# Contributing

## Run from source

Follow the [installation guide](install.md) for your platform. Quit any
installed copy before running the recorder from source.

On Mac, use `cargo run --locked` with FFmpeg on your path. Use the installed
app to test Screen Recording permission under its own bundle identifier.

On Windows, run the following in PowerShell.

```powershell
$env:GIFNOTJIF_FFMPEG = 'C:\tools\ffmpeg.exe'
cargo run --locked
```

On Windows, to try the picker and recording bar without recording or changing the clipboard,
use `cargo run --locked -- --preview`. The preview can run alongside the
installed tray app.

## Check changes

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

With `GIFNOTJIF_FFMPEG` set, run `cargo test --locked -- --include-ignored`
to include the encoding test. On Mac, run `./scripts/test-macos.sh` to test
the picker and clipboard with a generated GIF on a private pasteboard.

For capture changes, try a real recording
on a second display and check that the GIF pastes as an animation.
In your pull request, say what you tested and include the OS version
and display scaling if relevant.

## Code and assets

- See [How it works](architecture.md) for the capture pipeline and why it
  probes and stops FFmpeg the way it does.
- The standalone [`scripts/make-icons.mjs`](../scripts/make-icons.mjs)
  regenerates the PNG icons. It uses Node.js built-ins and needs no npm
  dependencies. The PNGs are checked in.
- Use concise Conventional Commits such as `fix(windows): restore picker focus`.
- Contributions are accepted under the project's [GPL-3.0-or-later license](../LICENSE).
