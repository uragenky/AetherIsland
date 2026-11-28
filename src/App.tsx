import { useState, useEffect, useRef } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { DynamicIsland } from './components/DynamicIsland';
import {
  SystemMetrics,
  MetricsHistory,
  MediaSessionInfo,
  LyricsData,
} from './types';

export function App() {
  const [metrics, setMetrics] = useState<SystemMetrics>({
    cpu_usage: 0,
    ram_used_bytes: 0,
    ram_total_bytes: 0,
    ram_percentage: 0,
    gpu_usage: null,
    battery_percentage: null,
    is_charging: false,
    net_download_kbps: 0,
    net_upload_kbps: 0,
  });

  const [metricsHistory, setMetricsHistory] = useState<MetricsHistory>({
    cpu: [],
    ram: [],
    gpu: [],
  });

  const [media, setMedia] = useState<MediaSessionInfo>({
    has_media: false,
    title: '',
    artist: '',
    album: '',
    cover_url: null,
    is_playing: false,
    position_ms: 0,
    duration_ms: 0,
    can_seek: false,
  });

  const [lyricsData, setLyricsData] = useState<LyricsData | null>(null);
  const [isLyricsLoading, setIsLyricsLoading] = useState(false);
  const lastTrackKey = useRef<string>('');
  const lastFetchedDurSecs = useRef<number | undefined>(undefined);
  const lastExplicitSeekAtRef = useRef<number>(0);

  const pushMetricsSample = (m: SystemMetrics) => {
    setMetrics(m);
    setMetricsHistory((prev) => ({
      cpu: [...prev.cpu.slice(-11), m.cpu_usage],
      ram: [...prev.ram.slice(-11), m.ram_percentage],
      gpu:
        m.gpu_usage !== undefined && m.gpu_usage !== null
          ? [...prev.gpu.slice(-11), m.gpu_usage]
          : prev.gpu,
    }));
  };

  // Initial fetch and Tauri event listeners
  useEffect(() => {
    invoke<SystemMetrics>('get_system_metrics')
      .then(pushMetricsSample)
      .catch(() => {});

    invoke<MediaSessionInfo>('get_media_info')
      .then((m) => setMedia(m))
      .catch(() => {});

    const unlistenMetrics = listen<SystemMetrics>('system-metrics', (event) => {
      pushMetricsSample(event.payload);
    });

    const unlistenMedia = listen<MediaSessionInfo>('media-status', (event) => {
      setMedia((prev) => {
        const incoming = event.payload;
        const sameTrack = incoming.title === prev.title && incoming.artist === prev.artist;

        if (!sameTrack || !incoming.has_media) {
          return incoming;
        }

        const recentSeek = performance.now() - lastExplicitSeekAtRef.current < 1000;
        if (!recentSeek && incoming.is_playing && prev.is_playing && prev.position_ms > 500) {
          const drift = Math.abs(incoming.position_ms - prev.position_ms);
          if (drift < 850 && incoming.position_ms > 0) {
            return {
              ...incoming,
              position_ms: prev.position_ms,
              duration_ms: incoming.duration_ms > 0 ? incoming.duration_ms : prev.duration_ms,
            };
          }
        }

        return {
          ...incoming,
          duration_ms: incoming.duration_ms > 0 ? incoming.duration_ms : prev.duration_ms,
        };
      });
    });

    return () => {
      unlistenMetrics.then((f) => f());
      unlistenMedia.then((f) => f());
    };
  }, []);

  // Fetch lyrics whenever track changes (or duration arrives after initial metadata)
  useEffect(() => {
    if (!media.has_media || !media.title) {
      lastTrackKey.current = '';
      lastFetchedDurSecs.current = undefined;
      setLyricsData(null);
      setIsLyricsLoading(false);
      return;
    }

    const currentKey = `${media.artist}::${media.title}`;
    const durationSecs = media.duration_ms > 0 ? Math.floor(media.duration_ms / 1000) : undefined;
    const isSameTrack = lastTrackKey.current === currentKey;

    // Allow one retry if track originally lacked duration and synced lyrics weren't found yet
    const shouldRetryWithDuration =
      isSameTrack &&
      lastFetchedDurSecs.current === undefined &&
      durationSecs !== undefined &&
      (!lyricsData || lyricsData.parsed_lines.length === 0);

    if (isSameTrack && !shouldRetryWithDuration) {
      return;
    }

    lastTrackKey.current = currentKey;
    lastFetchedDurSecs.current = durationSecs;
    setIsLyricsLoading(true);

    const artistClean = (media.artist || '').trim().toLowerCase();
    const titleClean = (media.title || '').trim().toLowerCase();
    const prefKey = `custom_lyrics_${artistClean}_${titleClean}`;
    const savedIdStr = localStorage.getItem(prefKey);
    const savedId = savedIdStr ? parseInt(savedIdStr, 10) : null;

    const lyricsPromise = savedId
      ? invoke<LyricsData>('get_lyrics_by_id', {
          id: savedId,
          title: media.title,
          artist: media.artist,
        }).catch(() =>
          invoke<LyricsData>('get_lyrics', {
            title: media.title,
            artist: media.artist,
            durationSecs,
          })
        )
      : invoke<LyricsData>('get_lyrics', {
          title: media.title,
          artist: media.artist,
          durationSecs,
        });

    lyricsPromise
      .then((data) => {
        if (lastTrackKey.current !== currentKey) return;
        setLyricsData(data);
        if (data.duration_ms && data.duration_ms > 0) {
          setMedia((prev) => ({
            ...prev,
            duration_ms: prev.duration_ms > 0 ? prev.duration_ms : data.duration_ms!,
          }));
        }
      })
      .catch(() => {
        if (lastTrackKey.current !== currentKey) return;
        setLyricsData({
          title: media.title,
          artist: media.artist,
          synced_lyrics: null,
          plain_lyrics: null,
          parsed_lines: [],
        });
      })
      .finally(() => {
        if (lastTrackKey.current === currentKey) {
          setIsLyricsLoading(false);
        }
      });
  }, [media.has_media, media.title, media.artist, media.duration_ms]);

  // High-precision local micro-clock (100ms delta based on performance.now)
  useEffect(() => {
    if (!media.is_playing) return;
    let lastTime = performance.now();
    const interval = setInterval(() => {
      const now = performance.now();
      const deltaMs = Math.round(now - lastTime);
      lastTime = now;

      setMedia((prev) => {
        if (!prev.is_playing) return prev;
        const nextPos = prev.position_ms + deltaMs;
        const maxPos = prev.duration_ms > 0 ? prev.duration_ms : Infinity;
        return {
          ...prev,
          position_ms: Math.min(nextPos, maxPos),
        };
      });
    }, 100);
    return () => clearInterval(interval);
  }, [media.is_playing, media.duration_ms]);

  // Media Controls handlers
  const handlePlayPause = async () => {
    try {
      const updated = await invoke<MediaSessionInfo>('media_play_pause');
      setMedia(updated);
    } catch {
      setMedia((prev) => ({ ...prev, is_playing: !prev.is_playing }));
    }
  };

  const handleNext = async () => {
    lastExplicitSeekAtRef.current = performance.now();
    try {
      const updated = await invoke<MediaSessionInfo>('media_skip_next');
      setMedia(updated);
    } catch {}
  };

  const handlePrev = async () => {
    lastExplicitSeekAtRef.current = performance.now();
    try {
      const updated = await invoke<MediaSessionInfo>('media_skip_previous');
      setMedia(updated);
    } catch {}
  };

  const handleSeek = async (positionMs: number) => {
    lastExplicitSeekAtRef.current = performance.now();
    try {
      const updated = await invoke<MediaSessionInfo>('media_seek', { positionMs });
      setMedia(updated);
    } catch {
      // Seek failed - do not mutate position to keep lyrics synchronized
    }
  };

  return (
    <main className="w-screen h-screen bg-transparent overflow-hidden">
      <DynamicIsland
        metrics={metrics}
        metricsHistory={metricsHistory}
        media={media}
        lyricsData={lyricsData}
        isLyricsLoading={isLyricsLoading}
        onPlayPause={handlePlayPause}
        onNext={handleNext}
        onPrev={handlePrev}
        onSeek={handleSeek}
        onLyricsChange={(data) => setLyricsData(data)}
      />
    </main>
  );
}

export default App;
