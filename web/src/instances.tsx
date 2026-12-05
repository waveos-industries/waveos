import { useState } from 'react';
import { api, useResource } from './api';
import { AsyncForm, Button, ErrorBox, Field } from './components';
import { checkinSummary, idPattern, usd } from './model';
import type { Agent, AgentInstance, InstanceDetail, MemoryNote } from './types';

export function Instances({ agents }: { agents: Agent[] }) {
  const { data: instances, error } = useResource<AgentInstance[]>('instances', 3000);
  const { data: notes } = useResource<MemoryNote[]>('memory', 3000);
  const [open, setOpen] = useState<string | null>(null);
  const [editing, setEditing] = useState<MemoryNote | 'new' | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const act = (work: Promise<unknown>) => { setFailure(null); work.catch(error => setFailure(error instanceof Error ? error.message : String(error))); };
  const note = editing === 'new' ? null : editing;
  return <section className="panel padded-panel">
    <ErrorBox message={failure || error} />
    <h2>Agentes recorrentes</h2>
    <p className="muted">Cada verificação lê apenas os caminhos aprovados. Sem novidades, nenhum modelo é chamado. Qualquer escrita precisa da sua aprovação.</p>
    {instances?.map(instance => <div key={instance.id}>
      <button className="text-link" onClick={() => setOpen(open === instance.id ? null : instance.id)}>{instance.id}</button>
      <span> · {instance.agent_id} r{instance.definition_revision} · {instance.sources.join(', ')} · limite diário {usd(instance.daily_micros)} · {instance.enabled ? 'ativo' : 'pausado'}</span>
      <Button onClick={() => act(api(`instances/${instance.id}/enabled`, 'POST', { enabled: !instance.enabled }))}>{instance.enabled ? 'Pausar' : 'Ativar'}</Button>
      {instance.enabled && <Button onClick={() => act(api(`instances/${instance.id}/check`, 'POST'))}>Verificar agora</Button>}
      {open === instance.id && <Detail id={instance.id} act={act} />}
    </div>)}
    {agents.length > 0 && <details><summary>Nova instância</summary><AsyncForm label="Salvar instância" submit={async form => {
      await api('instances', 'PUT', { id: String(form.get('id')), agent_id: String(form.get('agent')), sources: String(form.get('sources')).split('\n').map(line => line.trim()).filter(Boolean), verify: String(form.get('verify')).split('\n').filter(Boolean), interval_secs: Number(form.get('minutes')) * 60, per_check_micros: Math.round(Number(form.get('check')) * 1_000_000), daily_micros: Math.round(Number(form.get('daily')) * 1_000_000), enabled: false });
    }}>
      <Field label="Identificador"><input name="id" required pattern={idPattern} /></Field>
      <Field label="Agente (modelo HTTP)"><select name="agent">{agents.map(agent => <option key={agent.id} value={agent.id}>{agent.name}</option>)}</select></Field>
      <Field label="Fontes aprovadas, uma por linha"><textarea name="sources" required /></Field>
      <Field label="Verificação das propostas, um argumento por linha"><textarea name="verify" required /></Field>
      <div className="form-grid">
        <Field label="Intervalo em minutos"><input name="minutes" type="number" min="1" max="1440" defaultValue="60" required /></Field>
        <Field label="Teto por verificação (USD)"><input name="check" type="number" min="0.01" step="0.01" defaultValue="0.10" required /></Field>
        <Field label="Teto diário UTC (USD)"><input name="daily" type="number" min="0.01" step="0.01" defaultValue="1" required /></Field>
      </div>
    </AsyncForm></details>}
    <h2>Notas do projeto</h2>
    <p className="muted">Só notas marcadas entram no contexto dos agentes. Excluir remove do contexto e mantém o histórico.</p>
    {notes?.map(item => <div key={item.id}>
      <button className="text-link" onClick={() => setEditing(item)}>{item.id}</button>
      <span> · revisão {item.revision} por {item.author}{item.source_run_id ? ` (execução ${item.source_run_id})` : ''} · {item.selected ? 'no contexto' : 'fora do contexto'}</span>
      <Button tone="danger quiet" onClick={() => { if (window.confirm(`Excluir a nota ${item.id}?`)) act(api(`memory/${item.id}?revision=${item.revision}`, 'DELETE')); }}>Excluir</Button>
    </div>)}
    <Button onClick={() => setEditing('new')}>Nova nota</Button>
    {editing && <AsyncForm key={note?.id ?? 'new'} label="Salvar nota" submit={async form => {
      await api('memory', 'PUT', { id: note?.id ?? String(form.get('id')), content: String(form.get('content')), selected: form.get('selected') === 'on', expected_revision: note?.revision ?? null });
      setEditing(null);
    }}>
      {!note && <Field label="Identificador"><input name="id" required pattern={idPattern} /></Field>}
      <Field label="Conteúdo (até 8 KiB)"><textarea name="content" required defaultValue={note?.content} /></Field>
      <label className="check"><input type="checkbox" name="selected" defaultChecked={note?.selected} /><span>Incluir no contexto</span></label>
    </AsyncForm>}
  </section>;
}

function Detail({ id, act }: { id: string; act: (work: Promise<unknown>) => void }) {
  const { data, error } = useResource<InstanceDetail>(`instances/${id}`, 3000);
  if (!data) return <ErrorBox message={error} />;
  return <div>
    <h3>Propostas</h3>
    {data.proposals.map(proposal => <div key={proposal.id}>
      <strong>{proposal.action.title}</strong> · {proposal.status} · teto {usd(proposal.action.cost_micros)}
      <pre>{proposal.action.prompt}</pre>
      <p className="mono">{JSON.stringify(proposal.action.verify)}</p>
      {proposal.status === 'pending' && <>
        <Button tone="primary" onClick={() => act(api(`proposals/${proposal.id}/approve`, 'POST', { revision: proposal.revision }))}>Aprovar e executar</Button>
        <Button onClick={() => act(api(`proposals/${proposal.id}/reject`, 'POST', { revision: proposal.revision }))}>Rejeitar</Button>
      </>}
    </div>)}
    <h3>Verificações</h3>
    <ul>{data.checkins.map(checkin => <li key={checkin.id}>{new Date(checkin.created_at * 1000).toLocaleString('pt-BR')} · {checkinSummary(checkin)} · {usd(checkin.spent_micros ?? checkin.reserved_micros)}{checkin.report && <pre>{checkin.report}</pre>}</li>)}</ul>
  </div>;
}
