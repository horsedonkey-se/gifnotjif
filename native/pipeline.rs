use std::collections::VecDeque;
use std::fs;
#[cfg(windows)]
use std::io::Write;
use std::io::{self, Read};
#[cfg(windows)]
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command as ProcessCommand, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::sync::mpsc::Sender;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use anyhow::{Context, Result, bail};
#[cfg(windows)]
use windows_sys::Win32::System::JobObjects::{
    AssignProcessToJobObject, CreateJobObjectW, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectExtendedLimitInformation,
    SetInformationJobObject, TerminateJobObject,
};

#[cfg(windows)]
use crate::Rect;
use crate::Settings;

const POLL_INTERVAL: Duration = Duration::from_millis(50);
#[cfg(windows)]
const STOP_GRACE: Duration = Duration::from_secs(5);
#[cfg(windows)]
const CLIPBOARD_TIMEOUT: Duration = Duration::from_secs(30);
const LOG_LIMIT: usize = 8 * 1024;
static NEXT_TAKE: AtomicU64 = AtomicU64::new(0);

#[cfg(windows)]
pub struct Take {
    pub commands: Sender<Command>,
    pub events: Receiver<Event>,
}

pub enum Command {
    #[cfg(windows)]
    Stop,
    Discard,
}

#[cfg(windows)]
pub enum Event {
    Capturing,
    Encoding,
    Copying,
    Saved {
        path: PathBuf,
        clipboard_error: Option<String>,
    },
    Discarded,
    Failed(String),
}

#[cfg(windows)]
pub fn record(
    ffmpeg: PathBuf,
    clipboard_script: PathBuf,
    directory: PathBuf,
    region: Rect,
    settings: Settings,
) -> Result<Take> {
    let (commands, control) = mpsc::channel();
    let (updates, events) = mpsc::channel();
    thread::Builder::new()
        .name("gifnotjif-recording".into())
        .spawn(move || {
            let event = run_take(
                &ffmpeg,
                &clipboard_script,
                &directory,
                region,
                settings,
                &control,
                &updates,
            )
            .unwrap_or_else(|error| Event::Failed(format!("{error:#}")));
            let _ = updates.send(event);
        })
        .context("could not start the recording worker")?;
    Ok(Take { commands, events })
}

#[cfg(windows)]
fn run_take(
    ffmpeg: &Path,
    clipboard_script: &Path,
    directory: &Path,
    region: Rect,
    settings: Settings,
    control: &Receiver<Command>,
    updates: &Sender<Event>,
) -> Result<Event> {
    let files = TakeFiles::create(directory)?;
    let mut capture_command = ffmpeg_command(ffmpeg);
    capture_command
        .args([
            "-probesize",
            "32",
            "-analyzeduration",
            "0",
            "-f",
            "gdigrab",
            "-framerate",
            &settings.fps.to_string(),
            "-draw_mouse",
            if settings.draw_mouse { "1" } else { "0" },
            "-offset_x",
            &region.x.to_string(),
            "-offset_y",
            &region.y.to_string(),
            "-video_size",
            &format!("{}x{}", region.width, region.height),
            "-i",
            "desktop",
            // Lossless 4:4:4 keeps coloured text sharp before quantization.
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-qp",
            "0",
            "-pix_fmt",
            "yuv444p",
            "-y",
        ])
        .arg(&files.video)
        .stdin(Stdio::piped());
    let mut capture = RunningProcess::spawn(&mut capture_command, "screen capture")?;
    if updates.send(Event::Capturing).is_err() || !finish_capture(&mut capture, control)? {
        return Ok(Event::Discarded);
    }
    drop(capture);

    if updates.send(Event::Encoding).is_err() || !encode(ffmpeg, &files, &settings, control)? {
        return Ok(Event::Discarded);
    }
    files.publish()?;
    let path = files.saved_gif.clone();
    drop(files);
    let clipboard_error = if updates.send(Event::Copying).is_ok() {
        copy(clipboard_script, &path, control)
            .err()
            .map(|error| format!("{error:#}"))
    } else {
        Some("Clipboard copy cancelled".into())
    };
    Ok(Event::Saved {
        path,
        clipboard_error,
    })
}

#[cfg(windows)]
fn finish_capture(capture: &mut RunningProcess, control: &Receiver<Command>) -> Result<bool> {
    let mut stop_deadline = None;
    loop {
        match control.recv_timeout(POLL_INTERVAL) {
            Ok(Command::Discard) | Err(RecvTimeoutError::Disconnected) => return Ok(false),
            Ok(Command::Stop) if stop_deadline.is_none() => {
                if let Some(status) = capture.try_wait()? {
                    return Err(capture.exit_error("screen capture ended before Stop", status));
                }
                // Closing stdin after `q` lets FFmpeg flush the MP4 trailer.
                if let Some(mut stdin) = capture.child.stdin.take() {
                    let _ = stdin.write_all(b"q");
                }
                stop_deadline = Some(Instant::now() + STOP_GRACE);
            }
            _ => {}
        }

        if let Some(status) = capture.try_wait()? {
            if stop_deadline.is_some() {
                // Some FFmpeg builds report 255 for an interactive quit.
                if status.success() || status.code() == Some(255) {
                    return Ok(true);
                }
                return Err(capture.exit_error("screen capture failed", status));
            }
            return Err(capture.exit_error("screen capture ended before Stop", status));
        }
        if stop_deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            capture.terminate();
            let log = capture.log_tail();
            bail!("Screen capture did not respond to Stop and the take was lost.\n{log}");
        }
    }
}

fn encode(
    ffmpeg: &Path,
    files: &TakeFiles,
    settings: &Settings,
    control: &Receiver<Command>,
) -> Result<bool> {
    let mut filters = format!("fps={}", settings.fps);
    if settings.max_width > 0 {
        filters.push_str(&format!(
            ",scale='min({},iw)':-1:flags=lanczos:force_divisible_by=2",
            settings.max_width
        ));
    }

    // Generate the palette separately so FFmpeg never needs to hold all the
    // video frames in memory while waiting for palettegen's final frame.
    let palette_filter = format!(
        "{filters},palettegen=max_colors={}:stats_mode=diff",
        settings.colors
    );
    let mut palette = ffmpeg_command(ffmpeg);
    palette
        .args(["-nostdin", "-i"])
        .arg(&files.video)
        .args([
            "-vf",
            &palette_filter,
            "-frames:v",
            "1",
            "-update",
            "1",
            "-y",
        ])
        .arg(&files.palette);
    if !run_stage(&mut palette, "palette generation", control, None)? {
        return Ok(false);
    }

    let gif_filter = format!(
        "[0:v]{filters}[frames];[frames][1:v]paletteuse=dither={}:diff_mode=rectangle",
        settings.dither
    );
    let mut gif = ffmpeg_command(ffmpeg);
    gif.args(["-nostdin", "-i"])
        .arg(&files.video)
        .arg("-i")
        .arg(&files.palette)
        .args(["-filter_complex", &gif_filter, "-loop", "0", "-y"])
        .arg(&files.staged_gif);
    run_stage(&mut gif, "GIF encoding", control, None)
}

#[cfg(windows)]
fn copy(script: &Path, gif: &Path, control: &Receiver<Command>) -> Result<()> {
    let mut command = hidden_command(Path::new("powershell.exe"));
    command
        .args([
            "-STA",
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-File",
        ])
        .arg(script)
        .arg("-Path")
        .arg(gif);
    if !run_stage(
        &mut command,
        "clipboard copy",
        control,
        Some(CLIPBOARD_TIMEOUT),
    )? {
        bail!("Clipboard copy cancelled");
    }
    Ok(())
}

fn run_stage(
    command: &mut ProcessCommand,
    stage: &str,
    control: &Receiver<Command>,
    timeout: Option<Duration>,
) -> Result<bool> {
    // Check already queued cancellation before launching the next child.
    #[cfg(windows)]
    loop {
        match control.try_recv() {
            Ok(Command::Stop) => {}
            Err(mpsc::TryRecvError::Empty) => break,
            Ok(Command::Discard) | Err(mpsc::TryRecvError::Disconnected) => return Ok(false),
        }
    }
    #[cfg(target_os = "macos")]
    if !matches!(control.try_recv(), Err(mpsc::TryRecvError::Empty)) {
        return Ok(false);
    }
    let mut process = RunningProcess::spawn(command, stage)?;
    let started = Instant::now();
    loop {
        match control.recv_timeout(POLL_INTERVAL) {
            Ok(Command::Discard) | Err(RecvTimeoutError::Disconnected) => return Ok(false),
            _ => {}
        }
        if let Some(status) = process.try_wait()? {
            if status.success() {
                return Ok(true);
            }
            return Err(process.exit_error(stage, status));
        }
        if timeout.is_some_and(|limit| started.elapsed() >= limit) {
            process.terminate();
            let log = process.log_tail();
            bail!("{stage} timed out.\n{log}");
        }
    }
}

fn ffmpeg_command(ffmpeg: &Path) -> ProcessCommand {
    let mut command = hidden_command(ffmpeg);
    command.args(["-hide_banner", "-nostats"]);
    command
}

fn hidden_command(program: &Path) -> ProcessCommand {
    let mut command = ProcessCommand::new(program);
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command.stdin(Stdio::null()).stdout(Stdio::null());
    command
}

struct RunningProcess {
    #[cfg(windows)]
    job: OwnedHandle,
    child: Child,
    stderr: Option<JoinHandle<VecDeque<u8>>>,
    reaped: bool,
}

impl RunningProcess {
    fn spawn(command: &mut ProcessCommand, stage: &str) -> Result<Self> {
        #[cfg(windows)]
        let job = child_job().with_context(|| format!("could not supervise {stage}"))?;
        let child = command
            .stderr(Stdio::piped())
            .spawn()
            .with_context(|| format!("could not start {stage}"))?;
        // Establish the guard before starting the reader, in case creating the
        // reader thread fails after the child has already been launched.
        let mut process = Self {
            #[cfg(windows)]
            job,
            child,
            stderr: None,
            reaped: false,
        };
        // Tie FFmpeg (and any descendants) to this handle. Windows closes the
        // handle even if the tray process is killed before Rust can unwind.
        #[cfg(windows)]
        if unsafe {
            AssignProcessToJobObject(process.job.as_raw_handle(), process.child.as_raw_handle())
        } == 0
        {
            return Err(io::Error::last_os_error())
                .with_context(|| format!("could not supervise {stage}"));
        }
        let stderr = process.child.stderr.take().context("missing stderr pipe")?;
        process.stderr = Some(
            thread::Builder::new()
                .name("gifnotjif-stderr".into())
                .spawn(move || read_tail(stderr))
                .with_context(|| format!("could not read diagnostics for {stage}"))?,
        );
        Ok(process)
    }

    fn try_wait(&mut self) -> Result<Option<ExitStatus>> {
        let status = self
            .child
            .try_wait()
            .context("could not check child status")?;
        self.reaped = status.is_some();
        Ok(status)
    }

    fn terminate(&mut self) {
        if !self.reaped {
            // The child can exit on its own between checking and killing.
            #[cfg(windows)]
            unsafe {
                TerminateJobObject(self.job.as_raw_handle(), 1);
            }
            // Also covers the case where assignment to the job failed.
            let _ = self.child.kill();
            self.reaped = self.child.wait().is_ok();
        }
    }

    fn log_tail(&mut self) -> String {
        let Some(mut tail) = self.stderr.take().and_then(|reader| reader.join().ok()) else {
            return String::new();
        };
        String::from_utf8_lossy(tail.make_contiguous())
            .trim()
            .to_owned()
    }

    fn exit_error(&mut self, stage: &str, status: ExitStatus) -> anyhow::Error {
        let log = self.log_tail();
        if log.is_empty() {
            anyhow::anyhow!("{stage}: {status}")
        } else {
            anyhow::anyhow!("{stage}: {status}\n{log}")
        }
    }
}

#[cfg(windows)]
fn child_job() -> io::Result<OwnedHandle> {
    // Default security attributes make this handle non-inheritable.
    let handle = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if handle.is_null() {
        return Err(io::Error::last_os_error());
    }
    let job = unsafe { OwnedHandle::from_raw_handle(handle) };
    let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let configured = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&limits as *const JOBOBJECT_EXTENDED_LIMIT_INFORMATION).cast(),
            std::mem::size_of_val(&limits) as u32,
        )
    };
    if configured == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(job)
}

impl Drop for RunningProcess {
    fn drop(&mut self) {
        self.terminate();
        if let Some(reader) = self.stderr.take() {
            let _ = reader.join();
        }
    }
}

fn read_tail(mut stderr: impl Read) -> VecDeque<u8> {
    let mut tail = VecDeque::with_capacity(LOG_LIMIT);
    let mut buffer = [0; 4096];
    loop {
        match stderr.read(&mut buffer) {
            Ok(0) => break,
            Ok(bytes) => {
                tail.drain(..(tail.len() + bytes).saturating_sub(LOG_LIMIT));
                tail.extend(&buffer[..bytes]);
            }
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => break,
        }
    }
    tail
}

pub(crate) struct TakeFiles {
    work: PathBuf,
    pub(crate) video: PathBuf,
    palette: PathBuf,
    staged_gif: PathBuf,
    saved_gif: PathBuf,
}

pub fn workspace_owner(name: &str) -> Option<u32> {
    let stem = name.strip_prefix(".gifnotjif-")?.strip_suffix(".work")?;
    let mut parts = stem.split('-');
    let _: u128 = parts.next()?.parse().ok()?;
    let pid: u32 = parts.next()?.parse().ok()?;
    let _: u64 = parts.next()?.parse().ok()?;
    (pid > 0 && parts.next().is_none()).then_some(pid)
}

impl TakeFiles {
    #[cfg(target_os = "macos")]
    pub fn finish(
        self,
        ffmpeg: &Path,
        settings: &Settings,
        control: &Receiver<Command>,
    ) -> Result<PathBuf> {
        anyhow::ensure!(
            encode(ffmpeg, &self, settings, control)?,
            "Encoding cancelled"
        );
        self.publish()?;
        Ok(self.saved_gif.clone())
    }

    pub fn create(directory: &Path) -> Result<Self> {
        fs::create_dir_all(directory).context("could not create the recordings folder")?;
        let timestamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_millis();
        loop {
            let sequence = NEXT_TAKE.fetch_add(1, Ordering::Relaxed);
            let stem = format!("gifnotjif-{timestamp}-{}-{sequence}", std::process::id());
            let work = directory.join(format!(".{stem}.work"));
            match fs::create_dir(&work) {
                Ok(()) => {
                    return Ok(Self {
                        video: work.join("capture.mp4"),
                        palette: work.join("palette.png"),
                        staged_gif: work.join("output.gif"),
                        saved_gif: directory.join(format!("{stem}.gif")),
                        work,
                    });
                }
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
                Err(error) => return Err(error).context("could not create recording workspace"),
            }
        }
    }

    fn publish(&self) -> Result<()> {
        if fs::metadata(&self.staged_gif)
            .context("GIF encoder did not produce a file")?
            .len()
            == 0
        {
            bail!("GIF encoder produced an empty file");
        }
        // Reserve the name exclusively before rename so no existing GIF can
        // be overwritten, even if a previous app instance used this stem.
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&self.saved_gif)
            .context("could not reserve the GIF filename")?;
        if let Err(error) = fs::rename(&self.staged_gif, &self.saved_gif) {
            let _ = fs::remove_file(&self.saved_gif);
            return Err(error).context("could not save the GIF");
        }
        Ok(())
    }
}

impl Drop for TakeFiles {
    fn drop(&mut self) {
        // Child guards are dropped first; Windows won't delete open video files.
        let _ = fs::remove_dir_all(&self.work);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stderr_tail_keeps_only_the_last_bytes() {
        let mut log = vec![b'x'; LOG_LIMIT * 3];
        log.extend_from_slice(b"last error");
        let mut tail = read_tail(log.as_slice());
        assert_eq!(tail.len(), LOG_LIMIT);
        assert!(tail.make_contiguous().ends_with(b"last error"));
    }

    #[test]
    fn only_managed_workspace_names_have_an_owner() {
        assert_eq!(
            workspace_owner(".gifnotjif-1760000000000-1024-0.work"),
            Some(1024)
        );
        assert_eq!(workspace_owner(".gifnotjif-backup-1024-0.work"), None);
        assert_eq!(
            workspace_owner(".gifnotjif-1760000000000-1024-0-extra.work"),
            None
        );
    }

    #[cfg(windows)]
    #[test]
    fn closing_a_child_job_stops_the_process() -> Result<()> {
        use windows_sys::Win32::{
            Foundation::WAIT_OBJECT_0, System::Threading::WaitForSingleObject,
        };
        let job = child_job()?;
        let mut child = hidden_command(Path::new("powershell.exe"))
            .args([
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Start-Sleep -Seconds 30",
            ])
            .spawn()?;
        let assigned =
            unsafe { AssignProcessToJobObject(job.as_raw_handle(), child.as_raw_handle()) };
        drop(job);
        let result = unsafe { WaitForSingleObject(child.as_raw_handle(), 2000) };
        if result != WAIT_OBJECT_0 {
            let _ = child.kill();
        }
        child.wait()?;
        assert_ne!(assigned, 0);
        assert_eq!(result, WAIT_OBJECT_0);
        Ok(())
    }

    #[test]
    #[ignore = "requires GIFNOTJIF_FFMPEG; uses a generated source, not the desktop"]
    fn two_pass_encoding_matches_split_graph() -> Result<()> {
        let ffmpeg =
            PathBuf::from(std::env::var_os("GIFNOTJIF_FFMPEG").context("set GIFNOTJIF_FFMPEG")?);
        let root = std::env::temp_dir().join(format!(
            "gifnotjif-encode-test-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos()
        ));
        let files = TakeFiles::create(&root)?;
        let outcome = (|| {
            let (_send, control) = mpsc::channel();
            let mut source = ffmpeg_command(&ffmpeg);
            source
                .args([
                    "-f",
                    "lavfi",
                    "-i",
                    "testsrc2=size=1280x720:rate=12",
                    "-t",
                    "2",
                    "-c:v",
                    "libx264",
                    "-qp",
                    "0",
                    "-y",
                ])
                .arg(&files.video);
            assert!(run_stage(&mut source, "generating input", &control, None)?);
            assert!(encode(&ffmpeg, &files, &Settings::default(), &control)?);
            files.publish()?;
            let split_path = files.work.join("split.gif");
            let mut split = ffmpeg_command(&ffmpeg);
            split.arg("-i").arg(&files.video).args([
                "-filter_complex",
                "fps=12,scale='min(800,iw)':-1:flags=lanczos:force_divisible_by=2,split[a][b];[a]palettegen=max_colors=128:stats_mode=diff[p];[b][p]paletteuse=dither=none:diff_mode=rectangle",
                "-loop", "0", "-y",
            ]).arg(&split_path);
            assert!(run_stage(
                &mut split,
                "encoding split graph",
                &control,
                None
            )?);
            let gif = fs::read(&files.saved_gif)?;
            assert_eq!(gif.get(..6), Some(b"GIF89a".as_slice()));
            assert!(gif == fs::read(split_path)?, "GIF output changed");
            Ok(())
        })();
        let saved = files.saved_gif.clone();
        drop(files);
        let _ = fs::remove_file(saved);
        let _ = fs::remove_dir(root);
        outcome
    }
}
