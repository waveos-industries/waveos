import { describe, expect, test } from 'bun:test';
import fixture from '../../docs/api/fixtures/agent-platform.json';
import {
  errorMessage,
  follow,
  parseEnvelope,
  parseOverview,
  type EventSourceLike,
} from '../src/api/client';
import { statusSummary } from '../src/utils/model';

class FakeSource implements EventSourceLike {
  closed = false;
  private listeners = new Map<string, (event: { data: string }) => void>();
  addEventListener(name: string, listener: (event: { data: string }) => void) {
    this.listeners.set(name, listener);
  }
  emit(name: string, value: unknown) {
    this.listeners.get(name)?.({ data: JSON.stringify(value) });
  }
  close() {
    this.closed = true;
  }
}

const settle = () => new Promise(resolve => setTimeout(resolve, 0));

async function start() {
  const controller = new AbortController();
  const sources: FakeSource[] = [];
  const cursors: number[] = [];
  let loads = 0;
  await follow({
    signal: controller.signal,
    load: async () => {
      loads += 1;
      return fixture.overview;
    },
    open: after => {
      cursors.push(after);
      const source = new FakeSource();
      sources.push(source);
      return source;
    },
    onOverview: () => {},
    onError: message => {
      throw new Error(message);
    },
  });
  return { controller, sources, cursors, loads: () => loads };
}

describe('client contract', () => {
  test('accepts the payloads the server publishes', () => {
    expect(statusSummary(parseOverview(fixture.overview).runs[0].status)).toBe(
      'Aguardando sua aprovação'
    );
    expect(parseEnvelope(fixture.page.events[0])?.sequence).toBe(7);
    expect(errorMessage(fixture.error, 'x')).toBe('Unknown run: RUN-missing');
    expect(() => parseOverview({ ...fixture.overview, schema_version: 2 })).toThrow();
  });

  test('opens the stream at the snapshot cursor and ignores duplicate events', async () => {
    const { sources, cursors, loads } = await start();
    expect(cursors).toEqual([7]);
    sources[0].emit('domain', fixture.page.events[0]);
    await settle();
    sources[0].emit('domain', fixture.page.events[0]);
    await settle();
    expect(loads()).toBe(2);
  });

  test('reloads on expired cursors and unknown event versions', async () => {
    const { sources, loads } = await start();
    sources[0].emit('resync_required', {});
    await settle();
    sources[1].emit('domain', { ...fixture.page.events[0], schema_version: 2 });
    await settle();
    expect(sources.length).toBe(3);
    expect(sources[0].closed && sources[1].closed).toBe(true);
    expect(loads()).toBe(3);
  });

  test('a scope change closes the stream', async () => {
    const { controller, sources } = await start();
    controller.abort();
    expect(sources[0].closed).toBe(true);
  });
});
