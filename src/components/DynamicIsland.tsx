import React, { useState, useEffect, useRef, useMemo } from 'react';
import { motion, AnimatePresence } from 'framer-motion';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { EyesCompanion } from './EyesCompanion';
import { MediaController } from './MediaController';
import { SyncedLyricsView } from './SyncedLyricsView';
import { SystemDashboard } from './SystemDashboard';
import {
  AmbientLyrics,
  AMBIENT_LYRICS_GAP,
  AMBIENT_LYRICS_HEIGHT,
} from './AmbientLyrics';
import {
  IslandMode,
  SystemMetrics,
  MetricsHistory,
  MediaSessionInfo,
  LyricsData,
  VisibleStatsConfig,
  DEFAULT_VISIBLE_STATS,
} from '../types';
import {
  Activity,
  Music2,
  Disc,
  Ghost,
  Minimize2,
  Cpu,
  MemoryStick,
  Gpu,
  ArrowDown,
  ArrowUp,
  BatteryCharging,
  BatteryFull,
  BatteryMedium,
  BatteryLow,
  Mic2,
  Play,
  Pause,
  SkipBack,
  SkipForward,
  Volume2,
} from 'lucide-react';
import { hasNonLatinScript, transliterateText } from '../utils/transliterate';
import { formatSpeed, calculateStatsWidth } from '../utils/islandLayout';

const COMPACT_HEIGHT = 38;
const AMBIENT_DOCKED_HEIGHT = COMPACT_HEIGHT + AMBIENT_LYRICS_GAP + AMBIENT_LYRICS_HEIGHT;
const AMBIENT_FLOATING_HEIGHT =
  COMPACT_HEIGHT + (AMBIENT_LYRICS_GAP + AMBIENT_LYRICS_HEIGHT) * 2;

interface DynamicIslandProps {
  metrics: SystemMetrics;
  metricsHistory: MetricsHistory;
  media: MediaSessionInfo;
  lyricsData: LyricsData | null;
  isLyricsLoading: boolean;
  onPlayPause: () => void;
  onNext: () => void;
  onPrev: () => void;
  onSeek: (posMs: number) => void;
  onLyricsChange?: (data: LyricsData) => void;
}

export const DynamicIsland: React.FC<DynamicIslandProps> = ({
  metrics,
  metricsHistory,
  media,
  lyricsData,
  isLyricsLoading,
  onPlayPause,
  onNext,
  onPrev,
  onSeek,
  onLyricsChange,
}) => {
  const [mode, setMode] = useState<IslandMode>('compact');
  const [activeTab, setActiveTab] = useState<'media' | 'system'>('media');
  const [dockStatus, setDockStatus] = useState<'top' | 'bottom' | 'floating'>('top');
  const [showIdleStats, setShowIdleStats] = useState(false);
  const [isDragging, setIsDragging] = useState(false);
  const isDraggingRef = useRef(false);

  const isDockTop = dockStatus === 'top';
  const isDockBottom = dockStatus === 'bottom';
  const isFloating = !isDockTop && !isDockBottom;
  const [volumeFeedback, setVolumeFeedback] = useState<'up' | 'down' | null>(null);
  const volumeTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const resizeDelayTimerRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const prevModeRef = useRef<IslandMode>('compact');
  const lastWheelTimeRef = useRef<number>(0);
  const wheelDeltaAccumRef = useRef<number>(0);

  const [visibleStats, setVisibleStats] = useState<VisibleStatsConfig>(() => {
    try {
      const saved = localStorage.getItem('aether_visible_stats');
      if (saved) {
        return { ...DEFAULT_VISIBLE_STATS, ...JSON.parse(saved) };
      }
    } catch {}
    return DEFAULT_VISIBLE_STATS;
  });

  // Persistent Transparent / Ghost mode
  const [isTransparentMode, setIsTransparentMode] = useState<boolean>(() => {
    try {
      return localStorage.getItem('aether_transparent_mode') === 'true';
    } catch {
      return false;
    }
  });
  const [isAltHeld, setIsAltHeld] = useState<boolean>(false);

  // Persistent Ambient Lyrics preference (Ghost Mode only)
  const [showAmbientLyrics, setShowAmbientLyrics] = useState<boolean>(() => {
    try {
      return localStorage.getItem('aether_ambient_lyrics') === 'true';
    } catch {
      return false;
    }
  });

  const showAmbientLyricsRef = useRef(showAmbientLyrics);
  showAmbientLyricsRef.current = showAmbientLyrics;
  const visibleStatsRef = useRef(visibleStats);
  visibleStatsRef.current = visibleStats;
  const isTransparentRef = useRef(isTransparentMode);
  isTransparentRef.current = isTransparentMode;

  const handleToggleStat = (key: keyof VisibleStatsConfig) => {
    setVisibleStats((prev) => {
      const next = { ...prev, [key]: !prev[key] };
      try {
        localStorage.setItem('aether_visible_stats', JSON.stringify(next));
      } catch {}
      return next;
    });
  };

  const isMediaActive = Boolean(media.has_media);
  const hasSyncedLyrics = Boolean(
    lyricsData?.parsed_lines?.some((l) => l.text.trim().length > 0)
  );
  const hasAnyLyrics = Boolean(hasSyncedLyrics || lyricsData?.plain_lyrics?.trim());
  const hasBattery = metrics.battery_percentage !== undefined && metrics.battery_percentage !== null;
  const hasVisibleStatItems =
    visibleStats.cpu ||
    visibleStats.ram ||
    visibleStats.gpu ||
    (visibleStats.battery && hasBattery) ||
    visibleStats.net;

  const isAmbientLyricsVisible =
    isTransparentMode &&
    mode === 'compact' &&
    isMediaActive &&
    hasSyncedLyrics &&
    showAmbientLyrics;

  const ambientAnchorTop = isAmbientLyricsVisible && dockStatus === 'top';
  const ambientAnchorBottom = isAmbientLyricsVisible && dockStatus === 'bottom';
  const anchorTop = isDockTop || ambientAnchorTop;
  const anchorBottom = isDockBottom || ambientAnchorBottom;

  const statsWidth = useMemo(
    () => calculateStatsWidth(visibleStats, hasBattery),
    [visibleStats, hasBattery]
  );

  // Exit lyrics view automatically if the media player closes
  useEffect(() => {
    if (!isMediaActive && mode === 'lyrics') {
      setMode('compact');
    }
  }, [isMediaActive, mode]);

  // Listen to real-time window movement, edge snap state & menu events from Tauri backend
  useEffect(() => {
    invoke<string>('get_dock_status')
      .then((status) => {
        if (status === 'top' || status === 'bottom' || status === 'floating') {
          setDockStatus(status);
        }
      })
      .catch(() => setDockStatus('top'));

    const unlistenSnap = listen<string>('edge-snap-status', (event) => {
      const payload = event.payload;
      if (payload === 'top' || payload === 'bottom' || payload === 'floating') {
        setDockStatus(payload);
      }
    });

    const unlistenDashboard = listen('menu-toggle-dashboard', () => {
      setMode((prev) => (prev === 'compact' ? 'expanded' : 'compact'));
    });

    const unlistenStats = listen('menu-toggle-stats', () => {
      setShowIdleStats((prev) => !prev);
    });

    const unlistenMenuStat = listen<string>('menu-toggle-stat', (event) => {
      const statKey = event.payload as keyof VisibleStatsConfig;
      if (statKey && ['cpu', 'ram', 'gpu', 'battery', 'net'].includes(statKey)) {
        handleToggleStat(statKey);
      }
    });

    const unlistenGhost = listen('menu-toggle-ghost', () => {
      setIsTransparentMode((prev) => !prev);
    });

    const unlistenAmbient = listen('menu-toggle-ambient', () => {
      setShowAmbientLyrics((prev) => !prev);
    });

    const unlistenAlt = listen<boolean>('ghost-alt-state', (event) => {
      setIsAltHeld(Boolean(event.payload));
    });

    return () => {
      unlistenSnap.then((f) => f());
      unlistenDashboard.then((f) => f());
      unlistenStats.then((f) => f());
      unlistenMenuStat.then((f) => f());
      unlistenGhost.then((f) => f());
      unlistenAmbient.then((f) => f());
      unlistenAlt.then((f) => f());
    };
  }, []);

  // Cleanup timers on unmount
  useEffect(() => {
    return () => {
      if (volumeTimerRef.current) clearTimeout(volumeTimerRef.current);
      if (resizeDelayTimerRef.current) clearTimeout(resizeDelayTimerRef.current);
    };
  }, []);

  // Sync transparent mode with persistent storage and native OS backend
  useEffect(() => {
    try {
      localStorage.setItem('aether_transparent_mode', String(isTransparentMode));
    } catch {}
    setIsHovered(false);
    invoke('set_transparent_mode', { enabled: isTransparentMode }).catch(() => {});
  }, [isTransparentMode]);

  // Persist Ambient Lyrics preference
  useEffect(() => {
    try {
      localStorage.setItem('aether_ambient_lyrics', String(showAmbientLyrics));
    } catch {}
  }, [showAmbientLyrics]);

  // Keep expanded / lyrics views interactable without requiring Alt hold
  useEffect(() => {
    invoke('set_interactive_override', { active: mode !== 'compact' }).catch(() => {});
  }, [mode]);

  // Dynamically resize OS native window when layout changes (never mid-drag!)
  useEffect(() => {
    if (isDraggingRef.current) return;

    if (resizeDelayTimerRef.current) {
      clearTimeout(resizeDelayTimerRef.current);
      resizeDelayTimerRef.current = null;
    }

    const isCollapsing = prevModeRef.current !== 'compact' && mode === 'compact';
    prevModeRef.current = mode;

    const applySize = async () => {
      if (isDraggingRef.current) return;
      try {
        const isDocked = dockStatus === 'top' || dockStatus === 'bottom';
        const earBuffer = isDocked ? 30.0 : 0.0;
        if (mode === 'compact') {
          if (isAmbientLyricsVisible) {
            const height = isDocked ? AMBIENT_DOCKED_HEIGHT : AMBIENT_FLOATING_HEIGHT;
            await invoke('set_island_window_size', {
              width: 370.0 + earBuffer,
              height,
              yOffset: 0.0,
            });
          } else if (isMediaActive) {
            await invoke('set_island_window_size', {
              width: 370.0 + earBuffer,
              height: COMPACT_HEIGHT,
              yOffset: 0.0,
            });
          } else if (showIdleStats && hasVisibleStatItems) {
            await invoke('set_island_window_size', {
              width: statsWidth + earBuffer,
              height: COMPACT_HEIGHT,
              yOffset: 0.0,
            });
          } else {
            await invoke('set_island_window_size', {
              width: 84.0 + earBuffer,
              height: COMPACT_HEIGHT,
              yOffset: 0.0,
            });
          }
        } else {
          await invoke('set_island_window_size', {
            width: 430.0 + earBuffer,
            height: 276.0,
            yOffset: 0.0,
          });
        }
      } catch {
        // Ignored in non-windowed environments
      }
    };

    if (isCollapsing) {
      // Allow Framer Motion spring shrink to finish before shrinking OS window bounds
      resizeDelayTimerRef.current = setTimeout(() => {
        resizeDelayTimerRef.current = null;
        applySize();
      }, 240);
    } else {
      applySize();
    }
  }, [
    mode,
    isMediaActive,
    showIdleStats,
    hasVisibleStatItems,
    statsWidth,
    dockStatus,
    isAmbientLyricsVisible,
  ]);

  const toggleExpand = () => {
    setMode((prev) => (prev === 'compact' ? 'expanded' : 'compact'));
  };

  // Drag threshold handler to avoid swallowing clicks and double-clicks
  const dragStartRef = useRef<{ x: number; y: number; isDown: boolean } | null>(null);

  const handlePointerDown = (e: React.PointerEvent) => {
    if (e.button === 1) {
      e.preventDefault();
      if (isMediaActive) {
        onPlayPause();
      } else {
        invoke('toggle_mute').catch(() => {});
      }
      return;
    }

    if (e.button === 0) {
      invoke('force_topmost').catch(() => {});
      dragStartRef.current = { x: e.screenX, y: e.screenY, isDown: true };
    }
  };

  const handlePointerMove = (e: React.PointerEvent) => {
    if (dragStartRef.current && dragStartRef.current.isDown) {
      const dist = Math.hypot(e.screenX - dragStartRef.current.x, e.screenY - dragStartRef.current.y);
      if (dist > 5) {
        dragStartRef.current.isDown = false;
        isDraggingRef.current = true;
        setIsDragging(true);
        invoke<string>('start_window_drag')
          .then((status) => {
            if (status === 'top' || status === 'bottom' || status === 'floating') {
              setDockStatus(status);
            }
          })
          .catch(() => {})
          .finally(() => {
            isDraggingRef.current = false;
            setIsDragging(false);
          });
      }
    }
  };

  // Mouse wheel volume scrubber on compact pill with threshold throttling
  const handleWheel = (e: React.WheelEvent) => {
    if (mode === 'compact') {
      wheelDeltaAccumRef.current += e.deltaY;
      const now = performance.now();
      if (now - lastWheelTimeRef.current < 90 && Math.abs(wheelDeltaAccumRef.current) < 40) {
        return;
      }
      if (Math.abs(wheelDeltaAccumRef.current) < 12) {
        return;
      }
      const steps = wheelDeltaAccumRef.current < 0 ? 1 : -1;
      wheelDeltaAccumRef.current = 0;
      lastWheelTimeRef.current = now;
      invoke('change_volume', { steps }).catch(() => {});
      setVolumeFeedback(steps > 0 ? 'up' : 'down');
      if (volumeTimerRef.current) clearTimeout(volumeTimerRef.current);
      volumeTimerRef.current = setTimeout(() => {
        setVolumeFeedback(null);
      }, 850);
    }
  };

  const handlePointerUp = () => {
    if (dragStartRef.current) {
      dragStartRef.current.isDown = false;
    }
  };

  // Fallback snap only if pointer pressed without entering native start_window_drag
  useEffect(() => {
    const handleGlobalRelease = () => {
      if (dragStartRef.current?.isDown) {
        dragStartRef.current.isDown = false;
      }
    };
    window.addEventListener('pointerup', handleGlobalRelease);
    window.addEventListener('mouseup', handleGlobalRelease);
    return () => {
      window.removeEventListener('pointerup', handleGlobalRelease);
      window.removeEventListener('mouseup', handleGlobalRelease);
    };
  }, []);

  const displayTrack = media.title
    ? `${media.title}${media.artist ? ` — ${media.artist}` : ''}`
    : 'No Track Playing';

  const romajiTrack = useMemo(
    () => (hasNonLatinScript(displayTrack) ? transliterateText(displayTrack) : null),
    [displayTrack]
  );

  const [isHovered, setIsHovered] = useState(false);

  const effectiveHovered = isTransparentMode
    ? mode === 'compact'
      ? isAltHeld
      : isHovered
    : isHovered;

  const compactStatsActive = showIdleStats && hasVisibleStatItems;
  const pillWidth =
    mode === 'compact'
      ? isMediaActive
        ? 370
        : compactStatsActive
        ? statsWidth
        : 84
      : 430;
  const pillHeight = mode === 'compact' ? COMPACT_HEIGHT : 276;

  // Compact Ghost stays 100% transparent content-only; Expanded/Lyrics Ghost uses a readable dark scrim
  const pillBgColor = isTransparentMode
    ? mode === 'compact'
      ? 'transparent'
      : 'rgba(10, 12, 16, 0.72)'
    : '#000000';

  const ghostTextShadow =
    isTransparentMode && mode === 'compact'
      ? isAltHeld
        ? '0 1px 2px rgba(0,0,0,0.9), 0 0 8px rgba(56,189,248,0.55)'
        : '0 1px 2px rgba(0,0,0,0.9), 0 0 6px rgba(0,0,0,0.5)'
      : 'none';

  const floatingOutlineColor = isMediaActive
    ? effectiveHovered
      ? 'rgba(56, 189, 248, 0.75)'
      : 'rgba(56, 189, 248, 0.42)'
    : metrics.cpu_usage > 80
    ? effectiveHovered
      ? 'rgba(251, 113, 133, 0.75)'
      : 'rgba(251, 113, 133, 0.42)'
    : effectiveHovered
    ? 'rgba(255, 255, 255, 0.55)'
    : 'rgba(255, 255, 255, 0.30)';

  const showDockedOutline = effectiveHovered || metrics.cpu_usage > 80;
  const dockedStrokeColor = showDockedOutline
    ? metrics.cpu_usage > 80
      ? 'rgba(251, 113, 133, 0.65)'
      : isMediaActive
      ? 'rgba(56, 189, 248, 0.65)'
      : 'rgba(255, 255, 255, 0.45)'
    : 'transparent';

  // Continuous symmetric vector path for docked modes (ears + body silhouette)
  const dockedPath = useMemo(() => {
    if (isFloating) return '';
    const r = mode === 'compact' ? 19 : 24;
    const wingW = 14;
    const wingH = 10;
    const w = pillWidth;
    const h = pillHeight;

    if (isDockTop) {
      return [
        `M ${-wingW} 0`,
        `C ${-wingW * 0.45} 0 0.5 ${wingH * 0.45} 0.5 ${wingH}`,
        `L 0.5 ${h - r}`,
        `A ${r - 0.5} ${r - 0.5} 0 0 0 ${r} ${h - 0.5}`,
        `L ${w - r} ${h - 0.5}`,
        `A ${r - 0.5} ${r - 0.5} 0 0 0 ${w - 0.5} ${h - r}`,
        `L ${w - 0.5} ${wingH}`,
        `C ${w - 0.5} ${wingH * 0.45} ${w + wingW * 0.45} 0 ${w + wingW} 0`,
      ].join(' ');
    }

    if (isDockBottom) {
      return [
        `M ${-wingW} ${h}`,
        `C ${-wingW * 0.45} ${h} 0.5 ${h - wingH * 0.45} 0.5 ${h - wingH}`,
        `L 0.5 ${r}`,
        `A ${r - 0.5} ${r - 0.5} 0 0 1 ${r} 0.5`,
        `L ${w - r} 0.5`,
        `A ${r - 0.5} ${r - 0.5} 0 0 1 ${w - 0.5} ${r}`,
        `L ${w - 0.5} ${h - wingH}`,
        `C ${w - 0.5} ${h - wingH * 0.45} ${w + wingW * 0.45} ${h} ${w + wingW} ${h}`,
      ].join(' ');
    }

    return '';
  }, [pillWidth, pillHeight, isDockTop, isDockBottom, isFloating, mode]);

  const showEarWings = !isFloating && (!isTransparentMode || mode !== 'compact');
  const shouldMarquee = displayTrack.length > 24;

  return (
    <div
      className={`fixed inset-0 flex justify-center ${
        anchorBottom ? 'items-end' : anchorTop ? 'items-start' : 'items-center'
      } select-none pointer-events-none`}
    >
      <motion.div
        layout
        transition={{
          type: 'spring',
          stiffness: 300,
          damping: 26,
          mass: 0.8,
        }}
        onWheel={handleWheel}
        onContextMenu={(e) => {
          e.preventDefault();
          e.stopPropagation();
          invoke('show_context_menu', {
            config: visibleStatsRef.current,
            transparentMode: isTransparentRef.current,
            ambientLyrics: showAmbientLyricsRef.current,
          }).catch(() => {});
        }}
        onPointerEnter={() => {
          if (isTransparentMode && !isAltHeld && mode === 'compact') {
            return;
          }
          setIsHovered(true);
          invoke('force_topmost').catch(() => {});
        }}
        onPointerLeave={() => {
          setIsHovered(false);
        }}
        style={{
          backgroundColor: pillBgColor,
          backdropFilter: isTransparentMode && mode !== 'compact' ? 'blur(12px)' : undefined,
          WebkitBackdropFilter: isTransparentMode && mode !== 'compact' ? 'blur(12px)' : undefined,
          width: `${pillWidth}px`,
          height: `${pillHeight}px`,
          border:
            isFloating && (!isTransparentMode || mode !== 'compact')
              ? `1px solid ${
                  isTransparentMode ? 'rgba(255, 255, 255, 0.16)' : floatingOutlineColor
                }`
              : 'none',
          borderTopLeftRadius: isDockTop
            ? '0px'
            : mode === 'compact'
            ? isDockBottom
              ? '19px'
              : '9999px'
            : '24px',
          borderTopRightRadius: isDockTop
            ? '0px'
            : mode === 'compact'
            ? isDockBottom
              ? '19px'
              : '9999px'
            : '24px',
          borderBottomLeftRadius: isDockBottom
            ? '0px'
            : mode === 'compact'
            ? isDockTop
              ? '19px'
              : '9999px'
            : '24px',
          borderBottomRightRadius: isDockBottom
            ? '0px'
            : mode === 'compact'
            ? isDockTop
              ? '19px'
              : '9999px'
            : '24px',
          textShadow: ghostTextShadow,
          boxShadow:
            isTransparentMode && mode === 'compact'
              ? 'none'
              : metrics.cpu_usage > 80
              ? 'inset 0 0 16px rgba(251, 113, 133, 0.18)'
              : isMediaActive && mode === 'compact'
              ? 'inset 0 0 16px rgba(56, 189, 248, 0.14)'
              : effectiveHovered
              ? 'inset 0 0 12px rgba(255, 255, 255, 0.08)'
              : 'none',
        }}
        className={`relative pointer-events-auto ${
          isTransparentMode ? '' : 'bg-black'
        } flex items-center justify-center select-none`}
      >
        {/* Outward Concave Ear Wings (Docked only) */}
        {showEarWings && (
          <>
            {isDockTop && (
              <>
                <svg
                  className="absolute -left-[14px] top-0 pointer-events-none select-none z-0"
                  width="16"
                  height="10"
                  viewBox="0 0 16 10"
                  fill="none"
                >
                  <path d="M 0 0 C 7.7 0 14 4.5 14 10 L 16 10 L 16 0 Z" fill={pillBgColor} />
                </svg>
                <svg
                  className="absolute -right-[14px] top-0 pointer-events-none select-none z-0"
                  width="16"
                  height="10"
                  viewBox="0 0 16 10"
                  fill="none"
                >
                  <path d="M 0 0 L 0 10 L 2 10 C 2 4.5 8.3 0 16 0 Z" fill={pillBgColor} />
                </svg>
              </>
            )}
            {isDockBottom && (
              <>
                <svg
                  className="absolute -left-[14px] bottom-0 pointer-events-none select-none z-0"
                  width="16"
                  height="10"
                  viewBox="0 0 16 10"
                  fill="none"
                >
                  <path d="M 0 10 C 7.7 10 14 5.5 14 0 L 16 0 L 16 10 Z" fill={pillBgColor} />
                </svg>
                <svg
                  className="absolute -right-[14px] bottom-0 pointer-events-none select-none z-0"
                  width="16"
                  height="10"
                  viewBox="0 0 16 10"
                  fill="none"
                >
                  <path d="M 0 10 L 0 0 L 2 0 C 2 5.5 8.3 10 16 10 Z" fill={pillBgColor} />
                </svg>
              </>
            )}

            {/* Seamless Notch Perimeter Stroke */}
            <svg
              className="absolute inset-0 pointer-events-none select-none z-0"
              style={{ overflow: 'visible', width: `${pillWidth}px`, height: `${pillHeight}px` }}
            >
              <path
                d={dockedPath}
                fill="none"
                stroke={dockedStrokeColor}
                strokeWidth="1"
                strokeLinecap="round"
                strokeLinejoin="round"
                style={{ transition: 'stroke 0.25s ease' }}
              />
            </svg>
          </>
        )}

        {/* Temporary Volume Feedback Overlay */}
        <AnimatePresence>
          {volumeFeedback && mode === 'compact' && (
            <motion.div
              initial={{ opacity: 0, scale: 0.88 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.88 }}
              transition={{ duration: 0.12 }}
              className="absolute inset-0 rounded-full flex items-center justify-center gap-1.5 text-cyan-300 text-xs font-medium z-50 pointer-events-none bg-black/88 border border-cyan-500/40 backdrop-blur-sm"
            >
              <Volume2 className="w-3.5 h-3.5 text-cyan-400" />
              <span className="font-mono text-[11px] tracking-wide">
                {volumeFeedback === 'up' ? 'Volume +' : 'Volume -'}
              </span>
            </motion.div>
          )}
        </AnimatePresence>

        {/* COMPACT & EXPANDED VIEWS */}
        <AnimatePresence mode="wait" initial={false}>
          {mode === 'compact' ? (
            isMediaActive ? (
              <motion.div
                key="compact-media"
                initial={{ opacity: 0, scale: 0.96 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.96 }}
                transition={{ duration: 0.18, ease: [0.16, 1, 0.3, 1] }}
                className="relative z-10 flex items-center justify-between w-full h-full gap-1.5 px-3 py-1"
              >
                {/* Eyes Companion (Left) */}
                <div
                  className="flex items-center flex-shrink-0 cursor-pointer"
                  title="Double-click to expand dashboard"
                >
                  <EyesCompanion
                    mood="idle"
                    isMusicPlaying={media.is_playing}
                    cpuUsage={metrics.cpu_usage}
                    isCharging={metrics.is_charging}
                    isDragging={isDragging}
                    size="small"
                    onDoubleClick={toggleExpand}
                  />
                </div>

                {/* Lyrics Icon Button (Opens Synced Lyrics consistently) */}
                {hasAnyLyrics && (
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      setMode('lyrics');
                    }}
                    className="relative p-1 rounded-full transition-all cursor-pointer flex-shrink-0 text-cyan-400 hover:text-white hover:bg-cyan-500/20"
                    title="Lyrics Available — Click to view Live Lyrics"
                  >
                    <Mic2 className="w-3.5 h-3.5 drop-shadow-[0_0_6px_rgba(6,182,212,0.8)]" />
                    {hasSyncedLyrics && (
                      <span className="absolute -top-0.5 -right-0.5 w-1.5 h-1.5 bg-cyan-400 rounded-full animate-pulse shadow-[0_0_4px_#22d3ee]" />
                    )}
                  </button>
                )}

                {/* Middle Content (Draggable Area, Double-Click to Expand Dashboard) */}
                <div
                  onPointerDown={handlePointerDown}
                  onPointerMove={handlePointerMove}
                  onPointerUp={handlePointerUp}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    toggleExpand();
                  }}
                  className="flex-1 min-w-0 flex items-center justify-center px-1 overflow-hidden cursor-grab active:cursor-grabbing"
                  title={romajiTrack ? `${displayTrack} (${romajiTrack})` : displayTrack}
                >
                  <div className="max-w-full overflow-hidden whitespace-nowrap text-xs pointer-events-none">
                    <span
                      className={`text-cyan-300 font-medium text-[11px] ${
                        shouldMarquee ? 'animate-aether-marquee' : 'truncate block'
                      }`}
                    >
                      {displayTrack}
                    </span>
                  </div>
                </div>

                {/* Compact Media Transport Controls */}
                <div className="flex items-center gap-0.5 flex-shrink-0">
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onPrev();
                    }}
                    className="p-1 text-cyan-400 hover:text-cyan-200 transition-colors cursor-pointer"
                    title="Previous Track"
                  >
                    <SkipBack className="w-3 h-3" />
                  </button>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onPlayPause();
                    }}
                    className="p-1 text-cyan-300 hover:text-white transition-colors cursor-pointer"
                    title={media.is_playing ? 'Pause' : 'Play'}
                  >
                    {media.is_playing ? (
                      <Pause className="w-3.5 h-3.5" />
                    ) : (
                      <Play className="w-3.5 h-3.5" />
                    )}
                  </button>
                  <button
                    onClick={(e) => {
                      e.stopPropagation();
                      onNext();
                    }}
                    className="p-1 text-cyan-400 hover:text-cyan-200 transition-colors cursor-pointer"
                    title="Next Track"
                  >
                    <SkipForward className="w-3 h-3" />
                  </button>
                </div>

                {/* Right Mini Audio Visualizer */}
                <div
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    toggleExpand();
                  }}
                  className="flex items-center gap-0.5 h-3 cursor-pointer flex-shrink-0"
                  title="Double-click to expand dashboard"
                >
                  <motion.div
                    animate={
                      media.is_playing ? { height: ['4px', '13px', '6px'] } : { height: '3px' }
                    }
                    transition={{ repeat: Infinity, duration: 0.55 }}
                    className="w-0.5 bg-cyan-400 rounded-full"
                  />
                  <motion.div
                    animate={
                      media.is_playing ? { height: ['12px', '5px', '14px'] } : { height: '3px' }
                    }
                    transition={{ repeat: Infinity, duration: 0.45, delay: 0.1 }}
                    className="w-0.5 bg-sky-400 rounded-full"
                  />
                  <motion.div
                    animate={
                      media.is_playing ? { height: ['5px', '14px', '4px'] } : { height: '3px' }
                    }
                    transition={{ repeat: Infinity, duration: 0.65, delay: 0.2 }}
                    className="w-0.5 bg-blue-400 rounded-full"
                  />
                </div>
              </motion.div>
            ) : compactStatsActive ? (
              /* IDLE STATS MODE: THE PARTITIONED HUD (CONCEPT A) */
              <motion.div
                key="compact-stats"
                initial={{ opacity: 0, scale: 0.96 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.96 }}
                transition={{ duration: 0.18, ease: [0.16, 1, 0.3, 1] }}
                className="relative z-10 flex items-center w-full h-full py-1 box-border"
                style={{
                  paddingLeft: '12px',
                  paddingRight: '12.5px',
                }}
              >
                <div
                  className="flex items-center justify-center flex-shrink-0 cursor-pointer w-[36px]"
                  title="Double-click eye to hide stats, stroke to pet, click to wink"
                >
                  <EyesCompanion
                    mood="idle"
                    isMusicPlaying={false}
                    cpuUsage={metrics.cpu_usage}
                    isCharging={metrics.is_charging}
                    isDragging={isDragging}
                    size="small"
                    onDoubleClick={() => setShowIdleStats(false)}
                  />
                </div>

                {/* Micro Vertical Hairline Partition */}
                <div
                  style={{
                    width: '1.5px',
                    height: '18px',
                    backgroundColor: isTransparentMode
                      ? 'rgba(255, 255, 255, 0.22)'
                      : 'rgba(255, 255, 255, 0.45)',
                    boxShadow: isTransparentMode
                      ? 'none'
                      : '0 0 4px rgba(255, 255, 255, 0.25)',
                    borderRadius: '9999px',
                    marginLeft: '10px',
                    marginRight: '10px',
                    flexShrink: 0,
                  }}
                  aria-hidden="true"
                />

                {/* Hardware Stats HUD */}
                <div
                  onPointerDown={handlePointerDown}
                  onPointerMove={handlePointerMove}
                  onPointerUp={handlePointerUp}
                  onDoubleClick={(e) => {
                    e.stopPropagation();
                    toggleExpand();
                  }}
                  className="flex items-center gap-[6px] text-[10px] font-mono text-neutral-300 select-none cursor-grab active:cursor-grabbing flex-shrink-0"
                  title="Double-click for full dashboard, right-click to choose metrics or quit"
                >
                  {visibleStats.cpu && (
                    <div
                      className="flex items-center justify-between w-[40px] flex-shrink-0"
                      title={`CPU: ${metrics.cpu_usage.toFixed(0)}%`}
                    >
                      <Cpu className="w-3 h-3 text-emerald-400 flex-shrink-0" />
                      <span
                        className={`tabular-nums text-right ml-auto ${
                          metrics.cpu_usage > 80
                            ? 'text-rose-400 font-semibold'
                            : 'text-neutral-100 font-medium'
                        }`}
                      >
                        {metrics.cpu_usage.toFixed(0)}%
                      </span>
                    </div>
                  )}

                  {visibleStats.ram && (
                    <div
                      className="flex items-center justify-between w-[40px] flex-shrink-0"
                      title={`RAM: ${metrics.ram_percentage.toFixed(0)}%`}
                    >
                      <MemoryStick className="w-3 h-3 text-sky-400 flex-shrink-0" />
                      <span
                        className={`tabular-nums text-right ml-auto ${
                          metrics.ram_percentage > 85
                            ? 'text-rose-400 font-semibold'
                            : 'text-neutral-100 font-medium'
                        }`}
                      >
                        {metrics.ram_percentage.toFixed(0)}%
                      </span>
                    </div>
                  )}

                  {visibleStats.gpu && (
                    <div
                      className="flex items-center justify-between w-[40px] flex-shrink-0"
                      title={
                        metrics.gpu_usage !== null && metrics.gpu_usage !== undefined
                          ? `GPU: ${metrics.gpu_usage.toFixed(0)}%`
                          : 'GPU: N/A'
                      }
                    >
                      <Gpu className="w-3.5 h-3.5 text-amber-400 flex-shrink-0" />
                      <span
                        className={`tabular-nums text-right ml-auto ${
                          (metrics.gpu_usage ?? 0) > 80
                            ? 'text-rose-400 font-semibold'
                            : 'text-neutral-100 font-medium'
                        }`}
                      >
                        {metrics.gpu_usage !== null && metrics.gpu_usage !== undefined
                          ? `${metrics.gpu_usage.toFixed(0)}%`
                          : '--'}
                      </span>
                    </div>
                  )}

                  {visibleStats.battery && hasBattery && (
                    <div
                      className="flex items-center justify-between w-[42px] flex-shrink-0"
                      title={
                        metrics.is_charging
                          ? `Charging: ${metrics.battery_percentage}%`
                          : `Battery: ${metrics.battery_percentage}%`
                      }
                    >
                      {metrics.is_charging ? (
                        <BatteryCharging className="w-3.5 h-3.5 text-amber-400 flex-shrink-0 animate-pulse" />
                      ) : (metrics.battery_percentage ?? 100) > 75 ? (
                        <BatteryFull className="w-3 h-3 text-emerald-400 flex-shrink-0" />
                      ) : (metrics.battery_percentage ?? 100) > 25 ? (
                        <BatteryMedium className="w-3 h-3 text-sky-400 flex-shrink-0" />
                      ) : (
                        <BatteryLow className="w-3 h-3 text-rose-400 flex-shrink-0" />
                      )}
                      <span
                        className={`tabular-nums text-right ml-auto ${
                          (metrics.battery_percentage ?? 100) <= 20
                            ? 'text-rose-400 font-semibold'
                            : 'text-neutral-100 font-medium'
                        }`}
                      >
                        {metrics.battery_percentage}%
                      </span>
                    </div>
                  )}

                  {visibleStats.net && (
                    <div className="flex items-center gap-[2px] font-semibold flex-shrink-0">
                      <span
                        className="flex items-center justify-between text-emerald-300 w-[42px] flex-shrink-0"
                        title={`Download: ${formatSpeed(metrics.net_download_kbps)}/s`}
                      >
                        <ArrowDown className="w-2.5 h-2.5 flex-shrink-0" />
                        <span className="tabular-nums text-right ml-auto">
                          {formatSpeed(metrics.net_download_kbps)}
                        </span>
                      </span>
                      <span
                        className="flex items-center justify-between text-sky-300 w-[42px] flex-shrink-0"
                        title={`Upload: ${formatSpeed(metrics.net_upload_kbps)}/s`}
                      >
                        <ArrowUp className="w-2.5 h-2.5 flex-shrink-0" />
                        <span className="tabular-nums text-right ml-auto">
                          {formatSpeed(metrics.net_upload_kbps)}
                        </span>
                      </span>
                    </div>
                  )}
                </div>
              </motion.div>
            ) : (
              /* IDLE MINIMALIST MODE: ONLY EYES COMPANION */
              <motion.div
                key="compact-idle"
                initial={{ opacity: 0, scale: 0.94 }}
                animate={{ opacity: 1, scale: 1 }}
                exit={{ opacity: 0, scale: 0.94 }}
                transition={{ duration: 0.16, ease: [0.16, 1, 0.3, 1] }}
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                onDoubleClick={(e) => {
                  e.stopPropagation();
                  setShowIdleStats(true);
                }}
                className="relative z-10 flex items-center justify-center w-full h-full px-2 py-1 cursor-pointer active:cursor-grabbing"
                title="Click to wink, double-click to view stats, drag to move"
              >
                <EyesCompanion
                  mood="idle"
                  isMusicPlaying={false}
                  cpuUsage={metrics.cpu_usage}
                  isCharging={metrics.is_charging}
                  isDragging={isDragging}
                  size="small"
                  onDoubleClick={() => setShowIdleStats(true)}
                />
              </motion.div>
            )
          ) : (
            /* EXPANDED / LYRICS MODE */
            <motion.div
              key={mode}
              initial={{ opacity: 0, scale: 0.96 }}
              animate={{ opacity: 1, scale: 1 }}
              exit={{ opacity: 0, scale: 0.96 }}
              transition={{ duration: 0.2, ease: [0.16, 1, 0.3, 1] }}
              className="relative z-10 flex flex-col w-full h-full justify-between p-3.5"
              onClick={(e) => e.stopPropagation()}
            >
              {/* Unified Header */}
              <div
                onPointerDown={handlePointerDown}
                onPointerMove={handlePointerMove}
                onPointerUp={handlePointerUp}
                className={`flex items-center justify-between pb-2 border-b mb-1.5 ${
                  isTransparentMode ? 'border-white/15' : 'border-white/10'
                } cursor-grab active:cursor-grabbing flex-shrink-0`}
                title="Drag header to move"
              >
                <div className="flex items-center gap-2 select-none pointer-events-none min-w-0">
                  <EyesCompanion
                    mood="idle"
                    isMusicPlaying={media.is_playing}
                    cpuUsage={metrics.cpu_usage}
                    isCharging={metrics.is_charging}
                    isDragging={isDragging}
                    size="medium"
                  />
                  <div className="flex flex-col min-w-0 max-w-[190px]">
                    <span
                      className="text-xs font-semibold text-white tracking-wide truncate"
                      title={media.title}
                    >
                      {media.title || 'AetherIsland'}
                    </span>
                    <span
                      className="text-[10px] text-cyan-300/80 -mt-0.5 truncate"
                      title={media.artist}
                    >
                      {media.artist ||
                        (isDockTop ? 'Top Notch' : isDockBottom ? 'Bottom Dock' : 'Floating Pill')}
                    </span>
                  </div>
                </div>

                {/* Stop pointerdown propagation so header drag never hijacks button clicks */}
                <div
                  className="flex items-center gap-1 rounded-full p-0.5 bg-white/5 border border-white/10"
                  onPointerDown={(e) => e.stopPropagation()}
                  onMouseDown={(e) => e.stopPropagation()}
                >
                  {mode === 'lyrics' ? (
                    <button
                      onClick={() => setMode('expanded')}
                      className="px-2.5 py-1 text-xs rounded-full transition-all flex items-center gap-1 cursor-pointer active:scale-95 bg-cyan-500/20 text-cyan-300 border border-cyan-500/30 font-medium shadow-sm"
                    >
                      <Disc className="w-3 h-3" />
                      <span>Player</span>
                    </button>
                  ) : (
                    <>
                      <button
                        onClick={() => {
                          setMode('expanded');
                          setActiveTab('media');
                        }}
                        className={`px-2.5 py-1 text-xs rounded-full transition-all flex items-center gap-1 cursor-pointer active:scale-95 border ${
                          mode === 'expanded' && activeTab === 'media'
                            ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/30 font-medium shadow-sm'
                            : 'text-neutral-400 hover:text-white hover:bg-white/5 border-transparent'
                        }`}
                      >
                        <Disc className="w-3 h-3" />
                        <span>Media</span>
                      </button>

                      <button
                        onClick={() => {
                          setMode('expanded');
                          setActiveTab('system');
                        }}
                        className={`px-2.5 py-1 text-xs rounded-full transition-all flex items-center gap-1 cursor-pointer active:scale-95 border ${
                          mode === 'expanded' && activeTab === 'system'
                            ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/30 font-medium shadow-sm'
                            : 'text-neutral-400 hover:text-white hover:bg-white/5 border-transparent'
                        }`}
                      >
                        <Activity className="w-3 h-3" />
                        <span>System</span>
                      </button>
                    </>
                  )}

                  <button
                    onClick={() => setIsTransparentMode((prev) => !prev)}
                    className={`p-1 rounded-full transition-colors cursor-pointer active:scale-90 ${
                      isTransparentMode
                        ? 'text-cyan-300 bg-cyan-500/15 hover:text-cyan-100'
                        : 'text-neutral-400 hover:text-white hover:bg-white/10'
                    }`}
                    title={
                      isTransparentMode
                        ? 'Ghost Mode Active (Transparent / Hold Alt to interact on Windows) - Click for Solid Mode'
                        : 'Solid Mode Active - Click for Ghost Mode'
                    }
                  >
                    <Ghost className="w-3.5 h-3.5" />
                  </button>

                  <button
                    onClick={toggleExpand}
                    className="p-1 text-neutral-400 hover:text-white hover:bg-white/10 rounded-full transition-colors cursor-pointer ml-0.5 active:scale-90"
                    title="Minimize Island"
                  >
                    <Minimize2 className="w-3.5 h-3.5" />
                  </button>
                </div>
              </div>

              {/* Main Body View */}
              {mode === 'lyrics' ? (
                <SyncedLyricsView
                  media={media}
                  lyricsData={lyricsData}
                  currentPositionMs={media.position_ms}
                  isLoading={isLyricsLoading}
                  onSeek={onSeek}
                  onPlayPause={onPlayPause}
                  onLyricsChange={onLyricsChange}
                  isGhost={isTransparentMode}
                  showAmbientLyrics={showAmbientLyrics}
                  onToggleAmbientLyrics={() => setShowAmbientLyrics((prev) => !prev)}
                />
              ) : activeTab === 'media' ? (
                <MediaController
                  media={media}
                  onPlayPause={onPlayPause}
                  onNext={onNext}
                  onPrev={onPrev}
                  onSeek={onSeek}
                  onToggleLyrics={() => setMode('lyrics')}
                  showLyricsButton={true}
                  isGhost={isTransparentMode}
                />
              ) : (
                <div className="flex flex-col gap-2.5">
                  <SystemDashboard
                    metrics={metrics}
                    history={metricsHistory}
                    visibleStats={visibleStats}
                    onToggleStat={handleToggleStat}
                    isGhost={isTransparentMode}
                  />
                  {/* Mini Media Bar inside System Tab */}
                  <div
                    className={`flex items-center justify-between rounded-xl px-3 py-2 border ${
                      isTransparentMode
                        ? 'bg-white/5 border-white/10'
                        : 'bg-neutral-900/80 border-white/10'
                    }`}
                  >
                    <div className="flex items-center gap-2.5 min-w-0">
                      <Music2
                        className={`w-4 h-4 text-cyan-400 flex-shrink-0 ${
                          media.is_playing ? 'animate-pulse' : 'opacity-65'
                        }`}
                      />
                      <div className="flex flex-col min-w-0">
                        <span className="text-xs font-medium text-white truncate max-w-[180px]">
                          {media.title || 'No Media'}
                        </span>
                        <span className="text-[10px] text-neutral-400 truncate max-w-[180px]">
                          {media.artist || 'Idle'}
                        </span>
                      </div>
                    </div>

                    <div className="flex items-center gap-1">
                      <button
                        onClick={onPrev}
                        disabled={!media.has_media}
                        title="Previous Track"
                        className={`p-1 text-cyan-400 transition-all ${
                          media.has_media
                            ? 'hover:text-cyan-200 active:scale-90 cursor-pointer'
                            : 'opacity-40 cursor-not-allowed'
                        }`}
                      >
                        <SkipBack className="w-3.5 h-3.5" />
                      </button>
                      <button
                        onClick={onPlayPause}
                        disabled={!media.has_media}
                        title={media.is_playing ? 'Pause' : 'Play'}
                        className={`p-1 text-cyan-300 transition-all ${
                          media.has_media
                            ? 'hover:text-white active:scale-90 cursor-pointer'
                            : 'opacity-40 cursor-not-allowed'
                        }`}
                      >
                        {media.is_playing ? (
                          <Pause className="w-3.5 h-3.5" />
                        ) : (
                          <Play className="w-3.5 h-3.5" />
                        )}
                      </button>
                      <button
                        onClick={onNext}
                        disabled={!media.has_media}
                        title="Next Track"
                        className={`p-1 text-cyan-400 transition-all ${
                          media.has_media
                            ? 'hover:text-cyan-200 active:scale-90 cursor-pointer'
                            : 'opacity-40 cursor-not-allowed'
                        }`}
                      >
                        <SkipForward className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>
                </div>
              )}
            </motion.div>
          )}
        </AnimatePresence>
      </motion.div>

      {/* Ghost Mode Ambient Lyrics: single active line, adjacent to the pill */}
      {isAmbientLyricsVisible && (
        <div
          className="absolute left-1/2 -translate-x-1/2 z-20 flex justify-center px-3 pointer-events-none"
          style={{
            width: '370px',
            ...(anchorBottom
              ? { bottom: `${COMPACT_HEIGHT + AMBIENT_LYRICS_GAP}px` }
              : anchorTop
              ? { top: `${COMPACT_HEIGHT + AMBIENT_LYRICS_GAP}px` }
              : { top: `calc(50% + ${COMPACT_HEIGHT / 2 + AMBIENT_LYRICS_GAP}px)` }),
          }}
          aria-live="polite"
        >
          <AmbientLyrics
            media={media}
            lyricsData={lyricsData}
            currentPositionMs={media.position_ms}
            isAltHeld={isAltHeld}
          />
        </div>
      )}
    </div>
  );
};
