use std::{
    cell::RefCell,
    ffi::{CString, c_char, c_void},
    fs,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::Duration,
};

use anyhow::{Context, Result};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};

use crate::{
    Settings,
    pipeline::{self, Command, TakeFiles},
};

// AppKit copies all strings before returning. Only the main thread touches App.
unsafe extern "C" {
    fn mac_init();
    fn mac_error(error: *const c_char);
    fn mac_run(
        app: *const c_void,
        root: *const c_char,
        shortcut: *const c_char,
        fps: u32,
        mouse: bool,
        max_secs: u64,
        min_mb: u64,
    );
    fn mac_key(discard: bool);
    fn mac_result(message: *const c_char, success: bool);
    fn mac_process_absent(pid: u32) -> bool;
}

struct App {
    settings: Settings,
    directory: PathBuf,
    ffmpeg: PathBuf,
    keys: GlobalHotKeyManager,
    discard: Option<HotKey>,
    take: RefCell<Option<(TakeFiles, CString)>>,
    encoder: RefCell<Option<mpsc::Sender<Command>>>,
}

fn string(value: &str) -> CString {
    CString::new(value.replace('\0', "�")).unwrap()
}

fn find_ffmpeg() -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("GIFNOTJIF_FFMPEG") {
        return fs::canonicalize(path).context("check GIFNOTJIF_FFMPEG");
    }
    let bundled = std::env::current_exe()?.with_file_name("ffmpeg");
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::iter::once(bundled)
        .chain(std::env::split_paths(&path).map(|p| p.join("ffmpeg")))
        .chain([
            "/opt/homebrew/bin/ffmpeg".into(),
            "/usr/local/bin/ffmpeg".into(),
        ])
        .find(|p| p.is_file())
        .context("FFmpeg not found. Install FFmpeg or set GIFNOTJIF_FFMPEG.")
}

fn prune(directory: &Path, days: u64) {
    let Ok(items) = fs::read_dir(directory) else {
        return;
    };
    let limit = Duration::from_secs(days.saturating_mul(86400));
    for entry in items.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if let Some(pid) = pipeline::workspace_owner(name)
            && unsafe { mac_process_absent(pid) }
        {
            let _ = fs::remove_dir_all(entry.path());
        } else if name.starts_with("gifnotjif-")
            && name.ends_with(".gif")
            && entry
                .metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age > limit)
        {
            let _ = fs::remove_file(entry.path());
        }
    }
}

pub fn run() {
    unsafe { mac_init() };
    if let Err(error) = start() {
        unsafe { mac_error(string(&format!("{error:#}")).as_ptr()) };
        std::process::exit(1);
    }
}

fn start() -> Result<()> {
    let ffmpeg = find_ffmpeg()?;
    let root = match std::env::var_os("GIFNOTJIF_DATA_DIR") {
        Some(path) => PathBuf::from(path),
        None => std::env::home_dir()
            .context("missing home directory")?
            .join("Library/Application Support/gifnotjif"),
    };
    let directory = root.join("recordings");
    fs::create_dir_all(&directory)?;
    let file = root.join("settings.json");
    let settings = Settings::load(&file).unwrap_or_else(|error| {
        unsafe {
            mac_error(
                string(&format!(
                    "Could not read settings.json. Using defaults.\n{error:#}"
                ))
                .as_ptr(),
            )
        };
        Settings::default()
    });
    if !file.exists() {
        fs::write(&file, serde_json::to_string_pretty(&settings)? + "\n")?;
    }
    prune(&directory, settings.keep_for_days);

    let keys = GlobalHotKeyManager::new()?;
    let binding = [
        settings.hotkey.as_str(),
        "Ctrl+Shift+G",
        "Ctrl+Alt+G",
        "Alt+Shift+G",
    ]
    .into_iter()
    .find_map(|text| {
        let key = text.parse::<HotKey>().ok()?;
        keys.register(key).ok().map(|_| (key, text))
    });
    let label = binding
        .map_or("Shortcut unavailable", |(_, text)| text)
        .replace("CommandOrControl", "Cmd");
    let record = binding.map(|(key, _)| key);
    let discard = settings
        .discard_hotkey
        .parse::<HotKey>()
        .ok()
        .filter(|k| Some(*k) != record);
    GlobalHotKeyEvent::set_event_handler(Some(move |event: GlobalHotKeyEvent| {
        if event.state == HotKeyState::Pressed {
            if record.is_some_and(|key| key.id() == event.id) {
                unsafe { mac_key(false) };
            } else if discard.is_some_and(|key| key.id() == event.id) {
                unsafe { mac_key(true) };
            }
        }
    }));
    let app = App {
        settings,
        directory,
        ffmpeg,
        keys,
        discard,
        take: RefCell::default(),
        encoder: RefCell::default(),
    };
    let s = &app.settings;
    unsafe {
        mac_run(
            (&raw const app).cast(),
            string(&root.to_string_lossy()).as_ptr(),
            string(&label).as_ptr(),
            s.fps,
            s.draw_mouse,
            s.max_duration_secs,
            s.min_free_disk_mb,
        );
    }
    Ok(())
}

// The path stays valid until the matching finish_capture call.
#[unsafe(no_mangle)]
extern "C" fn begin_capture(app: &App) -> *const c_char {
    match TakeFiles::create(&app.directory) {
        Ok(files) => {
            let path = string(&files.video.to_string_lossy());
            let ptr = path.as_ptr();
            app.take.replace(Some((files, path)));
            if let Some(key) = app.discard {
                let _ = app.keys.register(key);
            }
            ptr
        }
        Err(error) => {
            unsafe { mac_error(string(&format!("{error:#}")).as_ptr()) };
            std::ptr::null()
        }
    }
}

#[unsafe(no_mangle)]
extern "C" fn finish_capture(app: &App, save: bool) {
    let Some((files, _)) = app.take.take() else {
        return;
    };
    if let Some(key) = app.discard {
        let _ = app.keys.unregister(key);
    }
    if !save {
        return;
    }
    let ffmpeg = app.ffmpeg.clone();
    let settings = app.settings.clone();
    let (sender, control) = mpsc::channel();
    app.encoder.replace(Some(sender));
    thread::spawn(move || {
        let result = files.finish(&ffmpeg, &settings, &control);
        let message = match &result {
            Ok(path) => string(&path.to_string_lossy()),
            Err(error) => string(&format!("{error:#}")),
        };
        unsafe { mac_result(message.as_ptr(), result.is_ok()) };
    });
}

#[unsafe(no_mangle)]
extern "C" fn cancel_encoding(app: &App) {
    if let Some(sender) = app.encoder.take() {
        let _ = sender.send(Command::Discard);
    }
}
