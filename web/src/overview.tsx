import { useEffect, useState } from 'react';
import { api } from './api';
import { ErrorBox, Loading, PageHead } from './components';
import { follow, type Overview, type Projection } from './client';
import { statusSummary } from './model';

export function Operations({ profile }: { profile: string }) {
  const [overview, setOverview] = useState<Overview | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    const controller = new AbortController();
    setOverview(null);
    setError(null);
    void follow({
      signal: controller.signal,
      load: () => api<unknown>('overview'),
      open: after => new EventSource(`/api/domain-events/stream?after=${after}`),
      onOverview: next => { setOverview(next); setError(null); },
      onError: setError,
    });
    return () => controller.abort();
  }, [profile]);
  return <div className="page-content">
    <PageHead eyebrow="Diagnóstico" title="Operação">{null}</PageHead>
    <p className="page-description">Estado gravado no banco, com os identificadores para investigar cada item pela CLI.</p>
    <ErrorBox message={error} />
    {!overview ? <Loading /> : <>
      <Group title="Execuções" items={overview.runs} />
      <Group title="Loops" items={overview.loops} />
      <Group title="Conexões" items={overview.connections} />
      <Group title="Disparos de automação" items={overview.automations} />
    </>}
  </div>;
}

function Group({ title, items }: { title: string; items: Projection[] }) {
  return <section className="panel padded-panel">
    <h2>{title}</h2>
    {items.length ? <ul>{items.map(item => <li key={item.id}>
      <code>{item.id}</code> · {statusSummary(item.status)}
      {item.links.task_id && <> · tarefa <code>{item.links.task_id}</code></>}
      {item.detail && <p className="muted">{item.detail}</p>}
    </li>)}</ul> : <p className="muted">Nada registrado.</p>}
  </section>;
}
