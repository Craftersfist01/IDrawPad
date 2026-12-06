# IDrawPad

**Wireless drawing surface for Windows.** Use an iPad or Android tablet as a low-latency input surface for a selected region of your PC screen.

## Status

Early prototype. The Windows desktop app includes a native Windows Graphics Capture picker, continuous frame capture (up to 30 FPS), JPEG preview events, start/stop controls, and native rectangular cropping. It also includes a local LAN pairing server with a temporary six-digit code, explicit desktop approval, session-scoped tokens, and an authenticated WebSocket signaling relay. The desktop converts the live capture preview into a browser MediaStream and negotiates a direct WebRTC video track with the tablet. Signaling and ICE gathering are local-network only; no STUN/TURN relay or cloud service is configured. The tablet now sends pointer events through a WebRTC data channel; Windows receives normalized pointer coordinates through SendInput, with a local ghost-stroke preview and two-finger pan/zoom/rotation.

## Product decisions

- Windows first. Linux is deliberately deferred.
- Desktop app: Tauri 2 + Rust.
- UI and tablet client: TypeScript, Vite, HTML and CSS.
- Tablet is a full-screen browser client with no toolbars.
- Live desktop video and tablet pointer input use separate WebRTC media/data channels.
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
1. Improve target-aware coordinate mapping for secondary monitors and captured windows.
2. Add true Windows pen-pressure injection (current SendInput path is mouse-compatible and does not transmit pressure to drawing apps).
3. Reconcile ghost strokes against the returning desktop image and tune input latency.
4. Network diagnostics and optional relay support for networks that block direct peers.
5. Signed Windows installer and GitHub Releases.

## Security requirements

The LAN service requires a temporary pairing code and explicit desktop approval, issues an unpredictable session token, and accepts authenticated WebSocket sessions. It binds to the host's network interfaces and should only be used on a trusted private LAN. The current HTTP/WebSocket transport is not encrypted; do not use it on untrusted networks or expose it to the public internet. WebRTC video now uses a direct peer connection with host ICE candidates only. Pairing and signaling currently use plain HTTP/WebSocket, so use them only on a trusted private LAN. WebRTC media itself is encrypted by DTLS-SRTP. Direct host-candidate connectivity may still be blocked by Windows Firewall or restrictive Wi-Fi client isolation. The current native input backend uses Windows SendInput and releases the left mouse button when the data channel or peer disconnects. It maps normalized tablet coordinates over the Windows virtual desktop; precise mapping for captured windows and individual secondary monitors still needs target-origin detection. Pen pressure is transported but is not yet injected as native pen pressure.

## License

MIT
