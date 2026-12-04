# Security

## Reporting

Report a vulnerability privately through GitHub's
[security advisory form](https://github.com/horsedonkey-se/gifnotjif/security/advisories/new), or by email to
hello@horsedonkey.se. Please do not open a public issue for one.

This is a spare-time project, so expect a first reply within a week rather than
a day.

## What this app touches

Worth knowing if you are auditing it:

- It spawns `ffmpeg` and, on Windows, `powershell.exe`. Anything that reaches
  the arguments of those commands is worth a close look.
- `settings.json` in the user data folder is read at startup and some of its
  values reach ffmpeg's command line. It is a local file the user owns, so this
  is not a privilege boundary, but a bad value should fail rather than run.
- Recordings are written unencrypted to the app's user data folder. On startup,
  the app removes recordings older than `keepForDays`. Quit leaves the files
  in place so clipboard references remain usable.
- The native recorder has no telemetry or automatic updater. FFmpeg is supplied
  separately during setup.
