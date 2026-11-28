import React, { useState, useEffect, useRef, useMemo, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { LyricsData, MediaSessionInfo, LyricsCandidate } from '../types';
import { Sparkles, Disc3, Languages, Play, Pause, ListMusic, Check, Search, Subtitles } from 'lucide-react';
import {
  ProcessedLyricLine,
  buildProcessedLines,
  findActiveLyricIndex,
} from '../utils/lyricsSync';

interface SyncedLyricsViewProps {
  media: MediaSessionInfo;
  lyricsData: LyricsData | null;
  currentPositionMs: number;
  isLoading: boolean;
  onSeek: (positionMs: number) => void;
  onPlayPause?: () => void;
  onLyricsChange?: (data: LyricsData) => void;
  isGhost?: boolean;
  showAmbientLyrics?: boolean;
  onToggleAmbientLyrics?: () => void;
}

export const SyncedLyricsView: React.FC<SyncedLyricsViewProps> = ({
  media,
  lyricsData,
  currentPositionMs,
  isLoading,
  onSeek,
  onPlayPause,
  onLyricsChange,
  isGhost = false,
  showAmbientLyrics = false,
  onToggleAmbientLyrics,
}) => {
  const containerRef = useRef<HTMLDivElement>(null);
  const lineRefs = useRef<(HTMLDivElement | null)[]>([]);
  const isUserScrollingRef = useRef(false);
  const isProgrammaticScrollRef = useRef(false);
  const userScrollTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);
  const programmaticResetTimeoutRef = useRef<ReturnType<typeof setTimeout> | null>(null);

  const [showRomanized, setShowRomanized] = useState(true);
  const [showCandidateModal, setShowCandidateModal] = useState(false);
  const [candidates, setCandidates] = useState<LyricsCandidate[]>([]);
  const [isSearchingCandidates, setIsSearchingCandidates] = useState(false);
  const [customSearchQuery, setCustomSearchQuery] = useState('');

  // Preference key for custom selected lyric
  const candidatePrefKey = useMemo(() => {
    const a = (media.artist || '').trim().toLowerCase();
    const t = (media.title || '').trim().toLowerCase();
    return `custom_lyrics_${a}_${t}`;
  }, [media.artist, media.title]);

  const [savedCustomId, setSavedCustomId] = useState<number | null>(() => {
    try {
      const saved = localStorage.getItem(candidatePrefKey);
      return saved ? parseInt(saved, 10) : null;
    } catch {
      return null;
    }
  });

  // Reset modal, search state, and scroll position when track changes
  useEffect(() => {
    setShowCandidateModal(false);
    setCandidates([]);
    setCustomSearchQuery('');
    isUserScrollingRef.current = false;
    if (containerRef.current) {
      containerRef.current.scrollTop = 0;
    }
    try {
      const saved = localStorage.getItem(candidatePrefKey);
      setSavedCustomId(saved ? parseInt(saved, 10) : null);
    } catch {
      setSavedCustomId(null);
    }
  }, [candidatePrefKey]);

  const fetchCandidates = async (queryOverride?: string) => {
    setIsSearchingCandidates(true);
    try {
      const results = await invoke<LyricsCandidate[]>('search_lyrics_candidates', {
        title: media.title,
        artist: media.artist,
        customQuery: queryOverride?.trim() || undefined,
      });
      setCandidates(results);
    } catch {
      setCandidates([]);
    } finally {
      setIsSearchingCandidates(false);
    }
  };

  const handleToggleCandidates = async () => {
    if (showCandidateModal) {
      setShowCandidateModal(false);
      return;
    }
    setShowCandidateModal(true);
    await fetchCandidates();
  };

  const handleManualCandidateSearch = async (e: React.FormEvent) => {
    e.preventDefault();
    await fetchCandidates(customSearchQuery);
  };

  const handleSelectCandidate = async (c: LyricsCandidate) => {
    try {
      const data = await invoke<LyricsData>('get_lyrics_by_id', {
        id: c.id,
        title: media.title,
        artist: media.artist,
      });
      localStorage.setItem(candidatePrefKey, c.id.toString());
      setSavedCustomId(c.id);
      onLyricsChange?.(data);
      setShowCandidateModal(false);
    } catch (err) {
      console.error('Failed to apply lyrics candidate', err);
    }
  };

  const handleResetToDefault = async () => {
    try {
      localStorage.removeItem(candidatePrefKey);
      setSavedCustomId(null);
      const durationSecs = media.duration_ms > 0 ? Math.floor(media.duration_ms / 1000) : undefined;
      const data = await invoke<LyricsData>('get_lyrics', {
        title: media.title,
        artist: media.artist,
        durationSecs,
        bypassCache: true,
      });
      onLyricsChange?.(data);
      setShowCandidateModal(false);
    } catch (err) {
      console.error('Failed to reset lyrics', err);
    }
  };

  // Storage key for per-track manual offset compensation
  const storageKey = useMemo(() => {
    const a = (media.artist || '').trim().toLowerCase();
    const t = (media.title || '').trim().toLowerCase();
    return `circo_lyric_offset_${a}_${t}`;
  }, [media.artist, media.title]);

  const [userOffsetMs, setUserOffsetMs] = useState<number>(() => {
    try {
      const saved = localStorage.getItem(storageKey);
      return saved ? parseInt(saved, 10) || 0 : 0;
    } catch {
      return 0;
    }
  });

  useEffect(() => {
    try {
      const saved = localStorage.getItem(storageKey);
      setUserOffsetMs(saved ? parseInt(saved, 10) || 0 : 0);
    } catch {
      setUserOffsetMs(0);
    }
  }, [storageKey]);

  const handleAdjustOffset = (deltaMs: number) => {
    setUserOffsetMs((prev) => {
      const next = Math.max(-15000, Math.min(15000, prev + deltaMs));
      try {
        localStorage.setItem(storageKey, next.toString());
      } catch {}
      return next;
    });
  };

  const handleResetOffset = () => {
    setUserOffsetMs(0);
    try {
      localStorage.removeItem(storageKey);
    } catch {}
  };

  // Precompute transliteration once per track
  const processedLines = useMemo<ProcessedLyricLine[]>(
    () => buildProcessedLines(lyricsData),
    [lyricsData]
  );

  const activeIndex = useMemo(
    () => findActiveLyricIndex(processedLines, currentPositionMs, userOffsetMs),
    [processedLines, currentPositionMs, userOffsetMs]
  );

  // Trim stale lineRefs and reset scroll on new track intro
  useEffect(() => {
    lineRefs.current.length = processedLines.length;
    if (containerRef.current && processedLines.length > 0 && activeIndex < 0) {
      containerRef.current.scrollTop = 0;
    }
  }, [processedLines, activeIndex]);

  const scrollToLine = useCallback((index: number) => {
    if (index < 0) return;
    const lineEl = lineRefs.current[index];
    if (!lineEl) return;

    isProgrammaticScrollRef.current = true;
    if (programmaticResetTimeoutRef.current) {
      clearTimeout(programmaticResetTimeoutRef.current);
    }
    programmaticResetTimeoutRef.current = setTimeout(() => {
      isProgrammaticScrollRef.current = false;
    }, 550);

    lineEl.scrollIntoView({
      behavior: 'smooth',
      block: 'center',
      inline: 'nearest',
    });
  }, []);

  useEffect(() => {
    if (!isUserScrollingRef.current && activeIndex >= 0) {
      scrollToLine(activeIndex);
    }
  }, [activeIndex, scrollToLine]);

  // Center on mount when lyrics view opens
  useEffect(() => {
    const timer = setTimeout(() => {
      if (activeIndex >= 0) {
        scrollToLine(activeIndex);
      }
    }, 60);
    return () => clearTimeout(timer);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const pauseAutoScrollForUser = useCallback(() => {
    isUserScrollingRef.current = true;
    if (userScrollTimeoutRef.current) {
      clearTimeout(userScrollTimeoutRef.current);
    }
    userScrollTimeoutRef.current = setTimeout(() => {
      isUserScrollingRef.current = false;
      if (activeIndex >= 0) {
        scrollToLine(activeIndex);
      }
    }, 2500);
  }, [activeIndex, scrollToLine]);

  const handleContainerScroll = () => {
    if (!isProgrammaticScrollRef.current) {
      pauseAutoScrollForUser();
    }
  };

  useEffect(() => {
    return () => {
      if (userScrollTimeoutRef.current) clearTimeout(userScrollTimeoutRef.current);
      if (programmaticResetTimeoutRef.current) clearTimeout(programmaticResetTimeoutRef.current);
    };
  }, []);

  const formatTime = (ms: number) => {
    const totalSeconds = Math.floor(ms / 1000);
    const minutes = Math.floor(totalSeconds / 60);
    const seconds = totalSeconds % 60;
    return `${minutes}:${seconds < 10 ? '0' : ''}${seconds}`;
  };

  const canSeek = Boolean(media.has_media && media.duration_ms > 0 && media.can_seek !== false);

  const progressPercent =
    media.duration_ms > 0 ? Math.min(100, (currentPositionMs / media.duration_ms) * 100) : 0;

  const handleSliderClick = (e: React.MouseEvent<HTMLDivElement>) => {
    if (!canSeek) return;
    const rect = e.currentTarget.getBoundingClientRect();
    const clickX = e.clientX - rect.left;
    const ratio = Math.max(0, Math.min(1, clickX / rect.width));
    onSeek(Math.floor(ratio * media.duration_ms));
  };

  const plainLines = useMemo(() => {
    if (processedLines.length > 0 || !lyricsData?.plain_lyrics) return [];
    return lyricsData.plain_lyrics
      .split(/\r?\n/)
      .map((l) => l.trim())
      .filter((l) => l.length > 0);
  }, [processedLines.length, lyricsData?.plain_lyrics]);

  return (
    <div className="flex flex-col w-full h-full text-white justify-between">
      {/* Sub-toolbar */}
      <div
        className={`flex items-center justify-between pb-1 mb-1 px-1 flex-shrink-0 border-b ${
          isGhost ? 'border-white/15' : 'border-white/10'
        }`}
      >
        <div className="flex items-center gap-1.5 text-xs font-medium text-cyan-400">
          <Sparkles className="w-3.5 h-3.5 animate-pulse" />
          <span className="tracking-wide text-[11px]">
            {processedLines.length > 0
              ? 'Live Synced Lyrics'
              : plainLines.length > 0
              ? 'Plain Lyrics'
              : 'Lyrics'}
          </span>
        </div>

        <div className="flex items-center gap-1">
          {/* Per-track Manual Sync Offset: [-] [±0.00s] [+] */}
          <div
            className="flex items-center bg-cyan-500/10 border border-cyan-500/20 rounded-full px-1 py-0.5 text-[10px] text-neutral-300"
            title="Adjust sync offset: [-] delay / [+] advance (0.25s). Click number to reset."
          >
            <button
              onClick={() => handleAdjustOffset(-250)}
              className="w-4 h-4 flex items-center justify-center text-neutral-400 hover:text-cyan-300 active:scale-90 transition-all cursor-pointer text-xs font-bold rounded-full hover:bg-cyan-500/20"
              title="Delay lyrics (-0.25s)"
            >
              -
            </button>
            <button
              onClick={handleResetOffset}
              className={`px-1 font-mono text-[9px] cursor-pointer transition-colors ${
                userOffsetMs !== 0 ? 'text-cyan-300 font-semibold' : 'text-neutral-400 hover:text-neutral-200'
              }`}
              title="Click to reset offset to 0.00s"
            >
              {userOffsetMs > 0
                ? `+${(userOffsetMs / 1000).toFixed(2)}s`
                : `${(userOffsetMs / 1000).toFixed(2)}s`}
            </button>
            <button
              onClick={() => handleAdjustOffset(250)}
              className="w-4 h-4 flex items-center justify-center text-neutral-400 hover:text-cyan-300 active:scale-90 transition-all cursor-pointer text-xs font-bold rounded-full hover:bg-cyan-500/20"
              title="Advance lyrics (+0.25s)"
            >
              +
            </button>
          </div>

          <button
            onClick={() => setShowRomanized((prev) => !prev)}
            className={`flex items-center gap-1 text-[10px] px-2 py-0.5 rounded-full transition-all cursor-pointer border active:scale-95 ${
              showRomanized
                ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/30'
                : 'text-neutral-400 border-white/10 hover:text-white hover:bg-white/5'
            }`}
            title="Toggle Latin / Romanized text for non-Latin lyrics"
          >
            <Languages className="w-3 h-3" />
            <span>Latin</span>
          </button>

          {onToggleAmbientLyrics && (
            <button
              onClick={onToggleAmbientLyrics}
              className={`flex items-center gap-1 text-[10px] px-2 py-0.5 rounded-full transition-all cursor-pointer border active:scale-95 ${
                showAmbientLyrics
                  ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/30'
                  : 'text-neutral-400 border-white/10 hover:text-white hover:bg-white/5'
              }`}
              title="Toggle single-line Ambient Lyrics in compact Ghost Mode"
            >
              <Subtitles className="w-3 h-3" />
            </button>
          )}

          <button
            onClick={handleToggleCandidates}
            className={`flex items-center gap-1 text-[10px] px-2 py-0.5 rounded-full transition-all cursor-pointer border active:scale-95 ${
              showCandidateModal
                ? 'bg-cyan-500/20 text-cyan-300 border-cyan-500/30'
                : 'text-neutral-400 border-white/10 hover:text-white hover:bg-white/5'
            }`}
            title="Search & select alternative lyrics from LRCLIB"
          >
            <ListMusic className="w-3 h-3" />
            <span>Lyrics</span>
          </button>
        </div>
      </div>

      {showCandidateModal ? (
        <div className="h-[142px] overflow-y-auto px-1 py-1 space-y-1.5 select-none scrollbar-thin">
          <div className="flex items-center justify-between text-[11px] px-1 text-neutral-400">
            <span>Select lyric version:</span>
            <div className="flex items-center gap-2">
              {savedCustomId && (
                <button
                  onClick={handleResetToDefault}
                  className="text-cyan-400 hover:text-cyan-300 text-[10px] underline cursor-pointer"
                >
                  Reset to default
                </button>
              )}
              <button
                onClick={() => setShowCandidateModal(false)}
                className="text-neutral-400 hover:text-white text-[10px] bg-white/10 hover:bg-white/20 px-1.5 py-0.5 rounded cursor-pointer transition-colors"
                title="Back to active lyrics"
              >
                ✕ Close
              </button>
            </div>
          </div>

          {/* Manual search query form */}
          <form onSubmit={handleManualCandidateSearch} className="flex items-center gap-1 px-1">
            <input
              type="text"
              value={customSearchQuery}
              onChange={(e) => setCustomSearchQuery(e.target.value)}
              placeholder="Custom search (title / artist)..."
              className="flex-1 bg-white/5 border border-white/15 rounded-lg px-2 py-1 text-[11px] text-white placeholder-neutral-500 focus:outline-none focus:border-cyan-400/60 select-text"
            />
            <button
              type="submit"
              className="px-2 py-1 rounded-lg bg-cyan-500/20 border border-cyan-500/30 text-cyan-300 hover:bg-cyan-500/30 text-[10px] cursor-pointer active:scale-95 transition-all"
              title="Search LRCLIB"
            >
              <Search className="w-3 h-3" />
            </button>
          </form>

          {isSearchingCandidates ? (
            <div className="flex flex-col items-center justify-center h-[72px] text-xs text-neutral-400 gap-2">
              <div className="w-4 h-4 border-2 border-cyan-400 border-t-transparent rounded-full animate-spin" />
              <span className="text-[11px]">Searching LRCLIB database...</span>
            </div>
          ) : candidates.length === 0 ? (
            <div className="flex flex-col items-center justify-center h-[72px] text-xs text-neutral-400 gap-1.5">
              <span>No alternative versions found</span>
              <button
                onClick={() => setShowCandidateModal(false)}
                className="text-cyan-400 hover:text-cyan-300 text-[10px] underline cursor-pointer"
              >
                Back to active lyrics
              </button>
            </div>
          ) : (
            candidates.map((c) => {
              const isSelected = savedCustomId === c.id;
              return (
                <div
                  key={c.id}
                  onClick={() => handleSelectCandidate(c)}
                  className={`flex items-center justify-between p-2 rounded-xl border text-xs cursor-pointer transition-all active:scale-[0.98] ${
                    isSelected
                      ? 'bg-cyan-500/20 border-cyan-500/40 text-cyan-200'
                      : 'bg-white/5 border-white/10 hover:bg-white/10 text-neutral-300'
                  }`}
                >
                  <div className="flex flex-col min-w-0 pr-2 text-left">
                    <span className="font-semibold truncate text-[11px] text-white">
                      {c.track_name}
                    </span>
                    <span className="text-[10px] text-neutral-400 truncate">
                      {c.artist_name} {c.album_name ? `• ${c.album_name}` : ''}
                    </span>
                  </div>
                  <div className="flex items-center gap-1.5 flex-shrink-0">
                    <span
                      className={`text-[9px] px-1.5 py-0.5 rounded-full border ${
                        c.has_synced
                          ? 'bg-emerald-500/20 text-emerald-300 border-emerald-500/30'
                          : 'bg-neutral-800 text-neutral-400 border-neutral-700'
                      }`}
                    >
                      {c.has_synced ? 'Synced' : 'Plain'}
                    </span>
                    {Boolean(c.duration && c.duration > 0) && (
                      <span className="text-[10px] font-mono text-neutral-400">
                        {Math.floor(c.duration! / 60)}:
                        {Math.floor(c.duration! % 60)
                          .toString()
                          .padStart(2, '0')}
                      </span>
                    )}
                    {isSelected && <Check className="w-3.5 h-3.5 text-cyan-400 ml-0.5" />}
                  </div>
                </div>
              );
            })
          )}
        </div>
      ) : (
        <div
          ref={containerRef}
          onWheel={pauseAutoScrollForUser}
          onTouchMove={pauseAutoScrollForUser}
          onScroll={handleContainerScroll}
          className="h-[142px] overflow-y-auto overflow-x-hidden space-y-2 py-16 text-center select-none"
          style={{
            maskImage:
              'linear-gradient(to bottom, transparent 0%, black 18%, black 82%, transparent 100%)',
            WebkitMaskImage:
              'linear-gradient(to bottom, transparent 0%, black 18%, black 82%, transparent 100%)',
          }}
        >
          {isLoading ? (
            <div className="flex flex-col items-center justify-center h-full text-neutral-400 text-xs gap-2">
              <div className="w-5 h-5 border-2 border-cyan-400 border-t-transparent rounded-full animate-spin" />
              <span className="text-neutral-400 font-medium">Fetching real-time lyrics...</span>
            </div>
          ) : processedLines.length > 0 ? (
            processedLines.map((line: ProcessedLyricLine, index: number) => {
              const isActive = index === activeIndex;
              const isNear = Math.abs(index - activeIndex) <= 1;
              const romanized = showRomanized ? line.romanized : null;
              const isRest = line.text.length === 0;

              return (
                <div
                  key={`${line.time_ms}-${index}`}
                  ref={(el) => {
                    lineRefs.current[index] = el;
                  }}
                  onClick={() => {
                    if (canSeek && !isRest) onSeek(line.time_ms);
                  }}
                  title={
                    !isRest && !canSeek
                      ? 'Seeking not supported by active player'
                      : undefined
                  }
                  style={{
                    transform: isActive
                      ? 'scale(1.06) translateZ(0)'
                      : isNear
                      ? 'scale(0.97) translateZ(0)'
                      : 'scale(0.92) translateZ(0)',
                    opacity: isRest ? (isActive ? 0.65 : 0.2) : isActive ? 1 : isNear ? 0.6 : 0.22,
                    color: isActive ? '#38bdf8' : isNear ? '#e2e8f0' : '#64748b',
                    textShadow:
                      isActive && !isRest ? '0 0 14px rgba(56, 189, 248, 0.45)' : 'none',
                    backgroundColor:
                      isActive && !isRest && !isGhost ? 'rgba(6, 182, 212, 0.12)' : 'transparent',
                    borderColor:
                      isActive && !isRest && !isGhost ? 'rgba(56, 189, 248, 0.35)' : 'transparent',
                    boxShadow:
                      isActive && !isRest && !isGhost
                        ? 'inset 0 0 12px rgba(56, 189, 248, 0.08)'
                        : 'none',
                    transition:
                      'transform 320ms cubic-bezier(0.2, 0.9, 0.3, 1), opacity 260ms ease, color 260ms ease, background-color 260ms ease, border-color 260ms ease, text-shadow 260ms ease',
                    willChange: 'transform, opacity',
                  }}
                  className={`${
                    canSeek && !isRest ? 'cursor-pointer' : 'cursor-default'
                  } px-3 py-1.5 rounded-xl border flex flex-col items-center justify-center text-[13px] leading-snug ${
                    isActive && !isRest ? 'font-semibold' : 'font-normal'
                  }`}
                >
                  <span>{isRest ? '• • •' : line.text}</span>
                  {romanized && !isRest && (
                    <span
                      style={{
                        opacity: isActive ? 0.95 : 0.7,
                        color: isActive ? '#bae6fd' : '#94a3b8',
                        transition: 'color 260ms ease, opacity 260ms ease',
                      }}
                      className="text-[10px] font-normal tracking-wide italic mt-0.5"
                    >
                      {romanized}
                    </span>
                  )}
                </div>
              );
            })
          ) : plainLines.length > 0 ? (
            <div className="space-y-1.5 px-3 -my-12 py-2">
              {plainLines.map((line, i) => (
                <p key={i} className="text-xs text-neutral-200/90 leading-relaxed">
                  {line}
                </p>
              ))}
            </div>
          ) : (
            <div className="flex flex-col items-center justify-center h-full text-neutral-400 text-xs px-4 gap-1">
              <Disc3 className="w-6 h-6 text-neutral-600 animate-spin" style={{ animationDuration: '6s' }} />
              <p className="font-semibold text-neutral-300 mt-1">No synchronized lyrics available</p>
              <p className="text-[11px] text-neutral-500">
                {lyricsData?.title ? `${lyricsData.title} • ${lyricsData.artist}` : 'Enjoy the music'}
              </p>
            </div>
          )}
        </div>
      )}

      {/* Bottom Mini Progress Scrubber */}
      <div
        className={`pt-2 border-t flex items-center gap-2 px-1 text-white select-none flex-shrink-0 ${
          isGhost ? 'border-white/15' : 'border-white/10'
        }`}
      >
        {onPlayPause && (
          <button
            onClick={onPlayPause}
            disabled={!media.has_media}
            className={`p-1 text-cyan-400 transition-all flex-shrink-0 ${
              media.has_media
                ? 'hover:text-cyan-200 active:scale-90 cursor-pointer'
                : 'opacity-40 cursor-not-allowed'
            }`}
            title={media.is_playing ? 'Pause' : 'Play'}
          >
            {media.is_playing ? (
              <Pause className="w-3.5 h-3.5 fill-current" />
            ) : (
              <Play className="w-3.5 h-3.5 fill-current ml-0.5" />
            )}
          </button>
        )}
        <span className="text-[10px] font-mono text-neutral-400 flex-shrink-0">
          {formatTime(currentPositionMs)}
        </span>
        <div
          onClick={handleSliderClick}
          className={`flex-1 h-1.5 bg-white/10 rounded-full overflow-hidden relative ${
            canSeek ? 'cursor-pointer' : 'cursor-default'
          }`}
          title={canSeek ? 'Click to seek' : 'Seeking not supported by active player'}
        >
          <div
            className="h-full bg-gradient-to-r from-cyan-400 to-blue-500 rounded-full"
            style={{
              width: `${progressPercent}%`,
              transition: 'width 100ms linear',
            }}
          />
        </div>
        <span className="text-[10px] font-mono text-neutral-400 flex-shrink-0">
          {media.duration_ms > 0 ? formatTime(media.duration_ms) : '--:--'}
        </span>
      </div>
    </div>
  );
};
