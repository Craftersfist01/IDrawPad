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
        <article class="panel connect-panel"><div class="panel-heading"><div><span class="eyebrow">STEP 02</span><h3>Connect a device</h3></div><span class="step-number">02</span></div><p class="muted">Open the local tablet page on your iPad or Android tablet.</p><div class="qr-placeholder"><div class="qr-lock">⌁</div><b>Waiting for desktop service</b><span>The local pairing server is not running yet.</span></div><div class="connect-row"><div><small>CONNECTION</small><b id="connection-text">Not available yet</b></div><span class="connection-pill" id="connection-pill">Offline</span></div><button class="secondary-button" id="start-server" disabled title="Implemented in a later milestone">Start local connection <span>↗</span></button><div class="hint">Pairing will require desktop approval. No cloud account.</div></article>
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
    captureImage.src = payload.dataUrl;
    captureImage.hidden = false;
    if (!hasLiveFrame) {
      originalCapture = payload.dataUrl;
      hasLiveFrame = true;
      regionButton.hidden = false;
      notify("Kontinuierliche Aufnahme gestartet.");
    }
    captureHint.textContent = `Live-Aufnahme · ${payload.width} × ${payload.height} px · ${payload.fps} FPS`;
  });
  void listen<string>("capture-error", ({ payload }) => {
    liveCapture = false;
    captureButton.disabled = false;
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
    captureHint.textContent = "Die kontinuierliche Aufnahme wurde wegen eines Fehlers beendet.";
    notify(payload);
  });
  void listen("capture-closed", () => {
    liveCapture = false;
    captureButton.disabled = false;
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
    captureHint.textContent = "Das Aufnahmefenster wurde geschlossen.";
  });
  void listen("capture-stopped", () => {
    liveCapture = false;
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
      await invoke("stop_live_capture");
      captureHint.textContent = "Aufnahme wird beendet …";
      liveCapture = false;
    } else {
      hasLiveFrame = false;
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
      await invoke("start_live_capture");
      captureButton.innerHTML = "<span>■</span> Aufnahme stoppen";
      captureHint.textContent = "Aufnahme läuft. Warte auf das erste Bild …";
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
    captureButton.innerHTML = "<span>＋</span> Bildschirm oder Fenster auswählen";
  } finally {
    captureButton.disabled = false;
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
document.querySelector("#devices-nav")?.addEventListener("click", () => {
  notify("Device management arrives with local pairing.");
});
document.querySelector("#start-server")?.addEventListener("click", () => {
  notify("The local pairing server is not implemented yet.");
});

if ("__TAURI_INTERNALS__" in window) {
  document.body.dataset.runtime = "tauri";
} else {
  document.body.dataset.runtime = "browser-preview";
}
