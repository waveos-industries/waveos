import type { Event, Snapshot, Task, UsageWindow } from '../types';

export interface ContextUsage {
  used: number;
  size: number;
  percent: number;
}

function latest(events: Event[], kind: string): unknown {
  for (let index = events.length - 1; index >= 0; index -= 1) {
    if (events[index].kind === kind) return events[index].payload;
  }
  return undefined;
}

export function contextUsage(events: Event[]): ContextUsage | null {
  const payload = latest(events, 'context_usage') as Partial<ContextUsage> | undefined;
  if (!payload || !(payload.size && payload.size > 0)) return null;
  const used = payload.used ?? 0;
  return {
    used,
    size: payload.size,
    percent: clampPercent(Math.floor((used / payload.size) * 100)),
  };
}

export function mcpCount(events: Event[]): number | null {
  const payload = latest(events, 'acp_session') as { mcp_servers?: number } | undefined;
  return typeof payload?.mcp_servers === 'number' ? payload.mcp_servers : null;
}

export function clampPercent(value: number): number {
  return Number.isFinite(value) ? Math.min(100, Math.max(0, Math.round(value))) : 0;
}

export function stripRuntime(task: Task, data: Snapshot): string {
  const agent = task.agent ? data.agents.find(item => item.id === task.agent) : undefined;
  const model = agent?.model ?? data.config.models[task.tier ?? 'deep'];
  return model.transport === 'acp' ? (model.runtime ?? '') : '';
}

export function windowLabel(window: UsageWindow): string {
  const secs = window.duration_secs;
  if (secs && secs >= 86_400 && secs % 86_400 === 0) return `${secs / 86_400}d`;
  if (secs && secs >= 3_600 && secs % 3_600 === 0) return `${secs / 3_600}h`;
  return window.label;
}

export function visibleWindows(windows: UsageWindow[]): (UsageWindow & { percent: number })[] {
  return windows.flatMap(window =>
    window.used_percent === null ? [] : [{ ...window, percent: clampPercent(window.used_percent) }]
  );
}
