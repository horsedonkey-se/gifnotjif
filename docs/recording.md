# Recording and clipboard

1. Click the gifnotjif icon or press **Ctrl+Shift+G** on Windows or **⌘⇧G**
   on Mac. Right-click the icon to see the active shortcut and settings.
2. Drag a box to select a region. To pick a window, choose **Window** on
   Windows or press **Space** on Mac, then click the window. **Esc** cancels.
3. Press the shortcut to stop. On Mac, gifnotjif hides its icon while you
   record so only the macOS recording control is visible. You can also stop
   there. **Esc** discards the recording by default. Windows also has **Stop**
   and **Discard** buttons on the recording bar.
4. Wait for encoding to finish, then paste into a destination such as Slack,
   Discord, or a GitHub comment.

**Window** selects the window's current position on the desktop. The recording
stays fixed to that area, so moving or covering the window changes what appears
in the GIF. On Mac, only the part on the display you click is recorded.

## If paste doesn't work

Some apps accept an animated GIF as a file upload but paste a still frame from
image data. Try attaching the saved `.gif` directly. Keep the file until you're
done pasting: some clipboard formats point to it on disk.

Right-click the icon and choose **Open recordings folder**. Recordings live
in `%APPDATA%\gifnotjif\recordings` on Windows and
`~/Library/Application Support/gifnotjif/recordings` on Mac.
