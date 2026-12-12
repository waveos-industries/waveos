export const SCHEMA_VERSION = 1;

export interface EventEnvelope {
  event_id: string;
  sequence: number;
  timestamp: string;
  schema_version: number;
  profile_id: string;
  entity: { kind: string; id: string };
  kind: string;
  payload: Record<string, unknown>;
}
export interface EventPage {
  events: EventEnvelope[];
  cursor: number;
  has_more: boolean;
  resync_required: boolean;
}
export interface Status {
  phase: 'pending' | 'active' | 'waiting' | 'finished';
  waiting_on: 'approval' | 'review' | 'connection' | null;
  health: 'healthy' | 'quiet' | 'lease_expired' | null;
  outcome: string | null;
}
export interface Projection {
  kind: string;
  id: string;
  status: Status;
  detail: string | null;
  links: { task_id: string | null; run_id: string | null };
}
export interface Overview {
  schema_version: number;
  cursor: number;
  profile_id: string;
  runs: Projection[];
  loops: Projection[];
  agents: Projection[];
  connections: Projection[];
  automations: Projection[];
}

const isObject = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

export function parseEnvelope(value: unknown): EventEnvelope | null {
  if (!isObject(value) || value.schema_version !== SCHEMA_VERSION || !isObject(value.entity))
    return null;
  if (
    typeof value.event_id !== 'string' ||
    typeof value.sequence !== 'number' ||
    typeof value.kind !== 'string'
  )
    return null;
  return value as unknown as EventEnvelope;
}

export function parseOverview(value: unknown): Overview {
  const lists = ['runs', 'loops', 'agents', 'connections', 'automations'] as const;
  if (
    !isObject(value) ||
    value.schema_version !== SCHEMA_VERSION ||
    typeof value.cursor !== 'number' ||
    lists.some(key => !Array.isArray(value[key]))
  ) {
    throw new Error('Contrato de visão geral não suportado; recarregue a página');
  }
  return value as unknown as Overview;
}

export function errorMessage(value: unknown, fallback: string) {
  return isObject(value) && typeof value.error === 'string' ? value.error : fallback;
}

export interface EventSourceLike {
  addEventListener(name: string, listener: (event: { data: string }) => void): void;
  close(): void;
}

export function follow(options: {
  signal: AbortSignal;
  load: (signal: AbortSignal) => Promise<unknown>;
  open: (after: number) => EventSourceLike;
  onOverview: (overview: Overview) => void;
  onError: (message: string) => void;
}) {
  const seen = new Set<string>();
  let source: EventSourceLike | null = null;
  let loading = false;
  let dirty = false;
  const close = () => {
    source?.close();
    source = null;
  };
  options.signal.addEventListener('abort', close);
  async function refresh(): Promise<Overview | null> {
    if (loading) {
      dirty = true;
      return null;
    }
    loading = true;
    try {
      let overview: Overview;
      do {
        dirty = false;
        overview = parseOverview(await options.load(options.signal));
        if (options.signal.aborted) return null;
        options.onOverview(overview);
      } while (dirty);
      return overview;
    } catch (error) {
      if (!options.signal.aborted)
        options.onError(error instanceof Error ? error.message : String(error));
      return null;
    } finally {
      loading = false;
    }
  }
  async function connect() {
    close();
    const overview = await refresh();
    if (!overview || options.signal.aborted) return;
    source = options.open(overview.cursor);
    source.addEventListener('resync_required', () => {
      seen.clear();
      void connect();
    });
    source.addEventListener('domain', event => {
      const envelope = parseEnvelope(JSON.parse(event.data));
      if (!envelope) {
        seen.clear();
        void connect();
        return;
      }
      if (seen.has(envelope.event_id)) return;
      seen.add(envelope.event_id);
      if (seen.size > 1000) seen.delete(seen.values().next().value as string);
      void refresh();
    });
  }
  return connect();
}
