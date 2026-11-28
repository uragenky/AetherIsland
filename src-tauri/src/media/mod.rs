use serde::{Deserialize, Serialize};
use std::sync::{mpsc, Arc, Mutex};
use tauri::{AppHandle, Emitter};
use tokio::sync::oneshot;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MediaSessionInfo {
    pub has_media: bool,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub cover_url: Option<String>,
    pub is_playing: bool,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub can_seek: bool,
}

impl Default for MediaSessionInfo {
    fn default() -> Self {
        Self {
            has_media: false,
            title: "".to_string(),
            artist: "".to_string(),
            album: "".to_string(),
            cover_url: None,
            is_playing: false,
            position_ms: 0,
            duration_ms: 0,
            can_seek: false,
        }
    }
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
#[derive(Debug)]
enum MediaCommand {
    PlayPause,
    SkipNext,
    SkipPrevious,
    Seek(u64),
}

#[cfg_attr(not(target_os = "windows"), allow(dead_code))]
struct MediaCommandMsg {
    cmd: MediaCommand,
    reply: oneshot::Sender<MediaSessionInfo>,
}

pub struct MediaManager {
    current: Mutex<MediaSessionInfo>,
    last_native_pos: Mutex<Option<u64>>,
    cmd_tx: Mutex<Option<mpsc::Sender<MediaCommandMsg>>>,
}

impl Default for MediaManager {
    fn default() -> Self {
        Self::new()
    }
}

impl MediaManager {
    pub fn new() -> Self {
        Self {
            current: Mutex::new(MediaSessionInfo::default()),
            last_native_pos: Mutex::new(None),
            cmd_tx: Mutex::new(None),
        }
    }

    pub fn get_info(&self) -> MediaSessionInfo {
        self.current.lock().unwrap_or_else(|e| e.into_inner()).clone()
    }

    #[cfg_attr(not(target_os = "windows"), allow(dead_code))]
    fn set_command_sender(&self, tx: mpsc::Sender<MediaCommandMsg>) {
        *self.cmd_tx.lock().unwrap_or_else(|e| e.into_inner()) = Some(tx);
    }

    async fn dispatch_command(&self, cmd: MediaCommand) -> MediaSessionInfo {
        let tx_opt = self.cmd_tx.lock().unwrap_or_else(|e| e.into_inner()).clone();
        if let Some(tx) = tx_opt {
            let (reply_tx, reply_rx) = oneshot::channel();
            if tx.send(MediaCommandMsg { cmd, reply: reply_tx }).is_ok() {
                if let Ok(Ok(info)) =
                    tokio::time::timeout(std::time::Duration::from_millis(1500), reply_rx).await
                {
                    return info;
                }
            }
        }
        self.get_info()
    }

    pub async fn play_pause(&self) -> MediaSessionInfo {
        self.dispatch_command(MediaCommand::PlayPause).await
    }

    pub async fn skip_next(&self) -> MediaSessionInfo {
        self.dispatch_command(MediaCommand::SkipNext).await
    }

    pub async fn skip_previous(&self) -> MediaSessionInfo {
        self.dispatch_command(MediaCommand::SkipPrevious).await
    }

    pub async fn seek(&self, position_ms: u64) -> MediaSessionInfo {
        self.dispatch_command(MediaCommand::Seek(position_ms)).await
    }

    pub fn apply_seek_result(&self, position_ms: u64, success: bool) -> MediaSessionInfo {
        let mut curr = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if success {
            curr.position_ms = if curr.duration_ms > 0 {
                position_ms.min(curr.duration_ms)
            } else {
                position_ms
            };
            *self.last_native_pos.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(curr.position_ms);
        }
        curr.clone()
    }

    pub fn reset_position_on_skip(&self) {
        let mut curr = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if curr.has_media {
            curr.position_ms = 0;
        }
        *self.last_native_pos.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub fn update_from_native(&self, info: MediaSessionInfo) {
        let mut curr = self.current.lock().unwrap_or_else(|e| e.into_inner());
        if !info.has_media {
            *curr = MediaSessionInfo::default();
            *self.last_native_pos.lock().unwrap_or_else(|e| e.into_inner()) = None;
            return;
        }

        let track_changed = curr.title != info.title || curr.artist != info.artist;
        if track_changed {
            *curr = info.clone();
            *self.last_native_pos.lock().unwrap_or_else(|e| e.into_inner()) =
                Some(info.position_ms);
            return;
        }

        curr.is_playing = info.is_playing;
        curr.has_media = info.has_media;
        curr.can_seek = info.can_seek;
        if !info.album.is_empty() {
            curr.album = info.album;
        }
        if info.cover_url.is_some() {
            curr.cover_url = info.cover_url;
        }
        if info.duration_ms > 0 {
            curr.duration_ms = info.duration_ms;
        }

        let mut last_native = self.last_native_pos.lock().unwrap_or_else(|e| e.into_inner());
        let native_changed = match *last_native {
            Some(prev) => prev != info.position_ms,
            None => true,
        };

        if native_changed {
            *last_native = Some(info.position_ms);

            // Protect against Chromium/YouTube SMTC zero-reset glitches mid-song
            let near_track_end = curr.duration_ms > 0
                && curr.position_ms >= curr.duration_ms.saturating_sub(2500);
            let is_spurious_zero =
                curr.is_playing && info.position_ms == 0 && curr.position_ms > 3000 && !near_track_end;

            if is_spurious_zero {
                return;
            }

            let diff = (info.position_ms as i64 - curr.position_ms as i64).abs();
            if diff > 1500 || !curr.is_playing || (info.position_ms == 0 && near_track_end) {
                curr.position_ms = info.position_ms;
            }
        }
    }
}

pub fn encode_base64(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(input.len().div_ceil(3) * 4);
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let triple = (b0 << 16) | (b1 << 8) | b2;

        out.push(TABLE[((triple >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

pub fn start_media_service(app_handle: AppHandle, manager: Arc<MediaManager>) {
    #[cfg(target_os = "windows")]
    {
        windows_media::init_windows_smtc(app_handle.clone(), manager.clone());
    }

    // Background playback position progress ticker (updates position every 500ms if playing)
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(std::time::Duration::from_millis(500));
        loop {
            interval.tick().await;
            {
                let mut curr = manager.current.lock().unwrap_or_else(|e| e.into_inner());
                if curr.has_media && curr.is_playing {
                    if curr.duration_ms > 0 {
                        curr.position_ms = (curr.position_ms + 500).min(curr.duration_ms);
                    } else {
                        curr.position_ms += 500;
                    }
                }
            }
            let info = manager.get_info();
            let _ = app_handle.emit("media-status", &info);
        }
    });
}

#[cfg(target_os = "windows")]
mod windows_media {
    use super::*;
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSessionManager,
        GlobalSystemMediaTransportControlsSessionMediaProperties,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;

    const MAX_THUMBNAIL_BYTES: u64 = 512 * 1024;

    fn current_filetime_100ns() -> i64 {
        unsafe {
            let ft = GetSystemTimeAsFileTime();
            ((ft.dwHighDateTime as i64) << 32) | (ft.dwLowDateTime as i64)
        }
    }

    fn read_thumbnail_data_uri(
        props: &GlobalSystemMediaTransportControlsSessionMediaProperties,
    ) -> Option<String> {
        let thumb_ref = props.Thumbnail().ok()?;
        let stream = thumb_ref.OpenReadAsync().ok()?.get().ok()?;
        let size = stream.Size().ok()?;
        if size == 0 || size > MAX_THUMBNAIL_BYTES {
            return None;
        }
        let mime = stream
            .ContentType()
            .map(|s| s.to_string())
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "image/jpeg".to_string());

        let input_stream = stream.GetInputStreamAt(0).ok()?;
        let reader = DataReader::CreateDataReader(&input_stream).ok()?;
        let loaded = reader.LoadAsync(size as u32).ok()?.get().ok()?;
        if loaded == 0 {
            return None;
        }
        let mut bytes = vec![0u8; loaded as usize];
        reader.ReadBytes(&mut bytes).ok()?;

        Some(format!("data:{};base64,{}", mime, encode_base64(&bytes)))
    }

    fn poll_session(
        session_manager: &GlobalSystemMediaTransportControlsSessionManager,
        manager: &MediaManager,
        app_handle: &AppHandle,
        cached_thumb: &mut (String, Option<String>),
    ) {
        let mut session_found = false;
        if let Ok(current_session) = session_manager.GetCurrentSession() {
            if let Ok(media_props_op) = current_session.TryGetMediaPropertiesAsync() {
                if let Ok(props) = media_props_op.get() {
                    let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
                    let artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
                    let album = props.AlbumTitle().map(|s| s.to_string()).unwrap_or_default();

                    if !title.is_empty() {
                        session_found = true;

                        let track_key = format!("{}::{}", artist, title);
                        if cached_thumb.0 != track_key {
                            cached_thumb.0 = track_key;
                            cached_thumb.1 = read_thumbnail_data_uri(&props);
                        } else if cached_thumb.1.is_none() {
                            cached_thumb.1 = read_thumbnail_data_uri(&props);
                        }

                        let playback_info = current_session.GetPlaybackInfo().ok();
                        let is_playing = playback_info
                            .as_ref()
                            .and_then(|p| p.PlaybackStatus().ok())
                            .map(|s| s.0 == 4) // 4 = Playing
                            .unwrap_or(false);
                        let can_seek = playback_info
                            .as_ref()
                            .and_then(|p| p.Controls().ok())
                            .and_then(|c| c.IsPlaybackPositionEnabled().ok())
                            .unwrap_or(false);

                        let mut pos_ms = 0u64;
                        let mut dur_ms = 0u64;
                        if let Ok(tl) = current_session.GetTimelineProperties() {
                            let start_ticks = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
                            let end_ticks = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                            let max_seek_ticks = tl.MaxSeekTime().map(|t| t.Duration).unwrap_or(0);
                            let min_seek_ticks = tl.MinSeekTime().map(|t| t.Duration).unwrap_or(0);
                            let pos_ticks = tl.Position().map(|t| t.Duration).unwrap_or(0);

                            let dur_ticks = if end_ticks > start_ticks {
                                end_ticks - start_ticks
                            } else if max_seek_ticks > min_seek_ticks {
                                max_seek_ticks - min_seek_ticks
                            } else {
                                end_ticks.max(max_seek_ticks)
                            };
                            dur_ms = if dur_ticks > 0 {
                                (dur_ticks / 10_000) as u64
                            } else {
                                0
                            };

                            let rel_pos_ticks = if start_ticks > 0 && pos_ticks >= start_ticks {
                                pos_ticks - start_ticks
                            } else {
                                pos_ticks
                            };
                            pos_ms = if rel_pos_ticks > 0 {
                                (rel_pos_ticks / 10_000) as u64
                            } else {
                                0
                            };

                            // Extrapolate real position using SMTC LastUpdatedTime while playing
                            if is_playing {
                                if let Ok(last_dt) = tl.LastUpdatedTime() {
                                    let now_100ns = current_filetime_100ns();
                                    if last_dt.UniversalTime > 0 && now_100ns > last_dt.UniversalTime
                                    {
                                        let elapsed_ms =
                                            ((now_100ns - last_dt.UniversalTime) / 10_000) as u64;
                                        if dur_ms == 0 || pos_ms + elapsed_ms <= dur_ms + 5000 {
                                            pos_ms = pos_ms.saturating_add(elapsed_ms);
                                        }
                                    }
                                }
                            }

                            if dur_ms > 0 {
                                pos_ms = pos_ms.min(dur_ms);
                            }
                        }

                        let info = MediaSessionInfo {
                            has_media: true,
                            title,
                            artist,
                            album,
                            cover_url: cached_thumb.1.clone(),
                            is_playing,
                            position_ms: pos_ms,
                            duration_ms: dur_ms,
                            can_seek,
                        };
                        manager.update_from_native(info);
                        let current = manager.get_info();
                        let _ = app_handle.emit("media-status", &current);
                    }
                }
            }
        }

        if !session_found {
            cached_thumb.0.clear();
            cached_thumb.1 = None;
            if manager.get_info().has_media {
                let empty = MediaSessionInfo::default();
                manager.update_from_native(empty.clone());
                let _ = app_handle.emit("media-status", &empty);
            }
        }
    }

    fn execute_command(
        session_manager: &GlobalSystemMediaTransportControlsSessionManager,
        manager: &MediaManager,
        app_handle: &AppHandle,
        cmd: MediaCommand,
        cached_thumb: &mut (String, Option<String>),
    ) -> MediaSessionInfo {
        if let Ok(session) = session_manager.GetCurrentSession() {
            match cmd {
                MediaCommand::PlayPause => {
                    if let Ok(op) = session.TryTogglePlayPauseAsync() {
                        let _ = op.get();
                    }
                    std::thread::sleep(std::time::Duration::from_millis(60));
                    poll_session(session_manager, manager, app_handle, cached_thumb);
                }
                MediaCommand::SkipNext => {
                    if let Ok(op) = session.TrySkipNextAsync() {
                        if op.get().unwrap_or(false) {
                            manager.reset_position_on_skip();
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    poll_session(session_manager, manager, app_handle, cached_thumb);
                }
                MediaCommand::SkipPrevious => {
                    if let Ok(op) = session.TrySkipPreviousAsync() {
                        if op.get().unwrap_or(false) {
                            manager.reset_position_on_skip();
                        }
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    poll_session(session_manager, manager, app_handle, cached_thumb);
                }
                MediaCommand::Seek(position_ms) => {
                    let is_seek_enabled = session
                        .GetPlaybackInfo()
                        .ok()
                        .and_then(|pi| pi.Controls().ok())
                        .and_then(|c| c.IsPlaybackPositionEnabled().ok())
                        .unwrap_or(false);

                    let mut seek_success = false;
                    if is_seek_enabled {
                        let start_100ns = session
                            .GetTimelineProperties()
                            .ok()
                            .and_then(|tl| tl.StartTime().ok())
                            .map(|st| st.Duration)
                            .unwrap_or(0);
                        let pos_100ns = (position_ms as i64) * 10_000 + start_100ns;
                        if let Ok(async_op) = session.TryChangePlaybackPositionAsync(pos_100ns) {
                            seek_success = async_op.get().unwrap_or(false);
                        }
                    }
                    let updated = manager.apply_seek_result(position_ms, seek_success);
                    let _ = app_handle.emit("media-status", &updated);
                    return updated;
                }
            }
        }
        manager.get_info()
    }

    pub fn init_windows_smtc(app_handle: AppHandle, manager: Arc<MediaManager>) {
        let (tx, rx) = mpsc::channel::<MediaCommandMsg>();
        manager.set_command_sender(tx);

        std::thread::spawn(move || {
            unsafe {
                windows::Win32::System::Com::CoInitializeEx(
                    None,
                    windows::Win32::System::Com::COINIT_MULTITHREADED,
                )
                .ok();
            }

            let async_op = GlobalSystemMediaTransportControlsSessionManager::RequestAsync();
            if let Ok(session_manager) = async_op.and_then(|op| op.get()) {
                let mut cached_thumb: (String, Option<String>) = (String::new(), None);
                poll_session(&session_manager, &manager, &app_handle, &mut cached_thumb);

                loop {
                    match rx.recv_timeout(std::time::Duration::from_millis(1000)) {
                        Ok(msg) => {
                            let res = execute_command(
                                &session_manager,
                                &manager,
                                &app_handle,
                                msg.cmd,
                                &mut cached_thumb,
                            );
                            let _ = msg.reply.send(res);
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {
                            poll_session(&session_manager, &manager, &app_handle, &mut cached_thumb);
                        }
                        Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    }
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_track(pos: u64, dur: u64, playing: bool) -> MediaSessionInfo {
        MediaSessionInfo {
            has_media: true,
            title: "Test Track".to_string(),
            artist: "Test Artist".to_string(),
            album: "Test Album".to_string(),
            cover_url: None,
            is_playing: playing,
            position_ms: pos,
            duration_ms: dur,
            can_seek: true,
        }
    }

    #[test]
    fn test_encode_base64() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"Aether"), "QWV0aGVy");
    }

    #[test]
    fn test_update_from_native_ignores_spurious_zero_glitch() {
        let mgr = MediaManager::new();
        mgr.update_from_native(sample_track(45_000, 180_000, true));
        assert_eq!(mgr.get_info().position_ms, 45_000);

        // Simulated Chromium SMTC zero reset mid-song
        mgr.update_from_native(sample_track(0, 180_000, true));
        assert_eq!(mgr.get_info().position_ms, 45_000);
    }

    #[test]
    fn test_update_from_native_accepts_track_loop_reset() {
        let mgr = MediaManager::new();
        mgr.update_from_native(sample_track(178_500, 180_000, true));
        assert_eq!(mgr.get_info().position_ms, 178_500);

        // Same song looped back to 0 near track end
        mgr.update_from_native(sample_track(0, 180_000, true));
        assert_eq!(mgr.get_info().position_ms, 0);
    }

    #[test]
    fn test_update_from_native_ignores_small_drift_while_playing() {
        let mgr = MediaManager::new();
        mgr.update_from_native(sample_track(20_000, 180_000, true));
        mgr.update_from_native(sample_track(20_600, 180_000, true));
        assert_eq!(mgr.get_info().position_ms, 20_000);

        // Large seek (> 1500ms) is accepted
        mgr.update_from_native(sample_track(60_000, 180_000, true));
        assert_eq!(mgr.get_info().position_ms, 60_000);
    }

    #[test]
    fn test_apply_seek_result() {
        let mgr = MediaManager::new();
        mgr.update_from_native(sample_track(10_000, 100_000, true));
        let failed = mgr.apply_seek_result(50_000, false);
        assert_eq!(failed.position_ms, 10_000);
        let ok = mgr.apply_seek_result(50_000, true);
        assert_eq!(ok.position_ms, 50_000);
    }
}
