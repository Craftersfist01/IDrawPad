# IDrawPad

**Wireless drawing surface for Windows.** Use an iPad or Android tablet as a low-latency input surface for a selected region of your PC screen.

## Status

Early prototype. The Windows desktop app includes a native Windows Graphics Capture picker, continuous frame capture (up to 30 FPS), JPEG preview events, start/stop controls, and native rectangular cropping. It also includes a local LAN pairing server with a temporary six-digit code, explicit desktop approval, one-time session tokens, and an authenticated WebSocket connection. The WebSocket currently establishes the local session only; WebRTC video transport and native mouse injection remain future milestones.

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

The LAN service requires a temporary pairing code and explicit desktop approval, issues an unpredictable session token, and accepts authenticated WebSocket sessions. It binds to the host's network interfaces and should only be used on a trusted private LAN. The current HTTP/WebSocket transport is not encrypted; do not use it on untrusted networks or expose it to the public internet. WebRTC transport and safe mouse-button release are not implemented yet.

## License

MIT
