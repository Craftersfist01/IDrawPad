# IDrawPad

**Wireless drawing surface for Windows.** Use an iPad or Android tablet as a low-latency input surface for a selected region of your PC screen.

## Status

Early prototype. The Windows desktop app includes a native Windows Graphics Capture picker for choosing a display or application window, continuous frame capture (up to 30 FPS), JPEG preview events to the Tauri frontend, start/stop controls, and native rectangular cropping while capture is running. The current frame bridge is for the desktop preview only; LAN pairing, WebRTC transport and native mouse injection remain future milestones.

## Product decisions

- Windows first. Linux is deliberately deferred.
- Desktop app: Tauri 2 + Rust.
- UI and tablet client: TypeScript, Vite, HTML and CSS.
- Tablet is a full-screen browser client with no toolbars.
- Live desktop video is intended to use WebRTC; input uses a separate low-latency data channel.
- The tablet renders an immediate translucent ghost stroke, then reconciles it with the returning desktop image.
- One pointer draws. Two pointers pan, pinch-zoom and rotate.
- No cloud account or remote relay is planned. Pairing is local-network only.

## Development prerequisites

- Node.js 20+
- Rust stable
- Tauri 2 Windows prerequisites: https://v2.tauri.app/start/prerequisites/

## Run the UI prototype

```bash
npm install
npm run dev
```

## Run the desktop shell

```bash
npm run tauri dev
```

## Roadmap

1. Desktop shell and area-selection overlay.
2. Windows Graphics Capture integration.
3. Secure local pairing and tablet discovery.
4. WebRTC live video.
5. Windows mouse injection with safe button release.
6. Tablet drawing surface, gestures and ghost-stroke reconciliation.
7. Latency and network adaptation.
8. Signed Windows installer and GitHub Releases.

## Security requirements

The eventual LAN service must require explicit desktop approval for pairing, use an unpredictable per-session secret, validate origins, bind only to local interfaces, and release all pressed mouse buttons on disconnect. Do not expose it to the public internet.

## License

MIT
