use serde::{Deserialize, Serialize};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use sysinfo::{CpuRefreshKind, MemoryRefreshKind, Networks, RefreshKind, System};
use tauri::{AppHandle, Emitter, Manager};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SystemMetrics {
    pub cpu_usage: f32,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub ram_percentage: f32,
    pub gpu_usage: Option<f32>,
    pub battery_percentage: Option<u8>,
    pub is_charging: bool,
    pub net_download_kbps: f32,
    pub net_upload_kbps: f32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DesktopActivity {
    pub cursor_x: f64,
    pub cursor_y: f64,
    pub idle_ms: u64,
    pub win_x: f64,
    pub win_y: f64,
    pub win_w: f64,
    pub win_h: f64,
}

#[cfg(target_os = "windows")]
#[repr(C)]
struct SYSTEM_POWER_STATUS {
    ac_line_status: u8,
    battery_flag: u8,
    battery_life_percent: u8,
    system_status_flag: u8,
    battery_life_time: u32,
    battery_full_life_time: u32,
}

#[cfg(target_os = "windows")]
extern "system" {
    fn GetSystemPowerStatus(lpSystemPowerStatus: *mut SYSTEM_POWER_STATUS) -> i32;
}

#[cfg(target_os = "windows")]
struct GpuMonitor {
    query: isize,
    counter: isize,
}

#[cfg(target_os = "windows")]
impl GpuMonitor {
    fn new() -> Option<Self> {
        use windows::core::PCWSTR;
        use windows::Win32::System::Performance::{
            PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhOpenQueryW,
        };

        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 || query == 0 {
                return None;
            }

            let path: Vec<u16> = "\\GPU Engine(*)\\Utilization Percentage"
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let mut counter: isize = 0;
            if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0
                || counter == 0
            {
                let _ = PdhCloseQuery(query);
                return None;
            }

            // Prime the first baseline sample required by rate counters
            let _ = PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn sample(&mut self) -> Option<f32> {
        use std::collections::HashMap;
        use windows::Win32::System::Performance::{
            PdhCollectQueryData, PdhGetFormattedCounterArrayW, PDH_FMT_COUNTERVALUE_ITEM_W,
            PDH_FMT_DOUBLE, PDH_MORE_DATA,
        };

        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }

            let mut buf_size: u32 = 0;
            let mut item_count: u32 = 0;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );

            if status != PDH_MORE_DATA || buf_size == 0 {
                return None;
            }

            let struct_size = std::mem::size_of::<PDH_FMT_COUNTERVALUE_ITEM_W>();
            let cap = (buf_size as usize).div_ceil(struct_size);
            let mut items: Vec<PDH_FMT_COUNTERVALUE_ITEM_W> =
                vec![PDH_FMT_COUNTERVALUE_ITEM_W::default(); cap];

            if PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(items.as_mut_ptr()),
            ) != 0
            {
                return None;
            }

            let count = (item_count as usize).min(items.len());
            if count == 0 {
                return None;
            }

            let mut engine_totals: HashMap<String, f64> = HashMap::new();
            let mut fallback_sum: f64 = 0.0;

            for item in &items[..count] {
                if item.FmtValue.CStatus != 0 {
                    continue;
                }
                let val = item.FmtValue.Anonymous.doubleValue;
                if !val.is_finite() || val < 0.0 {
                    continue;
                }

                let name = if !item.szName.is_null() {
                    item.szName.to_string().unwrap_or_default()
                } else {
                    String::new()
                };

                if let Some(idx) = name.find("engtype_") {
                    let eng = name[idx..].to_string();
                    *engine_totals.entry(eng).or_insert(0.0) += val;
                } else {
                    fallback_sum += val;
                }
            }

            let max_engine = engine_totals
                .values()
                .copied()
                .fold(fallback_sum, f64::max);

            let clamped = (max_engine.clamp(0.0, 100.0) * 10.0).round() / 10.0;
            Some(clamped as f32)
        }
    }
}

#[cfg(target_os = "windows")]
impl Drop for GpuMonitor {
    fn drop(&mut self) {
        use windows::Win32::System::Performance::PdhCloseQuery;
        unsafe {
            if self.query != 0 {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

pub struct MonitorState {
    sys: Mutex<System>,
    networks: Mutex<Networks>,
    last_net_check: Mutex<Instant>,
    last_rx_total: Mutex<u64>,
    last_tx_total: Mutex<u64>,
    #[cfg(target_os = "windows")]
    gpu: Mutex<Option<GpuMonitor>>,
}

impl Default for MonitorState {
    fn default() -> Self {
        Self::new()
    }
}

impl MonitorState {
    pub fn new() -> Self {
        let refresh_kind = RefreshKind::nothing()
            .with_cpu(CpuRefreshKind::nothing().with_cpu_usage())
            .with_memory(MemoryRefreshKind::nothing().with_ram());
        let sys = System::new_with_specifics(refresh_kind);
        let networks = Networks::new_with_refreshed_list();

        Self {
            sys: Mutex::new(sys),
            networks: Mutex::new(networks),
            last_net_check: Mutex::new(Instant::now()),
            last_rx_total: Mutex::new(0),
            last_tx_total: Mutex::new(0),
            #[cfg(target_os = "windows")]
            gpu: Mutex::new(GpuMonitor::new()),
        }
    }

    pub fn collect_metrics(&self) -> SystemMetrics {
        let mut sys = self.sys.lock().unwrap_or_else(|e| e.into_inner());
        sys.refresh_cpu_usage();
        sys.refresh_memory();

        let cpu_usage = sys.global_cpu_usage();
        let ram_used_bytes = sys.used_memory();
        let ram_total_bytes = sys.total_memory();
        let ram_percentage = if ram_total_bytes > 0 {
            (ram_used_bytes as f32 / ram_total_bytes as f32) * 100.0
        } else {
            0.0
        };

        // Network metrics
        let mut networks = self.networks.lock().unwrap_or_else(|e| e.into_inner());
        networks.refresh(true);

        let mut current_rx_total: u64 = 0;
        let mut current_tx_total: u64 = 0;
        for data in networks.values() {
            current_rx_total += data.total_received();
            current_tx_total += data.total_transmitted();
        }

        let mut last_check = self.last_net_check.lock().unwrap_or_else(|e| e.into_inner());
        let mut last_rx = self.last_rx_total.lock().unwrap_or_else(|e| e.into_inner());
        let mut last_tx = self.last_tx_total.lock().unwrap_or_else(|e| e.into_inner());

        let elapsed_secs = last_check.elapsed().as_secs_f32().max(0.1);
        *last_check = Instant::now();

        let download_bytes = if *last_rx > 0 && current_rx_total >= *last_rx {
            current_rx_total - *last_rx
        } else {
            0
        };
        let upload_bytes = if *last_tx > 0 && current_tx_total >= *last_tx {
            current_tx_total - *last_tx
        } else {
            0
        };

        *last_rx = current_rx_total;
        *last_tx = current_tx_total;

        let net_download_kbps = (download_bytes as f32 / elapsed_secs) / 1024.0;
        let net_upload_kbps = (upload_bytes as f32 / elapsed_secs) / 1024.0;

        // Battery detection via native Windows power API
        #[allow(unused_mut)]
        let mut battery_percentage: Option<u8> = None;
        #[allow(unused_mut)]
        let mut is_charging = false;

        #[cfg(target_os = "windows")]
        {
            let mut status = SYSTEM_POWER_STATUS {
                ac_line_status: 255,
                battery_flag: 255,
                battery_life_percent: 255,
                system_status_flag: 0,
                battery_life_time: 0,
                battery_full_life_time: 0,
            };
            unsafe {
                if GetSystemPowerStatus(&mut status) != 0 {
                    is_charging = status.ac_line_status == 1;
                    if status.battery_life_percent <= 100 {
                        battery_percentage = Some(status.battery_life_percent);
                    }
                }
            }
        }

        #[cfg(target_os = "windows")]
        let gpu_usage = {
            let mut gpu_guard = self.gpu.lock().unwrap_or_else(|e| e.into_inner());
            gpu_guard.as_mut().and_then(|g| g.sample())
        };
        #[cfg(not(target_os = "windows"))]
        let gpu_usage: Option<f32> = None;

        SystemMetrics {
            cpu_usage,
            ram_used_bytes,
            ram_total_bytes,
            ram_percentage,
            gpu_usage,
            battery_percentage,
            is_charging,
            net_download_kbps,
            net_upload_kbps,
        }
    }
}

#[cfg(target_os = "windows")]
fn read_windows_activity(window: &tauri::Window) -> Option<DesktopActivity> {
    use windows::Win32::Foundation::POINT;
    use windows::Win32::System::SystemInformation::GetTickCount;
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO};
    use windows::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let mut pt = POINT::default();
    let mut lii = LASTINPUTINFO {
        cbSize: std::mem::size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };

    unsafe {
        if GetCursorPos(&mut pt).is_err() {
            return None;
        }
        let idle_ms = if GetLastInputInfo(&mut lii).as_bool() {
            GetTickCount().wrapping_sub(lii.dwTime) as u64
        } else {
            0
        };

        let scale_factor = window
            .current_monitor()
            .ok()
            .flatten()
            .map(|m| m.scale_factor())
            .unwrap_or(1.0);
        let pos = window.outer_position().unwrap_or_default();
        let size = window.outer_size().unwrap_or_default();

        Some(DesktopActivity {
            cursor_x: pt.x as f64 / scale_factor,
            cursor_y: pt.y as f64 / scale_factor,
            idle_ms,
            win_x: pos.x as f64 / scale_factor,
            win_y: pos.y as f64 / scale_factor,
            win_w: size.width as f64 / scale_factor,
            win_h: size.height as f64 / scale_factor,
        })
    }
}

pub fn start_monitor_thread(app_handle: AppHandle, state: Arc<MonitorState>) {
    // Dedicated Win32 guard loop (50ms) for fullscreen suppression, topmost Z-order,
    // Ghost pass-through, and global cursor/idle tracking
    let app_topmost = app_handle.clone();
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(50));
        #[allow(unused_mut, unused_variables)]
        let mut last_alt = false;
        let mut tick: u32 = 0;
        #[cfg(target_os = "windows")]
        let mut last_cursor: Option<(f64, f64)> = None;
        #[cfg(target_os = "windows")]
        let mut last_idle_sleeping = false;

        loop {
            interval.tick().await;
            tick = tick.wrapping_add(1);

            if let Some(win) = app_topmost.get_webview_window("main") {
                let window_ref = win.as_ref().window();

                // Fullscreen suppression & Z-order maintenance every 1000ms
                if tick.is_multiple_of(20) {
                    crate::sync_fullscreen_and_zorder(&window_ref);
                }

                // Global desktop cursor & idle tracking (Windows) every 100ms
                #[cfg(target_os = "windows")]
                if tick.is_multiple_of(2) {
                    if let Some(act) = read_windows_activity(&window_ref) {
                        let moved = match last_cursor {
                            Some((lx, ly)) => {
                                (act.cursor_x - lx).abs() >= 2.0
                                    || (act.cursor_y - ly).abs() >= 2.0
                            }
                            None => true,
                        };
                        let now_sleeping = act.idle_ms >= 180_000;
                        let sleep_changed = now_sleeping != last_idle_sleeping;

                        if moved || sleep_changed || tick.is_multiple_of(20) {
                            last_cursor = Some((act.cursor_x, act.cursor_y));
                            last_idle_sleeping = now_sleeping;
                            let _ = app_topmost.emit("desktop-activity", &act);
                        }
                    }
                }

                // Ghost / Pass-through cursor handling (Windows only; on Linux Alt key hook
                // is unavailable so keep interactive to prevent permanent click-lock)
                #[cfg(target_os = "windows")]
                {
                    let is_transparent =
                        crate::IS_TRANSPARENT_MODE.load(std::sync::atomic::Ordering::Relaxed);
                    let is_popup_open =
                        crate::IS_POPUP_MENU_OPEN.load(std::sync::atomic::Ordering::Relaxed);
                    let is_override =
                        crate::IS_INTERACTIVE_OVERRIDE.load(std::sync::atomic::Ordering::Relaxed);

                    if is_transparent && !is_popup_open && !is_override {
                        let alt_down = crate::is_alt_key_pressed();
                        let should_ignore = !alt_down;

                        let prev_ignored =
                            crate::LAST_CURSOR_IGNORED.load(std::sync::atomic::Ordering::Relaxed);
                        if should_ignore != prev_ignored {
                            let _ = window_ref.set_ignore_cursor_events(should_ignore);
                            crate::LAST_CURSOR_IGNORED
                                .store(should_ignore, std::sync::atomic::Ordering::Relaxed);
                        }

                        if alt_down != last_alt {
                            last_alt = alt_down;
                            let _ = app_topmost.emit("ghost-alt-state", alt_down);
                        }
                    } else {
                        let prev_ignored =
                            crate::LAST_CURSOR_IGNORED.load(std::sync::atomic::Ordering::Relaxed);
                        if prev_ignored {
                            let _ = window_ref.set_ignore_cursor_events(false);
                            crate::LAST_CURSOR_IGNORED
                                .store(false, std::sync::atomic::Ordering::Relaxed);
                        }
                        if last_alt && !is_popup_open {
                            last_alt = false;
                            let _ = app_topmost.emit("ghost-alt-state", false);
                        }
                    }
                }

                #[cfg(not(target_os = "windows"))]
                {
                    let prev_ignored =
                        crate::LAST_CURSOR_IGNORED.load(std::sync::atomic::Ordering::Relaxed);
                    if prev_ignored {
                        let _ = window_ref.set_ignore_cursor_events(false);
                        crate::LAST_CURSOR_IGNORED
                            .store(false, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }
        }
    });

    // System metrics collection loop (1500ms)
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(1500));
        loop {
            interval.tick().await;
            let metrics = state.collect_metrics();
            let _ = app_handle.emit("system-metrics", &metrics);
        }
    });
}
