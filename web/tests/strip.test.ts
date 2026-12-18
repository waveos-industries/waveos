import { describe, expect, test } from 'bun:test';
import {
  clampPercent,
  contextUsage,
  mcpCount,
  stripRuntime,
  visibleWindows,
  windowLabel,
} from '../src/utils/strip';
import type { Event, Snapshot, Task, UsageWindow } from '../src/types';

const event = (kind: string, payload: unknown, seq = 1): Event => ({
  seq,
  kind,
  created_at: '',
  payload,
});
const window = (patch: Partial<UsageWindow>): UsageWindow => ({
  id: 'session',
  label: 'Session',
  used_percent: 10,
  duration_secs: 18_000,
  resets_at: null,
  ...patch,
});

describe('contextUsage', () => {
  test('uses the latest context event and derives the percent from used and size', () => {
    const events = [
      event('context_usage', { used: 10, size: 100, percent: 10 }, 1),
      event('agent_chunk', 'x', 2),
      event('context_usage', { used: 245_300, size: 1_000_000, percent: 99 }, 3),
    ];
    expect(contextUsage(events)).toEqual({ used: 245_300, size: 1_000_000, percent: 24 });
  });

  test('is null without an event or without a window size', () => {
    expect(contextUsage([])).toBeNull();
    expect(contextUsage([event('context_usage', { used: 5, size: 0, percent: 0 })])).toBeNull();
  });

  test('rounds down like the backend so the strip matches the inspector', () => {
    expect(
      contextUsage([event('context_usage', { used: 28_905, size: 1_048_576, percent: 2 })])?.percent
    ).toBe(2);
  });

  test('caps a used value above the window at 100%', () => {
    expect(
      contextUsage([event('context_usage', { used: 300, size: 100, percent: 0 })])?.percent
    ).toBe(100);
  });
});

describe('mcpCount', () => {
  test('reads the latest ACP session and keeps a zero count', () => {
    expect(mcpCount([event('acp_session', { mcp_servers: 3 }, 1)])).toBe(3);
    expect(
      mcpCount([
        event('acp_session', { mcp_servers: 3 }, 1),
        event('acp_session', { mcp_servers: 0 }, 2),
      ])
    ).toBe(0);
  });

  test('is null when no session reported MCPs', () => {
    expect(mcpCount([])).toBeNull();
    expect(mcpCount([event('acp_session', {})])).toBeNull();
  });
});

describe('usage windows', () => {
  test('labels windows by their duration and falls back to the provider label', () => {
    expect(windowLabel(window({ duration_secs: 18_000 }))).toBe('5h');
    expect(windowLabel(window({ duration_secs: 604_800 }))).toBe('7d');
    expect(windowLabel(window({ duration_secs: 90, label: 'Weekly' }))).toBe('Weekly');
    expect(windowLabel(window({ duration_secs: null, label: 'Session' }))).toBe('Session');
  });

  test('hides windows without a measured percent and clamps the rest', () => {
    const result = visibleWindows([
      window({ id: 'a', used_percent: null }),
      window({ id: 'b', used_percent: 26.4 }),
      window({ id: 'c', used_percent: 140 }),
    ]);
    expect(result.map(item => [item.id, item.percent])).toEqual([
      ['b', 26],
      ['c', 100],
    ]);
  });

  test('clampPercent tolerates non-finite input', () => {
    expect(clampPercent(Number.NaN)).toBe(0);
    expect(clampPercent(-5)).toBe(0);
  });
});

describe('stripRuntime', () => {
  const acp = (runtime: string) => ({ transport: 'acp', runtime });
  const data = {
    agents: [
      { id: 'backend', model: acp('codex') },
      { id: 'api', model: { transport: 'openai', runtime: '' } },
    ],
    config: { models: { fast: acp('claude'), deep: acp('antigravity') } },
  } as unknown as Snapshot;
  const task = (patch: Partial<Task>) => ({ agent: null, tier: null, ...patch }) as Task;

  test('prefers the task agent, then the tier, then deep', () => {
    expect(stripRuntime(task({ agent: 'backend' }), data)).toBe('codex');
    expect(stripRuntime(task({ tier: 'fast' }), data)).toBe('claude');
    expect(stripRuntime(task({}), data)).toBe('antigravity');
  });

  test('has no runtime for API agents', () => {
    expect(stripRuntime(task({ agent: 'api' }), data)).toBe('');
  });
});
