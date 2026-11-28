import type { VisibleStatsConfig } from '../types/index.ts';

export const formatSpeed = (kbps: number): string => {
  if (kbps >= 1024) {
    return `${(kbps / 1024).toFixed(1)}M`;
  }
  return `${kbps.toFixed(0)}K`;
};

export function calculateStatsWidth(visibleStats: VisibleStatsConfig, hasBattery: boolean): number {
  let contentWidth = 0;
  let count = 0;
  if (visibleStats.cpu) {
    contentWidth += 40;
    count++;
  }
  if (visibleStats.ram) {
    contentWidth += 40;
    count++;
  }
  if (visibleStats.gpu) {
    contentWidth += 40;
    count++;
  }
  if (visibleStats.battery && hasBattery) {
    contentWidth += 42;
    count++;
  }
  if (visibleStats.net) {
    contentWidth += 86; // 42 down + 42 up + 2 gap
    count++;
  }

  if (count === 0) {
    return 84;
  }

  // Left padding (12) + eyes slot (36) + space (10) + divider (1.5) + space (10) + right padding (12.5) = 82
  const basePillWidth = 82;
  const gapWidth = Math.max(0, count - 1) * 6;
  return Math.max(120, basePillWidth + contentWidth + gapWidth);
}
