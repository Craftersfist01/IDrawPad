use axum::{
    extract::{ConnectInfo, Path, Query, State, ws::{Message, WebSocket, WebSocketUpgrade}},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use std::{
    collections::{HashMap, VecDeque},
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};
use tokio::sync::{mpsc, oneshot};

const PAIRING_ATTEMPT_WINDOW: Duration = Duration::from_secs(60);
const MAX_PAIRING_FAILURES: usize = 5;

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerInfo {
    pub address: String,
    pub port: u16,
    pub url: String,
    pub pairing_code: String,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PendingPairing {
    pub id: String,
    pub device_name: String,
    pub requested_at: u64,
}

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingStatus {
    pub status: String,
    pub token: Option<String>,
    pub message: Option<String>,
}

#[derive(Default)]
struct PairingState {
    code: String,
    pending: HashMap<String, PendingPairing>,
    approved: HashMap<String, String>,
    active_tokens: Vec<String>,
    peers: HashMap<String, HashMap<String, PeerSender>>,
    failed_pairing_attempts: HashMap<IpAddr, VecDeque<Instant>>,
}

#[derive(Clone)]
struct PeerSender {
    role: String,
    tx: mpsc::UnboundedSender<String>,
}

#[derive(Clone)]
struct HttpState {
    inner: Arc<Mutex<PairingState>>,
}

pub struct ConnectionServer {
    running: Mutex<Option<RunningServer>>,
}

struct RunningServer {
    info: ServerInfo,
    shutdown: Option<oneshot::Sender<()>>,
    task: std::thread::JoinHandle<()>,
    inner: Arc<Mutex<PairingState>>,
}

impl Default for ConnectionServer {
    fn default() -> Self {
        Self { running: Mutex::new(None) }
    }
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PairRequest {
    code: String,
    device_name: String,
}

#[derive(Deserialize)]
struct TokenQuery {
    token: String,
    role: String,
}

fn random_string(length: usize) -> String {
    rand::thread_rng()
        .sample_iter(&Alphanumeric)
        .take(length)
        .map(char::from)
        .collect()
}

fn pairing_code() -> String {
    format!("{:06}", rand::thread_rng().gen_range(0..1_000_000))
}

fn pairing_attempt_is_limited(state: &mut PairingState, client_ip: IpAddr, now: Instant) -> bool {
    state.failed_pairing_attempts.retain(|_, attempts| {
        while attempts
            .front()
            .is_some_and(|attempt| now.duration_since(*attempt) >= PAIRING_ATTEMPT_WINDOW)
        {
            attempts.pop_front();
        }
        !attempts.is_empty()
    });
    state
        .failed_pairing_attempts
        .get(&client_ip)
        .is_some_and(|attempts| attempts.len() >= MAX_PAIRING_FAILURES)
}

fn record_failed_pairing_attempt(state: &mut PairingState, client_ip: IpAddr, now: Instant) {
    state
        .failed_pairing_attempts
        .entry(client_ip)
        .or_default()
        .push_back(now);
}

pub fn start(server: &ConnectionServer) -> Result<ServerInfo, String> {
    let mut slot = server.running.lock().map_err(|_| "Serverstatus ist nicht verfügbar.")?;
    if let Some(running) = slot.as_ref() {
        return Ok(running.info.clone());
    }

    let address: IpAddr = local_ip_address::local_ip()
        .map_err(|error| format!("Lokale Netzwerkadresse konnte nicht ermittelt werden: {error}"))?;
    let listener = std::net::TcpListener::bind(SocketAddr::new(address, 0))
        .map_err(|error| format!("Lokaler Server konnte nicht gestartet werden: {error}"))?;
    listener.set_nonblocking(true).map_err(|error| error.to_string())?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let code = pairing_code();
    let inner = Arc::new(Mutex::new(PairingState { code: code.clone(), ..Default::default() }));
    let state = HttpState { inner: inner.clone() };
    let app = Router::new()
        .route("/", get(tablet_page))
        .route("/tablet.js", get(tablet_script))
        .route("/api/info", get(server_info))
        .route("/api/pair", post(request_pairing))
        .route("/api/pair/:id", get(pairing_status))
        .route("/ws", get(websocket))
        .with_state(state);
    let (shutdown_tx, shutdown_rx) = oneshot::channel();
    let task = std::thread::Builder::new()
        .name("idrawpad-local-server".into())
        .spawn(move || {
            let Ok(runtime) = tokio::runtime::Builder::new_multi_thread().enable_all().build() else { return; };
            runtime.block_on(async move {
                let Ok(listener) = tokio::net::TcpListener::from_std(listener) else { return; };
                let server = axum::serve(
                    listener,
                    app.into_make_service_with_connect_info::<SocketAddr>(),
                );
                tokio::select! {
                    _ = shutdown_rx => {},
                    _ = server => {},
                }
            });
        })
        .map_err(|error| format!("Serverthread konnte nicht gestartet werden: {error}"))?;

    let host = match address {
        IpAddr::V4(value) => value.to_string(),
        IpAddr::V6(value) => format!("[{value}]"),
    };
    let info = ServerInfo {
        address: address.to_string(),
        port,
        url: format!("http://{host}:{port}/"),
        pairing_code: code,
    };
    *slot = Some(RunningServer {
        info: info.clone(),
        shutdown: Some(shutdown_tx),
        task,
        inner,
    });
    Ok(info)
}

pub fn stop(server: &ConnectionServer) -> Result<(), String> {
    let mut slot = server.running.lock().map_err(|_| "Serverstatus ist nicht verfügbar.")?;
    if let Some(mut running) = slot.take() {
        if let Some(shutdown) = running.shutdown.take() { let _ = shutdown.send(()); }
        let _ = running.task.join();
    }
    Ok(())
}

pub fn pending(server: &ConnectionServer) -> Result<Vec<PendingPairing>, String> {
    let slot = server.running.lock().map_err(|_| "Serverstatus ist nicht verfügbar.")?;
    let Some(running) = slot.as_ref() else { return Ok(Vec::new()); };
    let state = running.inner.lock().map_err(|_| "Paarungsstatus ist nicht verfügbar.")?;
    Ok(state.pending.values().cloned().collect())
}

pub fn approve(server: &ConnectionServer, id: String) -> Result<String, String> {
    let slot = server.running.lock().map_err(|_| "Serverstatus ist nicht verfügbar.")?;
    let running = slot.as_ref().ok_or("Der Verbindungsserver läuft nicht.")?;
    let mut state = running.inner.lock().map_err(|_| "Paarungsstatus ist nicht verfügbar.")?;
    state.pending.remove(&id).ok_or("Diese Kopplungsanfrage existiert nicht mehr.")?;
    let token = random_string(48);
    state.approved.insert(id, token.clone());
    state.active_tokens.push(token.clone());
    Ok(token)
}

pub fn reject(server: &ConnectionServer, id: String) -> Result<(), String> {
    let slot = server.running.lock().map_err(|_| "Serverstatus ist nicht verfügbar.")?;
    let running = slot.as_ref().ok_or("Der Verbindungsserver läuft nicht.")?;
    let mut state = running.inner.lock().map_err(|_| "Paarungsstatus ist nicht verfügbar.")?;
    state.pending.remove(&id);
    Ok(())
}

pub fn connected_count(server: &ConnectionServer) -> Result<usize, String> {
    let slot = server.running.lock().map_err(|_| "Serverstatus ist nicht verfügbar.")?;
    let Some(running) = slot.as_ref() else { return Ok(0); };
    let state = running.inner.lock().map_err(|_| "Verbindungsstatus ist nicht verfügbar.")?;
    Ok(state.peers.values().filter(|peers| peers.values().any(|peer| peer.role == "tablet")).count())
}

async fn tablet_page() -> Html<&'static str> {
    Html(r##"<!doctype html>
<html lang="de">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,maximum-scale=1,user-scalable=no,viewport-fit=cover">
<meta name="theme-color" content="#111214">
<title>IDrawPad</title>
<style>
*{box-sizing:border-box}html,body{margin:0;width:100%;height:100%;background:#111214;color:#f1f2ee;font:15px system-ui}
body{min-height:100dvh;display:grid;place-items:center;padding:24px;touch-action:none;overscroll-behavior:none;user-select:none;-webkit-user-select:none}
.card{width:min(420px,100%);background:#1b1d21;border:1px solid #34363c;border-radius:18px;padding:26px}
h1{font-size:25px;margin:0 0 8px}p{color:#9a9da5;line-height:1.5;font-size:13px}
label{display:block;color:#a9e77d;font-size:11px;font-weight:700;letter-spacing:1px;margin:24px 0 8px}
input,button{width:100%;height:48px;border-radius:9px;font:inherit}
input{background:#101114;border:1px solid #41434b;color:white;padding:0 14px;font-size:22px;letter-spacing:5px;text-align:center}
button{margin-top:12px;border:0;background:#a9e77d;color:#17220f;font-weight:700}
#state{margin-top:18px;min-height:40px;color:#b9bdc3;font-size:13px;line-height:1.5}
#screen{display:none;position:fixed;inset:0;width:100%;height:100%;object-fit:contain;background:#08090b;transform:translate(var(--pan-x,0px),var(--pan-y,0px)) scale(var(--zoom,1)) rotate(var(--rotation,0rad));transform-origin:50% 50%}
#input-canvas{display:none;position:fixed;inset:0;width:100%;height:100%;touch-action:none;z-index:2;mix-blend-mode:difference}
#stream-status{display:none;position:fixed;left:50%;bottom:max(14px,env(safe-area-inset-bottom));transform:translateX(-50%);padding:8px 13px;border-radius:20px;background:#111214c9;color:#fff;font-size:12px;white-space:nowrap;pointer-events:none;z-index:3}
body.streaming{display:block;padding:0}body.streaming #screen,body.streaming #input-canvas,body.streaming #stream-status{display:block}body.streaming .card{display:none}
</style>
</head>
<body>
<main class="card">
<h1>IDrawPad verbinden</h1>
<p>Gib den sechsstelligen Kopplungscode ein, der in der Desktop-App angezeigt wird. Die Verbindung wird anschließend am PC bestätigt.</p>
<label for="code">KOPPLUNGSCODE</label>
<input id="code" inputmode="numeric" autocomplete="one-time-code" maxlength="6" placeholder="000000">
<button id="connect">Kopplung anfragen</button>
<div id="state" role="status">Warte auf Eingabe des Codes.</div>
</main>
<video id="screen" autoplay playsinline muted></video>
<canvas id="input-canvas"></canvas>
<div id="stream-status">Warte auf Desktop-Video …</div>
<script src="/tablet.js"></script>
</body>
</html>"##)
}

async fn tablet_script() -> impl IntoResponse {
    (
        [(axum::http::header::CONTENT_TYPE, "text/javascript; charset=utf-8")],
        include_str!("../../src/tablet-client.js"),
    )
}

async fn server_info(State(state): State<HttpState>) -> impl IntoResponse {
    let Ok(inner) = state.inner.lock() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error":"Serverstatus nicht verfügbar"}))).into_response();
    };
    (StatusCode::OK, Json(serde_json::json!({"service":"IDrawPad","pairingRequired":true,"status":"ready","codeLength":inner.code.len()}))).into_response()
}

async fn request_pairing(
    ConnectInfo(remote): ConnectInfo<SocketAddr>,
    State(state): State<HttpState>,
    Json(request): Json<PairRequest>,
) -> impl IntoResponse {
    let Ok(mut inner) = state.inner.lock() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error":"Serverstatus nicht verfügbar"}))).into_response();
    };
    let now = Instant::now();
    let client_ip = remote.ip();
    if pairing_attempt_is_limited(&mut inner, client_ip, now) {
        return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error":"Zu viele falsche Kopplungscodes. Bitte warte eine Minute."}))).into_response();
    }
    if request.code != inner.code {
        record_failed_pairing_attempt(&mut inner, client_ip, now);
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error":"Der Kopplungscode ist falsch."}))).into_response();
    }
    inner.failed_pairing_attempts.remove(&client_ip);
    if inner.pending.len() >= 5 {
        return (StatusCode::TOO_MANY_REQUESTS, Json(serde_json::json!({"error":"Zu viele offene Kopplungsanfragen."}))).into_response();
    }
    let id = random_string(24);
    let item = PendingPairing {
        id: id.clone(),
        device_name: request.device_name.chars().take(48).collect(),
        requested_at: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs(),
    };
    inner.pending.insert(id.clone(), item);
    (StatusCode::ACCEPTED, Json(serde_json::json!({"id":id,"status":"pending"}))).into_response()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::Ipv4Addr;

    #[test]
    fn limits_pairing_failures_per_ip_for_one_minute() {
        let mut state = PairingState::default();
        let now = Instant::now();
        let client_ip = IpAddr::V4(Ipv4Addr::LOCALHOST);

        for _ in 0..MAX_PAIRING_FAILURES {
            record_failed_pairing_attempt(&mut state, client_ip, now);
        }
        assert!(pairing_attempt_is_limited(&mut state, client_ip, now));
        assert!(!pairing_attempt_is_limited(
            &mut state,
            IpAddr::V4(Ipv4Addr::new(192, 168, 1, 2)),
            now
        ));
        assert!(!pairing_attempt_is_limited(
            &mut state,
            client_ip,
            now + PAIRING_ATTEMPT_WINDOW
        ));
    }
}

async fn pairing_status(
    State(state): State<HttpState>,
    Path(id): Path<String>,
) -> impl IntoResponse {
    let Ok(inner) = state.inner.lock() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"status":"error"}))).into_response();
    };
    if let Some(token) = inner.approved.get(&id) {
        return (StatusCode::OK, Json(PairingStatus { status:"approved".into(), token:Some(token.clone()), message:None })).into_response();
    }
    if inner.pending.contains_key(&id) {
        return (StatusCode::OK, Json(PairingStatus { status:"pending".into(), token:None, message:None })).into_response();
    }
    (StatusCode::OK, Json(PairingStatus { status:"rejected".into(), token:None, message:Some("Anfrage abgelehnt oder abgelaufen".into()) })).into_response()
}

async fn websocket(
    ws: WebSocketUpgrade,
    State(state): State<HttpState>,
    Query(query): Query<TokenQuery>,
) -> impl IntoResponse {
    if query.role != "desktop" && query.role != "tablet" {
        return StatusCode::BAD_REQUEST.into_response();
    }
    let valid = state.inner.lock().map(|inner| inner.active_tokens.iter().any(|token| token == &query.token)).unwrap_or(false);
    if !valid { return StatusCode::UNAUTHORIZED.into_response(); }
    let peer_id = random_string(24);
    ws.on_upgrade(move |socket| handle_socket(socket, query.token, query.role, peer_id, state)).into_response()
}

async fn handle_socket(mut socket: WebSocket, token: String, role: String, peer_id: String, state: HttpState) {
    let (tx, mut rx) = mpsc::unbounded_channel::<String>();
    let peer_available = {
        let Ok(mut inner) = state.inner.lock() else { return; };
        let peers = inner.peers.entry(token.clone()).or_default();
        if peers.len() >= 2 || peers.values().any(|peer| peer.role == role) {
            None
        } else {
            let existing_roles: Vec<String> = peers.values().map(|peer| peer.role.clone()).collect();
            peers.insert(peer_id.clone(), PeerSender { role: role.clone(), tx: tx.clone() });
            Some(existing_roles)
        }
    };
    let Some(peer_available) = peer_available else {
        let _ = socket.send(Message::Close(None)).await;
        return;
    };
    for existing_role in peer_available {
        let message = serde_json::json!({"type":"peer-available","role":existing_role}).to_string();
        let _ = tx.send(message);
    }
    if let Ok(inner) = state.inner.lock() {
        if let Some(peers) = inner.peers.get(&token) {
            for (id, peer) in peers {
                if id != &peer_id {
                    let _ = peer.tx.send(serde_json::json!({"type":"peer-available","role":role}).to_string());
                }
            }
        }
    }

    let (mut sender, mut receiver) = socket.split();
    loop {
        tokio::select! {
            incoming = receiver.next() => {
                match incoming {
                    Some(Ok(Message::Text(text))) => {
                        if text.len() > 65_536 { let _ = sender.send(Message::Close(None)).await; break; }
                        let parsed: serde_json::Value = match serde_json::from_str(text.as_str()) {
                            Ok(value) => value,
                            Err(_) => continue,
                        };
                        let kind = parsed.get("type").and_then(|value| value.as_str()).unwrap_or("");
                        if kind != "offer" && kind != "answer" { continue; }
                        let Ok(inner) = state.inner.lock() else { break; };
                        if let Some(peers) = inner.peers.get(&token) {
                            for (id, peer) in peers {
                                if id != &peer_id { let _ = peer.tx.send(text.to_string()); }
                            }
                        }
                    }
                    Some(Ok(Message::Ping(data))) => { if sender.send(Message::Pong(data)).await.is_err() { break; } }
                    Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                    _ => {}
                }
            }
            outgoing = rx.recv() => {
                match outgoing {
                    Some(text) => if sender.send(Message::Text(text.into())).await.is_err() { break; },
                    None => break,
                }
            }
        }
    }

    if let Ok(mut inner) = state.inner.lock() {
        let remove_group = if let Some(peers) = inner.peers.get_mut(&token) {
            peers.remove(&peer_id);
            peers.is_empty()
        } else {
            false
        };
        if remove_group { inner.peers.remove(&token); }
    }
}
