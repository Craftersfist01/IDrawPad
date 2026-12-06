import "./style.css";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";

type CaptureFrameEvent = { dataUrl: string; width: number; height: number; frameNumber: number; fps: number };

type CaptureSnapshot = { dataUrl: string; width: number; height: number };

type Status = "offline" | "ready" | "connected";
const app = document.querySelector<HTMLDivElement>("#app")!;

app.innerHTML = `
  <main class="shell">
    <aside class="sidebar">
      <div class="brand"><div class="brand-mark">i</div><div><b>IDrawPad</b><small>WIRELESS DRAWING SURFACE</small></div></div>
      <div class="nav-label">WORKSPACE</div>
      <button class="nav-item active"><span class="nav-icon">▦</span> Overview</button>
      <button class="nav-item" id="devices-nav"><span class="nav-icon">▣</span> Devices <span class="nav-count">0</span></button>
      <div class="sidebar-bottom">
        <div class="local-card"><span class="pulse"></span><div><b>Local mode</b><small>No cloud connection</small></div></div>
        <div class="version">IDrawPad <span>v0.1.0 · Prototype</span></div>
      </div>
    </aside>
    <section class="main">
      <header class="topbar"><div><span class="eyebrow">YOUR WORKSPACE</span><h1>Overview</h1></div><div class="top-status"><span class="status-dot"></span><span id="status-label">Not connected</span></div></header>
      <section class="welcome"><div><div class="eyebrow">WIRELESS DRAWING, WITHOUT THE CABLES</div><h2>Your iPad.<br><em>Your desktop.</em></h2><p>Turn your tablet into a precise wireless drawing surface for your PC.</p></div><div class="hero-art"><div class="monitor"><div class="monitor-screen"><div class="screen-window"><i></i><i></i><i></i></div><div class="screen-stroke"></div><div class="screen-stroke second"></div></div><div class="monitor-stand"></div></div><div class="tablet"><div class="tablet-screen"><div class="tablet-line"></div><div class="tablet-line two"></div></div><div class="pencil"></div></div><div class="orbit orbit-one"></div><div class="orbit orbit-two"></div></div></section>
      <section class="grid">
        <article class="panel setup-panel"><div class="panel-heading"><div><span class="eyebrow">STEP 01</span><h3>Choose your workspace</h3></div><span class="step-number">01</span></div><p class="muted">Select the part of your desktop that should appear on your tablet.</p><div class="capture-stage" id="capture-stage"><div class="capture-preview"><div class="capture-top"><span></span><span></span><span></span><label>Desktop preview</label></div><div class="capture-content"><div class="fake-window"><div class="fake-toolbar"></div><div class="fake-canvas"><div class="fake-art"></div><div class="selection-frame"><b>SELECTED AREA</b><i></i><i></i><i></i><i></i></div></div></div></div><img class="capture-image" id="capture-image" alt="Captured Windows screen preview" hidden /><div class="region-overlay" id="region-overlay" hidden><div class="region-rect" id="region-rect"></div><span>Ziehe ein Rechteck über den gewünschten Bereich</span></div></div><button class="primary-button" id="select-area"><span>＋</span> Bildschirm oder Fenster auswählen</button><div class="region-actions"><button class="secondary-button region-button" id="region-button" hidden>Bereich ausschneiden</button><button class="secondary-button region-button" id="reset-region" hidden>Gesamte Aufnahme</button></div><div class="hint" id="capture-hint">Öffnet die native Windows-Auswahl für Bildschirm oder Fenster.</div></article>
        <article class="panel connect-panel"><div class="panel-heading"><div><span class="eyebrow">STEP 02</span><h3>Connect a device</h3></div><span class="step-number">02</span></div><p class="muted">Open the local tablet page on your iPad or Android tablet.</p><div class="qr-placeholder server-details" id="server-details"><div class="qr-lock">⌁</div><b id="server-title">Local server stopped</b><span id="server-url">Start the server to show the tablet address.</span><div class="pair-code" id="pair-code" hidden>------</div></div><div class="connect-row"><div><small>CONNECTION</small><b id="connection-text">Server offline</b></div><span class="connection-pill" id="connection-pill">Offline</span></div><button class="secondary-button" id="start-server">Start local connection <span>↗</span></button><div class="pairing-requests" id="pairing-requests"><span>No pending pairing requests.</span></div><div class="hint">Tablet and PC must be on the same Wi-Fi/LAN. Every new device needs desktop approval.</div></article>
      </section>
      <section class="bottom-grid">
        <article class="panel compact"><div class="panel-heading"><h3>Input settings</h3><span class="muted tiny">Preview</span></div><div class="setting-row"><div><b>Drawing input</b><small>One pointer draws on the PC</small></div><span class="toggle on"></span></div><div class="setting-row"><div><b>Two-finger navigation</b><small>Pan, zoom and rotate locally</small></div><span class="toggle on"></span></div><div class="setting-row"><div><b>Ghost stroke preview</b><small>Instant translucent local line</small></div><span class="toggle on"></span></div></article>
        <article class="panel compact"><div class="panel-heading"><h3>Connection quality</h3><span class="muted tiny">Waiting for connection</span></div><div class="quality-empty"><div class="quality-icon">⌁</div><b>No active session</b><span>Latency and video statistics will appear here.</span></div></article>
      </section>
      <footer>Built for focus. Designed to stay out of your way. <span>Windows first · Linux later</span></footer>
    </section>
  </main>
  <div class="toast" id="toast" role="status"></div>
`;

const toast = document.querySelector<HTMLDivElement>("#toast")!;
let toastTimer = 0;
function notify(message: string) {
  toast.textContent = message;
  toast.classList.add("visible");
  window.clearTimeout(toastTimer);
  toastTimer = window.setTimeout(() => toast.classList.remove("visible"), 3200);
}
const captureButton = document.querySelector<HTMLButtonElement>("#select-area")!;
const captureHint = document.querySelector<HTMLDivElement>("#capture-hint")!;
const captureImage = document.querySelector<HTMLImageElement>("#capture-image")!;
const regionButton = document.querySelector<HTMLButtonElement>("#region-button")!;
const resetRegionButton = document.querySelector<HTMLButtonElement>("#reset-region")!;
const regionOverlay = document.querySelector<HTMLDivElement>("#region-overlay")!;
const regionRect = document.querySelector<HTMLDivElement>("#region-rect")!;
const captureStage = document.querySelector<HTMLDivElement>("#capture-stage")!;

const rtcCanvas = document.createElement("canvas");
rtcCanvas.width = 1280;
rtcCanvas.height = 720;
const rtcContext = rtcCanvas.getContext("2d", { alpha: false });
let rtcPeer: RTCPeerConnection | null = null;
let rtcSocket: WebSocket | null = null;
let rtcStream: MediaStream | null = null;
let rtcInputChannel: RTCDataChannel | null = null;
let rtcOfferStarted = false;
let rtcFramePending = false;
let inputQueue: Promise<void> = Promise.resolve();
let lastInputErrorAt = 0;
let sourceCaptureWidth = 0;
let sourceCaptureHeight = 0;
let captureStopping = false;

function queuePointerRelease() {
  inputQueue = inputQueue.then(async () => {
    await invoke("release_pointer");
  }).catch(() => undefined);
}

function closeDesktopRtc() {
  queuePointerRelease();
  rtcInputChannel?.close();
  rtcInputChannel = null;
  rtcSocket?.close();
  rtcSocket = null;
  rtcPeer?.close();
  rtcPeer = null;
  rtcStream?.getTracks().forEach((track) => track.stop());
  rtcStream = null;
  rtcOfferStarted = false;
}

function waitForIceGathering(peer: RTCPeerConnection): Promise<void> {
  if (peer.iceGatheringState === "complete") return Promise.resolve();
  return new Promise((resolve) => {
    const finish = () => {
      if (peer.iceGatheringState === "complete") {
        peer.removeEventListener("icegatheringstatechange", finish);
        resolve();
      }
    };
    peer.addEventListener("icegatheringstatechange", finish);
    window.setTimeout(resolve, 8000);
  });
}

async function startDesktopRtc(token: string) {
  closeDesktopRtc();
  if (!serverAddress) throw new Error("Lokale Serveradresse fehlt.");
  const socketUrl = new URL(serverAddress);
  socketUrl.protocol = socketUrl.protocol === "https:" ? "wss:" : "ws:";
  socketUrl.pathname = "/ws";
  socketUrl.searchParams.set("token", token);
  socketUrl.searchParams.set("role", "desktop");

  const peer = new RTCPeerConnection({ iceServers: [] });
  rtcPeer = peer;
  const inputChannel = peer.createDataChannel("input", { ordered: true });
  rtcInputChannel = inputChannel;
  inputChannel.onmessage = (event) => {
    // Tauri commands are asynchronous. Serialize them so an up/cancel can never
    // overtake earlier move events and leave a mouse or pen button held down.
    inputQueue = inputQueue.then(async () => {
      try {
        const input = JSON.parse(String(event.data)) as {
          phase: string; x: number; y: number; pressure: number;
          tiltX?: number; tiltY?: number; rotation?: number; eraser?: boolean; barrel?: boolean;
          pointerType?: string;
        };
        if (!["down", "move", "up", "cancel"].includes(input.phase)) return;
        if (![input.x, input.y, input.pressure].every(Number.isFinite)) return;
        const mappedInput = { ...input };
        if (selectedRegion && sourceCaptureWidth > 1 && sourceCaptureHeight > 1) {
          mappedInput.x = (selectedRegion.x + input.x * Math.max(0, selectedRegion.width - 1)) / (sourceCaptureWidth - 1);
          mappedInput.y = (selectedRegion.y + input.y * Math.max(0, selectedRegion.height - 1)) / (sourceCaptureHeight - 1);
        }
        await invoke("inject_pointer", { input: mappedInput });
      } catch (error) {
        const now = Date.now();
        if (now - lastInputErrorAt > 1200) {
          lastInputErrorAt = now;
          notify("Windows-Stifteingabe fehlgeschlagen: " + String(error));
        }
      }
    });
  };
  inputChannel.onopen = () => {
    const label = document.querySelector<HTMLSpanElement>("#status-label");
    if (label) label.textContent = "Tablet video + stylus input connected";
  };
  inputChannel.onclose = () => {
    if (rtcInputChannel === inputChannel) queuePointerRelease();
  };
  rtcStream = rtcCanvas.captureStream(30);
  for (const track of rtcStream.getTracks()) peer.addTrack(track, rtcStream);

  peer.onconnectionstatechange = () => {
    const label = document.querySelector<HTMLSpanElement>("#status-label");
    if (peer.connectionState === "connected") {
      if (label) label.textContent = "Tablet video + input connected";
      notify("WebRTC-Livevideo ist verbunden.");
    } else if (peer.connectionState === "failed" || peer.connectionState === "disconnected") {
      if (rtcPeer === peer) queuePointerRelease();
      if (label) label.textContent = "Video connection interrupted";
    }
  };

  const socket = new WebSocket(socketUrl);
  rtcSocket = socket;
  socket.onmessage = async (event) => {
    try {
      const message = JSON.parse(String(event.data)) as { type?: string; role?: string; sdp?: string };
      if (message.type === "peer-available" && message.role === "tablet" && !rtcOfferStarted) {
        rtcOfferStarted = true;
        const offer = await peer.createOffer();
        await peer.setLocalDescription(offer);
        await waitForIceGathering(peer);
        if (socket.readyState === WebSocket.OPEN && peer.localDescription) {
          socket.send(JSON.stringify({ type: "offer", sdp: peer.localDescription.sdp }));
        }
      } else if (message.type === "answer" && message.sdp) {
        await peer.setRemoteDescription({ type: "answer", sdp: message.sdp });
      }
    } catch (error) {
      notify("WebRTC-Signalisierung fehlgeschlagen: " + String(error));
    }
  };
  socket.onopen = () => {
    const label = document.querySelector<HTMLSpanElement>("#status-label");
    if (label) label.textContent = "Waiting for tablet video";
  };
  socket.onerror = () => notify("WebSocket-Signalisierung konnte nicht geöffnet werden.");
  socket.onclose = () => {
    if (rtcSocket === socket) {
      peer.close();
      queuePointerRelease();
      rtcInputChannel = null;
      rtcPeer = null;
      rtcStream?.getTracks().forEach((track) => track.stop());
      rtcStream = null;
      const label = document.querySelector<HTMLSpanElement>("#status-label");
      if (label) label.textContent = "Not connected";
    }
  };
}

function updateRtcFrame(dataUrl: string) {
  if (!rtcContext) return;
  const image = new Image();
  if (rtcFramePending) return;
  rtcFramePending = true;
  image.onload = () => {
    rtcFramePending = false;
    const scale = Math.min(1, 1920 / image.naturalWidth, 1080 / image.naturalHeight);
    const width = Math.max(1, Math.round(image.naturalWidth * scale));
    const height = Math.max(1, Math.round(image.naturalHeight * scale));
    if (rtcCanvas.width !== width || rtcCanvas.height !== height) {
      rtcCanvas.width = width;
      rtcCanvas.height = height;
    }
    rtcContext.drawImage(image, 0, 0, width, height);
  };
  image.onerror = () => { rtcFramePending = false; };
  image.src = dataUrl;
}
let originalCapture = "";
let selectedRegion: { x: number; y: number; width: number; height: number } | null = null;
let liveCapture = false;
let hasLiveFrame = false;
let selectingRegion = false;
let selectionStart: { x: number; y: number } | null = null;

function getImageContentRect(): DOMRect {
  const box = captureImage.getBoundingClientRect();
  const imageRatio = captureImage.naturalWidth / captureImage.naturalHeight;
  const boxRatio = box.width / box.height;
  let width = box.width;
  let height = box.height;
  if (imageRatio > boxRatio) height = width / imageRatio;
  else width = height * imageRatio;
  return new DOMRect(
    box.left + (box.width - width) / 2,
    box.top + (box.height - height) / 2,
    width,
    height,
  );
}
if ("__TAURI_INTERNALS__" in window) {
  void listen<CaptureFrameEvent>("capture-frame", ({ payload }) => {
    updateRtcFrame(payload.dataUrl);
    captureImage.src = payload.dataUrl;
    captureImage.hidden = false;
    if (!hasLiveFrame) {
      originalCapture = payload.dataUrl;
      sourceCaptureWidth = payload.width;
      sourceCaptureHeight = payload.height;
      hasLiveFrame = true;
      regionButton.hidden = false;
      notify("Kontinuierliche Aufnahme gestartet.");
    }
    captureHint.textContent = `Live-Aufnahme · ${payload.width} × ${payload.height} px · ${payload.fps} FPS`;
  });
  void listen<string>("capture-error", ({ payload }) => {
    liveCapture = false;
    captureStopping = true;
    captureButton.disabled = true;
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
    captureHint.textContent = "Die kontinuierliche Aufnahme wurde wegen eines Fehlers beendet.";
    notify(payload);
  });
  void listen("capture-closed", () => {
    liveCapture = false;
    captureStopping = true;
    captureButton.disabled = true;
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
    captureHint.textContent = "Das Aufnahmefenster wurde geschlossen.";
  });
  void listen("capture-stopped", () => {
    liveCapture = false;
    captureStopping = false;
    captureButton.disabled = false;
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
  });
}

captureButton.addEventListener("click", async () => {
  if (!("__TAURI_INTERNALS__" in window)) {
    notify("Die kontinuierliche Aufnahme funktioniert nur in der Windows-Desktop-App.");
    return;
  }

  captureButton.disabled = true;
  try {
    if (liveCapture) {
      captureStopping = true;
      await invoke("stop_live_capture");
      captureHint.textContent = "Aufnahme wird beendet …";
      liveCapture = false;
    } else {
      captureStopping = false;
      hasLiveFrame = false;
      sourceCaptureWidth = 0;
      sourceCaptureHeight = 0;
      originalCapture = "";
      selectedRegion = null;
      delete captureStage.dataset.region;
      selectingRegion = false;
      regionOverlay.hidden = true;
      regionButton.hidden = true;
      resetRegionButton.hidden = true;
      captureHint.textContent = "Wähle im Windows-Dialog einen Bildschirm oder ein Fenster aus.";
      liveCapture = true;
      captureButton.innerHTML = "<span>■</span> Aufnahme stoppen";
      captureHint.textContent = "Warte auf die Windows-Auswahl …";
      await invoke("start_live_capture");
    }
  } catch (error) {
    const message = String(error);
    if (message.toLowerCase().includes("abgebrochen") || message.toLowerCase().includes("interrupted")) {
      captureHint.textContent = "Auswahl abgebrochen. Du kannst es erneut versuchen.";
    } else {
      captureHint.textContent = "Aufnahme konnte nicht gestartet werden.";
      notify(message);
    }
    liveCapture = false;
    captureStopping = false;
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
  } finally {
    captureButton.disabled = captureStopping;
  }
});

regionButton.addEventListener("click", async () => {
  if (!originalCapture) return;
  selectingRegion = !selectingRegion;
  if (selectingRegion) {
    resetRegionButton.hidden = true;
    selectedRegion = null;
    if (liveCapture) {
      await invoke("set_capture_region", { region: null });
      captureImage.src = originalCapture;
      await captureImage.decode();
    }
  }
  regionOverlay.hidden = !selectingRegion;
  regionButton.textContent = selectingRegion ? "Auswahl abbrechen" : "Bereich ausschneiden";
  captureHint.textContent = selectingRegion
    ? "Ziehe mit der Maus einen Rahmen auf dem Bild."
    : "Bereichsauswahl beendet.";
  if (!selectingRegion) selectionStart = null;
});

resetRegionButton.addEventListener("click", () => {
  if (!originalCapture) return;
  captureImage.src = originalCapture;
  void invoke("set_capture_region", { region: null }).catch((error) => notify(String(error)));
  delete captureStage.dataset.region;
  resetRegionButton.hidden = true;
  selectedRegion = null;
  selectingRegion = false;
  regionOverlay.hidden = true;
  regionButton.textContent = "Bereich ausschneiden";
  captureHint.textContent = "Gesamte Bildschirm- oder Fensteraufnahme wiederhergestellt.";
});

regionOverlay.addEventListener("pointerdown", (event) => {
  if (!selectingRegion) return;
  const bounds = getImageContentRect();
  const x = Math.max(bounds.left, Math.min(event.clientX, bounds.right));
  const y = Math.max(bounds.top, Math.min(event.clientY, bounds.bottom));
  selectionStart = { x, y };
  regionRect.style.left = `${x - captureStage.getBoundingClientRect().left}px`;
  regionRect.style.top = `${y - captureStage.getBoundingClientRect().top}px`;
  regionRect.style.width = "0px";
  regionRect.style.height = "0px";
  regionOverlay.setPointerCapture(event.pointerId);
});

regionOverlay.addEventListener("pointermove", (event) => {
  if (!selectingRegion || !selectionStart) return;
  const bounds = getImageContentRect();
  const x = Math.max(bounds.left, Math.min(event.clientX, bounds.right));
  const y = Math.max(bounds.top, Math.min(event.clientY, bounds.bottom));
  const stage = captureStage.getBoundingClientRect();
  regionRect.style.left = `${Math.min(selectionStart.x, x) - stage.left}px`;
  regionRect.style.top = `${Math.min(selectionStart.y, y) - stage.top}px`;
  regionRect.style.width = `${Math.abs(x - selectionStart.x)}px`;
  regionRect.style.height = `${Math.abs(y - selectionStart.y)}px`;
});

regionOverlay.addEventListener("pointerup", async (event) => {
  if (!selectingRegion || !selectionStart) return;
  const bounds = getImageContentRect();
  const x = Math.max(bounds.left, Math.min(event.clientX, bounds.right));
  const y = Math.max(bounds.top, Math.min(event.clientY, bounds.bottom));
  const left = Math.min(selectionStart.x, x);
  const top = Math.min(selectionStart.y, y);
  const width = Math.abs(x - selectionStart.x);
  const height = Math.abs(y - selectionStart.y);
  selectionStart = null;
  if (width < 8 || height < 8) {
    captureHint.textContent = "Auswahl zu klein. Ziehe einen größeren Bereich.";
    return;
  }

  const imageBounds = getImageContentRect();
  const scaleX = captureImage.naturalWidth / imageBounds.width;
  const scaleY = captureImage.naturalHeight / imageBounds.height;
  const sourceX = Math.round((left - imageBounds.left) * scaleX);
  const sourceY = Math.round((top - imageBounds.top) * scaleY);
  const sourceWidth = Math.max(1, Math.min((captureImage.naturalWidth - sourceX), Math.round(width * scaleX)));
  const sourceHeight = Math.max(1, Math.min((captureImage.naturalHeight - sourceY), Math.round(height * scaleY)));
  const bitmap = new Image();
  bitmap.src = originalCapture;
  try {
    await bitmap.decode();
    const canvas = document.createElement("canvas");
    canvas.width = Math.min(sourceWidth, bitmap.naturalWidth - sourceX);
    canvas.height = Math.min(sourceHeight, bitmap.naturalHeight - sourceY);
    if (canvas.width <= 0 || canvas.height <= 0) throw new Error("Ungültiger Auswahlbereich.");
    const context = canvas.getContext("2d");
    if (!context) throw new Error("Canvas ist nicht verfügbar.");
    context.drawImage(bitmap, sourceX, sourceY, canvas.width, canvas.height, 0, 0, canvas.width, canvas.height);
    selectedRegion = { x: sourceX, y: sourceY, width: canvas.width, height: canvas.height };
    captureStage.dataset.region = `${sourceX},${sourceY},${canvas.width},${canvas.height}`;
    await invoke("set_capture_region", { region: selectedRegion });
    captureImage.src = canvas.toDataURL("image/png");
    selectingRegion = false;
    regionOverlay.hidden = true;
    regionButton.textContent = "Bereich ausschneiden";
    resetRegionButton.hidden = false;
    captureHint.textContent = `Live-Ausschnitt: ${canvas.width} × ${canvas.height} px (Position ${sourceX}, ${sourceY})`;
  } catch (error) {
    notify(String(error));
  }
});
const serverButton = document.querySelector<HTMLButtonElement>("#start-server")!;
const serverTitle = document.querySelector<HTMLDivElement>("#server-title")!;
const serverUrl = document.querySelector<HTMLSpanElement>("#server-url")!;
const pairCode = document.querySelector<HTMLDivElement>("#pair-code")!;
const pairingRequests = document.querySelector<HTMLDivElement>("#pairing-requests")!;
const connectionText = document.querySelector<HTMLDivElement>("#connection-text")!;
const connectionPill = document.querySelector<HTMLSpanElement>("#connection-pill")!;
let serverRunning = false;
let pairingPoll: number | undefined;
let serverAddress = "";

function renderPairingRequests(items: Array<{id:string;deviceName:string}>) {
  pairingRequests.replaceChildren();
  if (!items.length) {
    const empty = document.createElement("span");
    empty.textContent = "No pending pairing requests.";
    pairingRequests.append(empty);
    return;
  }
  for (const item of items) {
    const row = document.createElement("div");
    row.className = "pairing-request";
    const name = document.createElement("b");
    name.textContent = item.deviceName || "Tablet";
    const approve = document.createElement("button");
    approve.textContent = "Allow";
    approve.addEventListener("click", async () => {
      approve.disabled = true;
      try {
        const token = await invoke<string>("approve_pairing", { id: item.id });
        await startDesktopRtc(token);
        notify(`${item.deviceName} freigegeben. WebRTC wird aufgebaut.`);
        await refreshPairings();
      } catch (error) {
        notify(String(error));
        approve.disabled = false;
      }
    });
    const reject = document.createElement("button");
    reject.className = "reject";
    reject.textContent = "Reject";
    reject.addEventListener("click", async () => {
      try { await invoke("reject_pairing", { id: item.id }); await refreshPairings(); }
      catch (error) { notify(String(error)); }
    });
    row.append(name, approve, reject);
    pairingRequests.append(row);
  }
}

async function refreshPairings() {
  if (!serverRunning) return;
  try {
    const [items, connected] = await Promise.all([
      invoke<Array<{id:string;deviceName:string}>>("get_pending_pairings"),
      invoke<number>("get_connected_tablet_count"),
    ]);
    renderPairingRequests(items);
    if (items.length) {
      connectionText.textContent = `${items.length} pairing request${items.length === 1 ? "" : "s"}`;
      connectionPill.textContent = "Approval needed";
      connectionPill.classList.add("pending");
    } else if (connected > 0) {
      connectionText.textContent = `${connected} tablet${connected === 1 ? "" : "s"} connected`;
      connectionPill.textContent = "Connected";
      connectionPill.classList.remove("pending");
    } else {
      connectionText.textContent = "Waiting for tablet";
      connectionPill.textContent = "Online";
      connectionPill.classList.remove("pending");
    }
  } catch (error) {
    notify(String(error));
  }
}

serverButton.addEventListener("click", async () => {
  if (!("__TAURI_INTERNALS__" in window)) {
    notify("Der lokale Server kann nur in der Windows-Desktop-App gestartet werden.");
    return;
  }
  serverButton.disabled = true;
  try {
    if (!serverRunning) {
      const info = await invoke<{address:string;port:number;url:string;pairingCode:string}>("start_connection_server");
      serverRunning = true;
      serverAddress = info.url;
      serverTitle.textContent = "Server running";
      serverUrl.textContent = info.url;
      pairCode.textContent = info.pairingCode;
      pairCode.hidden = false;
      connectionText.textContent = "Waiting for tablet";
      connectionPill.textContent = "Online";
      serverButton.innerHTML = "Stop local connection <span>■</span>";
      pairingPoll = window.setInterval(() => void refreshPairings(), 1500);
      await refreshPairings();
      notify("Lokaler Verbindungsserver gestartet.");
    } else {
      closeDesktopRtc();
      await invoke("stop_connection_server");
      serverRunning = false;
      if (pairingPoll) window.clearInterval(pairingPoll);
      pairingPoll = undefined;
      serverTitle.textContent = "Local server stopped";
      serverUrl.textContent = "Start the server to show the tablet address.";
      pairCode.hidden = true;
      connectionText.textContent = "Server offline";
      connectionPill.textContent = "Offline";
      connectionPill.classList.remove("pending");
      serverButton.innerHTML = "Start local connection <span>↗</span>";
      renderPairingRequests([]);
      notify("Lokaler Verbindungsserver gestoppt.");
    }
  } catch (error) {
    notify(String(error));
  } finally {
    serverButton.disabled = false;
  }
});

document.querySelector("#devices-nav")?.addEventListener("click", () => {
  document.querySelector("#pairing-requests")?.scrollIntoView({ behavior: "smooth", block: "center" });
});

if ("__TAURI_INTERNALS__" in window) {
  document.body.dataset.runtime = "tauri";
} else {
  document.body.dataset.runtime = "browser-preview";
}

window.addEventListener("beforeunload", () => { void invoke("release_pointer").catch(() => undefined); });
