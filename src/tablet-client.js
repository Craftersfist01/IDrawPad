const state = document.querySelector("#state");
const code = document.querySelector("#code");
const button = document.querySelector("#connect");
const video = document.querySelector("#screen");
const streamStatus = document.querySelector("#stream-status");
const canvas = document.querySelector("#input-canvas");
const ctx = canvas.getContext("2d", { alpha: true });

let poll = null, signal = null, peer = null, inputChannel = null;
let activePointerId = null, gestureStart = null, penInContact = false, lastActiveSample = null;
let lastPoint = null, clearTimer = 0, frameFallback = 0, ghostGeneration = 0;
const pointers = new Map();
let transform = { x: 0, y: 0, scale: 1, rotation: 0 };

function resize() {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.round(window.innerWidth * dpr);
  canvas.height = Math.round(window.innerHeight * dpr);
  canvas.style.width = "100vw";
  canvas.style.height = "100dvh";
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
}
function setStatus(message) { streamStatus.textContent = message; }
function showStream(message) { document.body.classList.add("streaming"); setStatus(message); }
function applyTransform() {
  document.documentElement.style.setProperty("--pan-x", transform.x + "px");
  document.documentElement.style.setProperty("--pan-y", transform.y + "px");
  document.documentElement.style.setProperty("--zoom", String(transform.scale));
  document.documentElement.style.setProperty("--rotation", transform.rotation + "rad");
}
function mapPoint(clientX, clientY) {
  const cx = innerWidth / 2 + transform.x, cy = innerHeight / 2 + transform.y;
  const dx = clientX - cx, dy = clientY - cy;
  const co = Math.cos(-transform.rotation), si = Math.sin(-transform.rotation);
  const x = (dx * co - dy * si) / transform.scale + innerWidth / 2;
  const y = (dx * si + dy * co) / transform.scale + innerHeight / 2;
  const vw = video.videoWidth || innerWidth, vh = video.videoHeight || innerHeight;
  const fit = Math.min(innerWidth / vw, innerHeight / vh);
  const w = vw * fit, h = vh * fit, left = (innerWidth - w) / 2, top = (innerHeight - h) / 2;
  return { x: Math.max(0, Math.min(1, (x - left) / w)), y: Math.max(0, Math.min(1, (y - top) / h)) };
}
function pressureOf(e) {
  if (e.pointerType === "mouse") return e.buttons ? 0.5 : 0;
  return Math.max(0, Math.min(1, Number.isFinite(e.pressure) ? e.pressure : 0));
}
function sendInput(phase, e) {
  if (!inputChannel || inputChannel.readyState !== "open") return false;
  const p = mapPoint(e.clientX, e.clientY);
  const payload = {
    phase, x: p.x, y: p.y, pressure: pressureOf(e),
    tiltX: Math.max(-90, Math.min(90, Number(e.tiltX) || 0)),
    tiltY: Math.max(-90, Math.min(90, Number(e.tiltY) || 0)),
    rotation: ((Number(e.twist) || 0) % 360 + 360) % 360,
    eraser: e.pointerType === "pen" && (e.button === 5 || (e.buttons & 32) !== 0),
    barrel: e.pointerType === "pen" && (e.buttons & 2) !== 0,
    pointerType: e.pointerType || "touch"
  };
  if (phase === "move" && inputChannel.bufferedAmount > 262144) return false;
  try { inputChannel.send(JSON.stringify(payload)); return true; }
  catch { setStatus("Eingabekanal überlastet. Verbindung wird geprüft …"); return false; }
}
function drawGhost(e) {
  const x = e.clientX, y = e.clientY, p = Math.max(0.12, pressureOf(e) || 0.45);
  if (!lastPoint) {
    lastPoint = { x, y };
    ctx.beginPath(); ctx.arc(x, y, 1.3 + p * 2.1, 0, Math.PI * 2);
    ctx.fillStyle = "rgba(255,255,255,.86)"; ctx.fill(); return;
  }
  ctx.beginPath(); ctx.moveTo(lastPoint.x, lastPoint.y); ctx.lineTo(x, y);
  ctx.strokeStyle = "rgba(255,255,255,.86)"; ctx.lineWidth = 1.2 + p * 3.8;
  ctx.lineCap = "round"; ctx.lineJoin = "round"; ctx.stroke(); lastPoint = { x, y };
}
function scheduleGhostClear() {
  const generation = ++ghostGeneration;
  clearTimeout(clearTimer); clearTimeout(frameFallback);
  clearTimer = setTimeout(() => {
    let cleared = false;
    const clear = () => {
      if (cleared || generation !== ghostGeneration) return;
      cleared = true; clearTimeout(frameFallback); ctx.clearRect(0, 0, innerWidth, innerHeight);
    };
    frameFallback = setTimeout(clear, 1100);
    if (typeof video.requestVideoFrameCallback === "function") video.requestVideoFrameCallback(() => clear());
    else setTimeout(clear, 300);
  }, 180);
}
function metrics() {
  const a = [...pointers.values()];
  if (a.length < 2) return null;
  const dx = a[1].x - a[0].x, dy = a[1].y - a[0].y;
  return { distance: Math.hypot(dx, dy), angle: Math.atan2(dy, dx), cx: (a[0].x + a[1].x) / 2, cy: (a[0].y + a[1].y) / 2 };
}
function stopActive(phase, e) {
  if (activePointerId === null) return;
  const endEvent = e.pointerId === activePointerId ? e : (lastActiveSample || e);
  sendInput(phase, endEvent); activePointerId = null; penInContact = false; lastActiveSample = null; lastPoint = null; scheduleGhostClear();
}
canvas.addEventListener("pointerdown", e => {
  e.preventDefault();
  try { canvas.setPointerCapture(e.pointerId); } catch {}
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, type: e.pointerType });
  if (e.pointerType === "touch" && penInContact) { pointers.delete(e.pointerId); return; }
  if (e.pointerType === "pen") {
    if (activePointerId !== null) stopActive("cancel", e);
    for (const [id, pointer] of pointers) if (pointer.type === "touch" && id !== e.pointerId) pointers.delete(id);
  }
  if (pointers.size >= 2) {
    if (activePointerId !== null) stopActive("up", e);
    const m = metrics(); if (m) gestureStart = { ...m, transform: { ...transform } };
    return;
  }
  if (pointers.size === 1 && (e.pointerType !== "touch" || !penInContact)) {
    if (!inputChannel || inputChannel.readyState !== "open") { setStatus("Stifteingabe noch nicht verbunden"); return; }
    activePointerId = e.pointerId; penInContact = e.pointerType === "pen"; lastActiveSample = e;
    ghostGeneration++; clearTimeout(clearTimer); clearTimeout(frameFallback); lastPoint = null;
    sendInput("down", e); drawGhost(e);
  }
});
canvas.addEventListener("pointermove", e => {
  if (!pointers.has(e.pointerId)) return;
  e.preventDefault(); pointers.set(e.pointerId, { x: e.clientX, y: e.clientY, type: e.pointerType });
  if (pointers.size >= 2) {
    const m = metrics();
    if (m && gestureStart) {
      transform.scale = Math.max(0.25, Math.min(5, gestureStart.transform.scale * m.distance / Math.max(1, gestureStart.distance)));
      transform.rotation = gestureStart.transform.rotation + m.angle - gestureStart.angle;
      transform.x = gestureStart.transform.x + m.cx - gestureStart.cx;
      transform.y = gestureStart.transform.y + m.cy - gestureStart.cy;
      applyTransform();
    }
    return;
  }
  if (activePointerId === e.pointerId) {
    const samples = typeof e.getCoalescedEvents === "function" ? e.getCoalescedEvents() : [e];
    for (const sample of (samples.length ? samples : [e])) { lastActiveSample = sample; sendInput("move", sample); drawGhost(sample); }
  }
});
function finishPointer(e, cancelled) {
  if (!pointers.has(e.pointerId)) return;
  if (activePointerId === e.pointerId) stopActive(cancelled ? "cancel" : "up", e);
  pointers.delete(e.pointerId); gestureStart = null;
  if (pointers.size === 2) { const m = metrics(); if (m) gestureStart = { ...m, transform: { ...transform } }; }
}
canvas.addEventListener("pointerup", e => finishPointer(e, false));
canvas.addEventListener("pointercancel", e => finishPointer(e, true));
canvas.addEventListener("lostpointercapture", e => finishPointer(e, true));
window.addEventListener("blur", () => {
  if (activePointerId !== null) {
    const p = pointers.get(activePointerId);
    if (p) sendInput("cancel", { clientX: p.x, clientY: p.y, pressure: 0, pointerType: p.type });
  }
  activePointerId = null; penInContact = false; lastActiveSample = null; pointers.clear(); gestureStart = null; lastPoint = null;
  sendRelease();
});
window.addEventListener("resize", resize);
async function sendRelease() {
  if (inputChannel && inputChannel.readyState === "open") {
    try { inputChannel.send(JSON.stringify({ phase: "cancel", x: 0, y: 0, pressure: 0, tiltX: 0, tiltY: 0, rotation: 0, eraser: false, barrel: false })); } catch {}
  }
}
window.addEventListener("pagehide", () => { sendRelease(); if (signal) signal.close(); if (peer) peer.close(); });
resize();

const waitIce = pc => pc.iceGatheringState === "complete" ? Promise.resolve() : new Promise(resolve => {
  const done = () => { if (pc.iceGatheringState === "complete") { pc.removeEventListener("icegatheringstatechange", done); resolve(); } };
  pc.addEventListener("icegatheringstatechange", done); setTimeout(resolve, 8000);
});
async function receiveOffer(sdp) {
  if (peer) peer.close();
  peer = new RTCPeerConnection({ iceServers: [] });
  peer.ondatachannel = e => {
    inputChannel = e.channel;
    inputChannel.onopen = () => setStatus("Livebild und Stifteingabe verbunden");
    inputChannel.onclose = () => { inputChannel = null; activePointerId = null; penInContact = false; setStatus("Stifteingabe getrennt"); };
    inputChannel.onerror = () => setStatus("Fehler im Stifteingabekanal");
  };
  peer.ontrack = e => {
    video.srcObject = e.streams[0];
    void video.play().catch(() => setStatus("Tippe auf die Seite, um die Videowiedergabe zu starten."));
    showStream("Livebild verbunden · Eingabekanal wird aufgebaut");
  };
  peer.onconnectionstatechange = () => {
    if (peer && ["failed", "disconnected", "closed"].includes(peer.connectionState)) {
      sendRelease(); setStatus("Verbindung unterbrochen. Seite neu laden, um erneut zu koppeln.");
    }
  };
  await peer.setRemoteDescription({ type: "offer", sdp });
  const answer = await peer.createAnswer(); await peer.setLocalDescription(answer); await waitIce(peer);
  if (signal && signal.readyState === WebSocket.OPEN && peer.localDescription) signal.send(JSON.stringify({ type: "answer", sdp: peer.localDescription.sdp }));
  showStream("Verbindung wird aufgebaut …");
}
button.addEventListener("click", async () => {
  button.disabled = true; state.textContent = "Kopplung wird angefragt …";
  try {
    const response = await fetch("/api/pair", {
      method: "POST", headers: { "content-type": "application/json" },
      body: JSON.stringify({ code: code.value, deviceName: /iPad/i.test(navigator.userAgent) ? "iPad" : /Android/i.test(navigator.userAgent) ? "Android-Tablet" : "Tablet" })
    });
    const result = await response.json();
    if (!response.ok) throw new Error(result.error || "Kopplung fehlgeschlagen");
    state.textContent = "Anfrage gesendet. Bestätige die Verbindung am PC.";
    poll = setInterval(async () => {
      try {
        const response = await fetch("/api/pair/" + encodeURIComponent(result.id));
        const pairing = await response.json();
        if (pairing.status === "approved") {
          clearInterval(poll);
          signal = new WebSocket((location.protocol === "https:" ? "wss:" : "ws:") + "//" + location.host + "/ws?token=" + encodeURIComponent(pairing.token) + "&role=tablet");
          state.textContent = "Freigegeben. Warte auf Videoverbindung …";
          signal.onmessage = async event => {
            try { const message = JSON.parse(event.data); if (message.type === "offer" && message.sdp) await receiveOffer(message.sdp); }
            catch (error) { state.textContent = "WebRTC-Fehler: " + String(error); }
          };
          signal.onclose = () => setStatus("Verbindung getrennt. Seite neu laden, um erneut zu koppeln.");
          signal.onerror = () => { state.textContent = "Lokale Signalisierung fehlgeschlagen."; };
        } else if (pairing.status === "rejected") {
          clearInterval(poll); state.textContent = "Die Kopplungsanfrage wurde abgelehnt."; button.disabled = false;
        }
      } catch (error) { clearInterval(poll); state.textContent = String(error); button.disabled = false; }
    }, 700);
  } catch (error) { state.textContent = String(error); button.disabled = false; }
});
code.addEventListener("input", () => { code.value = code.value.replace(/\D/g, "").slice(0, 6); });
