# IDrawPad

**Wireless drawing surface for Windows.** Use an iPad or Android tablet as a low-latency input surface for a selected region of your PC screen.

## Status

Early prototype. The Windows desktop app includes a native Windows Graphics Capture picker, continuous frame capture (up to 30 FPS), JPEG preview events, start/stop controls, and native rectangular cropping. It also includes a local LAN pairing server with a temporary six-digit code, explicit desktop approval, session-scoped tokens, and an authenticated WebSocket signaling relay. The desktop converts the live capture preview into a browser MediaStream and negotiates a direct WebRTC video track with the tablet. Signaling and ICE gathering are local-network only; no STUN/TURN relay or cloud service is configured. Native mouse/stylus injection and full tablet input synchronization remain future milestones.

## Product decisions

- Windows first. Linux is deliberately deferred.
- Desktop app: Tauri 2 + Rust.
- UI and tablet client: TypeScript, Vite, HTML and CSS.
- Tablet is a full-screen browser client with no toolbars.
- Live desktop video uses WebRTC; tablet input will use a separate low-latency data channel.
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

Completed:
- Desktop shell and Windows Graphics Capture with live preview and region cropping.
- Local LAN pairing with explicit approval and authenticated signaling.
- Direct WebRTC video track from the desktop to the tablet.

Remaining:
1. Native Windows mouse/stylus injection with safe button release.
2. Connect tablet drawing input and gestures to a WebRTC data channel.
3. Coordinate mapping, ghost-stroke reconciliation and input latency tuning.
4. Network diagnostics and optional relay support for networks that block direct peers.
5. Signed Windows installer and GitHub Releases.

## Security requirements

The LAN service requires a temporary pairing code and explicit desktop approval, issues an unpredictable session token, and accepts authenticated WebSocket sessions. It binds to the host's network interfaces and should only be used on a trusted private LAN. The current HTTP/WebSocket transport is not encrypted; do not use it on untrusted networks or expose it to the public internet. WebRTC video now uses a direct peer connection with host ICE candidates only. Pairing and signaling currently use plain HTTP/WebSocket, so use them only on a trusted private LAN. WebRTC media itself is encrypted by DTLS-SRTP. Direct host-candidate connectivity may still be blocked by Windows Firewall or restrictive Wi-Fi client isolation. Safe mouse-button release and native input injection are not implemented yet.

## License

MIT
