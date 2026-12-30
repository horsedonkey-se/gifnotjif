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

## Install on macOS

Use macOS 15 or later with the Xcode Command Line Tools (macOS 15 SDK or
newer), stable Rust, and FFmpeg. For example, with Homebrew:

```sh
xcode-select --install  # If the command line tools are missing
brew install rust ffmpeg
```

Quit any older copy of gifnotjif. From the repository root, run:

```sh
./scripts/install-macos.sh
open ~/Applications/gifnotjif.app
```

The installer builds for this Mac, copies FFmpeg into the app, and signs the
bundle locally. To choose another FFmpeg executable, set `GIFNOTJIF_FFMPEG`
before running the installer. If you use Homebrew FFmpeg, keep its libraries
installed.

Click the gifnotjif menu bar icon or press **⌘⇧G**. When prompted,
allow gifnotjif in **System Settings → Privacy & Security → Screen & System
Audio Recording**. Quit and reopen the app if macOS asks. You may need to
grant access again after rebuilding.

## Update

Quit gifnotjif and repeat the installation steps for your platform. There is no
automatic updater. Existing downloads on
[GitHub Releases](https://github.com/horsedonkey-se/gifnotjif/releases) are
from the previous Electron app.
