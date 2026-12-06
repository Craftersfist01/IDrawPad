use axum::{
    extract::{Path, Query, State, ws::{Message, WebSocket, WebSocketUpgrade}},
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Json, Router,
};
use futures_util::{SinkExt, StreamExt};
use rand::{distributions::Alphanumeric, Rng};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashMap,
    net::{IpAddr, SocketAddr},
    sync::{Arc, Mutex},
};
use tokio::sync::{mpsc, oneshot};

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
                let server = axum::serve(listener, app);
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
<script>
const state=document.querySelector('#state'),code=document.querySelector('#code'),button=document.querySelector('#connect'),video=document.querySelector('#screen'),streamStatus=document.querySelector('#stream-status'),canvas=document.querySelector('#input-canvas'),ctx=canvas.getContext('2d');
let poll=null,signal=null,peer=null,inputChannel=null,active=false,gestureStart=null;
const pointers=new Map();
let transform={x:0,y:0,scale:1,rotation:0},lastPoint=null,clearTimer=0,frameFallback=0,ghostGeneration=0;
function resize(){const dpr=Math.min(devicePixelRatio||1,2);canvas.width=Math.round(innerWidth*dpr);canvas.height=Math.round(innerHeight*dpr);canvas.style.width='100vw';canvas.style.height='100dvh';ctx.setTransform(dpr,0,0,dpr,0,0);}
function setStatus(message){streamStatus.textContent=message;}
function showStream(message){document.body.classList.add('streaming');setStatus(message);}
function sendInput(phase,event){if(!inputChannel||inputChannel.readyState!=='open')return;const p=mapPoint(event.clientX,event.clientY);inputChannel.send(JSON.stringify({phase,x:p.x,y:p.y,pressure:Math.max(0,Math.min(1,event.pressure||0.5))}));}
function mapPoint(clientX,clientY){
 const cx=innerWidth/2+transform.x,cy=innerHeight/2+transform.y,dx=clientX-cx,dy=clientY-cy,co=Math.cos(-transform.rotation),si=Math.sin(-transform.rotation);
 const x=(dx*co-dy*si)/transform.scale+innerWidth/2,y=(dx*si+dy*co)/transform.scale+innerHeight/2;
 const vw=video.videoWidth||innerWidth,vh=video.videoHeight||innerHeight,scale=Math.min(innerWidth/vw,innerHeight/vh),w=vw*scale,h=vh*scale,left=(innerWidth-w)/2,top=(innerHeight-h)/2;
 return {x:Math.max(0,Math.min(1,(x-left)/w)),y:Math.max(0,Math.min(1,(y-top)/h))};
}
function drawGhost(event){const x=event.clientX,y=event.clientY,p=Math.max(.15,event.pressure||.5);if(!lastPoint){lastPoint={x,y};ctx.beginPath();ctx.arc(x,y,1.5+p*2,0,Math.PI*2);ctx.fillStyle='rgba(255,255,255,.82)';ctx.fill();return;}ctx.beginPath();ctx.moveTo(lastPoint.x,lastPoint.y);ctx.lineTo(x,y);ctx.strokeStyle='rgba(255,255,255,.82)';ctx.lineWidth=1.5+p*3.5;ctx.lineCap='round';ctx.lineJoin='round';ctx.stroke();lastPoint={x,y};}
function scheduleGhostClear(){const generation=++ghostGeneration;clearTimeout(clearTimer);clearTimeout(frameFallback);clearTimer=setTimeout(()=>{let cleared=false;const clear=()=>{if(cleared||generation!==ghostGeneration)return;cleared=true;clearTimeout(frameFallback);ctx.clearRect(0,0,innerWidth,innerHeight);};frameFallback=setTimeout(clear,900);if(typeof video.requestVideoFrameCallback==='function')video.requestVideoFrameCallback(()=>clear());else setTimeout(clear,250);},180);}
function metrics(){const a=[...pointers.values()];if(a.length<2)return null;const dx=a[1].x-a[0].x,dy=a[1].y-a[0].y;return {distance:Math.hypot(dx,dy),angle:Math.atan2(dy,dx),cx:(a[0].x+a[1].x)/2,cy:(a[0].y+a[1].y)/2};}
function applyTransform(){document.documentElement.style.setProperty('--pan-x',transform.x+'px');document.documentElement.style.setProperty('--pan-y',transform.y+'px');document.documentElement.style.setProperty('--zoom',String(transform.scale));document.documentElement.style.setProperty('--rotation',transform.rotation+'rad');}
canvas.addEventListener('pointerdown',e=>{
 e.preventDefault();canvas.setPointerCapture(e.pointerId);pointers.set(e.pointerId,{x:e.clientX,y:e.clientY});
 if(pointers.size===1){ghostGeneration++;clearTimeout(clearTimer);clearTimeout(frameFallback);active=true;lastPoint=null;sendInput('down',e);drawGhost(e);}
 else if(pointers.size===2){if(active){sendInput('up',e);active=false;scheduleGhostClear();}const m=metrics();if(m)gestureStart={...m,transform:{...transform}};}
});
canvas.addEventListener('pointermove',e=>{
 if(!pointers.has(e.pointerId))return;e.preventDefault();pointers.set(e.pointerId,{x:e.clientX,y:e.clientY});
 if(pointers.size>=2){const m=metrics();if(m&&gestureStart){transform.scale=Math.max(.25,Math.min(5,gestureStart.transform.scale*m.distance/Math.max(1,gestureStart.distance)));transform.rotation=gestureStart.transform.rotation+m.angle-gestureStart.angle;transform.x=gestureStart.transform.x+m.cx-gestureStart.cx;transform.y=gestureStart.transform.y+m.cy-gestureStart.cy;applyTransform();}return;}
 if(active){for(const sample of (e.getCoalescedEvents?.()||[e])){sendInput('move',sample);drawGhost(sample);}}
});
function finishPointer(e){if(!pointers.has(e.pointerId))return;if(active){sendInput('up',e);active=false;}pointers.delete(e.pointerId);gestureStart=null;if(!pointers.size){lastPoint=null;scheduleGhostClear();}}
canvas.addEventListener('pointerup',finishPointer);canvas.addEventListener('pointercancel',e=>{if(active&&inputChannel?.readyState==='open')sendInput('cancel',e);finishPointer(e);});canvas.addEventListener('lostpointercapture',finishPointer);
window.addEventListener('resize',resize);resize();
const waitIce=pc=>pc.iceGatheringState==='complete'?Promise.resolve():new Promise(resolve=>{const done=()=>{if(pc.iceGatheringState==='complete'){pc.removeEventListener('icegatheringstatechange',done);resolve();}};pc.addEventListener('icegatheringstatechange',done);setTimeout(resolve,8000);});
async function receiveOffer(sdp){
 peer=new RTCPeerConnection({iceServers:[]});
 peer.ondatachannel=e=>{inputChannel=e.channel;inputChannel.onopen=()=>setStatus('Live-Video und Stifteingabe verbunden');inputChannel.onclose=()=>setStatus('Stifteingabe getrennt');};
 peer.ontrack=e=>{video.srcObject=e.streams[0];void video.play().catch(()=>{});showStream('Live-Video verbunden · warte auf Eingabekanal');};
 peer.onconnectionstatechange=()=>{if(peer.connectionState==='failed'||peer.connectionState==='disconnected')setStatus('Videoverbindung unterbrochen');};
 await peer.setRemoteDescription({type:'offer',sdp});const answer=await peer.createAnswer();await peer.setLocalDescription(answer);await waitIce(peer);
 if(signal&&signal.readyState===WebSocket.OPEN)signal.send(JSON.stringify({type:'answer',sdp:peer.localDescription.sdp}));showStream('Verbindung wird aufgebaut …');
}
button.addEventListener('click',async()=>{
 button.disabled=true;state.textContent='Kopplung wird angefragt …';
 try{
  const response=await fetch('/api/pair',{method:'POST',headers:{'content-type':'application/json'},body:JSON.stringify({code:code.value,deviceName:/iPad/i.test(navigator.userAgent)?'iPad':/Android/i.test(navigator.userAgent)?'Android-Tablet':'Tablet'})});
  const result=await response.json();if(!response.ok)throw Error(result.error||'Kopplung fehlgeschlagen');state.textContent='Anfrage gesendet. Bestätige die Verbindung am PC.';
  poll=setInterval(async()=>{try{const check=await fetch('/api/pair/'+encodeURIComponent(result.id));const status=await check.json();
   if(status.status==='approved'){clearInterval(poll);signal=new WebSocket('ws://'+location.host+'/ws?token='+encodeURIComponent(status.token)+'&role=tablet');state.textContent='Freigegeben. Warte auf Videoverbindung …';
    signal.onmessage=async event=>{try{const message=JSON.parse(event.data);if(message.type==='offer')await receiveOffer(message.sdp);}catch(error){state.textContent='WebRTC-Fehler: '+error;}};
    signal.onclose=()=>{setStatus('Verbindung getrennt. Seite neu laden, um erneut zu koppeln.');};
    signal.onerror=()=>{state.textContent='Lokale Signalisierung fehlgeschlagen.';};
   }else if(status.status==='rejected'){clearInterval(poll);state.textContent='Die Kopplungsanfrage wurde abgelehnt.';button.disabled=false;}
  }catch(error){clearInterval(poll);state.textContent=String(error);button.disabled=false;}},700);
 }catch(error){state.textContent=String(error);button.disabled=false;}
});
code.addEventListener('input',()=>{code.value=code.value.replace(/\D/g,'').slice(0,6);});
</script>
</body>
</html>"##)
}

async fn server_info(State(state): State<HttpState>) -> impl IntoResponse {
    let Ok(inner) = state.inner.lock() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error":"Serverstatus nicht verfügbar"}))).into_response();
    };
    (StatusCode::OK, Json(serde_json::json!({"service":"IDrawPad","pairingRequired":true,"status":"ready","codeLength":inner.code.len()}))).into_response()
}

async fn request_pairing(
    State(state): State<HttpState>,
    Json(request): Json<PairRequest>,
) -> impl IntoResponse {
    let Ok(mut inner) = state.inner.lock() else {
        return (StatusCode::INTERNAL_SERVER_ERROR, Json(serde_json::json!({"error":"Serverstatus nicht verfügbar"}))).into_response();
    };
    if request.code != inner.code {
        return (StatusCode::UNAUTHORIZED, Json(serde_json::json!({"error":"Der Kopplungscode ist falsch."}))).into_response();
    }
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
