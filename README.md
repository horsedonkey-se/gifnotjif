<img src="assets/logo.png" alt="gifnotjif" width="96">

# gifnotjif

gifnotjif is a Windows tray app that records a region or window and copies
the result to your clipboard as an animated GIF.

## Get started

[Build and install gifnotjif](docs/install.md) with Rust and FFmpeg.
This repository currently builds for Windows only.

## Record a GIF

1. Press **Ctrl+Shift+G**.
2. Drag to select a region or switch to **Window** and pick a window.
3. Use the same hotkey to stop, then paste once encoding finishes.

If the shortcut is already taken, check the tray for the active shortcut.

## Documentation

| Guide | What it covers |
| --- | --- |
| [Installation and updates](docs/install.md) | Windows prerequisites, installation, and updates |
| [Recording and clipboard](docs/recording.md) | Capture modes, canceling, and pasting animated GIFs |
| [Settings](docs/settings.md) | Hotkeys, quality, capture limits, and retention |
| [How it works](docs/architecture.md) | Capture, encoding, and clipboard implementation |
| [Contributing](docs/CONTRIBUTING.md) | Run from source, preview the native UI, and test changes |
| [Releasing](docs/RELEASING.md) · [Legacy release notes](docs/release-notes.md) | Windows build checklist and previous release history |
| [Security](docs/SECURITY.md) | Private vulnerability reporting and local data handling |

## License

[GPL-3.0-or-later](LICENSE). Copyright © 2026 Hargaaya Idris.
The bundled Inter font is licensed under the [SIL Open Font License](assets/inter/OFL.txt).
