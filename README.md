<img src="assets/logo.png" alt="gifnotjif" width="96">

# gifnotjif

gifnotjif records a region or window and copies it to your clipboard as an
animated GIF. It runs in the Windows system tray or the macOS menu bar.

## Get started

Build from source with Rust and FFmpeg on [Windows](docs/install.md#install-on-windows)
or [macOS 15 or later](docs/install.md#install-on-macos).

## Record a GIF

1. Click the gifnotjif icon or press **Ctrl+Shift+G** on Windows or **⌘⇧G** on Mac.
2. Drag a region, or choose **Window** (**Space** on Mac) and click a window.
3. Press the shortcut to stop, then paste once encoding finishes.

On Mac, right-click the icon for settings and recordings. While recording,
macOS shows its stop control in place of the app icon.

If the shortcut is already taken, check the tray or menu bar for the active shortcut.

## Documentation

| Guide | What it covers |
| --- | --- |
| [Installation and updates](docs/install.md) | Platform prerequisites, installation, and updates |
| [Recording and clipboard](docs/recording.md) | Capture modes, canceling, and pasting animated GIFs |
| [Settings](docs/settings.md) | Hotkeys, quality, capture limits, and retention |
| [How it works](docs/architecture.md) | Capture, encoding, and clipboard implementation |
| [Contributing](docs/CONTRIBUTING.md) | Run from source, preview the native UI, and test changes |
| [Releasing](docs/RELEASING.md) · [Legacy release notes](docs/release-notes.md) | Build checklist and previous release history |
| [Security](docs/SECURITY.md) | Private vulnerability reporting and local data handling |

## License

[GPL-3.0-or-later](LICENSE). Copyright © 2026 Hargaaya Idris.
The bundled Inter font is licensed under the [SIL Open Font License](assets/inter/OFL.txt).
