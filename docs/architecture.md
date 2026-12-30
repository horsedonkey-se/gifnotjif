# How it works

1. The hotkey opens a transparent selection overlay on each display.
2. FFmpeg on Windows or ScreenCaptureKit on Mac records the selected area
   into a temporary MP4.
3. After Stop, FFmpeg generates a palette and encodes the GIF. Keeping this
   work out of the capture step helps avoid dropped frames.
4. The app copies the GIF to the clipboard and removes the intermediate MP4.
   The GIF stays on disk according to [`keepForDays`](settings.md).

The [Mac app](../native/macos/) uses AppKit for the menu bar and picker.
The picker gives ScreenCaptureKit a display-relative rectangle in points and
uses the display scale to set the output size in pixels. The shared
[Rust encoder](../native/pipeline.rs) waits for `SCRecordingOutput` to finish
writing before processing the video.

On Windows, [`native/app.rs`](../native/app.rs) coordinates the tray, hotkeys, and capture
lifecycle. [`native/ui.rs`](../native/ui.rs) renders the picker and recording
bar with GPUI, while [`native/windows.rs`](../native/windows.rs) handles Win32
display and window integration. Windows build 19041 or newer supports
excluding the recording bar from capture.

## Clipboard formats

On Mac, one pasteboard item holds the file URL, original GIF bytes, and path
text. Offering a bitmap can cause apps to paste a still image.

On Windows, the [clipboard script](../scripts/copy-gif.ps1) offers `CF_HDROP`, GIF bytes,
and path text. It omits the bitmap format so applications don't prefer a still
image. It uses Windows PowerShell with `-STA` to call
`System.Windows.Forms.Clipboard`. If copying fails, the GIF remains on disk.

## Windows capture details

**Input probing:** On `gdigrab`, FFmpeg's default 5 MB probe can consume seconds
at small region sizes and low frame rates. `-probesize 32 -analyzeduration 0`
lets capture start on the first frame.

**Stopping:** Write `q` to FFmpeg's stdin as the normal stop path so it can flush
the MP4 trailer. An input that stops delivering frames can prevent FFmpeg from
reading `q`. The
[native Windows pipeline](../native/pipeline.rs) puts child processes in a
Windows job so stalled processes can be cleaned up.
