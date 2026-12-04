# Installation and updates

## Install on Windows

1. Install stable Rust and the Visual Studio C++ Build Tools, including MSVC
   and a Windows SDK.
2. Get a Windows `ffmpeg.exe` with `gdigrab`, `libx264`, and the GIF palette
   filters. From the repository root, run:

   ```powershell
   cargo build --locked --release
   .\scripts\install-windows.ps1 -FfmpegPath 'C:\tools\ffmpeg.exe'
   ```

3. If you have the old Electron app, quit it to free the recording hotkey.
   Open **gifnotjif (GPUI)** from Start.

If the execution policy blocks the installer, run it from the repository root
with a policy override scoped to that PowerShell process:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File .\scripts\install-windows.ps1 -FfmpegPath 'C:\tools\ffmpeg.exe'
```

The installer is per-user. It adds a Start menu shortcut and installs the app,
FFmpeg, and the clipboard helper under `%LOCALAPPDATA%\Programs\gifnotjif-gpui`.
Settings and recordings stay in `%APPDATA%\gifnotjif`, the same location used
by the previous Windows app.

## Update

Quit gifnotjif from the tray, rebuild, and rerun the installer. There is no
automatic updater. Existing downloads on
[GitHub Releases](https://github.com/horsedonkey-se/gifnotjif/releases) are
from the previous Electron app.
