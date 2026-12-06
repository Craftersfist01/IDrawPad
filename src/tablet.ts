import "./tablet.css";

const canvas = document.querySelector<HTMLCanvasElement>("#tablet-canvas")!;
const ctx = canvas.getContext("2d")!;
const video = document.querySelector<HTMLVideoElement>("#screen-video")!;
const status = document.querySelector<HTMLDivElement>("#tablet-status")!;

type Point = { x: number; y: number; pressure: number; time: number };
type Stroke = { points: Point[] };
let strokes: Stroke[] = [];
let activeStroke: Stroke | null = null;
let pointers = new Map<number, { x: number; y: number }>();
let transform = { x: 0, y: 0, scale: 1, rotation: 0 };
let gestureStart: { distance: number; angle: number; centerX: number; centerY: number; transform: typeof transform } | null = null;
let previewColor = "rgba(255,255,255,.55)";

function resize() {
  const dpr = Math.min(window.devicePixelRatio || 1, 2);
  canvas.width = Math.round(window.innerWidth * dpr);
  canvas.height = Math.round(window.innerHeight * dpr);
  canvas.style.width = "100vw";
  canvas.style.height = "100dvh";
  ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
  render();
}
function pointFromEvent(e: PointerEvent): Point {
  const rect = canvas.getBoundingClientRect();
  const screenX = e.clientX - rect.left;
  const screenY = e.clientY - rect.top;
  // Store points in workspace coordinates so the preview follows the transformed video.
  const cx = window.innerWidth / 2 + transform.x;
  const cy = window.innerHeight / 2 + transform.y;
  const dx = screenX - cx;
  const dy = screenY - cy;
  const cos = Math.cos(-transform.rotation);
  const sin = Math.sin(-transform.rotation);
  const x = (dx * cos - dy * sin) / transform.scale + window.innerWidth / 2;
  const y = (dx * sin + dy * cos) / transform.scale + window.innerHeight / 2;
  return { x, y, pressure: e.pressure || 0.5, time: performance.now() };
}
function drawStroke(stroke: Stroke, color: string, width = 2.2) {
  if (!stroke.points.length) return;
  ctx.beginPath();
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  ctx.strokeStyle = color;
  ctx.lineWidth = width;
  ctx.moveTo(stroke.points[0].x, stroke.points[0].y);
  for (let i = 1; i < stroke.points.length; i++) {
    const a = stroke.points[i - 1], b = stroke.points[i];
    const mx = (a.x + b.x) / 2, my = (a.y + b.y) / 2;
    ctx.quadraticCurveTo(a.x, a.y, mx, my);
  }
  const last = stroke.points[stroke.points.length - 1];
  ctx.lineTo(last.x, last.y);
  ctx.stroke();
}
function render() {
  const w = window.innerWidth, h = window.innerHeight;
  ctx.clearRect(0, 0, w, h);
  document.documentElement.style.setProperty("--pan-x", `${transform.x}px`);
  document.documentElement.style.setProperty("--pan-y", `${transform.y}px`);
  document.documentElement.style.setProperty("--zoom", String(transform.scale));
  document.documentElement.style.setProperty("--rotation", `${transform.rotation}rad`);
  ctx.save();
  ctx.translate(w / 2 + transform.x, h / 2 + transform.y);
  ctx.rotate(transform.rotation);
  ctx.scale(transform.scale, transform.scale);
  ctx.translate(-w / 2, -h / 2);
  for (const stroke of strokes) drawStroke(stroke, previewColor, 2.2);
  if (activeStroke) drawStroke(activeStroke, previewColor, 2.2);
  ctx.restore();
}
function gestureMetrics() {
  const pts = [...pointers.values()];
  if (pts.length < 2) return null;
  const dx = pts[1].x - pts[0].x, dy = pts[1].y - pts[0].y;
  return { distance: Math.hypot(dx, dy), angle: Math.atan2(dy, dx), centerX: (pts[0].x + pts[1].x) / 2, centerY: (pts[0].y + pts[1].y) / 2 };
}
canvas.addEventListener("pointerdown", (e) => {
  e.preventDefault();
  canvas.setPointerCapture(e.pointerId);
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pointers.size === 1) {
    activeStroke = { points: [pointFromEvent(e)] };
    render();
  } else if (pointers.size === 2) {
    activeStroke = null;
    const m = gestureMetrics();
    if (m) gestureStart = { ...m, transform: { ...transform } };
    render();
  }
});
canvas.addEventListener("pointermove", (e) => {
  if (!pointers.has(e.pointerId)) return;
  e.preventDefault();
  pointers.set(e.pointerId, { x: e.clientX, y: e.clientY });
  if (pointers.size >= 2) {
    const m = gestureMetrics();
    if (m && gestureStart) {
      transform.scale = Math.max(.25, Math.min(5, gestureStart.transform.scale * m.distance / Math.max(1, gestureStart.distance)));
      transform.rotation = gestureStart.transform.rotation + m.angle - gestureStart.angle;
      transform.x = gestureStart.transform.x + m.centerX - gestureStart.centerX;
      transform.y = gestureStart.transform.y + m.centerY - gestureStart.centerY;
      render();
    }
    return;
  }
  if (activeStroke) {
    const events = e.getCoalescedEvents?.() ?? [e];
    for (const sample of events) activeStroke.points.push(pointFromEvent(sample));
    render();
  }
});
function finishPointer(e: PointerEvent) {
  pointers.delete(e.pointerId);
  if (activeStroke) {
    if (activeStroke.points.length > 1) strokes.push(activeStroke);
    activeStroke = null;
  }
  gestureStart = null;
  if (pointers.size === 1) {
    const remaining = [...pointers.entries()][0];
    pointers.set(remaining[0], remaining[1]);
  }
  render();
}
canvas.addEventListener("pointerup", finishPointer);
canvas.addEventListener("pointercancel", finishPointer);
canvas.addEventListener("lostpointercapture", finishPointer);
window.addEventListener("resize", resize);
window.addEventListener("keydown", (e) => {
  if (e.key === "Escape") { strokes = []; activeStroke = null; transform = { x: 0, y: 0, scale: 1, rotation: 0 }; render(); }
});

function chooseOverlay() {
  if (video.readyState < 2 || !video.videoWidth) return;
  const sample = document.createElement("canvas");
  sample.width = 24; sample.height = 24;
  const sampleCtx = sample.getContext("2d", { willReadFrequently: true });
  if (!sampleCtx) return;
  sampleCtx.drawImage(video, 0, 0, 24, 24);
  const data = sampleCtx.getImageData(0, 0, 24, 24).data;
  let luminance = 0;
  for (let i = 0; i < data.length; i += 4) luminance += .2126 * data[i] + .7152 * data[i + 1] + .0722 * data[i + 2];
  const average = luminance / (data.length / 4);
  const overlay = average > 127 ? "rgba(24,25,28,.50)" : "rgba(255,255,255,.50)";
  document.documentElement.style.setProperty("--overlay-color", overlay);
  previewColor = average > 127 ? "rgba(24,25,28,.58)" : "rgba(255,255,255,.58)";
}
video.addEventListener("loadeddata", () => { status.textContent = "Live desktop stream connected"; chooseOverlay(); });
video.addEventListener("timeupdate", chooseOverlay);
resize();

// This page is an interaction prototype. A desktop pairing/WebRTC session will attach
// a MediaStream to #screen-video in a later milestone.
status.textContent = "Tablet canvas preview · waiting for desktop pairing";
