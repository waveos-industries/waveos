import { useEffect, useState } from 'react';
import type { Snapshot, Task } from '../types';

const unreachable =
  'Não foi possível falar com o WaveOS. Confira se o wave ui ainda está rodando e tente de novo.';

export async function api<T>(
  path: string,
  method = 'GET',
  body?: unknown,
  signal?: AbortSignal
): Promise<T> {
  let response: Response;
  try {
    response = await fetch(`/api/${path}`, {
      method,
      signal,
      headers: { 'Content-Type': 'application/json', 'X-WaveOS-Client': 'web' },
      body: body === undefined ? undefined : JSON.stringify(body),
    });
  } catch (error) {
    if (error instanceof TypeError) throw new Error(unreachable);
    throw error;
  }
  const raw = await response.text();
  let data;
  try {
    data = JSON.parse(raw);
  } catch {
    throw new Error(raw || `Erro HTTP ${response.status}`);
  }
  if (!response.ok) throw new Error(data.error || `Erro HTTP ${response.status}`);
  return data as T;
}

export function useResource<T>(path: string, interval = 0, enabled = true) {
  const [state, setState] = useState<{ data: T | null; error: string | null }>({
    data: null,
    error: null,
  });
  useEffect(() => {
    if (!enabled) return;
    const controller = new AbortController();
    let timer: ReturnType<typeof setTimeout>;
    let disposed = false;
    async function load() {
      try {
        const data = await api<T>(path, 'GET', undefined, controller.signal);
        if (!disposed) setState({ data, error: null });
      } catch (error) {
        if (!disposed)
          setState(previous => ({
            ...previous,
            error: error instanceof Error ? error.message : 'Falha na conexão',
          }));
      }
      if (!disposed && interval) timer = setTimeout(load, interval);
    }
    void load();
    return () => {
      disposed = true;
      controller.abort();
      clearTimeout(timer);
    };
  }, [path, interval, enabled]);
  return state;
}

export function useSnapshot() {
  const [data, setData] = useState<Snapshot | null>(null);
  const [connected, setConnected] = useState(false);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    let disposed = false;
    api<Snapshot>('snapshot', 'GET', undefined, controller.signal)
      .then(value => {
        if (!disposed) setData(previous => previous ?? value);
      })
      .catch(error => {
        if (!disposed) setError(String(error));
      });
    const source = new EventSource('/api/events');
    source.onopen = () => {
      setConnected(true);
      setError(null);
    };
    source.addEventListener('snapshot', event => {
      try {
        setData(JSON.parse(event.data) as Snapshot);
        setConnected(true);
        setError(null);
      } catch {
        setError('Resposta inválida do servidor');
      }
    });
    source.addEventListener('problem', event => setError((event as MessageEvent).data));
    source.onerror = () => setConnected(false);
    return () => {
      disposed = true;
      controller.abort();
      source.close();
    };
  }, []);
  function upsert(task: Task) {
    setData(previous =>
      previous
        ? {
            ...previous,
            tasks: previous.tasks.some(item => item.id === task.id)
              ? previous.tasks.map(item => (item.id === task.id ? task : item))
              : [...previous.tasks, task],
          }
        : previous
    );
  }
  return { data, connected, error, upsert };
}
