# Releasing

Install from source on Windows or macOS. CI runs formatting, lint, and tests
on both platforms and builds the Mac app bundle. Releases are published manually.

## Prepare a Mac build

1. Run the [contributor checks](CONTRIBUTING.md#check-changes) on macOS 15 or later.
2. [Install the app](install.md#install-on-macos) and check Screen Recording permission.
3. Test region and window capture, Stop, Discard, and animated GIF paste.
   The installer signs for local use only.

## Prepare a Windows build

1. If changing the version, update `Cargo.toml` and refresh `Cargo.lock`.
2. Run the [contributor checks](CONTRIBUTING.md#check-changes) on Windows.
3. Use the [installation guide](install.md) to create and install the release
   build with FFmpeg.
4. Open the installed tray app and check region and window capture, Stop,
   Discard, and animated GIF paste.

The [legacy release notes](release-notes.md) describe the last Electron
release. Existing GitHub releases are historical downloads.
