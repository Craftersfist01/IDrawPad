# IDrawPad

**Wireless drawing surface for Windows (early prototype).** Stream a selected screen or window to an iPad or Android tablet and forward stylus input over a direct local-network WebRTC connection.

## Status

Early prototype. The Windows desktop app uses the native Windows Graphics Capture picker for continuous screen or window capture (up to 30 FPS), live preview, start/stop controls, and rectangular cropping. The native desktop selection overlay is started with F6 or the in-app **Bereich auswählen** button; it dims the virtual desktop, supports Escape to cancel, and crops the existing capture stream without restarting capture or interrupting tablet pairing. Selection is constrained to the currently selected capture target, including monitors positioned at negative virtual-desktop coordinates. A local pairing server serves the tablet page and requires a temporary six-digit code plus explicit approval on the PC; failed codes are limited to five attempts per client IP per minute. The desktop streams the capture preview to the tablet over a direct WebRTC video track and receives ordered pointer events over a separate data channel. No STUN/TURN relay or cloud service is configured.

On Windows, stylus pressure, tilt, barrel button, rotation, and eraser state are passed to synthetic pen input where supported. A mouse fallback is used when synthetic pen injection is unavailable, without pressure, tilt, or eraser semantics. Coalesced pointer samples are forwarded in order, touch input is ignored while the pen is in contact, and input releases are serialized on disconnect to avoid leaving contact active. The tablet provides an immediate ghost-stroke preview and two-finger pan/zoom/rotation; pixel-level reconciliation with the desktop image is still planned.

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
1. Validate target-aware coordinate mapping and native selection accuracy on mixed-DPI multi-monitor setups and unusual window types; selections currently cannot span multiple capture targets.
2. Add pixel-level ghost-stroke reconciliation against the returning desktop image and tune input latency.
3. Add network diagnostics and optional relay support for networks that block direct peers.
4. Code-sign the Windows installer for public distribution.

## Manual stylus validation

1. Start a Windows capture and select a monitor or window.
2. Start selection from the **Bereich auswählen** button and F6; test drags in all four directions, the live size label, ESC cancellation and selecting again.
3. Confirm the capture preview and tablet video show only the selected crop, and that changing or cancelling the crop does not interrupt an existing pairing.
4. Repeat on each monitor, including displays positioned left/above the primary screen and mixed-DPI displays.
5. Start the local connection, open the shown address on the tablet and pair with the six-digit code.
6. Approve the tablet on the PC and wait until both live video and stylus input are connected.
7. Open a drawing application on the selected PC target and test contact, slow/fast strokes, pressure variation, tilt, barrel button and eraser mode.
8. Test two-finger pan/zoom/rotation, pen-to-finger transitions, tablet sleep/wake, browser tab changes and disconnects to confirm that contact is always released.

The automated CI checks compile the frontend and Windows native backend. Real Apple Pencil/iPad hardware behavior, pressure curves, tilt interpretation and mixed-DPI multi-monitor accuracy still require physical-device validation. Windows mouse fallback cannot emulate pressure, tilt or eraser behavior.

## Security requirements

The LAN service requires a temporary pairing code and explicit desktop approval, issues an unpredictable token for each approved pairing, and accepts authenticated WebSocket sessions. It limits failed pairing codes to five attempts per client IP per minute. The server binds to one detected local address, not every network interface. Pairing and signaling use unencrypted HTTP/WebSocket; use them only on a trusted private LAN and never expose the service to the public internet. WebRTC media is encrypted by DTLS-SRTP, but direct host-candidate connectivity may be blocked by Windows Firewall or Wi-Fi client isolation. Stopping the local server invalidates its pairing tokens.

The native input backend uses Windows synthetic pen injection when available and SendInput mouse fallback otherwise. It releases active contact on cancellation, focus loss, or connection teardown. Capture coordinates are mapped to a uniquely identified monitor or top-level window, including negative virtual-desktop coordinates; crop offsets are mapped back to the full capture. If the target cannot be uniquely identified, input is blocked rather than sent to the primary display. Mixed-DPI and multi-monitor behavior still requires validation on real hardware.

## License

MIT
