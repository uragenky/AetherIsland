# AetherIsland - Windows Dynamic Island & Companion Specification

## 1. System Overview

**AetherIsland** is an ultra-lightweight, high-performance Dynamic Island utility primarily designed for Windows 10 and Windows 11 (with cross-platform Linux build support for UI, system telemetry, and lyrics). It rests seamlessly at the top-center, bottom-docked, or floating edge of the active display, serving as an interactive companion with expressive eye animations, real-time system resource monitoring, universal media controls, Ghost Mode click-through transparency, and auto-synchronized scrolling lyrics.

### Design Principles
- **Minimal Footprint**: Native-first architecture targeting `< 35 MB` RAM usage and `< 1%` CPU utilization during idle states.
- **Zero Click-Interference**: Dynamic OS window sizing matched to visual pill bounds, plus Ghost Mode (`Alt` hold to interact on Windows) for transparent click-through overlay usage.
- **Full Compatibility**: Universal media transport control using native Windows WinRT GSMTC APIs (supporting Spotify, YouTube in Chromium/Gecko browsers, Foobar2000, Apple Music, and VLC).
- **Distraction-Free Gaming**: Automatic detection of fullscreen applications on the active monitor to hide the overlay window cleanly.

---

## 2. Technology Stack & Rationale

| Layer | Technology | Rationale |
| :--- | :--- | :--- |
| **Desktop Application Framework** | **Tauri v2** | Combines the safety and low-level performance of Rust with modern WebView2 / WebKitGTK UI rendering. Eliminates Node/Chromium runtime overhead found in Electron. |
| **Backend Core** | **Rust** (`windows-rs`, `tokio`, `sysinfo`) | Direct interop with Windows Win32, PDH, and WinRT COM APIs without C# runtime dependencies. Guarantees deterministic memory management and zero garbage collection pauses. |
| **Frontend Framework** | **React 19 + TypeScript** | Strongly typed component tree for UI states (pill expansion, views, transitions). |
| **Styling & Motion** | **Tailwind CSS + Framer Motion** | Hardware-accelerated fluid spring dynamics for the signature liquid morphing island aesthetic without heavy GPU blur transitions. |
| **Lyrics Provider** | **LRCLIB API** | Free, public, zero-authentication REST API providing synchronized time-tagged lyrics (`.lrc`) and plain fallback lyrics. |

---

## 3. High-Level Architecture

```
+-----------------------------------------------------------------------------------+
|                                FRONTEND (Webview2)                                |
|                                                                                   |
|  +--------------------+  +----------------------+  +---------------------------+  |
|  | Eye Companion View |  | Island Shell (Pill)  |  | Synced & Ambient Lyrics   |  |
|  | (SVG Morphing)     |  | (Spring Animations)  |  | (100ms Micro-Clock)       |  |
|  +---------+----------+  +----------+-----------+  +-------------+-------------+  |
|            |                        |                            |                |
|            +------------------------+----------------------------+                |
|                                     |                                             |
|                                     v                                             |
|                     Tauri IPC Channel (Bi-directional)                            |
+-------------------------------------+---------------------------------------------+
                                      |
+-------------------------------------v---------------------------------------------+
|                                BACKEND (Rust)                                     |
|                                                                                   |
|  +-------------------+  +--------------------+  +------------------------------+  |
|  | WinRT GSMTC Worker|  | System Monitor     |  | Lyrics Fetcher & Cache       |  |
|  | (MTA + Channel)   |  | (sysinfo/PDH,1.5s) |  | (LRCLIB REST Client)         |  |
|  +---------+---------+  +---------+----------+  +--------------+---------------+  |
|            |                      |                            |                  |
|  +---------v----------------------v----------------------------v---------------+  |
|  |                            Win32 OS Interop                                 |  |
|  | (DPI/Display Subclass, Z-Order & Flyout Guard, Fullscreen Auto-Hide)        |  |
|  +-----------------------------------------------------------------------------+  |
+-----------------------------------------------------------------------------------+
```

---

## 4. Module Specifications

### 4.1. Windowing & Display Engine (`src-tauri/src/lib.rs`)
- **Window Attributes**:
  - `decorations: false`
  - `transparent: true`
  - `always_on_top: true`
  - `skip_taskbar: true`
- **Dynamic Hit-Testing & Sizing (`earBuffer`)**:
  - Visual capsule sizes: `84x38` in idle compact capsule, `120-354x38` in compact stats HUD, `370x38` in compact media mode, and `430x276` in expanded/lyrics mode.
  - When docked (`top` or `bottom`), the native OS window includes a `30px` horizontal `earBuffer` (`15px` per side) to enclose the outward concave SVG ear wings cleanly without clipping (e.g., `114x38` initial top-docked window, `400x38` media docked, `460x276` expanded docked).
  - Resize and reposition are committed atomically on Windows via a single `SetWindowPos` call to prevent 1-frame visual jumps, and collapse shrinks wait for the Framer Motion spring (~240ms) before shrinking the OS window bounds.
  - Dragging guards: `resizeWindow` is suspended during active window drag (`isDraggingRef`) so `earBuffer` never shifts mid-drag.
- **Smart Non-Intrusive Taskbar Z-Order & Start Menu Guard**:
  - **Start Menu & Flyout Detection (`is_system_flyout_open`)**: Inspects foreground window classes (`Windows.UI.Core.CoreWindow`, `StartMenuExperienceHost`, `XamlExplorerHostIslandWindow`, `Shell_TrayWnd`, `Shell_SecondaryTrayWnd`) and checks `Shell_LightDismissOverlay` visibility via `FindWindowW` + `IsWindowVisible`.
  - **Covered-by-Taskbar Detection (`is_island_covered_by_taskbar`)**: Climbs the Z-order chain (`GW_HWNDPREV`) and checks `WS_EX_TOPMOST`. Only when `Shell_TrayWnd` / `Shell_SecondaryTrayWnd` is elevated above the island (and no flyout or fullscreen app is active) is `SetWindowPos` invoked with `SWP_NOOWNERZORDER | SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE`.
- **Ghost Mode (Click-Through Transparency)**:
  - Compact Ghost Mode renders content-only (`transparent` background/border) and ignores cursor events on Windows unless `Alt` (`VK_MENU`) is held (`monitor.rs` 50ms check + `WH_MSGFILTER` menu hook so `Alt+RightClick` keeps the context menu open).
  - Expanded / Lyrics Ghost Mode temporarily sets `IS_INTERACTIVE_OVERRIDE` and applies a readable translucent dark scrim (`rgba(10, 12, 16, 0.72)` + `backdrop-filter: blur(12px)`).
  - On non-Windows platforms where global `GetAsyncKeyState` isn't available, click-through locking is bypassed to prevent permanently locking pointer input.
- **Native OS Context Menu**:
  - Right-clicking invokes a native context menu (`Toggle Dashboard`, `Toggle Hardware Stats`, `Ghost / Transparent Mode`, `Ambient Lyrics (Ghost Mode)`, `Visible Metrics` submenu, `Reset Position`, `Quit AetherIsland`) guarded by a monotonic generation token (`POPUP_MENU_GENERATION`).
- **Multi-Edge Docking, Explicit Dock State & Magnetic Snapping**:
  - Supports `'top'`, `'bottom'`, and `'floating'` modes stored explicitly in `CURRENT_DOCK_MODE` (preventing clamped floating pills from accidentally locking into docked mode on collapse).
  - Uses Win32 `GetMonitorInfoW` (`rcWork`) so bottom-docking sits flush above the Windows Taskbar and expands upward.
  - Snapping thresholds on drag completion (`snap_window_to_edges`):
    - Top threshold: $\le 20\text{px} \to$ snaps to $y = \text{work\_area.top}$.
    - Bottom threshold: $\le 20\text{px} \to$ snaps to $y = \text{work\_area.bottom} - \text{height}$.
    - Left/Right threshold: $\le 22\text{px} \to$ snaps to horizontal screen margin ($16\text{px}$).
    - Center threshold: $\pm 30\text{px} \to$ snaps to horizontal center.
- **Display & DPI Change Handling**:
  - Subclasses the main window `WndProc` on Windows to intercept `WM_DISPLAYCHANGE` and `WM_DPICHANGED`, dispatching `reanchor_window_for_display` on the main thread to keep the island properly positioned across DPI/resolution changes or monitor disconnects.
- **Fullscreen Suppression**:
  - Runs every `1000ms` in `monitor.rs` (`sync_fullscreen_and_zorder`).
  - Checks if the foreground window on the **same monitor** covers the full physical `rcMonitor` bounds (excluding desktop windows `Progman`/`WorkerW` and shell flyouts). Automatically calls `window.hide()` while fullscreen and `window.show()` when returning to desktop/windowed apps.

---

### 4.2. Eyes Companion Engine (`src/components/EyesCompanion.tsx`)
- **Visual Representation**: Minimalist expressive capsule/arc eye pairs rendered via vector SVG paths.
- **Global Desktop Activity Tracking**: Listens to `"desktop-activity"` events emitted by `monitor.rs` (Win32 `GetCursorPos` + `GetLastInputInfo`) so cursor look-at works across the entire screen and deep sleep accurately measures OS-wide inactivity.
- **Behavioral State Machine**:
  1. `IDLE`: Regular calm blinking (3.0s–7.5s intervals, 25% double-blink chance) with clean timer cleanup.
  2. `LOOK_AT_MOUSE`: Tracks global cursor proximity relative to island coordinates.
  3. `PETTING_HAPPY` (`^ ^`): Triggered by scrubbing the cursor across the eyes; emerald arcs bounce for 1.4s.
  4. `CHARGING_FLASH` (`⚡ ⚡`): Triggered on `isCharging` `false -> true` transitions for 2.2s with safe timer handling if unplugged mid-flash.
  5. `DIZZY_SPIN`: Spinning lilac spirals while dragging the island window.
  6. `MUSIC_GROOVE`: Curved cyan arcs oscillating gently while media plays.
  7. `SYSTEM_STRESS`: High-frequency jitter and coral glow when CPU exceeds 80%.
  8. `DEEP_SLEEP`: Triggered after 3 minutes of OS-wide inactivity (no input and no active music) with resting slits and floating `"z"` particle.
  9. `WINK`: Triggered on single-click (debounced 180ms so double-clicks never trigger stray winks).

---

### 4.3. System Monitor Worker (`src-tauri/src/monitor.rs` & `SystemDashboard.tsx`)
- Utilizes `sysinfo` with minimal refresh flags (`CpuRefreshKind::nothing().with_cpu_usage()`, `MemoryRefreshKind::nothing().with_ram()`).
- **Native Battery Polling**: Reads AC status and battery percentage via Win32 `GetSystemPowerStatus`.
- **Real GPU Telemetry (Windows PDH)**: Queries `\GPU Engine(*)\Utilization Percentage` via Windows PDH (`PdhOpenQueryW`, `PdhAddEnglishCounterW`, `PdhGetFormattedCounterArrayW`), grouping by `engtype_` and reporting the peak engine load (`0.0..=100.0`). Returns `None` (`N/A`) when GPU counters are unavailable (e.g., headless VM or Linux) instead of estimating from CPU.
- **Actionable Telemetry**: Clicking the CPU or RAM metric card launches the native system monitor (`taskmgr.exe` on Windows; `gnome-system-monitor`/`plasma-systemmonitor`/`xfce4-taskmanager` on Linux).
- **Persistent Mini Sparklines**: `App.tsx` retains the last 12 telemetry samples across tab/mode switches and passes them to `SystemDashboard`.
- **Update Frequency**: `1500ms` asynchronous background loop emitting `system-metrics`.
- **Telemetry Payload (`SystemMetrics`)**:
  ```json
  {
    "cpu_usage": 14.2,
    "ram_used_bytes": 8589934592,
    "ram_total_bytes": 17179869184,
    "ram_percentage": 50.0,
    "gpu_usage": 18.4,
    "battery_percentage": 94,
    "is_charging": true,
    "net_download_kbps": 245.0,
    "net_upload_kbps": 34.0
  }
  ```

---

### 4.4. Global System Media Transport Controls (GSMTC) (`src-tauri/src/media/mod.rs` & `src-tauri/src/lib.rs`)
- Connects to Windows Runtime `GlobalSystemMediaTransportControlsSessionManager` inside a dedicated Multi-Threaded Apartment (`COINIT_MULTITHREADED`) thread.
- **Channel-Dispatched Controls**: Tauri commands (`media_play_pause`, `media_skip_next`, `media_skip_previous`, `media_seek`) dispatch messages over an `mpsc` channel into the MTA worker thread (`oneshot` reply), guaranteeing COM thread safety and immediate execution.
- **Accurate Timeline & Anti-Glitch Sync**:
  - Extrapolates playback position from `TimelineProperties.Position()` + `LastUpdatedTime()` against `GetSystemTimeAsFileTime()` so mid-song app launches sync immediately.
  - Guards against Chromium/YouTube SMTC zero-reset glitches while allowing legitimate track-loop resets near the end of a track.
  - Rust background ticker updates every `500ms` (`media-status` event); frontend runs a `100ms` `performance.now()` micro-clock. Native jumps `> 1500ms` or explicit user seeks (`can_seek` checked via `IsPlaybackPositionEnabled()`) synchronize cleanly.
- **Album Art Thumbnail Extraction**: Extracts `props.Thumbnail()` via WinRT `DataReader` (capped at 512 KB, cached per track) as a base64 `data:` URI in `cover_url`.
- **Quick Audio Controls**:
  - Mouse wheel over compact island invokes `change_volume(steps)` via Win32 `SendInput` (`VK_VOLUME_UP` / `VK_VOLUME_DOWN`) with an opaque HUD overlay.
  - Middle-click toggles Play/Pause during active media or native mute (`VK_VOLUME_MUTE`) via `SendInput` during idle.

---

### 4.5. Synced Lyrics Engine & Multi-Script Romanizer (`src-tauri/src/lyrics.rs` & `src/utils/transliterate.ts`)
- **Query Sanitization Pipeline**:
  - `clean_artist`: Removes YouTube `- Topic` and `VEVO` suffixes.
  - `clean_title`: Removes noise tags like `(Official Video)`, `[HD]`, `(feat. ...)` while preserving legitimate bracketed artist/title names (e.g., `[Alexandros]`). Supports `" - "`, `" – "`, and `" — "` splitting for generic browser titles.
- **Tiered LRCLIB Lookup & Separated Caches**:
  - Timeout: `5 seconds` (`reqwest::Client`).
  - Queries `/api/get` with duration, retries `/api/get` without duration, and falls back to `/api/search` (selecting synced lyrics with minimum duration delta) even if `/api/get` returned plain-only lyrics.
  - Separates `default_cache` from `id_cache` (`fetch_by_id`) so selecting a custom lyric candidate never poisons `Reset to default` (`bypass_cache: true`).
- **Enhanced LRC Parser**:
  - Supports `[m:ss]`, `[mm:ss.xx]`, `[mmm:ss.xxx]`, multi-timestamp compressed lines (`[00:15.20][01:30.40]Chorus`), `[offset: +/-ms]` headers, inline `<mm:ss.xx>` stripping, and empty instrumental rest lines.
- **UI Controls (`SyncedLyricsView.tsx` & `AmbientLyrics.tsx`)**:
  - Supports synchronized karaoke scrolling (pauses on wheel, touch, AND scrollbar drag; resets scroll on new track intros), plain-lyrics fallback display, per-track `±0.25s` offset adjustment, click-to-seek (disabled gracefully when `can_seek === false`), manual custom search in the alternative lyrics modal, and Ghost Mode single-line `AmbientLyrics`.
- **Multi-Script Transliteration Engine**:
  - **Japanese**: Single-pass digraph + dynamic sokuon (`っ`/`ッ`) engine (`"いっしょ"` $\to$ `"issho"`), standalone small kana (`ぁぃぅぇぉゃゅょゎ`), repetition mark `々`, curated lyric compounds (`KANJI_COMPOUNDS`), and 3,116 Joyo/Jinmeiyo Kanji readings (`kanjiMap.json`).
  - **Korean**: Hangul syllable decomposition (RR) + Compatibility Jamo (`ㅋㅋㅋ`, `ㅠㅠ`).
  - **Cyrillic & Arabic**: Full Cyrillic alphabet (including `П` and East-Slavic extensions) and Arabic mapping (including `ش`, `لا` ligature, `ئ`/`ؤ`, and harakat stripping).

---

## 5. UI Layout & State Transitions

1. **Compact Idle Modes**:
   - **Idle Emoticon Capsule (Default)**: `84px x 38px` visual (`114px x 38px` docked native window with ear wings).
   - **Idle Hardware Stats Pill**: `120px - 354px x 38px` visual partitioned HUD calculated by `calculateStatsWidth` in `src/utils/islandLayout.ts` (automatically falls back to eyes-only `84px` when all 5 metrics are hidden).
2. **Compact Media Pill (Active Playback)**:
   - `370px x 38px` visual with Eyes companion, `Mic2` lyrics button, smooth marquee for long titles, cyan transport controls, visualizer bars, and OLED inset cyan glow (`inset 0 0 16px rgba(56, 189, 248, 0.14)`).
3. **Expanded Island (`430px x 276px`)**:
   - Unified draggable header (with isolated button pointer events) + `Media` / `System` / `Player` tabs + Ghost toggle + Minimize.

### 4.6. Automated Testing (`npm test` & `cargo test`)
- **Frontend (`node --test src/utils/__tests__/*.test.mjs`)**: Verifies multi-script transliteration (`transliterate.ts`), synced lyric lead/offset indexing (`lyricsSync.ts`), and compact HUD layout calculations (`islandLayout.ts`).
- **Backend (`cd src-tauri && cargo test --lib`)**: Verifies LRC parsing, metadata sanitization, LRCLIB deserialization (`lyrics.rs`), SMTC timeline anti-glitch & base64 encoding (`media/mod.rs`), and magnetic snapping / dock resize math (`lib.rs`).

---

## 6. Edge Case Handling & Platform Scope

| Scenario | Defensive Strategy |
| :--- | :--- |
| **No active media playing** | Automatically collapses compact mode to the minimalist idle capsule and exits open `lyrics` view. |
| **No synced lyrics on LRCLIB** | Displays `plain_lyrics` if available, otherwise shows clean fallback metadata without UI jitter. |
| **High network latency** | Non-blocking async `reqwest` calls with a 5-second timeout and loading spinner. |
| **Display / DPI change** | Windows `WndProc` intercepts `WM_DISPLAYCHANGE` and `WM_DPICHANGED` to re-anchor the island cleanly. |
| **Fullscreen app active** | Hides native window when a foreground app covers the island's monitor; restores on exit. |
| **Linux builds** | System metrics (`sysinfo`), UI, and LRCLIB lyrics work natively; Ghost click-through locking is disabled on Linux due to no global Alt key hook, and native GSMTC/volume keys apply to Windows. |

---

## 7. Implementation Roadmap

- [x] **Phase 1–9**: Core Tauri v2 shell, Eyes companion, WinRT GSMTC, LRCLIB lyrics, `sysinfo` telemetry, Ghost Mode, Ambient Lyrics, and packaging.
- [x] **Phase 10–11**: Comprehensive audit remediation — fullscreen auto-hide, explicit `CURRENT_DOCK_MODE` & atomic `SetWindowPos`, `WM_DISPLAYCHANGE`/`WM_DPICHANGED` subclass, dedicated MTA SMTC command channel + `LastUpdatedTime` + album art thumbnails, Windows PDH GPU telemetry, separated lyrics caches + compressed LRC parser + `plain_lyrics` fallback, Cyrillic/Arabic/Sokuon transliteration fixes, `EyesCompanion` global sensor & timer safety, `DynamicIsland` drag/resize/Ghost UX fixes, and automated Rust + TypeScript test suites.
