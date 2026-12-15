import { useEffect, useState } from 'react';
import { useResource } from '../api/api';
import { eventTime } from '../utils/model';
import type { TaskState } from '../types';

export interface ActivityEvent {
  at: string;
  kind: string;
}

export type Activity = Record<string, ActivityEvent[]>;

const HEIGHT = 40;
const BASE = 34;
const SWELL = 28;

export function buildWave(points: string[], from: number, to: number, buckets: number): number[] {
  const counts = Array.from({ length: buckets }, () => 0);
  if (to <= from) return counts;
  for (const point of points) {
    const time = eventTime(point);
    if (!(time >= from && time <= to)) continue;
    counts[Math.min(buckets - 1, Math.floor(((time - from) / (to - from)) * buckets))] += 1;
  }
  const peak = Math.max(1, ...counts);
  return counts.map(count => count / peak);
}

export function taskWave(
  events: ActivityEvent[],
  state: TaskState,
  buckets: number,
  now: number
): number[] {
  const points = events.map(event => event.at);
  if (!points.length) return buildWave([], 0, 1, buckets);
  const from = eventTime(points[0]);
  const last = eventTime(points[points.length - 1]);
  const to = state === 'Done' || state === 'Canceled' ? last : now;
  return buildWave(points, from, Math.max(to, from + 60_000), buckets);
}

export function useNow(interval = 5000, enabled = true) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    if (!enabled) return;
    const timer = setInterval(() => setNow(Date.now()), interval);
    return () => clearInterval(timer);
  }, [interval, enabled]);
  return now;
}

export function useActivity(since: string, enabled = true): Activity {
  const { data } = useResource<{ tasks: Activity }>(
    `activity?since=${encodeURIComponent(since)}`,
    5000,
    enabled
  );
  return data?.tasks ?? {};
}

function swell(values: number[], end: number) {
  const step = 100 / values.length;
  const points = values
    .slice(0, end)
    .map((value, index) => `L${((index + 0.5) * step).toFixed(2)},${BASE - value * SWELL}`);
  return `M0,${BASE} ${points.join(' ')} L${(end * step).toFixed(2)},${BASE} Z`;
}

export function Wave({ values, state }: { values: number[]; state: TaskState }) {
  const first = values.findIndex(value => value > 0);
  const last = values.reduce((found, value, index) => (value > 0 ? index : found), -1);
  const end = last + 1;
  const position = values.length ? (end / values.length) * 100 : 0;
  return (
    <span className={`wave wave-${state}`} aria-hidden="true">
      <svg viewBox={`0 0 100 ${HEIGHT}`} preserveAspectRatio="none">
        <line
          className={first < 0 && state === 'Planned' ? 'wave-idle' : 'wave-base'}
          x1="0"
          y1={BASE}
          x2="100"
          y2={BASE}
        />
        {first >= 0 && <path className="wave-work" d={swell(values, end)} />}
        {state === 'NeedsYou' && (
          <line className="wave-wait" x1={position} y1={BASE} x2="100" y2={BASE} />
        )}
      </svg>
      {state === 'NeedsYou' && <i className="wave-flag" />}
      {state === 'Done' && first >= 0 && (
        <i className="wave-pass" style={{ left: `${position}%` }} />
      )}
    </span>
  );
}
