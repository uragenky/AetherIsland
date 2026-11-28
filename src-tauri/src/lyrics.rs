use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::Mutex;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct LyricLine {
    pub time_ms: u64,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsData {
    pub title: String,
    pub artist: String,
    pub duration_ms: Option<u64>,
    pub synced_lyrics: Option<String>,
    pub plain_lyrics: Option<String>,
    pub parsed_lines: Vec<LyricLine>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LyricsCandidate {
    pub id: u64,
    pub track_name: String,
    pub artist_name: String,
    pub album_name: Option<String>,
    pub duration: Option<f64>,
    pub instrumental: bool,
    pub has_synced: bool,
}

#[derive(Deserialize, Clone)]
#[serde(rename_all = "camelCase")]
struct LrclibResponse {
    duration: Option<f64>,
    synced_lyrics: Option<String>,
    plain_lyrics: Option<String>,
}

pub struct LyricsState {
    default_cache: Mutex<HashMap<String, LyricsData>>,
    id_cache: Mutex<HashMap<u64, LyricsData>>,
    client: reqwest::Client,
}

impl Default for LyricsState {
    fn default() -> Self {
        Self::new()
    }
}

impl LyricsState {
    pub fn new() -> Self {
        Self {
            default_cache: Mutex::new(HashMap::new()),
            id_cache: Mutex::new(HashMap::new()),
            client: reqwest::Client::builder()
                .timeout(std::time::Duration::from_secs(5))
                .build()
                .unwrap_or_default(),
        }
    }

    /// Sanitizes video/track titles (removes "Official Music Video", "[HD]", "(feat. ...)", etc.)
    /// while preserving legitimate bracketed artist/track names such as "[Alexandros]".
    pub fn clean_title(raw_title: &str) -> String {
        let patterns = [
            r"(?i)\s*\[[^\]]*(?:official|video|audio|lyric|lyrics|remaster|remastered|hd|4k|8k|1080p|720p|mv|pv|live|ver\.?|version|feat\.?|ft\.?|sub|subs|cc|eng|jp|romaji|color\s*coded|full|short|tv\s*size|ost|topic|\d{4})[^\]]*\]",
            r"(?i)\s*\([^)]*(?:official|video|audio|lyric|lyrics|remaster|remastered|hd|4k|mv|pv)[^)]*\)",
            r"(?i)\s*\(feat\..*?\)",
            r"(?i)\s*\(ft\..*?\)",
            r"(?i)\s*\|.*$",
            r"(?i)\s*-?\s*official\s*(music\s*)?video",
        ];

        let mut cleaned = raw_title.to_string();
        for pattern in patterns {
            if let Ok(re) = Regex::new(pattern) {
                cleaned = re.replace_all(&cleaned, "").to_string();
            }
        }
        cleaned.trim().to_string()
    }

    /// Sanitizes raw artist strings (removes YouTube "- Topic" and trailing "VEVO" tags).
    pub fn clean_artist(raw_artist: &str) -> String {
        let mut cleaned = raw_artist.trim().to_string();
        if let Ok(re_topic) = Regex::new(r"(?i)\s*[-–—]\s*topic\s*$") {
            cleaned = re_topic.replace(&cleaned, "").to_string();
        }
        if let Ok(re_vevo) = Regex::new(r"(?i)\s*vevo\s*$") {
            cleaned = re_vevo.replace(&cleaned, "").to_string();
        }
        cleaned.trim().to_string()
    }

    pub fn sanitize_metadata(raw_title: &str, raw_artist: &str) -> (String, String) {
        let mut clean_title = Self::clean_title(raw_title);
        let mut clean_artist = Self::clean_artist(raw_artist);

        let is_generic_artist = clean_artist.is_empty()
            || clean_artist.eq_ignore_ascii_case("youtube")
            || clean_artist.eq_ignore_ascii_case("youtube music")
            || clean_artist.eq_ignore_ascii_case("google chrome")
            || clean_artist.eq_ignore_ascii_case("msedge")
            || clean_artist.eq_ignore_ascii_case("microsoft edge")
            || clean_artist.eq_ignore_ascii_case("firefox")
            || clean_artist.eq_ignore_ascii_case("opera")
            || clean_artist.eq_ignore_ascii_case("brave");

        if is_generic_artist {
            for sep in [" - ", " – ", " — "] {
                if clean_title.contains(sep) {
                    let parts: Vec<&str> = clean_title.splitn(2, sep).collect();
                    if parts.len() == 2
                        && !parts[0].trim().is_empty()
                        && !parts[1].trim().is_empty()
                    {
                        clean_artist = Self::clean_artist(parts[0]);
                        clean_title = parts[1].trim().to_string();
                        break;
                    }
                }
            }
        }

        (clean_title, clean_artist)
    }

    /// Parses standard and compressed LRC timestamps: [m:ss], [mm:ss.xx], [mm:ss.xxx]
    /// Supports multiple timestamps per line, enhanced inline `<mm:ss.xx>` stripping,
    /// `[offset: +/-ms]` compensation, and empty instrumental rest lines.
    pub fn parse_lrc(lrc_text: &str) -> Vec<LyricLine> {
        let offset_regex = Regex::new(r"(?i)\[offset:\s*([+-]?\d+)\]").ok();
        let mut offset_ms: i64 = 0;

        for line in lrc_text.lines() {
            if let Some(ref re) = offset_regex {
                if let Some(caps) = re.captures(line) {
                    if let Ok(val) = caps[1].parse::<i64>() {
                        offset_ms = val;
                        break;
                    }
                }
            }
        }

        let tag_regex = match Regex::new(r"\[(\d{1,3}):(\d{2})(?:\.(\d{1,3}))?\]") {
            Ok(re) => re,
            Err(_) => return Vec::new(),
        };
        let enhanced_tag_regex = Regex::new(r"<\d{1,3}:\d{2}(?:\.\d{1,3})?>").ok();

        let mut lines = Vec::new();
        for line in lrc_text.lines() {
            let timestamps: Vec<u64> = tag_regex
                .captures_iter(line)
                .map(|caps| {
                    let min: u64 = caps[1].parse().unwrap_or(0);
                    let sec: u64 = caps[2].parse().unwrap_or(0);
                    let ms: u64 = match caps.get(3).map(|m| m.as_str()) {
                        Some(f) if f.len() == 1 => f.parse::<u64>().unwrap_or(0) * 100,
                        Some(f) if f.len() == 2 => f.parse::<u64>().unwrap_or(0) * 10,
                        Some(f) => f.parse::<u64>().unwrap_or(0),
                        None => 0,
                    };
                    let raw_time_ms = (min * 60 + sec) * 1000 + ms;
                    if offset_ms >= 0 {
                        raw_time_ms.saturating_sub(offset_ms as u64)
                    } else {
                        raw_time_ms.saturating_add((-offset_ms) as u64)
                    }
                })
                .collect();

            if timestamps.is_empty() {
                continue;
            }

            let stripped = tag_regex.replace_all(line, "");
            let cleaned = if let Some(ref enh) = enhanced_tag_regex {
                enh.replace_all(&stripped, "").trim().to_string()
            } else {
                stripped.trim().to_string()
            };

            for time_ms in timestamps {
                lines.push(LyricLine {
                    time_ms,
                    text: cleaned.clone(),
                });
            }
        }

        lines.sort_by_key(|l| l.time_ms);

        // Trim leading/trailing empty instrumental markers if there are lyric lines
        while lines.last().is_some_and(|l| l.text.is_empty()) {
            lines.pop();
        }
        if !lines.iter().any(|l| !l.text.is_empty()) {
            return Vec::new();
        }

        lines
    }

    fn has_usable_synced(data: &LrclibResponse) -> bool {
        data.synced_lyrics
            .as_deref()
            .is_some_and(|s| !Self::parse_lrc(s).is_empty())
    }

    fn build_lyrics_data(title: String, artist: String, resp: LrclibResponse) -> LyricsData {
        let parsed_lines = resp
            .synced_lyrics
            .as_deref()
            .map(Self::parse_lrc)
            .unwrap_or_default();

        LyricsData {
            title,
            artist,
            duration_ms: resp.duration.map(|d| (d * 1000.0) as u64),
            synced_lyrics: resp.synced_lyrics,
            plain_lyrics: resp.plain_lyrics,
            parsed_lines,
        }
    }

    pub async fn fetch_lyrics(
        &self,
        raw_title: &str,
        raw_artist: &str,
        duration_secs: Option<u64>,
        bypass_cache: bool,
    ) -> Result<LyricsData, String> {
        let (clean_title, clean_artist) = Self::sanitize_metadata(raw_title, raw_artist);
        let cache_key = format!(
            "{}::{}",
            clean_artist.to_lowercase(),
            clean_title.to_lowercase()
        );

        if !bypass_cache {
            let cache = self
                .default_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = cache.get(&cache_key) {
                return Ok(cached.clone());
            }
        }

        // 1. Exact /api/get query (with duration if known)
        let mut url = format!(
            "https://lrclib.net/api/get?track_name={}&artist_name={}",
            urlencoding::encode(&clean_title),
            urlencoding::encode(&clean_artist)
        );
        if let Some(dur) = duration_secs {
            url.push_str(&format!("&duration={}", dur));
        }

        let mut resp = self.client.get(&url).send().await;

        // Retry /api/get without &duration if duration-scoped request failed
        if duration_secs.is_some()
            && (resp.is_err() || !resp.as_ref().is_ok_and(|r| r.status().is_success()))
        {
            let fallback_url = format!(
                "https://lrclib.net/api/get?track_name={}&artist_name={}",
                urlencoding::encode(&clean_title),
                urlencoding::encode(&clean_artist)
            );
            if let Ok(retry_resp) = self.client.get(&fallback_url).send().await {
                if retry_resp.status().is_success() {
                    resp = Ok(retry_resp);
                }
            }
        }

        let mut exact_fallback: Option<LrclibResponse> = None;
        if let Ok(r) = resp {
            if r.status().is_success() {
                if let Ok(data) = r.json::<LrclibResponse>().await {
                    if Self::has_usable_synced(&data) {
                        let lyrics_data = Self::build_lyrics_data(clean_title, clean_artist, data);
                        let mut cache = self
                            .default_cache
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        cache.insert(cache_key, lyrics_data.clone());
                        return Ok(lyrics_data);
                    }
                    exact_fallback = Some(data);
                }
            }
        } else if exact_fallback.is_none() {
            // Network error on /api/get — still try /api/search or report network error below
        }

        // 2. Search LRCLIB for synced candidates (also handles case where /api/get had plain-only lyrics)
        let search_query = if clean_artist.is_empty() {
            clean_title.clone()
        } else {
            format!("{} {}", clean_title, clean_artist)
        };
        let search_url = format!(
            "https://lrclib.net/api/search?q={}",
            urlencoding::encode(&search_query)
        );

        let search_res = self.client.get(&search_url).send().await;
        if let Ok(search_resp) = search_res {
            if let Ok(results) = search_resp.json::<Vec<LrclibResponse>>().await {
                let chosen = if let Some(target_dur) = duration_secs {
                    let target_f = target_dur as f64;
                    results.into_iter().min_by(|a, b| {
                        let a_synced = Self::has_usable_synced(a);
                        let b_synced = Self::has_usable_synced(b);
                        if a_synced != b_synced {
                            return b_synced.cmp(&a_synced);
                        }
                        let diff_a = a.duration.map(|d| (d - target_f).abs()).unwrap_or(9999.0);
                        let diff_b = b.duration.map(|d| (d - target_f).abs()).unwrap_or(9999.0);
                        diff_a
                            .partial_cmp(&diff_b)
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                } else {
                    results
                        .iter()
                        .find(|r| Self::has_usable_synced(r))
                        .cloned()
                        .or_else(|| results.into_iter().next())
                };

                if let Some(candidate) = chosen {
                    if Self::has_usable_synced(&candidate) || exact_fallback.is_none() {
                        let lyrics_data =
                            Self::build_lyrics_data(clean_title, clean_artist, candidate);
                        let mut cache = self
                            .default_cache
                            .lock()
                            .unwrap_or_else(|e| e.into_inner());
                        cache.insert(cache_key, lyrics_data.clone());
                        return Ok(lyrics_data);
                    }
                }
            }
        }

        if let Some(plain) = exact_fallback {
            let lyrics_data = Self::build_lyrics_data(clean_title, clean_artist, plain);
            let mut cache = self
                .default_cache
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            cache.insert(cache_key, lyrics_data.clone());
            return Ok(lyrics_data);
        }

        Err("Lyrics not found".to_string())
    }

    pub async fn search_candidates(
        &self,
        raw_title: &str,
        raw_artist: &str,
        custom_query: Option<&str>,
    ) -> Result<Vec<LyricsCandidate>, String> {
        let (clean_title, clean_artist) = Self::sanitize_metadata(raw_title, raw_artist);

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawItem {
            id: u64,
            track_name: Option<String>,
            name: Option<String>,
            artist_name: Option<String>,
            album_name: Option<String>,
            duration: Option<f64>,
            #[serde(default)]
            instrumental: bool,
            synced_lyrics: Option<String>,
        }

        let mut results: Vec<RawItem> = Vec::new();
        let trimmed_custom = custom_query.map(str::trim).filter(|q| !q.is_empty());

        if let Some(query) = trimmed_custom {
            let url_q = format!(
                "https://lrclib.net/api/search?q={}",
                urlencoding::encode(query)
            );
            if let Ok(resp) = self.client.get(&url_q).send().await {
                if let Ok(items) = resp.json::<Vec<RawItem>>().await {
                    results = items;
                }
            }
        } else {
            let url_structured = format!(
                "https://lrclib.net/api/search?track_name={}&artist_name={}",
                urlencoding::encode(&clean_title),
                urlencoding::encode(&clean_artist)
            );
            if let Ok(resp) = self.client.get(&url_structured).send().await {
                if let Ok(items) = resp.json::<Vec<RawItem>>().await {
                    results = items;
                }
            }

            if results.is_empty() {
                let query = if clean_artist.is_empty() {
                    clean_title.clone()
                } else {
                    format!("{} {}", clean_title, clean_artist)
                };
                let url_q = format!(
                    "https://lrclib.net/api/search?q={}",
                    urlencoding::encode(&query)
                );
                if let Ok(resp) = self.client.get(&url_q).send().await {
                    if let Ok(items) = resp.json::<Vec<RawItem>>().await {
                        results = items;
                    }
                }
            }
        }

        let candidates = results
            .into_iter()
            .map(|item| {
                let has_synced = item
                    .synced_lyrics
                    .as_ref()
                    .is_some_and(|s| !s.trim().is_empty());
                LyricsCandidate {
                    id: item.id,
                    track_name: item
                        .track_name
                        .or(item.name)
                        .unwrap_or_else(|| clean_title.clone()),
                    artist_name: item
                        .artist_name
                        .unwrap_or_else(|| clean_artist.to_string()),
                    album_name: item.album_name,
                    duration: item.duration,
                    instrumental: item.instrumental,
                    has_synced,
                }
            })
            .collect();

        Ok(candidates)
    }

    pub async fn fetch_by_id(
        &self,
        id: u64,
        raw_title: Option<String>,
        raw_artist: Option<String>,
    ) -> Result<LyricsData, String> {
        {
            let id_cache = self.id_cache.lock().unwrap_or_else(|e| e.into_inner());
            if let Some(cached) = id_cache.get(&id) {
                return Ok(cached.clone());
            }
        }

        let url = format!("https://lrclib.net/api/get/{}", id);

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawLrclibGet {
            track_name: Option<String>,
            name: Option<String>,
            artist_name: Option<String>,
            duration: Option<f64>,
            synced_lyrics: Option<String>,
            plain_lyrics: Option<String>,
        }

        let resp = self
            .client
            .get(&url)
            .send()
            .await
            .map_err(|e| format!("Failed to fetch lyric ID {}: {}", id, e))?;

        if !resp.status().is_success() {
            return Err(format!("LRCLIB returned status {}", resp.status()));
        }

        let data: RawLrclibGet = resp
            .json()
            .await
            .map_err(|e| format!("Failed to parse lyric JSON: {}", e))?;

        let title = data
            .track_name
            .or(data.name)
            .unwrap_or_else(|| raw_title.unwrap_or_default());
        let artist = data
            .artist_name
            .unwrap_or_else(|| raw_artist.unwrap_or_default());
        let parsed_lines = data
            .synced_lyrics
            .as_deref()
            .map(Self::parse_lrc)
            .unwrap_or_default();

        let lyrics_data = LyricsData {
            title,
            artist,
            duration_ms: data.duration.map(|d| (d * 1000.0) as u64),
            synced_lyrics: data.synced_lyrics,
            plain_lyrics: data.plain_lyrics,
            parsed_lines,
        };

        // Store only in id_cache so user selections never overwrite default_cache
        let mut id_cache = self.id_cache.lock().unwrap_or_else(|e| e.into_inner());
        id_cache.insert(id, lyrics_data.clone());

        Ok(lyrics_data)
    }
}

mod urlencoding {
    pub fn encode(s: &str) -> String {
        let mut encoded = String::new();
        for byte in s.bytes() {
            match byte {
                b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                    encoded.push(byte as char);
                }
                b' ' => encoded.push('+'),
                _ => {
                    encoded.push_str(&format!("%{:02X}", byte));
                }
            }
        }
        encoded
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_clean_title_preserves_artist_brackets() {
        assert_eq!(
            LyricsState::clean_title("Blinding Lights (Official Music Video) [4K]"),
            "Blinding Lights"
        );
        assert_eq!(
            LyricsState::clean_title("Starboy (feat. Daft Punk) [HD]"),
            "Starboy"
        );
        assert_eq!(
            LyricsState::clean_title("Numb (Official Lyric Video)"),
            "Numb"
        );
        assert_eq!(
            LyricsState::clean_title("[Alexandros] - Senkou [Official MV]"),
            "[Alexandros] - Senkou"
        );
    }

    #[test]
    fn test_sanitize_metadata_youtube_topic_and_dashes() {
        let (title, artist) =
            LyricsState::sanitize_metadata("Idol [Official Music Video]", "YOASOBI - Topic");
        assert_eq!(title, "Idol");
        assert_eq!(artist, "YOASOBI");

        let (t2, a2) =
            LyricsState::sanitize_metadata("Adele — Hello (Official Video)", "YouTube");
        assert_eq!(t2, "Hello");
        assert_eq!(a2, "Adele");
    }

    #[test]
    fn test_parse_lrc() {
        let sample = "[00:12.50]Line 1\n[1:05.100]Line 2\n[02:00]Line 3\nInvalid Line";
        let parsed = LyricsState::parse_lrc(sample);
        assert_eq!(parsed.len(), 3);
        assert_eq!(parsed[0].time_ms, 12500);
        assert_eq!(parsed[0].text, "Line 1");
        assert_eq!(parsed[1].time_ms, 65100);
        assert_eq!(parsed[1].text, "Line 2");
        assert_eq!(parsed[2].time_ms, 120000);
        assert_eq!(parsed[2].text, "Line 3");
    }

    #[test]
    fn test_parse_lrc_multi_timestamp_and_instrumental() {
        let sample = "[00:15.20][01:30.40]Chorus <00:15.50>line\n[00:45.00]\n[00:50.00]Verse 2";
        let parsed = LyricsState::parse_lrc(sample);
        assert_eq!(parsed.len(), 4);
        assert_eq!(parsed[0].time_ms, 15200);
        assert_eq!(parsed[0].text, "Chorus line");
        assert_eq!(parsed[1].time_ms, 45000);
        assert_eq!(parsed[1].text, "");
        assert_eq!(parsed[2].time_ms, 50000);
        assert_eq!(parsed[2].text, "Verse 2");
        assert_eq!(parsed[3].time_ms, 90400);
        assert_eq!(parsed[3].text, "Chorus line");
    }

    #[test]
    fn test_parse_lrc_with_offset() {
        let sample_pos = "[offset: 500]\n[00:10.00]Line 1";
        let parsed_pos = LyricsState::parse_lrc(sample_pos);
        assert_eq!(parsed_pos.len(), 1);
        assert_eq!(parsed_pos[0].time_ms, 9500);

        let sample_neg = "[offset:-300]\n[00:10.00]Line 1";
        let parsed_neg = LyricsState::parse_lrc(sample_neg);
        assert_eq!(parsed_neg.len(), 1);
        assert_eq!(parsed_neg[0].time_ms, 10300);
    }

    #[test]
    fn test_lrclib_json_deserialization() {
        let json_data = r#"[
            {
                "id": 12345,
                "name": "Hello",
                "trackName": "Hello",
                "artistName": "Adele",
                "albumName": "25",
                "duration": 296.0,
                "instrumental": false,
                "syncedLyrics": "[00:10.00]Hello"
            }
        ]"#;

        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct RawItemTest {
            id: u64,
            track_name: Option<String>,
            name: Option<String>,
            artist_name: Option<String>,
            album_name: Option<String>,
            duration: Option<f64>,
            #[serde(default)]
            instrumental: bool,
            synced_lyrics: Option<String>,
        }

        let items: Vec<RawItemTest> =
            serde_json::from_str(json_data).expect("deserialization failed");
        let first = items.into_iter().next().expect("item missing");
        assert_eq!(first.id, 12345);
        assert_eq!(first.track_name.or(first.name).as_deref(), Some("Hello"));
        assert_eq!(first.artist_name.as_deref(), Some("Adele"));
        assert_eq!(first.album_name.as_deref(), Some("25"));
        assert_eq!(first.duration, Some(296.0));
        assert!(!first.instrumental);
        assert_eq!(first.synced_lyrics.as_deref(), Some("[00:10.00]Hello"));
    }
}
