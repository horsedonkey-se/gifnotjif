use std::io::{self, ErrorKind};
use std::mem::{size_of, size_of_val, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::os::windows::io::{FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr::{null, null_mut};
use std::sync::{
    OnceLock,
    atomic::{AtomicBool, Ordering},
};

use anyhow::{Context, Result, ensure};
use windows_sys::Win32::{
    Foundation::{
        BOOL, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, ERROR_INVALID_PARAMETER, ERROR_MORE_DATA,
        ERROR_PATH_NOT_FOUND, ERROR_SUCCESS, ERROR_UNSUPPORTED_TYPE, GetLastError, HWND, LPARAM,
        POINT, RECT, SetLastError,
    },
    Graphics::{
        Dwm::{DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute},
        Gdi::{
            ClientToScreen, EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR,
            MONITOR_DEFAULTTONULL, MONITORINFO, MonitorFromRect,
        },
    },
    Storage::FileSystem::GetDiskFreeSpaceExW,
    System::{
        LibraryLoader::{GetModuleHandleA, GetProcAddress},
        Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
            RegGetValueW, RegSetKeyValueW,
        },
        SystemInformation::OSVERSIONINFOW,
        Threading::{
            CreateMutexW, GetCurrentProcessId, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    },
    UI::{
        HiDpi::{
            DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
            SetThreadDpiAwarenessContext,
        },
        Shell::{DefSubclassProc, RemoveWindowSubclass, SetWindowSubclass},
        WindowsAndMessaging::{
            EnumWindows, GWL_EXSTYLE, GetClassNameW, GetClientRect, GetPhysicalCursorPos,
            GetWindowLongW, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
            HWND_TOPMOST, IsIconic, IsWindowVisible, MA_NOACTIVATE, SW_HIDE, SWP_FRAMECHANGED,
            SWP_NOACTIVATE, SetWindowDisplayAffinity, SetWindowLongW, SetWindowPos, ShowWindow,
            USER_DEFAULT_SCREEN_DPI, WDA_EXCLUDEFROMCAPTURE, WM_DISPLAYCHANGE, WM_MOUSEACTIVATE,
            WM_NCCALCSIZE, WM_NCDESTROY, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
};

use crate::Rect;

/// Call on the main thread before GPUI creates any HWNDs.
pub fn enable_per_monitor_dpi() {
    unsafe {
        if SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) == 0
            && SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2).is_null()
        {
            SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE);
            SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE);
        }
    }
}

#[derive(Clone, Copy)]
pub struct Monitor {
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f32,
}

pub fn monitors() -> Vec<Monitor> {
    let mut monitors = Vec::new();
    // EnumDisplayMonitors calls back synchronously and does not retain the pointer.
    unsafe {
        EnumDisplayMonitors(
            null_mut(),
            null(),
            Some(collect_monitor),
            &mut monitors as *mut Vec<Monitor> as LPARAM,
        );
    }
    monitors
}

unsafe extern "system" fn collect_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _bounds: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let mut info: MONITORINFO = unsafe { zeroed() };
    info.cbSize = size_of::<MONITORINFO>() as u32;
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        let bounds = rect(info.rcMonitor);
        if bounds.width <= 0 || bounds.height <= 0 {
            return 1;
        }
        let mut dpi_x = 0;
        let mut dpi_y = 0;
        let scale =
            if unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) } >= 0
                && dpi_x != 0
            {
                dpi_x as f32 / USER_DEFAULT_SCREEN_DPI as f32
            } else {
                1.0
            };
        let monitors = unsafe { &mut *(data as *mut Vec<Monitor>) };
        monitors.push(Monitor {
            bounds,
            work: rect(info.rcWork),
            scale,
        });
    }
    1
}

pub fn cursor() -> Option<(i32, i32)> {
    let mut point = POINT { x: 0, y: 0 };
    (unsafe { GetPhysicalCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

pub struct Pickable {
    pub bounds: Rect,
    pub title: String,
}

pub fn windows() -> Vec<Pickable> {
    let mut windows = Vec::new();
    // The synchronous callback preserves EnumWindows' front-to-back order.
    unsafe {
        EnumWindows(
            Some(collect_window),
            &mut windows as *mut Vec<Pickable> as LPARAM,
        );
    }
    windows
}

unsafe extern "system" fn collect_window(hwnd: HWND, data: LPARAM) -> BOOL {
    if let Some(window) = pickable_window(hwnd) {
        unsafe { &mut *(data as *mut Vec<Pickable>) }.push(window);
    }
    1
}

fn pickable_window(hwnd: HWND) -> Option<Pickable> {
    unsafe {
        if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
            return None;
        }
        let mut pid = 0;
        if GetWindowThreadProcessId(hwnd, &mut pid) == 0 || pid == GetCurrentProcessId() {
            return None;
        }
        let text_length = GetWindowTextLengthW(hwnd);
        if text_length <= 0 {
            return None;
        }
        let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
        if style & WS_EX_APPWINDOW == 0 && style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE) != 0 {
            return None;
        }
        let mut class = [0; 256];
        let length = GetClassNameW(hwnd, class.as_mut_ptr(), class.len() as i32);
        let class = String::from_utf16_lossy(&class[..length as usize]);
        if matches!(
            class.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return None;
        }
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            (&mut cloaked as *mut u32).cast(),
            size_of::<u32>() as u32,
        ) >= 0
            && cloaked != 0
        {
            return None;
        }

        // DWM's visible frame is already physical and leaves out invisible resize borders.
        let mut frame: RECT = zeroed();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut frame as *mut RECT).cast(),
            size_of::<RECT>() as u32,
        ) < 0
        {
            return None;
        }
        let bounds = rect(frame);
        if bounds.width < 32
            || bounds.height < 32
            || MonitorFromRect(&frame, MONITOR_DEFAULTTONULL).is_null()
        {
            return None;
        }
        let mut title = vec![0; text_length.saturating_add(1) as usize];
        let length = GetWindowTextW(hwnd, title.as_mut_ptr(), title.len() as i32);
        let title = String::from_utf16_lossy(&title[..length as usize]);
        if title.trim().is_empty() {
            return None;
        }
        Some(Pickable { bounds, title })
    }
}

fn rect(rect: RECT) -> Rect {
    Rect {
        x: rect.left,
        y: rect.top,
        width: rect.right.saturating_sub(rect.left),
        height: rect.bottom.saturating_sub(rect.top),
    }
}

/// Position an existing top-level HWND. For HUDs, call before showing the window.
pub fn configure_window(hwnd: HWND, bounds: Rect, hud: bool) -> Result<()> {
    ensure!(
        bounds.width > 0 && bounds.height > 0,
        "Invalid window bounds"
    );
    attach_popup_handler(hwnd, if hud { HUD } else { PICKER })?;
    if hud {
        unsafe {
            SetLastError(ERROR_SUCCESS);
            let style = GetWindowLongW(hwnd, GWL_EXSTYLE);
            if style == 0 && GetLastError() != ERROR_SUCCESS {
                return Err(io::Error::last_os_error()).context("Reading HUD window style");
            }
            let new_style = style | WS_EX_NOACTIVATE as i32;
            if new_style != style {
                SetLastError(ERROR_SUCCESS);
                if SetWindowLongW(hwnd, GWL_EXSTYLE, new_style) == 0
                    && GetLastError() != ERROR_SUCCESS
                {
                    return Err(io::Error::last_os_error()).context("Making the HUD nonactivating");
                }
            }
        }
    }

    // Moving across monitor DPI boundaries can make GPUI apply the WM_DPICHANGED
    // suggested rectangle. Reapply the physical bounds once the DPI has changed.
    for _ in 0..2 {
        unsafe {
            if SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                bounds.x,
                bounds.y,
                bounds.width,
                bounds.height,
                SWP_NOACTIVATE | SWP_FRAMECHANGED,
            ) == 0
            {
                return Err(io::Error::last_os_error()).context("Positioning topmost window");
            }
        }
        if client_bounds(hwnd)? == bounds {
            return Ok(());
        }
    }
    anyhow::bail!("Windows did not apply the requested physical client bounds");
}

fn client_bounds(hwnd: HWND) -> Result<Rect> {
    let mut bounds: RECT = unsafe { zeroed() };
    let mut origin: POINT = unsafe { zeroed() };
    if unsafe { GetClientRect(hwnd, &mut bounds) == 0 || ClientToScreen(hwnd, &mut origin) == 0 } {
        return Err(io::Error::last_os_error()).context("Reading the popup's client bounds");
    }
    Ok(Rect {
        x: origin.x,
        y: origin.y,
        width: bounds.right - bounds.left,
        height: bounds.bottom - bounds.top,
    })
}

const PICKER: usize = 0;
const HUD: usize = 1;
const LIFETIME: usize = 2;
static DISPLAY_CHANGED: AtomicBool = AtomicBool::new(false);

fn attach_popup_handler(hwnd: HWND, kind: usize) -> Result<()> {
    if unsafe { SetWindowSubclass(hwnd, Some(popup_proc), 1, kind) } == 0 {
        return Err(io::Error::last_os_error()).context("Configuring the borderless popup");
    }
    Ok(())
}

pub fn keep_hidden(hwnd: HWND) -> Result<()> {
    attach_popup_handler(hwnd, LIFETIME)
}

pub fn display_changed() -> bool {
    DISPLAY_CHANGED.swap(false, Ordering::Relaxed)
}

unsafe extern "system" fn popup_proc(
    hwnd: HWND,
    msg: u32,
    wparam: usize,
    lparam: isize,
    id: usize,
    kind: usize,
) -> isize {
    match msg {
        // GPUI 0.2.2 adds resize-frame insets even to our titlebar-less popups.
        WM_NCCALCSIZE => return 0,
        // WS_EX_NOACTIVATE does not cover Windows' focus-follows-mouse setting.
        WM_MOUSEACTIVATE if kind == HUD => return MA_NOACTIVATE as isize,
        WM_DISPLAYCHANGE => {
            // GPUI may show/activate a window when its monitor disappears.
            // Keep the lifetime window hidden and discard stale popup geometry.
            DISPLAY_CHANGED.store(true, Ordering::Relaxed);
            if kind != LIFETIME {
                unsafe {
                    ShowWindow(hwnd, SW_HIDE);
                }
            }
            return 0;
        }
        WM_NCDESTROY => unsafe {
            RemoveWindowSubclass(hwnd, Some(popup_proc), id);
        },
        _ => {}
    }
    unsafe { DefSubclassProc(hwnd, msg, wparam, lparam) }
}

pub fn exclude_from_capture(hwnd: HWND) -> Result<()> {
    static SUPPORTED: OnceLock<bool> = OnceLock::new();
    ensure!(
        *SUPPORTED.get_or_init(supports_capture_exclusion),
        "HUD capture exclusion requires Windows build 19041 or newer"
    );
    if unsafe { SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE) } == 0 {
        return Err(io::Error::last_os_error()).context("Excluding HUD from screen capture");
    }
    Ok(())
}

fn supports_capture_exclusion() -> bool {
    // GetVersionEx can report an older version for an app without a matching manifest.
    // Do not call SetWindowDisplayAffinity there: older builds use WDA_MONITOR instead.
    unsafe {
        let ntdll = GetModuleHandleA(c"ntdll.dll".as_ptr().cast());
        if ntdll.is_null() {
            return false;
        }
        let Some(proc) = GetProcAddress(ntdll, c"RtlGetVersion".as_ptr().cast()) else {
            return false;
        };
        let get_version = std::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            unsafe extern "system" fn(*mut OSVERSIONINFOW) -> i32,
        >(proc);
        let mut version: OSVERSIONINFOW = zeroed();
        version.dwOSVersionInfoSize = size_of::<OSVERSIONINFOW>() as u32;
        get_version(&mut version) == 0 && version.dwBuildNumber >= 19041
    }
}

pub fn free_disk_mb(path: &Path) -> Option<u64> {
    let path = std::path::absolute(path).ok()?;
    for ancestor in path.ancestors() {
        match ancestor.metadata() {
            Ok(metadata) if metadata.is_dir() => {
                let mut available = 0;
                let mut path: Vec<u16> = ancestor.as_os_str().encode_wide().collect();
                // GetDiskFreeSpaceExW requires a trailing separator for UNC paths.
                if path
                    .last()
                    .is_some_and(|&last| last != b'\\' as u16 && last != b'/' as u16)
                {
                    path.push(b'\\' as u16);
                }
                path.push(0);
                let success = unsafe {
                    GetDiskFreeSpaceExW(path.as_ptr(), &mut available, null_mut(), null_mut())
                };
                return (success != 0).then_some(available / (1024 * 1024));
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(_) => return None,
        }
    }
    None
}

pub fn process_absent(pid: u32) -> bool {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if !handle.is_null() {
            drop(OwnedHandle::from_raw_handle(handle));
            return false;
        }
        GetLastError() == ERROR_INVALID_PARAMETER
    }
}

pub struct SingleInstance {
    _mutex: OwnedHandle,
}

/// Returns `None` if another instance is running in this Windows session.
/// Keep the guard alive for the instance's lifetime.
pub fn acquire_single_instance() -> Result<Option<SingleInstance>> {
    let name = wide(r"Local\gifnotjif.SingleInstance");
    unsafe {
        SetLastError(ERROR_SUCCESS);
        let handle = CreateMutexW(null(), 0, name.as_ptr());
        if handle.is_null() {
            return Err(io::Error::last_os_error()).context("Creating single-instance mutex");
        }
        let already_exists = GetLastError() == ERROR_ALREADY_EXISTS;
        // Checking existence and keeping a handle alive avoids taking thread ownership.
        let mutex = OwnedHandle::from_raw_handle(handle);
        Ok((!already_exists).then_some(SingleInstance { _mutex: mutex }))
    }
}

const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const STARTUP_APPROVED_KEY: &str =
    r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const STARTUP_VALUE: &str = "gifnotjif";
const RUN_COMMAND_LIMIT: usize = 260;

pub fn starts_at_login(exe: &Path) -> bool {
    startup_entry_matches(&startup_command(exe)).unwrap_or(false)
        && matches!(startup_disabled_by_windows(), Ok(false))
}

pub fn set_start_at_login(exe: &Path, on: bool) -> Result<()> {
    let command = startup_command(exe);
    let key = wide(RUN_KEY);
    let name = wide(STARTUP_VALUE);
    if on {
        ensure!(
            exe.is_absolute(),
            "The startup executable path must be absolute"
        );
        ensure!(
            command.len() <= RUN_COMMAND_LIMIT + 1
                && !command[1..command.len() - 2]
                    .iter()
                    .any(|&character| character == 0 || character == '"' as u16),
            "The startup command is not a valid Windows Run entry"
        );
        let disabled_by_windows = startup_disabled_by_windows()?;
        let status = unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                command.as_ptr().cast(),
                size_of_val(command.as_slice()) as u32,
            )
        };
        registry_status(status).context("Registering gifnotjif to start at login")?;
        // Keep the entry visible in Startup apps so the user can enable it there.
        ensure!(
            !disabled_by_windows,
            "gifnotjif is disabled in Windows Startup apps"
        );
    } else if startup_entry_matches(&command)? {
        let status = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) };
        if status != ERROR_FILE_NOT_FOUND && status != ERROR_PATH_NOT_FOUND {
            registry_status(status).context("Removing gifnotjif from startup")?;
        }
    }
    Ok(())
}

fn startup_command(exe: &Path) -> Vec<u16> {
    let quote = '"' as u16;
    [quote]
        .into_iter()
        .chain(exe.as_os_str().encode_wide())
        .chain([quote, 0])
        .collect()
}

fn startup_entry_matches(command: &[u16]) -> Result<bool> {
    let key = wide(RUN_KEY);
    let name = wide(STARTUP_VALUE);
    let mut registered = [0u16; RUN_COMMAND_LIMIT + 1];
    let mut bytes = size_of_val(&registered) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            registered.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if matches!(
        status,
        ERROR_FILE_NOT_FOUND | ERROR_PATH_NOT_FOUND | ERROR_MORE_DATA | ERROR_UNSUPPORTED_TYPE
    ) {
        return Ok(false);
    }
    registry_status(status).context("Reading gifnotjif's startup command")?;
    Ok(&registered[..bytes as usize / size_of::<u16>()] == command)
}

fn startup_disabled_by_windows() -> Result<bool> {
    let key = wide(STARTUP_APPROVED_KEY);
    let name = wide(STARTUP_VALUE);
    let mut approval = [0u8; 12];
    let mut bytes = size_of_val(&approval) as u32;
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            name.as_ptr(),
            RRF_RT_REG_BINARY,
            null_mut(),
            approval.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status == ERROR_FILE_NOT_FOUND || status == ERROR_PATH_NOT_FOUND {
        return Ok(false);
    }
    registry_status(status).context("Reading Windows' startup approval for gifnotjif")?;
    // StartupApproved is maintained by Windows. Recognize the disabled states,
    // leaving approval data untouched when the Run entry changes.
    Ok(matches!(approval[0], 0x03 | 0x07))
}

fn registry_status(status: u32) -> io::Result<()> {
    if status == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(status as i32))
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
