pub mod lyrics;
pub mod media;
pub mod monitor;

use lyrics::{LyricsData, LyricsState};
use media::{MediaManager, MediaSessionInfo};
use monitor::{MonitorState, SystemMetrics};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Arc;
use tauri::{
    menu::{CheckMenuItemBuilder, MenuBuilder, SubmenuBuilder},
    Emitter, Manager, State, Window,
};

struct AppState {
    monitor: Arc<MonitorState>,
    media: Arc<MediaManager>,
    lyrics: Arc<LyricsState>,
}

#[tauri::command]
fn get_system_metrics(state: State<'_, AppState>) -> SystemMetrics {
    state.monitor.collect_metrics()
}

#[tauri::command]
fn get_media_info(state: State<'_, AppState>) -> MediaSessionInfo {
    state.media.get_info()
}

#[tauri::command]
async fn media_play_pause(state: State<'_, AppState>) -> Result<MediaSessionInfo, String> {
    Ok(state.media.play_pause().await)
}

#[tauri::command]
async fn media_skip_next(state: State<'_, AppState>) -> Result<MediaSessionInfo, String> {
    Ok(state.media.skip_next().await)
}

#[tauri::command]
async fn media_skip_previous(state: State<'_, AppState>) -> Result<MediaSessionInfo, String> {
    Ok(state.media.skip_previous().await)
}

#[tauri::command]
async fn media_seek(
    state: State<'_, AppState>,
    position_ms: u64,
) -> Result<MediaSessionInfo, String> {
    Ok(state.media.seek(position_ms).await)
}

#[tauri::command]
async fn get_lyrics(
    state: State<'_, AppState>,
    title: String,
    artist: String,
    duration_secs: Option<u64>,
    bypass_cache: Option<bool>,
) -> Result<LyricsData, String> {
    state
        .lyrics
        .fetch_lyrics(&title, &artist, duration_secs, bypass_cache.unwrap_or(false))
        .await
}

#[tauri::command]
async fn search_lyrics_candidates(
    state: State<'_, AppState>,
    title: String,
    artist: String,
    custom_query: Option<String>,
) -> Result<Vec<lyrics::LyricsCandidate>, String> {
    state
        .lyrics
        .search_candidates(&title, &artist, custom_query.as_deref())
        .await
}

#[tauri::command]
async fn get_lyrics_by_id(
    state: State<'_, AppState>,
    id: u64,
    title: Option<String>,
    artist: Option<String>,
) -> Result<LyricsData, String> {
    state.lyrics.fetch_by_id(id, title, artist).await
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScreenBounds {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct RectBounds {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

pub const DOCK_TOP: u8 = 0;
pub const DOCK_BOTTOM: u8 = 1;
pub const DOCK_FLOATING: u8 = 2;

pub fn dock_mode_str(mode: u8) -> &'static str {
    match mode {
        DOCK_TOP => "top",
        DOCK_BOTTOM => "bottom",
        _ => "floating",
    }
}

// Magnetic snap attraction thresholds (logical pixels)
const SNAP_THRESHOLD_TOP: f64 = 20.0;
const SNAP_THRESHOLD_BOTTOM: f64 = 20.0;
const SNAP_THRESHOLD_SIDES: f64 = 22.0;
const SNAP_THRESHOLD_CENTER: f64 = 30.0;
const SCREEN_MARGIN_X: f64 = 16.0;

pub fn compute_snap_target(
    cur_x: f64,
    cur_y: f64,
    cur_w: f64,
    cur_h: f64,
    screen: ScreenBounds,
) -> (f64, f64, u8) {
    let screen_w = (screen.right - screen.left).max(1.0);
    let max_x = (screen.right - cur_w).max(screen.left);
    let max_y = (screen.bottom - cur_h).max(screen.top);

    let dist_from_top = cur_y - screen.top;
    let dist_from_bottom = screen.bottom - (cur_y + cur_h);

    let (snapped_y, dock_mode) = if dist_from_top <= SNAP_THRESHOLD_TOP {
        (screen.top, DOCK_TOP)
    } else if dist_from_bottom <= SNAP_THRESHOLD_BOTTOM {
        (max_y, DOCK_BOTTOM)
    } else {
        (cur_y.clamp(screen.top, max_y), DOCK_FLOATING)
    };

    let dist_from_left = cur_x - screen.left;
    let dist_from_right = screen.right - (cur_x + cur_w);
    let center_x = screen.left + (screen_w - cur_w) / 2.0;
    let dist_from_center = (cur_x - center_x).abs();

    let snapped_x = if dist_from_left <= SNAP_THRESHOLD_SIDES {
        (screen.left + SCREEN_MARGIN_X).min(max_x)
    } else if dist_from_right <= SNAP_THRESHOLD_SIDES {
        (screen.right - cur_w - SCREEN_MARGIN_X).max(screen.left)
    } else if dist_from_center <= SNAP_THRESHOLD_CENTER {
        center_x.clamp(screen.left, max_x)
    } else {
        cur_x.clamp(screen.left, max_x)
    };

    (snapped_x, snapped_y, dock_mode)
}

pub fn compute_resized_bounds(
    current: RectBounds,
    new_w: f64,
    new_h: f64,
    dock_mode: u8,
    screen: ScreenBounds,
) -> (f64, f64) {
    let screen_w = (screen.right - screen.left).max(1.0);
    let max_x = (screen.right - new_w).max(screen.left);
    let max_y = (screen.bottom - new_h).max(screen.top);

    let new_y = match dock_mode {
        DOCK_TOP => screen.top,
        DOCK_BOTTOM => max_y,
        _ => (current.y + (current.h - new_h) / 2.0).clamp(screen.top, max_y),
    };

    let is_pinned_left = (current.x - (screen.left + SCREEN_MARGIN_X)).abs() <= 25.0;
    let is_pinned_right = (screen.right - (current.x + current.w) - SCREEN_MARGIN_X).abs() <= 25.0;
    let old_center_x = screen.left + (screen_w - current.w) / 2.0;
    let is_centered = (current.x - old_center_x).abs() <= 30.0;

    let new_x = if is_pinned_left {
        (screen.left + SCREEN_MARGIN_X).min(max_x)
    } else if is_pinned_right {
        (screen.right - new_w - SCREEN_MARGIN_X).max(screen.left)
    } else if is_centered {
        (screen.left + (screen_w - new_w) / 2.0).clamp(screen.left, max_x)
    } else {
        (current.x + (current.w - new_w) / 2.0).clamp(screen.left, max_x)
    };

    (new_x, new_y)
}

fn get_monitor_screen_bounds(window: &Window) -> Option<ScreenBounds> {
    let monitor = window.current_monitor().ok().flatten()?;
    let scale_factor = monitor.scale_factor();

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{HWND, RECT};
        use windows::Win32::Graphics::Gdi::{
            GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
        };

        if let Ok(hwnd_ptr) = window.hwnd() {
            unsafe {
                let hwnd = HWND(hwnd_ptr.0);
                let hmonitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
                let mut info = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    rcMonitor: RECT::default(),
                    rcWork: RECT::default(),
                    dwFlags: 0,
                };
                if GetMonitorInfoW(hmonitor, &mut info).as_bool() {
                    return Some(ScreenBounds {
                        left: info.rcWork.left as f64 / scale_factor,
                        top: info.rcWork.top as f64 / scale_factor,
                        right: info.rcWork.right as f64 / scale_factor,
                        bottom: info.rcWork.bottom as f64 / scale_factor,
                    });
                }
            }
        }
    }

    let mon_pos = monitor.position();
    let mon_size = monitor.size();
    let left = mon_pos.x as f64 / scale_factor;
    let top = mon_pos.y as f64 / scale_factor;
    let width = mon_size.width as f64 / scale_factor;
    let height = mon_size.height as f64 / scale_factor;

    Some(ScreenBounds {
        left,
        top,
        right: left + width,
        bottom: top + height,
    })
}

fn apply_window_bounds(window: &Window, x: f64, y: f64, width: f64, height: f64, scale_factor: f64) {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, SWP_NOACTIVATE, SWP_NOZORDER,
        };

        if let Ok(hwnd_ptr) = window.hwnd() {
            let px = (x * scale_factor).round() as i32;
            let py = (y * scale_factor).round() as i32;
            let pw = (width * scale_factor).round() as i32;
            let ph = (height * scale_factor).round() as i32;
            unsafe {
                if SetWindowPos(
                    HWND(hwnd_ptr.0),
                    HWND::default(),
                    px,
                    py,
                    pw,
                    ph,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                )
                .is_ok()
                {
                    return;
                }
            }
        }
    }

    let _ = scale_factor;
    let _ = window.set_size(tauri::LogicalSize::new(width, height));
    let _ = window.set_position(tauri::LogicalPosition::new(x, y));
}

pub static CURRENT_DOCK_MODE: AtomicU8 = AtomicU8::new(DOCK_TOP);
pub static IS_POPUP_MENU_OPEN: AtomicBool = AtomicBool::new(false);
pub static POPUP_MENU_GENERATION: AtomicU64 = AtomicU64::new(0);
pub static IS_TRANSPARENT_MODE: AtomicBool = AtomicBool::new(false);
pub static IS_INTERACTIVE_OVERRIDE: AtomicBool = AtomicBool::new(false);
pub static LAST_CURSOR_IGNORED: AtomicBool = AtomicBool::new(false);
pub static IS_HIDDEN_BY_FULLSCREEN: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "windows")]
static PREV_WNDPROC: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);
#[cfg(target_os = "windows")]
static APP_HANDLE_CELL: std::sync::OnceLock<tauri::AppHandle> = std::sync::OnceLock::new();

pub fn is_alt_key_pressed() -> bool {
    #[cfg(target_os = "windows")]
    unsafe {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_MENU};
        (GetAsyncKeyState(VK_MENU.0 as i32) as u16 & 0x8000) != 0
    }
    #[cfg(not(target_os = "windows"))]
    false
}

#[cfg(target_os = "windows")]
fn window_class_name(hwnd: windows::Win32::Foundation::HWND) -> String {
    use windows::Win32::UI::WindowsAndMessaging::GetClassNameW;
    let mut buf = [0u16; 256];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len > 0 {
        String::from_utf16_lossy(&buf[..len as usize])
    } else {
        String::new()
    }
}

#[cfg(target_os = "windows")]
pub fn is_system_flyout_open() -> bool {
    use windows::core::PCWSTR;
    use windows::Win32::UI::WindowsAndMessaging::{
        FindWindowW, GetForegroundWindow, IsWindowVisible,
    };

    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() {
            let s = window_class_name(fg);
            if matches!(
                s.as_str(),
                "Windows.UI.Core.CoreWindow"
                    | "StartMenuExperienceHost"
                    | "XamlExplorerHostIslandWindow"
                    | "Shell_LightDismissOverlay"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
            ) {
                return true;
            }
        }

        let overlay_class: Vec<u16> = "Shell_LightDismissOverlay"
            .encode_utf16()
            .chain(Some(0))
            .collect();
        if let Ok(overlay) = FindWindowW(PCWSTR(overlay_class.as_ptr()), PCWSTR::null()) {
            if IsWindowVisible(overlay).as_bool() {
                return true;
            }
        }

        false
    }
}

#[cfg(not(target_os = "windows"))]
pub fn is_system_flyout_open() -> bool {
    false
}

#[cfg(target_os = "windows")]
pub fn is_foreground_fullscreen(window: &Window) -> bool {
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowRect};

    if let Ok(hwnd_ptr) = window.hwnd() {
        unsafe {
            let island_hwnd = HWND(hwnd_ptr.0);
            let fg = GetForegroundWindow();
            if fg.0.is_null() || fg == island_hwnd {
                return false;
            }

            let cls = window_class_name(fg);
            if matches!(
                cls.as_str(),
                "Progman"
                    | "WorkerW"
                    | "Shell_TrayWnd"
                    | "Shell_SecondaryTrayWnd"
                    | "Windows.UI.Core.CoreWindow"
                    | "StartMenuExperienceHost"
                    | "XamlExplorerHostIslandWindow"
                    | "Shell_LightDismissOverlay"
            ) {
                return false;
            }

            let fg_mon = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            let island_mon = MonitorFromWindow(island_hwnd, MONITOR_DEFAULTTONEAREST);
            if fg_mon != island_mon {
                return false;
            }

            let mut rect = RECT::default();
            if GetWindowRect(fg, &mut rect).is_err() {
                return false;
            }

            let mut info = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                rcMonitor: RECT::default(),
                rcWork: RECT::default(),
                dwFlags: 0,
            };
            if GetMonitorInfoW(fg_mon, &mut info).as_bool()
                && rect.left <= info.rcMonitor.left
                && rect.top <= info.rcMonitor.top
                && rect.right >= info.rcMonitor.right
                && rect.bottom >= info.rcMonitor.bottom
            {
                return true;
            }
        }
    }
    false
}

#[cfg(not(target_os = "windows"))]
pub fn is_foreground_fullscreen(_window: &Window) -> bool {
    false
}

#[cfg(target_os = "windows")]
fn is_island_covered_by_taskbar(island_hwnd: windows::Win32::Foundation::HWND) -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        GetWindow, GetWindowLongW, IsWindowVisible, GWL_EXSTYLE, GW_HWNDPREV, WS_EX_TOPMOST,
    };

    unsafe {
        let ex_style = GetWindowLongW(island_hwnd, GWL_EXSTYLE);
        if (ex_style & (WS_EX_TOPMOST.0 as i32)) == 0 {
            return true;
        }

        let mut cur = island_hwnd;
        for _ in 0..128 {
            match GetWindow(cur, GW_HWNDPREV) {
                Ok(prev) if !prev.0.is_null() => {
                    if IsWindowVisible(prev).as_bool() {
                        let cls = window_class_name(prev);
                        if cls == "Shell_TrayWnd" || cls == "Shell_SecondaryTrayWnd" {
                            return true;
                        }
                    }
                    cur = prev;
                }
                _ => break,
            }
        }
    }
    false
}

pub fn ensure_always_on_top(window: &Window) {
    if IS_POPUP_MENU_OPEN.load(Ordering::Relaxed)
        || IS_HIDDEN_BY_FULLSCREEN.load(Ordering::Relaxed)
        || is_system_flyout_open()
    {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowLongW, SetWindowLongW, SetWindowPos, GWL_EXSTYLE, HWND_TOPMOST, SWP_NOACTIVATE,
            SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, WS_EX_TOPMOST,
        };

        if let Ok(hwnd_ptr) = window.hwnd() {
            unsafe {
                let hwnd = HWND(hwnd_ptr.0);
                let ex_style = GetWindowLongW(hwnd, GWL_EXSTYLE);
                if (ex_style & (WS_EX_TOPMOST.0 as i32)) == 0 {
                    let _ = SetWindowLongW(hwnd, GWL_EXSTYLE, ex_style | (WS_EX_TOPMOST.0 as i32));
                }
                let _ = SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOOWNERZORDER | SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
                return;
            }
        }
    }

    let _ = window.set_always_on_top(true);
}

pub fn sync_fullscreen_and_zorder(window: &Window) {
    if is_foreground_fullscreen(window) {
        if !IS_HIDDEN_BY_FULLSCREEN.swap(true, Ordering::SeqCst) {
            let _ = window.hide();
        }
        return;
    }

    if IS_HIDDEN_BY_FULLSCREEN.swap(false, Ordering::SeqCst) {
        let _ = window.show();
        ensure_always_on_top(window);
        return;
    }

    if IS_POPUP_MENU_OPEN.load(Ordering::Relaxed) || is_system_flyout_open() {
        return;
    }

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        if let Ok(hwnd_ptr) = window.hwnd() {
            let hwnd = HWND(hwnd_ptr.0);
            if is_island_covered_by_taskbar(hwnd) {
                ensure_always_on_top(window);
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window.set_always_on_top(true);
    }
}

#[tauri::command]
fn force_topmost(window: Window) {
    ensure_always_on_top(&window);
}

#[derive(serde::Deserialize, serde::Serialize, Clone, Copy, Debug)]
pub struct VisibleStatsConfig {
    pub cpu: bool,
    pub ram: bool,
    pub gpu: bool,
    pub battery: bool,
    pub net: bool,
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn menu_alt_filter_hook(
    code: i32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    // MSGF_MENU = 2 indicates message is being processed inside modal menu loop
    if code == 2 && lparam.0 != 0 {
        let msg = &*(lparam.0 as *const windows::Win32::UI::WindowsAndMessaging::MSG);
        // Intercept Alt key press, release, and repeat messages during menu tracking
        if (msg.message == 0x0100
            || msg.message == 0x0101
            || msg.message == 0x0104
            || msg.message == 0x0105)
            && msg.wParam.0 == 0x12
        {
            return windows::Win32::Foundation::LRESULT(1);
        }
    }
    windows::Win32::UI::WindowsAndMessaging::CallNextHookEx(
        windows::Win32::UI::WindowsAndMessaging::HHOOK(core::ptr::null_mut()),
        code,
        wparam,
        lparam,
    )
}

#[cfg(target_os = "windows")]
unsafe extern "system" fn island_wnd_proc(
    hwnd: windows::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows::Win32::Foundation::WPARAM,
    lparam: windows::Win32::Foundation::LPARAM,
) -> windows::Win32::Foundation::LRESULT {
    use windows::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, DefWindowProcW, WM_DISPLAYCHANGE, WM_DPICHANGED, WNDPROC,
    };

    let prev_ptr = PREV_WNDPROC.load(Ordering::Relaxed);
    let prev_proc: WNDPROC = if prev_ptr != 0 {
        std::mem::transmute::<isize, WNDPROC>(prev_ptr)
    } else {
        None
    };

    let result = if let Some(p) = prev_proc {
        CallWindowProcW(Some(p), hwnd, msg, wparam, lparam)
    } else {
        DefWindowProcW(hwnd, msg, wparam, lparam)
    };

    if msg == WM_DISPLAYCHANGE || msg == WM_DPICHANGED {
        if let Some(app) = APP_HANDLE_CELL.get() {
            let app_clone = app.clone();
            let _ = app.run_on_main_thread(move || {
                if let Some(win) = app_clone.get_webview_window("main") {
                    reanchor_window_for_display(&win.as_ref().window());
                }
            });
        }
    }

    result
}

#[cfg(target_os = "windows")]
fn reanchor_window_for_display(window: &Window) {
    let scale_factor = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);
    let screen = match get_monitor_screen_bounds(window) {
        Some(s) => s,
        None => return,
    };
    let pos = window.outer_position().unwrap_or_default();
    let size = window.outer_size().unwrap_or_default();
    let cur_x = pos.x as f64 / scale_factor;
    let cur_y = pos.y as f64 / scale_factor;
    let w = size.width as f64 / scale_factor;
    let h = size.height as f64 / scale_factor;
    let dock_mode = CURRENT_DOCK_MODE.load(Ordering::Relaxed);

    let (new_x, new_y) = compute_resized_bounds(
        RectBounds {
            x: cur_x,
            y: cur_y,
            w,
            h,
        },
        w,
        h,
        dock_mode,
        screen,
    );
    apply_window_bounds(window, new_x, new_y, w, h, scale_factor);
    let _ = window.emit("edge-snap-status", dock_mode_str(dock_mode));
}

#[tauri::command]
fn show_context_menu(
    window: Window,
    config: Option<VisibleStatsConfig>,
    transparent_mode: Option<bool>,
    ambient_lyrics: Option<bool>,
) -> Result<(), String> {
    let gen = POPUP_MENU_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    IS_POPUP_MENU_OPEN.store(true, Ordering::SeqCst);

    let cfg = config.unwrap_or(VisibleStatsConfig {
        cpu: true,
        ram: true,
        gpu: true,
        battery: true,
        net: true,
    });
    let is_transparent = transparent_mode.unwrap_or_else(|| IS_TRANSPARENT_MODE.load(Ordering::Relaxed));
    let is_ambient = ambient_lyrics.unwrap_or(false);

    let clear_guard_on_err = |msg: String| {
        if POPUP_MENU_GENERATION.load(Ordering::SeqCst) == gen {
            IS_POPUP_MENU_OPEN.store(false, Ordering::SeqCst);
        }
        msg
    };

    let check_ghost = CheckMenuItemBuilder::new("Ghost / Transparent Mode (Alt to Interact)")
        .id("toggle_ghost")
        .checked(is_transparent)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let check_ambient = CheckMenuItemBuilder::new("Ambient Lyrics (Ghost Mode)")
        .id("toggle_ambient")
        .checked(is_ambient)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let check_cpu = CheckMenuItemBuilder::new("CPU Usage")
        .id("toggle_cpu")
        .checked(cfg.cpu)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let check_ram = CheckMenuItemBuilder::new("RAM Usage")
        .id("toggle_ram")
        .checked(cfg.ram)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let check_gpu = CheckMenuItemBuilder::new("GPU Usage")
        .id("toggle_gpu")
        .checked(cfg.gpu)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let check_battery = CheckMenuItemBuilder::new("Battery")
        .id("toggle_battery")
        .checked(cfg.battery)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let check_net = CheckMenuItemBuilder::new("Bandwidth (Net)")
        .id("toggle_net")
        .checked(cfg.net)
        .build(&window)
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let stats_submenu = SubmenuBuilder::new(&window, "Visible Metrics")
        .item(&check_cpu)
        .item(&check_ram)
        .item(&check_gpu)
        .item(&check_battery)
        .item(&check_net)
        .build()
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    let menu = MenuBuilder::new(&window)
        .text("dashboard", "Toggle Dashboard")
        .text("stats", "Toggle Hardware Stats")
        .item(&check_ghost)
        .item(&check_ambient)
        .item(&stats_submenu)
        .text("reset", "Reset Position")
        .separator()
        .text("exit", "Quit AetherIsland")
        .build()
        .map_err(|e| clear_guard_on_err(e.to_string()))?;

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::{HINSTANCE, HWND};
        use windows::Win32::UI::WindowsAndMessaging::{
            GetWindowThreadProcessId, SetWindowsHookExW, UnhookWindowsHookEx, WH_MSGFILTER,
        };

        let hook_handle = if let Ok(hwnd_ptr) = window.hwnd() {
            unsafe {
                let hwnd = HWND(hwnd_ptr.0);
                let thread_id = GetWindowThreadProcessId(hwnd, None);

                let _ = window.set_ignore_cursor_events(false);
                LAST_CURSOR_IGNORED.store(false, Ordering::SeqCst);

                SetWindowsHookExW(
                    WH_MSGFILTER,
                    Some(menu_alt_filter_hook),
                    HINSTANCE(core::ptr::null_mut()),
                    thread_id,
                )
                .ok()
            }
        } else {
            None
        };

        let res = window.popup_menu(&menu);

        if let Some(hook) = hook_handle {
            unsafe {
                let _ = UnhookWindowsHookEx(hook);
            }
        }

        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            if POPUP_MENU_GENERATION.load(Ordering::SeqCst) == gen {
                IS_POPUP_MENU_OPEN.store(false, Ordering::SeqCst);
            }
        });
        res.map_err(|e| e.to_string())
    }

    #[cfg(not(target_os = "windows"))]
    {
        let res = window.popup_menu(&menu);
        std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(400));
            if POPUP_MENU_GENERATION.load(Ordering::SeqCst) == gen {
                IS_POPUP_MENU_OPEN.store(false, Ordering::SeqCst);
            }
        });
        res.map_err(|e| e.to_string())
    }
}

#[tauri::command]
fn set_transparent_mode(window: Window, enabled: bool) {
    IS_TRANSPARENT_MODE.store(enabled, Ordering::SeqCst);
    if !enabled {
        let _ = window.set_ignore_cursor_events(false);
        LAST_CURSOR_IGNORED.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
fn set_interactive_override(window: Window, active: bool) {
    IS_INTERACTIVE_OVERRIDE.store(active, Ordering::SeqCst);
    if active {
        let _ = window.set_ignore_cursor_events(false);
        LAST_CURSOR_IGNORED.store(false, Ordering::SeqCst);
    }
}

#[tauri::command]
fn exit_app(app_handle: tauri::AppHandle) {
    app_handle.exit(0);
}

#[tauri::command]
fn reset_island_position(window: Window) -> Result<(), String> {
    let scale_factor = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);

    let screen = get_monitor_screen_bounds(&window).unwrap_or(ScreenBounds {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1080.0,
    });
    let screen_w = screen.right - screen.left;
    let current_size = window.outer_size().unwrap_or_default();
    let cur_w = current_size.width as f64 / scale_factor;
    let cur_h = current_size.height as f64 / scale_factor;

    let target_x = screen.left + (screen_w - cur_w) / 2.0;
    let target_y = screen.top;

    CURRENT_DOCK_MODE.store(DOCK_TOP, Ordering::SeqCst);
    apply_window_bounds(&window, target_x, target_y, cur_w, cur_h, scale_factor);
    let _ = window.emit("edge-snap-status", "top");
    ensure_always_on_top(&window);
    Ok(())
}

fn snap_window_to_edges(window: &Window) -> String {
    let scale_factor = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);

    let current_pos = match window.outer_position() {
        Ok(p) => p,
        Err(_) => return dock_mode_str(CURRENT_DOCK_MODE.load(Ordering::Relaxed)).to_string(),
    };
    let current_size = match window.outer_size() {
        Ok(s) => s,
        Err(_) => return dock_mode_str(CURRENT_DOCK_MODE.load(Ordering::Relaxed)).to_string(),
    };

    let screen = match get_monitor_screen_bounds(window) {
        Some(s) => s,
        None => return dock_mode_str(CURRENT_DOCK_MODE.load(Ordering::Relaxed)).to_string(),
    };

    let cur_x = current_pos.x as f64 / scale_factor;
    let cur_y = current_pos.y as f64 / scale_factor;
    let cur_w = current_size.width as f64 / scale_factor;
    let cur_h = current_size.height as f64 / scale_factor;

    let (snapped_x, snapped_y, dock_mode) =
        compute_snap_target(cur_x, cur_y, cur_w, cur_h, screen);
    let status = dock_mode_str(dock_mode);

    CURRENT_DOCK_MODE.store(dock_mode, Ordering::SeqCst);
    apply_window_bounds(window, snapped_x, snapped_y, cur_w, cur_h, scale_factor);
    ensure_always_on_top(window);
    let _ = window.emit("edge-snap-status", status);

    status.to_string()
}

#[tauri::command]
async fn start_window_drag(window: Window) -> Result<String, String> {
    window.start_dragging().map_err(|e| e.to_string())?;

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON};
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let mut loop_count = 0;
        while (unsafe { GetAsyncKeyState(VK_LBUTTON.0 as i32) } as u16 & 0x8000) != 0
            && loop_count < 1800
        {
            tokio::time::sleep(std::time::Duration::from_millis(16)).await;
            loop_count += 1;
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
    }

    tokio::time::sleep(std::time::Duration::from_millis(35)).await;
    let status = snap_window_to_edges(&window);
    Ok(status)
}

#[tauri::command]
fn snap_island(window: Window) -> Result<String, String> {
    Ok(snap_window_to_edges(&window))
}

#[tauri::command]
fn get_dock_status() -> Result<String, String> {
    Ok(dock_mode_str(CURRENT_DOCK_MODE.load(Ordering::Relaxed)).to_string())
}

#[tauri::command]
fn get_is_notch() -> Result<bool, String> {
    Ok(CURRENT_DOCK_MODE.load(Ordering::Relaxed) == DOCK_TOP)
}

#[tauri::command]
fn set_island_window_size(
    window: Window,
    width: f64,
    height: f64,
    _y_offset: Option<f64>,
) -> Result<(), String> {
    let scale_factor = window
        .current_monitor()
        .ok()
        .flatten()
        .map(|m| m.scale_factor())
        .unwrap_or(1.0);

    let current_pos = window.outer_position().unwrap_or_default();
    let current_size = window.outer_size().unwrap_or_default();

    let cur_x = current_pos.x as f64 / scale_factor;
    let cur_y = current_pos.y as f64 / scale_factor;
    let old_w = current_size.width as f64 / scale_factor;
    let old_h = current_size.height as f64 / scale_factor;

    let screen = get_monitor_screen_bounds(&window).unwrap_or(ScreenBounds {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1080.0,
    });

    let dock_mode = CURRENT_DOCK_MODE.load(Ordering::Relaxed);
    let (new_x, new_y) = compute_resized_bounds(
        RectBounds {
            x: cur_x,
            y: cur_y,
            w: old_w,
            h: old_h,
        },
        width,
        height,
        dock_mode,
        screen,
    );

    apply_window_bounds(&window, new_x, new_y, width, height, scale_factor);
    ensure_always_on_top(&window);

    Ok(())
}

#[cfg(target_os = "windows")]
fn send_virtual_key(vk: windows::Win32::UI::Input::KeyboardAndMouse::VIRTUAL_KEY) {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, KEYBDINPUT, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP,
    };

    let inputs = [
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYBD_EVENT_FLAGS(0),
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
        INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: vk,
                    wScan: 0,
                    dwFlags: KEYEVENTF_KEYUP,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        },
    ];

    unsafe {
        let _ = SendInput(&inputs, std::mem::size_of::<INPUT>() as i32);
    }
}

#[tauri::command]
fn change_volume(steps: i32) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::{VK_VOLUME_DOWN, VK_VOLUME_UP};
        let vk = if steps > 0 {
            VK_VOLUME_UP
        } else {
            VK_VOLUME_DOWN
        };
        let count = steps.abs().min(10);
        for _ in 0..count {
            send_virtual_key(vk);
        }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = steps;
    }
    Ok(())
}

#[tauri::command]
fn toggle_mute() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::UI::Input::KeyboardAndMouse::VK_VOLUME_MUTE;
        send_virtual_key(VK_VOLUME_MUTE);
    }
    Ok(())
}

#[tauri::command]
fn launch_task_manager() -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("taskmgr.exe")
            .spawn()
            .map_err(|e| e.to_string())?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = std::process::Command::new("gnome-system-monitor")
            .spawn()
            .or_else(|_| std::process::Command::new("plasma-systemmonitor").spawn())
            .or_else(|_| std::process::Command::new("xfce4-taskmanager").spawn())
            .or_else(|_| {
                std::process::Command::new("x-terminal-emulator")
                    .args(["-e", "htop"])
                    .spawn()
            });
    }
    Ok(())
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let monitor = Arc::new(MonitorState::new());
    let media = Arc::new(MediaManager::new());
    let lyrics = Arc::new(LyricsState::new());

    let state = AppState {
        monitor: monitor.clone(),
        media: media.clone(),
        lyrics: lyrics.clone(),
    };

    tauri::Builder::default()
        .manage(state)
        .plugin(tauri_plugin_opener::init())
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::Focused(_) = event {
                ensure_always_on_top(window);
            }
        })
        .on_menu_event(|app, event| match event.id().as_ref() {
            "dashboard" => {
                let _ = app.emit("menu-toggle-dashboard", ());
            }
            "stats" => {
                let _ = app.emit("menu-toggle-stats", ());
            }
            "toggle_cpu" => {
                let _ = app.emit("menu-toggle-stat", "cpu");
            }
            "toggle_ram" => {
                let _ = app.emit("menu-toggle-stat", "ram");
            }
            "toggle_gpu" => {
                let _ = app.emit("menu-toggle-stat", "gpu");
            }
            "toggle_battery" => {
                let _ = app.emit("menu-toggle-stat", "battery");
            }
            "toggle_net" => {
                let _ = app.emit("menu-toggle-stat", "net");
            }
            "toggle_ghost" => {
                let _ = app.emit("menu-toggle-ghost", ());
            }
            "toggle_ambient" => {
                let _ = app.emit("menu-toggle-ambient", ());
            }
            "reset" => {
                if let Some(win) = app.get_webview_window("main") {
                    let _ = reset_island_position(win.as_ref().window().clone());
                }
            }
            "exit" => {
                app.exit(0);
            }
            _ => {}
        })
        .setup(move |app| {
            let handle = app.handle().clone();

            // Position initial window at top-center of primary work area
            if let Some(window) = app.get_webview_window("main") {
                let win_ref = window.as_ref().window().clone();
                let initial_w = 114.0;
                let initial_h = 38.0;
                let scale_factor = win_ref
                    .current_monitor()
                    .ok()
                    .flatten()
                    .map(|m| m.scale_factor())
                    .unwrap_or(1.0);
                let screen = get_monitor_screen_bounds(&win_ref).unwrap_or(ScreenBounds {
                    left: 0.0,
                    top: 0.0,
                    right: 1920.0,
                    bottom: 1080.0,
                });
                let new_x = screen.left + ((screen.right - screen.left) - initial_w) / 2.0;
                let new_y = screen.top;

                CURRENT_DOCK_MODE.store(DOCK_TOP, Ordering::SeqCst);
                apply_window_bounds(&win_ref, new_x, new_y, initial_w, initial_h, scale_factor);
                let _ = win_ref.set_always_on_top(true);
                ensure_always_on_top(&win_ref);

                #[cfg(target_os = "windows")]
                {
                    use windows::Win32::Foundation::HWND;
                    use windows::Win32::UI::WindowsAndMessaging::{
                        SetWindowLongPtrW, GWLP_WNDPROC,
                    };

                    let _ = APP_HANDLE_CELL.set(handle.clone());
                    if let Ok(hwnd_ptr) = win_ref.hwnd() {
                        unsafe {
                            let prev = SetWindowLongPtrW(
                                HWND(hwnd_ptr.0),
                                GWLP_WNDPROC,
                                island_wnd_proc as isize,
                            );
                            PREV_WNDPROC.store(prev, Ordering::SeqCst);
                        }
                    }
                }
            }

            monitor::start_monitor_thread(handle.clone(), monitor);
            media::start_media_service(handle, media);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_system_metrics,
            get_media_info,
            media_play_pause,
            media_skip_next,
            media_skip_previous,
            media_seek,
            get_lyrics,
            search_lyrics_candidates,
            get_lyrics_by_id,
            set_island_window_size,
            start_window_drag,
            snap_island,
            get_is_notch,
            get_dock_status,
            force_topmost,
            show_context_menu,
            set_transparent_mode,
            set_interactive_override,
            exit_app,
            reset_island_position,
            change_volume,
            toggle_mute,
            launch_task_manager,
        ])
        .run(tauri::generate_context!())
        .expect("error while running AetherIsland application");
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: ScreenBounds = ScreenBounds {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1040.0, // e.g., 1080p with 40px Windows taskbar
    };

    #[test]
    fn test_compute_snap_target_top_center() {
        let (x, y, mode) = compute_snap_target(910.0, 12.0, 114.0, 38.0, SCREEN);
        assert_eq!(mode, DOCK_TOP);
        assert_eq!(y, 0.0);
        // Center: (1920 - 114) / 2 = 903.0 (within 30px of 910.0)
        assert_eq!(x, 903.0);
    }

    #[test]
    fn test_compute_snap_target_bottom_left_margin() {
        let (x, y, mode) = compute_snap_target(8.0, 995.0, 114.0, 38.0, SCREEN);
        assert_eq!(mode, DOCK_BOTTOM);
        assert_eq!(y, 1002.0); // 1040 - 38
        assert_eq!(x, 16.0);
    }

    #[test]
    fn test_floating_expand_collapse_never_switches_to_docked() {
        // Floating pill at y = 30 (just outside 20px snap threshold)
        let (exp_x, exp_y) = compute_resized_bounds(
            RectBounds {
                x: 903.0,
                y: 30.0,
                w: 114.0,
                h: 38.0,
            },
            430.0,
            276.0,
            DOCK_FLOATING,
            SCREEN,
        );
        // Symmetric growth pushes above 0, clamped to 0.0
        assert_eq!(exp_y, 0.0);
        assert_eq!(exp_x, 745.0);

        // Collapsing back with DOCK_FLOATING stays floating (expands/shrinks symmetrically from 0)
        let (col_x, col_y) = compute_resized_bounds(
            RectBounds {
                x: exp_x,
                y: exp_y,
                w: 430.0,
                h: 276.0,
            },
            114.0,
            38.0,
            DOCK_FLOATING,
            SCREEN,
        );
        assert_eq!(col_x, 903.0);
        assert_eq!(col_y, 119.0);
    }

    #[test]
    fn test_bottom_docked_expands_upward() {
        let (x, y) = compute_resized_bounds(
            RectBounds {
                x: 16.0,
                y: 1002.0,
                w: 114.0,
                h: 38.0,
            },
            460.0,
            276.0,
            DOCK_BOTTOM,
            SCREEN,
        );
        assert_eq!(x, 16.0);
        assert_eq!(y, 1040.0 - 276.0);
    }
}
