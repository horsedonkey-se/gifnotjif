# Contributing

## Run from source

Use the Rust, MSVC, Windows SDK, and FFmpeg prerequisites from the
[installation guide](install.md). Quit any installed tray app before running
the recorder from source.

```powershell
$env:GIFNOTJIF_FFMPEG = 'C:\tools\ffmpeg.exe'
cargo run --locked
```

To try the picker and recording bar without recording or changing the clipboard,
use `cargo run --locked -- --preview`. The preview can run alongside the
installed tray app.

## Check changes

```powershell
cargo fmt --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

With `GIFNOTJIF_FFMPEG` set, run `cargo test --locked -- --include-ignored`
to include the encoding test. For capture changes, try a real recording
on a second display and check that the GIF pastes as an animation.
In your pull request, say what you tested and include the Windows version
and display scaling if relevant.

## Code and assets

- See [How it works](architecture.md) for the capture pipeline and why it
  probes and stops FFmpeg the way it does.
- The standalone [`scripts/make-icons.mjs`](../scripts/make-icons.mjs)
  regenerates the PNG icons. It uses Node.js built-ins and needs no npm
  dependencies. The PNGs are checked in.
- Use concise Conventional Commits such as `fix(windows): restore picker focus`.
- Contributions are accepted under the project's [GPL-3.0-or-later license](../LICENSE).
