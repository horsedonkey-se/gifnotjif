# Releasing

The current Windows build is installed from source. GitHub CI runs formatting,
lint, and tests; there is no automated packaging or publishing workflow.

## Prepare a Windows build

1. If changing the version, update `Cargo.toml` and refresh `Cargo.lock`.
2. Run the [contributor checks](CONTRIBUTING.md#check-changes) on Windows.
3. Use the [installation guide](install.md) to create and install the release
   build with FFmpeg.
4. Open the installed tray app and check region and window capture, Stop,
   Discard, and animated GIF paste.

The [legacy release notes](release-notes.md) describe the last Electron
release. Existing GitHub releases are historical downloads.
