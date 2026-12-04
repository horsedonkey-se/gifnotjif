use std::{
    fs,
    path::{Path, PathBuf},
    sync::mpsc::{self, TryRecvError},
    thread,
    time::{Duration, Instant, SystemTime},
};

use anyhow::{Context as _, Result};
use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState, hotkey::HotKey};
use gpui::{App, AppContext, Application, AsyncApp, Context, Render, Window, WindowHandle};
use tray_icon::{
    Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
    menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem},
};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::{
    Input::KeyboardAndMouse::GetCapture,
    WindowsAndMessaging::{
        GetForegroundWindow, MB_ICONERROR, MB_OK, MessageBoxW, SW_HIDE, SW_SHOWNOACTIVATE,
        SetForegroundWindow, ShowWindow,
    },
};

use crate::{
    Rect, Settings,
    pipeline::{self, Command, Event, Take},
    ui::{self, Action, HUD_HEIGHT, HUD_WIDTH, Hud, Mode, Picker, Preview},
    windows::{self, Monitor, Pickable},
};

const FALLBACKS: &[&str] = &["Ctrl+Shift+G", "Ctrl+Alt+G", "Ctrl+Shift+F9", "Alt+Shift+G"];

pub fn run() {
    windows::enable_per_monitor_dpi();
    let _instance = match windows::acquire_single_instance() {
        Ok(Some(guard)) => guard,
        Ok(None) => return,
        Err(error) => {
            message("Could not start gifnotjif", &format!("{error:#}"));
            return;
        }
    };
    Application::new().run(|cx| match new_tray_app(cx) {
        Ok(mut controller) => {
            cx.spawn(async move |cx| {
                loop {
                    if cx.update(|app| controller.tick(app)).is_err() {
                        break;
                    }
                    controller.apply_placement(cx);
                    let delay = if matches!(controller.state, State::Selecting(_)) {
                        16
                    } else {
                        40
                    };
                    cx.background_executor()
                        .timer(Duration::from_millis(delay))
                        .await;
                }
            })
            .detach();
        }
        Err(error) => {
            message("Could not start gifnotjif", &format!("{error:#}"));
            cx.quit();
        }
    });
}

// GPUI 0.2.2 quits on Windows when its last window closes. The app owns
// this never-shown popup for the lifetime of the tray.
struct TrayLifetime;

impl Render for TrayLifetime {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl gpui::IntoElement {
        gpui::div()
    }
}

fn new_tray_app(cx: &mut App) -> Result<Controller> {
    ui::load_inter(cx);
    let bounds = Rect {
        x: 0,
        y: 0,
        width: 32,
        height: 32,
    };
    let lifetime = cx.open_window(ui::popup(bounds, 1.), |_, cx| cx.new(|_| TrayLifetime))?;
    let hwnd = lifetime.update(cx, |_, window, _| ui::hwnd(window))??;
    windows::keep_hidden(hwnd)?;
    Controller::new()
}

fn message(title: &str, body: &str) {
    let wide = |text: &str| text.encode_utf16().chain([0]).collect::<Vec<_>>();
    // Both strings outlive the synchronous Win32 call.
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            wide(body).as_ptr(),
            wide(title).as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

fn report(title: &'static str, body: String) {
    // Only failures use a dialog; success feedback doesn't change the foreground.
    thread::spawn(move || message(title, &body));
}

fn open_path(path: &Path) -> Result<()> {
    // Use ShellExecute instead of cmd/start: paths can contain shell punctuation.
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let target: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
    let status = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            std::ptr::null(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    };
    anyhow::ensure!(
        status as isize > 32,
        "Windows could not open {}",
        path.display()
    );
    Ok(())
}

fn find_ffmpeg(exe: &Path) -> Result<PathBuf> {
    if let Some(path) = std::env::var_os("GIFNOTJIF_FFMPEG") {
        let path = PathBuf::from(path);
        anyhow::ensure!(path.is_file(), "GIFNOTJIF_FFMPEG does not point to a file");
        return Ok(path.canonicalize()?);
    }
    let bundled = exe.with_file_name("ffmpeg.exe");
    if bundled.is_file() {
        return Ok(bundled);
    }
    std::env::var_os("PATH")
        .and_then(|path| {
            std::env::split_paths(&path)
                .map(|p| p.join("ffmpeg.exe"))
                .find(|p| p.is_file())
        })
        .context("FFmpeg not found. Put ffmpeg.exe next to gifnotjif.exe or set GIFNOTJIF_FFMPEG.")
}

struct Tray {
    icon: TrayIcon,
    toggle: MenuItem,
    discard: MenuItem,
    last: MenuItem,
    directory: MenuItem,
    login: CheckMenuItem,
    settings: MenuItem,
    quit: MenuItem,
}

impl Tray {
    fn new(exe: &Path) -> Result<Self> {
        let image = image::load_from_memory(include_bytes!("../assets/tray.png"))?.into_rgba8();
        let (width, height) = image.dimensions();
        let icon = Icon::from_rgba(image.into_raw(), width, height)?;
        let toggle = MenuItem::new("Record a region", true, None);
        let discard = MenuItem::new("Discard recording", false, None);
        let last = MenuItem::new("Open last recording", false, None);
        let directory = MenuItem::new("Open recordings folder", true, None);
        let login = CheckMenuItem::new("Start at login", true, windows::starts_at_login(exe), None);
        let settings = MenuItem::new("Edit settings…", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::new();
        menu.append_items(&[
            &toggle,
            &discard,
            &PredefinedMenuItem::separator(),
            &last,
            &directory,
            &login,
            &settings,
            &PredefinedMenuItem::separator(),
            &quit,
        ])?;
        let icon = TrayIconBuilder::new()
            .with_icon(icon)
            .with_tooltip("gifnotjif")
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .build()?;
        Ok(Self {
            icon,
            toggle,
            discard,
            last,
            directory,
            login,
            settings,
            quit,
        })
    }
}

struct Selection {
    monitors: Vec<Monitor>,
    overlays: Vec<WindowHandle<Picker>>,
    windows: Vec<Pickable>,
    mode: Mode,
    press: Option<(usize, (i32, i32))>,
    preview: Option<Preview>,
    previous_foreground: HWND,
}

impl Selection {
    fn close(self, cx: &mut App) {
        for handle in self.overlays {
            let _ = handle.update(cx, |_, window, _| {
                if let Ok(hwnd) = ui::hwnd(window) {
                    unsafe {
                        ShowWindow(hwnd, SW_HIDE);
                    }
                }
                window.remove_window();
            });
        }
        if !self.previous_foreground.is_null() {
            unsafe {
                SetForegroundWindow(self.previous_foreground);
            }
        }
    }

    fn picked(&self, cursor: (i32, i32)) -> Option<Preview> {
        let window = self
            .windows
            .iter()
            .find(|window| window.bounds.contains(cursor))?;
        // A window can straddle monitors or extend past the edge of the desktop.
        let desktop = self.monitors.iter().map(|m| m.bounds).reduce(|a, b| {
            Rect::from_points(
                (a.x.min(b.x), a.y.min(b.y)),
                (a.right().max(b.right()), a.bottom().max(b.bottom())),
            )
        })?;
        Some(Preview {
            rect: window.bounds.intersection(desktop)?,
            title: Some(window.title.clone()),
        })
    }

    fn redraw(&self, cx: &mut App) {
        for handle in &self.overlays {
            let _ = handle.update(cx, |view, _, cx| {
                if view.mode != self.mode
                    || view.can_pick_window == self.windows.is_empty()
                    || view.preview != self.preview
                    || view.dragging != (self.mode == Mode::Region && self.press.is_some())
                {
                    view.mode = self.mode;
                    view.can_pick_window = !self.windows.is_empty();
                    view.preview.clone_from(&self.preview);
                    view.dragging = self.mode == Mode::Region && self.press.is_some();
                    cx.notify();
                }
            });
        }
    }
}

struct Recording {
    take: Take,
    hud: Option<WindowHandle<Hud>>,
    started: Instant,
    next_disk_check: Instant,
    processing: bool,
}

enum State {
    Idle,
    Selecting(Selection),
    Starting(Rect, Instant),
    Recording(Recording),
}

struct Popup<V> {
    handle: WindowHandle<V>,
    hwnd: HWND,
    bounds: Rect,
}

impl<V: 'static> Popup<V> {
    fn place(&self, cx: &mut AsyncApp, hud: bool) -> Result<()> {
        // SetWindowPos synchronously sends resize/DPI messages. GPUI must be
        // free to borrow the App in those callbacks, so don't call inside update.
        windows::configure_window(self.hwnd, self.bounds, hud)?;
        cx.update(|cx| {
            self.handle.update(cx, |_, window, _| {
                let size = window.viewport_size();
                let scale = window.scale_factor();
                let width = f32::from(size.width) * scale;
                let height = f32::from(size.height) * scale;
                anyhow::ensure!(
                    (width - self.bounds.width as f32).abs() <= 1.
                        && (height - self.bounds.height as f32).abs() <= 1.,
                    "GPUI viewport is {width}×{height}, expected {}×{}",
                    self.bounds.width,
                    self.bounds.height
                );
                Ok(())
            })
        })??
    }

    fn show(&self) {
        unsafe {
            ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
        }
    }
}

enum Placement {
    Picker(Vec<Popup<Picker>>, usize),
    Hud(Rect, Popup<Hud>),
}

struct Controller {
    tray: Tray,
    keys: GlobalHotKeyManager,
    record_key: Option<HotKey>,
    temporary_key: Option<HotKey>,
    exe: PathBuf,
    ffmpeg: PathBuf,
    clipboard: PathBuf,
    settings_file: PathBuf,
    recordings: PathBuf,
    settings: Settings,
    settings_mtime: Option<SystemTime>,
    next_settings_check: Instant,
    actions: mpsc::Receiver<Action>,
    send: mpsc::Sender<Action>,
    state: State,
    last: Option<PathBuf>,
    quitting: bool,
    completed_hud: Option<(WindowHandle<Hud>, Instant)>,
    placement: Option<Placement>,
}

impl Controller {
    fn new() -> Result<Self> {
        let exe = std::env::current_exe()?;
        let ffmpeg = find_ffmpeg(&exe)?;
        let clipboard = exe.with_file_name("copy-gif.ps1");
        let clipboard = if clipboard.is_file() {
            clipboard
        } else {
            Path::new(env!("CARGO_MANIFEST_DIR")).join("src/main/scripts/copy-gif.ps1")
        };
        let root = if let Some(path) = std::env::var_os("GIFNOTJIF_DATA_DIR") {
            PathBuf::from(path)
        } else {
            PathBuf::from(std::env::var_os("APPDATA").context("APPDATA not set")?).join("gifnotjif")
        };
        let settings_file = root.join("settings.json");
        let recordings = root.join("recordings");
        fs::create_dir_all(&recordings)?;
        let settings = Settings::load(&settings_file).unwrap_or_else(|error| {
            report(
                "Could not load gifnotjif settings",
                format!("{error:#}\nUsing defaults."),
            );
            Settings::default()
        });
        let prune_dir = recordings.clone();
        let keep_days = settings.keep_for_days;
        thread::spawn(move || prune(&prune_dir, keep_days));
        let tray = Tray::new(&exe)?;
        let keys = GlobalHotKeyManager::new()?;
        let (send, actions) = mpsc::channel();
        let settings_mtime = file_mtime(&settings_file);
        let mut controller = Self {
            tray,
            keys,
            exe,
            ffmpeg,
            clipboard,
            settings_file,
            recordings,
            settings,
            settings_mtime,
            next_settings_check: Instant::now(),
            actions,
            send,
            record_key: None,
            temporary_key: None,
            state: State::Idle,
            last: None,
            quitting: false,
            completed_hud: None,
            placement: None,
        };
        controller.bind_record_key();
        Ok(controller)
    }

    fn bind_record_key(&mut self) {
        if let Some(old) = self.record_key.take() {
            let _ = self.keys.unregister(old);
        }
        self.record_key = std::iter::once(self.settings.hotkey.as_str())
            .chain(FALLBACKS.iter().copied())
            .filter_map(|text| text.parse::<HotKey>().ok())
            .find(|key| self.keys.register(*key).is_ok());
        self.update_tray(None);
    }

    fn temporary_key(&mut self, text: &str) {
        self.release_key();
        if let Ok(key) = text.parse::<HotKey>()
            && self.record_key != Some(key)
            && self.keys.register(key).is_ok()
        {
            self.temporary_key = Some(key);
        }
    }

    fn release_key(&mut self) {
        if let Some(key) = self.temporary_key.take() {
            let _ = self.keys.unregister(key);
        }
    }

    fn update_tray(&self, status: Option<&str>) {
        let (text, enabled, recording) = match &self.state {
            State::Idle => ("Record a region", true, false),
            State::Selecting(_) => ("Cancel selection", true, false),
            State::Starting(..) => ("Starting…", false, false),
            State::Recording(r) if r.processing => ("Processing…", false, false),
            State::Recording(_) => ("Stop recording", true, true),
        };
        self.tray.toggle.set_text(text);
        self.tray.toggle.set_enabled(enabled);
        self.tray.discard.set_enabled(recording);
        self.tray.last.set_enabled(self.last.is_some());
        let tooltip = if let Some(status) = status {
            format!("gifnotjif — {status}")
        } else if matches!(self.state, State::Idle) {
            match self.record_key {
                Some(key) => format!("gifnotjif — {key} to record"),
                None => "gifnotjif — hotkey unavailable; click to record".to_owned(),
            }
        } else {
            format!("gifnotjif — {text}")
        };
        let _ = self.tray.icon.set_tooltip(Some(tooltip));
    }

    fn tick(&mut self, cx: &mut App) {
        if windows::display_changed() {
            self.display_changed(cx);
        }
        if let Some((hud, until)) = self.completed_hud
            && Instant::now() >= until
        {
            close_hud(Some(hud), cx);
            self.completed_hud = None;
        }
        while let Ok(event) = GlobalHotKeyEvent::receiver().try_recv() {
            if event.state != HotKeyState::Pressed || self.quitting {
                continue;
            }
            if self.record_key.is_some_and(|key| event.id == key.id()) {
                self.toggle(cx);
            } else if self.temporary_key.is_some_and(|key| event.id == key.id()) {
                if matches!(self.state, State::Selecting(_)) {
                    self.finish_selection(None, cx);
                } else {
                    self.command(Command::Discard, cx);
                }
            }
        }
        while let Ok(event) = TrayIconEvent::receiver().try_recv() {
            if !self.quitting
                && matches!(
                    event,
                    TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    }
                )
            {
                self.toggle(cx);
            }
        }
        while let Ok(event) = MenuEvent::receiver().try_recv() {
            self.menu(&event, cx);
        }
        while let Ok(action) = self.actions.try_recv() {
            self.action(action, cx);
        }
        match self.state {
            State::Idle => self.reload_settings(),
            State::Selecting(_) => self.preview(cx),
            State::Starting(rect, ready) if Instant::now() >= ready => self.start(rect, cx),
            State::Recording(_) => self.recording_tick(cx),
            State::Starting(..) => {}
        }
        if self.quitting && matches!(self.state, State::Idle) {
            cx.quit();
        }
    }

    fn display_changed(&mut self, cx: &mut App) {
        if let Some((hud, _)) = self.completed_hud.take() {
            close_hud(Some(hud), cx);
        }
        match &mut self.state {
            State::Selecting(_) => self.finish_selection(None, cx),
            State::Starting(..) => {
                self.state = State::Idle;
                self.update_tray(None);
            }
            State::Recording(recording) => {
                close_hud(recording.hud.take(), cx);
                self.command(Command::Stop, cx);
            }
            State::Idle => {}
        }
    }

    fn apply_placement(&mut self, cx: &mut AsyncApp) {
        match self.placement.take() {
            Some(Placement::Picker(popups, active))
                if matches!(self.state, State::Selecting(_)) =>
            {
                if let Err(error) = popups.iter().try_for_each(|popup| popup.place(cx, false)) {
                    let _ = cx.update(|cx| self.finish_selection(None, cx));
                    report("Could not open the capture picker", format!("{error:#}"));
                    return;
                }
                for popup in &popups {
                    popup.show();
                }
                // Global Escape works even if the OS declines foreground activation.
                unsafe {
                    SetForegroundWindow(popups[active].hwnd);
                }
            }
            Some(Placement::Hud(region, popup)) => {
                let ready = popup
                    .place(cx, true)
                    .and_then(|()| {
                        popup.show();
                        // Set affinity on the shown HWND before the capture starts.
                        if popup.bounds.intersection(region).is_some() {
                            windows::exclude_from_capture(popup.hwnd)?;
                        }
                        Ok(())
                    })
                    .is_ok();
                if !ready {
                    unsafe {
                        ShowWindow(popup.hwnd, SW_HIDE);
                    }
                }
                let _ = cx.update(|cx| {
                    if !ready {
                        close_hud(Some(popup.handle), cx);
                    }
                    self.begin_capture(region, ready.then_some(popup.handle), cx);
                });
            }
            _ => {}
        }
    }

    fn edit_settings(&self) -> Result<()> {
        if !self.settings_file.exists() {
            fs::write(
                &self.settings_file,
                serde_json::to_string_pretty(&self.settings)? + "\n",
            )?;
        }
        open_path(&self.settings_file)
    }

    fn menu(&mut self, event: &MenuEvent, cx: &mut App) {
        let id = event.id();
        if self.quitting {
            return;
        }
        let outcome = if id == self.tray.toggle.id() {
            self.toggle(cx);
            Ok(())
        } else if id == self.tray.discard.id() {
            self.command(Command::Discard, cx);
            Ok(())
        } else if id == self.tray.last.id() {
            self.last.as_deref().map_or(Ok(()), open_path)
        } else if id == self.tray.directory.id() {
            open_path(&self.recordings)
        } else if id == self.tray.login.id() {
            let result = windows::set_start_at_login(&self.exe, self.tray.login.is_checked());
            self.tray
                .login
                .set_checked(windows::starts_at_login(&self.exe));
            result
        } else if id == self.tray.settings.id() {
            self.edit_settings()
        } else if id == self.tray.quit.id() {
            self.quitting = true;
            match self.state {
                State::Recording(_) => self.command(Command::Discard, cx),
                State::Selecting(_) => self.finish_selection(None, cx),
                State::Starting(..) => self.state = State::Idle,
                State::Idle => {}
            }
            Ok(())
        } else {
            Ok(())
        };
        if let Err(error) = outcome {
            report("gifnotjif", format!("{error:#}"));
        }
    }

    fn reload_settings(&mut self) {
        if Instant::now() < self.next_settings_check {
            return;
        }
        self.next_settings_check = Instant::now() + Duration::from_secs(1);
        let mtime = file_mtime(&self.settings_file);
        if self.settings_mtime == mtime {
            return;
        }
        self.settings_mtime = mtime;
        match Settings::load(&self.settings_file) {
            Ok(new) => {
                let rebind = self.settings.hotkey != new.hotkey || self.record_key.is_none();
                self.settings = new;
                if rebind {
                    self.bind_record_key();
                }
            }
            Err(error) => report(
                "Could not reload gifnotjif settings",
                format!("{error:#}\nKeeping the previous settings."),
            ),
        }
    }

    fn toggle(&mut self, cx: &mut App) {
        match self.state {
            State::Idle => self.select(cx),
            State::Recording(_) => self.command(Command::Stop, cx),
            State::Selecting(_) => self.finish_selection(None, cx),
            State::Starting(..) => {}
        }
    }

    fn select(&mut self, cx: &mut App) {
        if let Some((hud, _)) = self.completed_hud.take() {
            close_hud(Some(hud), cx);
        }
        if self.low_disk() {
            report(
                "Not enough disk space",
                format!(
                    "gifnotjif keeps at least {} MB free.",
                    self.settings.min_free_disk_mb
                ),
            );
            return;
        }
        let monitors = windows::monitors();
        let mut selection = Selection {
            windows: windows::windows(),
            monitors,
            overlays: Vec::new(),
            mode: Mode::Region,
            press: None,
            preview: None,
            previous_foreground: unsafe { GetForegroundWindow() },
        };
        let cursor = windows::cursor();
        let first = cursor
            .and_then(|point| {
                selection
                    .monitors
                    .iter()
                    .position(|m| m.bounds.contains(point))
            })
            .unwrap_or(0);
        let mut popups = Vec::new();
        for (index, monitor) in selection.monitors.iter().copied().enumerate() {
            let options = ui::popup(monitor.bounds, monitor.scale);
            let bounds = monitor.bounds;
            let actions = self.send.clone();
            let close = actions.clone();
            let can_pick_window = !selection.windows.is_empty();
            let opened = cx.open_window(options, move |window, cx| {
                window.on_window_should_close(cx, move |_, _| {
                    let _ = close.send(Action::CancelSelection);
                    false
                });
                let focus = cx.focus_handle();
                focus.focus(window);
                cx.new(|_| Picker {
                    mode: Mode::Region,
                    sample_only: false,
                    can_pick_window,
                    preview: None,
                    dragging: false,
                    monitor,
                    index,
                    actions,
                    focus,
                })
            });
            let popup = opened.and_then(|handle| {
                selection.overlays.push(handle);
                let hwnd = handle.update(cx, |_, window, _| ui::hwnd(window))??;
                Ok(Popup {
                    handle,
                    hwnd,
                    bounds,
                })
            });
            match popup {
                Ok(popup) => popups.push(popup),
                Err(error) => {
                    selection.close(cx);
                    report("Could not open the capture picker", format!("{error:#}"));
                    return;
                }
            }
        }
        if selection.overlays.is_empty() {
            report(
                "Could not open the capture picker",
                "Windows reported no displays.".to_owned(),
            );
            return;
        }
        self.temporary_key("Escape");
        self.state = State::Selecting(selection);
        self.placement = Some(Placement::Picker(popups, first));
        self.update_tray(None);
    }

    fn action(&mut self, action: Action, cx: &mut App) {
        match action {
            Action::Stop => self.command(Command::Stop, cx),
            Action::Discard => self.command(Command::Discard, cx),
            Action::CancelSelection => self.finish_selection(None, cx),
            Action::Release(point) => self.release_selection(point, cx),
            Action::Pick(index, point) => {
                if let State::Selecting(selection) = &mut self.state
                    && selection
                        .monitors
                        .get(index)
                        .is_some_and(|m| m.bounds.contains(point))
                {
                    selection.press = Some((index, point));
                }
            }
            Action::Mode(_) | Action::SwitchMode => {
                if let State::Selecting(selection) = &mut self.state {
                    let next = match action {
                        Action::Mode(mode) => mode,
                        _ if selection.mode == Mode::Region => Mode::Window,
                        _ => Mode::Region,
                    };
                    if next == Mode::Region || !selection.windows.is_empty() {
                        selection.mode = next;
                        selection.press = None;
                        selection.preview = None;
                        selection.redraw(cx);
                    }
                }
            }
        }
    }

    fn preview(&mut self, cx: &mut App) {
        let State::Selecting(selection) = &mut self.state else {
            return;
        };
        // GPUI captures the mouse, including releases outside this window.
        // If another app takes capture without a release, abandon the drag.
        if selection.press.is_some() && unsafe { GetCapture() }.is_null() {
            selection.press = None;
        }
        let Some(point) = windows::cursor() else {
            return;
        };
        selection.preview = match (selection.mode, selection.press) {
            (Mode::Window, _) => selection.picked(point),
            (Mode::Region, Some((index, origin))) => {
                let rect = Rect::from_points(origin, selection.monitors[index].bounds.clamp(point));
                Some(Preview { rect, title: None })
            }
            (Mode::Region, None) => None,
        };
        selection.redraw(cx);
    }

    fn release_selection(&mut self, point: (i32, i32), cx: &mut App) {
        let State::Selecting(selection) = &mut self.state else {
            return;
        };
        let Some((index, origin)) = selection.press.take() else {
            return;
        };
        let rect = match selection.mode {
            Mode::Region => Some(Rect::from_points(
                origin,
                selection.monitors[index].bounds.clamp(point),
            )),
            Mode::Window => selection.picked(point).map(|preview| preview.rect),
        }
        .and_then(Rect::capture_size);
        if let Some(rect) = rect {
            self.finish_selection(Some(rect), cx);
        } else {
            selection.preview = None;
            selection.redraw(cx);
        }
    }

    fn finish_selection(&mut self, rect: Option<Rect>, cx: &mut App) {
        if !matches!(self.state, State::Selecting(_)) {
            return;
        }
        self.release_key();
        if let State::Selecting(selection) = std::mem::replace(&mut self.state, State::Idle) {
            selection.close(cx);
        }
        if let Some(rect) = rect {
            // Let DWM remove the picker before gdigrab reads the first frame.
            self.state = State::Starting(rect, Instant::now() + Duration::from_millis(200));
        }
        self.update_tray(None);
    }

    fn start(&mut self, rect: Rect, cx: &mut App) {
        if let Some(popup) = self.open_hud(rect, cx) {
            self.placement = Some(Placement::Hud(rect, popup));
        } else {
            self.begin_capture(rect, None, cx);
        }
    }

    fn begin_capture(&mut self, rect: Rect, hud: Option<WindowHandle<Hud>>, cx: &mut App) {
        let result = pipeline::record(
            self.ffmpeg.clone(),
            self.clipboard.clone(),
            self.recordings.clone(),
            rect,
            self.settings.clone(),
        );
        match result {
            Ok(take) => {
                self.temporary_key(&self.settings.discard_hotkey.clone());
                let now = Instant::now();
                self.state = State::Recording(Recording {
                    take,
                    hud,
                    started: now,
                    next_disk_check: now,
                    processing: false,
                });
            }
            Err(error) => {
                close_hud(hud, cx);
                self.state = State::Idle;
                report("Could not record", format!("{error:#}"));
            }
        }
        self.update_tray(None);
    }

    fn open_hud(&self, region: Rect, cx: &mut App) -> Option<Popup<Hud>> {
        let screens = windows::monitors();
        let primary = screens
            .iter()
            .find(|m| m.bounds.contains((region.x, region.y)))?;
        let (bounds, scale) = hud_spot(region, primary, &screens)?;
        let actions = self.send.clone();
        let limit = self.settings.max_duration_secs;
        let handle = cx
            .open_window(ui::popup(bounds, scale), move |_, cx| {
                cx.new(|_| Hud {
                    actions,
                    elapsed: 0,
                    limit,
                    status: None,
                })
            })
            .ok()?;
        match handle.update(cx, |_, window, _| ui::hwnd(window)) {
            Ok(Ok(hwnd)) => Some(Popup {
                handle,
                hwnd,
                bounds,
            }),
            _ => {
                close_hud(Some(handle), cx);
                None
            }
        }
    }

    fn low_disk(&self) -> bool {
        self.settings.min_free_disk_mb > 0
            && windows::free_disk_mb(&self.recordings)
                .is_some_and(|mb| mb < self.settings.min_free_disk_mb)
    }

    fn command(&mut self, command: Command, cx: &mut App) {
        let State::Recording(recording) = &mut self.state else {
            return;
        };
        let discarding = matches!(command, Command::Discard);
        if recording.processing && !(discarding && self.quitting) {
            return;
        }
        recording.processing = true;
        let _ = recording.take.commands.send(command);
        set_hud(
            recording.hud,
            if discarding {
                "Discarding…"
            } else {
                "Stopping…"
            },
            cx,
        );
        self.release_key();
        self.update_tray(None);
    }

    fn recording_tick(&mut self, cx: &mut App) {
        let State::Recording(rec) = &mut self.state else {
            return;
        };
        let elapsed = rec.started.elapsed().as_secs();
        let now = Instant::now();
        let limit = self.settings.max_duration_secs;
        let time_limit = !rec.processing && limit > 0 && elapsed >= limit;
        let check_disk =
            !rec.processing && self.settings.min_free_disk_mb > 0 && now >= rec.next_disk_check;
        if check_disk {
            rec.next_disk_check = now + Duration::from_secs(2);
        }
        if !rec.processing
            && let Some(hud) = rec.hud
        {
            let _ = hud.update(cx, |hud, _, cx| {
                if hud.elapsed != elapsed {
                    hud.elapsed = elapsed;
                    cx.notify();
                }
            });
        }
        loop {
            let event = match rec.take.events.try_recv() {
                Ok(event) => event,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    Event::Failed("The recording process ended unexpectedly.".to_owned())
                }
            };
            match event {
                Event::Capturing => {}
                Event::Encoding => set_hud(rec.hud, "Encoding…", cx),
                Event::Copying => set_hud(rec.hud, "Copying…", cx),
                event => {
                    let hud = rec.hud.take();
                    self.finish_recording(event, hud, cx);
                    return;
                }
            }
        }
        if time_limit || (check_disk && self.low_disk()) {
            self.command(Command::Stop, cx);
        }
    }

    fn finish_recording(&mut self, event: Event, hud: Option<WindowHandle<Hud>>, cx: &mut App) {
        self.release_key();
        self.state = State::Idle;
        match event {
            Event::Saved {
                path,
                clipboard_error,
            } => {
                self.last = Some(path.clone());
                let status = if let Some(error) = clipboard_error {
                    report(
                        "GIF saved; clipboard copy failed",
                        format!("{}\n\n{error}", path.display()),
                    );
                    "Saved to recordings"
                } else {
                    "GIF copied to clipboard"
                };
                if let Some(hud) = hud {
                    set_hud(Some(hud), status, cx);
                    self.completed_hud = Some((hud, Instant::now() + Duration::from_millis(1500)));
                }
                self.update_tray(Some(status));
            }
            Event::Failed(error) => {
                close_hud(hud, cx);
                if !self.quitting {
                    report("Recording failed", error);
                }
                self.update_tray(None);
            }
            _ => {
                close_hud(hud, cx);
                self.update_tray(None);
            }
        }
    }
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|m| m.modified()).ok()
}

fn prune(directory: &Path, days: u64) {
    let Ok(items) = fs::read_dir(directory) else {
        return;
    };
    let limit = Duration::from_secs(days.saturating_mul(86400));
    for entry in items.flatten() {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir())
            && let Some(pid) = entry
                .file_name()
                .to_str()
                .and_then(pipeline::workspace_owner)
            && windows::process_absent(pid)
        {
            let _ = fs::remove_dir_all(&path);
            continue;
        }
        if !matches!(
            path.extension().and_then(|ext| ext.to_str()),
            Some("gif" | "mp4" | "log" | "png")
        ) {
            continue;
        }
        if file_mtime(&path)
            .and_then(|time| time.elapsed().ok())
            .is_some_and(|age| age > limit)
        {
            let _ = fs::remove_file(path);
        }
    }
}

fn hud_spot(region: Rect, screen: &Monitor, screens: &[Monitor]) -> Option<(Rect, f32)> {
    let spot = |monitor: &Monitor, below: i32, above: i32| {
        let scale = monitor.scale;
        let width = (HUD_WIDTH * scale).round() as i32;
        let height = (HUD_HEIGHT * scale).round() as i32;
        let work = monitor.work;
        if work.width < width || work.height < height {
            return None;
        }
        let x = (region.x + (region.width - width) / 2).clamp(work.x, work.right() - width);
        let y = if below >= work.y && below + height <= work.bottom() {
            below
        } else if above >= work.y && above + height <= work.bottom() {
            above
        } else {
            return None;
        };
        Some((
            Rect {
                x,
                y,
                width,
                height,
            },
            scale,
        ))
    };
    let height = (HUD_HEIGHT * screen.scale).round() as i32;
    spot(screen, region.bottom() + 10, region.y - height - 10)
        .or_else(|| {
            screens
                .iter()
                .filter(|m| m.work.intersection(region).is_none())
                .find_map(|m| {
                    spot(
                        m,
                        m.work.bottom() - (HUD_HEIGHT * m.scale).round() as i32 - 10,
                        i32::MIN,
                    )
                })
        })
        .or_else(|| spot(screen, screen.work.bottom() - height - 10, i32::MIN))
}

fn set_hud(hud: Option<WindowHandle<Hud>>, status: &'static str, cx: &mut App) {
    if let Some(hud) = hud {
        let _ = hud.update(cx, |hud, _, cx| {
            hud.status = Some(status);
            cx.notify();
        });
    }
}

fn close_hud(hud: Option<WindowHandle<Hud>>, cx: &mut App) {
    if let Some(hud) = hud {
        let _ = hud.update(cx, |_, window, _| window.remove_window());
    }
}
