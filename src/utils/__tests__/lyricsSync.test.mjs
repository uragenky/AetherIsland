import { describe, it } from 'node:test';
import assert from 'node:assert/strict';
import { buildProcessedLines, findActiveLyricIndex } from '../lyricsSync.ts';
import { formatSpeed, calculateStatsWidth } from '../islandLayout.ts';
import { DEFAULT_VISIBLE_STATS } from '../../types/index.ts';

describe('lyricsSync', () => {
  it('processes non-latin lines and skips romanizing empty instrumental lines', () => {
    const processed = buildProcessedLines({
      title: 'Test',
      artist: 'Artist',
      parsed_lines: [
        { time_ms: 1000, text: 'いっしょに' },
        { time_ms: 5000, text: '' },
        { time_ms: 9000, text: 'Hello world' },
      ],
    });
    assert.equal(processed.length, 3);
    assert.equal(processed[0].romanized, 'isshoni');
    assert.equal(processed[1].romanized, null);
    assert.equal(processed[2].romanized, null);
  });

  it('finds active lyric index with lead and user offset', () => {
    const lines = [
      { time_ms: 1000, text: 'A', romanized: null },
      { time_ms: 5000, text: 'B', romanized: null },
      { time_ms: 10000, text: 'C', romanized: null },
    ];
    assert.equal(findActiveLyricIndex(lines, 500, 0), -1);
    assert.equal(findActiveLyricIndex(lines, 800, 0), 0); // 800 + 250 lead >= 1000
    assert.equal(findActiveLyricIndex(lines, 4500, 500), 1); // 4500 + 250 + 500 >= 5000
    assert.equal(findActiveLyricIndex(lines, 9900, -500), 1); // 9900 + 250 - 500 < 10000
  });
});

describe('islandLayout', () => {
  it('formats speeds consistently at 1024 KB/s boundary', () => {
    assert.equal(formatSpeed(512), '512K');
    assert.equal(formatSpeed(1024), '1.0M');
    assert.equal(formatSpeed(12800), '12.5M');
  });

  it('returns compact 84px capsule width when all metrics are hidden', () => {
    const width = calculateStatsWidth(
      { cpu: false, ram: false, gpu: false, battery: false, net: false },
      false
    );
    assert.equal(width, 84);
  });

  it('computes partitioned HUD width with all metrics active', () => {
    const widthWithBattery = calculateStatsWidth(DEFAULT_VISIBLE_STATS, true);
    assert.equal(widthWithBattery, 354);
  });
});
