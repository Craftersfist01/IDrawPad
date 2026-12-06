# IDrawPad

**Wireless drawing surface for Windows.** Use an iPad or Android tablet as a low-latency input surface for a selected region of your PC screen.

## Status

Early prototype. The Windows desktop app includes a native Windows Graphics Capture picker, continuous frame capture (up to 30 FPS), JPEG preview events, start/stop controls, and native rectangular cropping. It also includes a local LAN pairing server with a temporary six-digit code, explicit desktop approval, session-scoped tokens, and an authenticated WebSocket signaling relay. The desktop converts the live capture preview into a browser MediaStream and negotiates a direct WebRTC video track with the tablet. Signaling and ICE gathering are local-network only; no STUN/TURN relay or cloud service is configured. The tablet sends ordered pointer events through a dedicated WebRTC data channel. Apple Pencil/stylus pressure, tilt, barrel-button state, rotation and eraser state are forwarded to Windows synthetic pen input where supported; a SendInput mouse fallback is used on systems where synthetic pen injection is unavailable (without pressure/tilt/eraser semantics). Coalesced pointer samples are forwarded, touch palms are ignored while the pen is in contact, and contact is released on cancellation, focus loss or connection teardown. The tablet includes an immediate ghost-stroke preview and two-finger pan/zoom/rotation. Ghost strokes are cleared after the desktop video responds; pixel-perfect reconciliation is still planned.

## Product decisions

- Windows first. Linux is deliberately deferred.
- Desktop app: Tauri 2 + Rust.
- UI and tablet client: TypeScript, Vite, HTML and CSS.
- Tablet is a full-screen browser client with no toolbars.
- Live desktop video and tablet pointer input use separate WebRTC media/data channels.
- The tablet renders an immediate high-contrast ghost stroke and clears it after a subsequent desktop video frame; pixel-level reconciliation is still planned.
- Stylus pressure, tilt X/Y, barrel button, rotation and eraser metadata are passed to Windows synthetic pointer input where supported.
- Coalesced stylus samples are forwarded in order; touch input is ignored while a pen is actively contacting the tablet.
- The tablet client is served as a separate JavaScript asset at `/tablet.js` to keep the pairing page maintainable.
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

## Windows-Installer

Der Windows-Installer wird als NSIS-Setup-Datei (`.exe`) gebaut und installiert IDrawPad nur für den aktuell angemeldeten Windows-Benutzer. Dafür sind keine Administratorrechte nötig.

- Der Installer verwendet dauerhaft dieselbe Tauri-App-ID: `com.idrawpad.desktop`.
- Eine neuere Version wird mit ihrem neuen Setup über die vorhandene Installation installiert. Die feste App-ID sorgt dafür, dass Windows dieselbe Anwendung erkennt.
- Ein manueller Start des Workflows **Windows Installer** unter GitHub Actions baut einen Installer als herunterladbares Workflow-Artefakt.
- Für eine öffentliche Version wird ein Git-Tag gesetzt, das exakt zur Versionsnummer in `src-tauri/tauri.conf.json` passt. Aktuell wäre das `v0.1.0`. Der Workflow baut dann den Installer und hängt ihn automatisch an ein GitHub Release.

Beispiel für ein neues Release nach Erhöhung der Versionsnummer:

```bash
git tag v0.1.1
git push origin v0.1.1
```

Der Installer ist derzeit nicht code-signiert. Windows kann deshalb beim ersten Start eine SmartScreen-Warnung anzeigen. Für eine vertrauenswürdige öffentliche Verteilung ist später ein Code-Signing-Zertifikat sinnvoll.

## Roadmap

Completed:
- Desktop shell and Windows Graphics Capture with live preview and region cropping.
- Local LAN pairing with explicit approval and authenticated signaling.
- Direct WebRTC video track from the desktop to the tablet.

Remaining:
1. Validate target-aware coordinate mapping on mixed-DPI multi-monitor setups and unusual window types.
2. Add pixel-level ghost-stroke reconciliation against the returning desktop image and tune input latency.
4. Network diagnostics and optional relay support for networks that block direct peers.
5. Code-sign the Windows installer for public distribution.

## Manual stylus validation

1. Start a Windows capture and select the monitor, window or cropped region to draw into.
2. Start the local connection, open the shown address on the tablet and pair with the six-digit code.
3. Approve the tablet on the PC and wait until both live video and stylus input are connected.
4. Open a drawing application on the selected PC target and test contact, slow/fast strokes, pressure variation, tilt, barrel button and eraser mode.
5. Test two-finger pan/zoom/rotation, pen-to-finger transitions, tablet sleep/wake, browser tab changes and disconnects to confirm that contact is always released.

The automated CI checks compile the frontend and Windows native backend. Real Apple Pencil/iPad hardware behavior, pressure curves, tilt interpretation and mixed-DPI multi-monitor accuracy still require physical-device validation. Windows mouse fallback cannot emulate pressure, tilt or eraser behavior.

## Security requirements

The LAN service requires a temporary pairing code and explicit desktop approval, issues an unpredictable session token, and accepts authenticated WebSocket sessions. It binds to the host's network interfaces and should only be used on a trusted private LAN. The current HTTP/WebSocket transport is not encrypted; do not use it on untrusted networks or expose it to the public internet. WebRTC video now uses a direct peer connection with host ICE candidates only. Pairing and signaling currently use plain HTTP/WebSocket, so use them only on a trusted private LAN. WebRTC media itself is encrypted by DTLS-SRTP. Direct host-candidate connectivity may still be blocked by Windows Firewall or restrictive Wi-Fi client isolation. The native input backend uses Windows synthetic pen injection with pressure data where the Windows API is available, and SendInput mouse fallback otherwise. It releases active pen/mouse contact when the data channel or peer disconnects. Crop offsets are mapped back into the original capture. Native input now resolves the selected capture item against Windows monitor metadata or a matching top-level window. It maps to the monitor/window bounds, refreshes a window rectangle while drawing, supports negative virtual-desktop coordinates and uses the virtual-screen range for SendInput. Crop offsets are converted back to the full capture before native mapping. If the selected target cannot be identified uniquely, input is blocked rather than sent to the primary display. Runtime validation on real mixed-DPI and multi-monitor systems is still required.

## License

MIT
