# Settings

Right-click the icon and choose **Edit settings…** to open `settings.json`.
It lives in `%APPDATA%\gifnotjif` on Windows and
`~/Library/Application Support/gifnotjif` on Mac. On Mac, quit and reopen
gifnotjif to apply changes.

| Setting | Default | What it controls |
| --- | --- | --- |
| `hotkey` | `CommandOrControl+Shift+G` | Open the picker or stop recording. If taken, the tray or menu bar shows the fallback. |
| `discardHotkey` | `Escape` | Discard a recording. Active only while recording. Set to `""` to disable. On Mac this is the only discard control. |
| `maxDurationSecs` | `300` | Stop and encode after this many seconds. `0` removes the limit. |
| `minFreeDiskMb` | `500` | Refuse to start or stop recording below this threshold. `0` disables the check. |
| `fps` | `12` | Capture frame rate. |
| `maxWidth` | `800` | Maximum output width in pixels. Reduce it to make smaller GIFs. |
| `colors` | `128` | Number of colors in the GIF palette. |
| `dither` | `none` | Use `bayer:bayer_scale=5` if gradients or video show banding. |
| `drawMouse` | `true` | Include the mouse pointer where the capture backend supports it. |
| `keepForDays` | `7` | On startup, remove finished recordings older than this many days. |

Older settings files may contain `clipboardMimeType` and `autoUpdate`. The
native app accepts these keys but does not use them.

The default frame rate, palette, and dithering favor screen recordings with
flat colors and text. In a busy three-second 800 × 600 test, switching from
15 FPS and 256 colors to the current defaults with dithering off reduced the
GIF from 10 MB to 6 MB. Lower the width or shorten the recording if you run
into an upload limit.
