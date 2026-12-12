import { useState } from 'react';
import { Bot, FileText, Pause, Play, Plus, RefreshCw, Trash2 } from 'lucide-react';
import { api, useResource } from '../api/api';
import { AsyncForm, Button, ConfirmDialog, ErrorBox, Field, toast } from '../components/components';
import { checkinSummary, idPattern, usd } from '../utils/model';
import type { Agent, AgentInstance, InstanceDetail, MemoryNote } from '../types';

export function Instances({ agents }: { agents: Agent[] }) {
  const { data: instances, error } = useResource<AgentInstance[]>('instances', 3000);
  const { data: notes } = useResource<MemoryNote[]>('memory', 3000);
  const [open, setOpen] = useState<string | null>(null);
  const [editing, setEditing] = useState<MemoryNote | 'new' | null>(null);
  const [confirmNote, setConfirmNote] = useState<MemoryNote | null>(null);
  const [failure, setFailure] = useState<string | null>(null);

  const act = (work: Promise<unknown>, successMessage?: string) => {
    setFailure(null);
    work
      .then(() => {
        if (successMessage) toast(successMessage, 'success');
      })
      .catch(err => {
        const message = err instanceof Error ? err.message : String(err);
        setFailure(message);
        toast(message, 'error');
      });
  };

  const note = editing === 'new' ? null : editing;

  return (
    <div className="instances-stack">
      <ErrorBox message={failure || error} />

      <section className="panel">
        <div className="section-title">
          <h2>
            <Bot size={16} className="brand" />
            Agentes recorrentes
          </h2>
          <span>{instances?.length ?? 0}</span>
        </div>
        <div className="padded-panel">
          <p className="panel-lead">
            Cada verificação lê apenas os caminhos aprovados. Sem novidades, nenhum modelo é
            chamado. Qualquer escrita precisa da sua aprovação.
          </p>
          {instances && instances.length > 0 && (
            <div className="instance-list">
              {instances.map(instance => (
                <div className="instance-item" key={instance.id}>
                  <div className="instance-row">
                    <div className="grow">
                      <button
                        className="text-link"
                        onClick={() => setOpen(open === instance.id ? null : instance.id)}
                      >
                        {instance.id}
                      </button>
                      <p className="instance-meta">
                        {instance.agent_id} r{instance.definition_revision} ·{' '}
                        {instance.sources.join(', ')} · limite diário {usd(instance.daily_micros)} ·{' '}
                        {instance.enabled ? 'ativo' : 'pausado'}
                      </p>
                    </div>
                    <div className="inline-actions">
                      <Button
                        icon={instance.enabled ? Pause : Play}
                        onClick={() =>
                          act(
                            api(`instances/${instance.id}/enabled`, 'POST', {
                              enabled: !instance.enabled,
                            }),
                            instance.enabled ? 'Instância pausada' : 'Instância ativada'
                          )
                        }
                      >
                        {instance.enabled ? 'Pausar' : 'Ativar'}
                      </Button>
                      {instance.enabled && (
                        <Button
                          icon={RefreshCw}
                          onClick={() =>
                            act(
                              api(`instances/${instance.id}/check`, 'POST'),
                              'Verificação iniciada'
                            )
                          }
                        >
                          Verificar agora
                        </Button>
                      )}
                    </div>
                  </div>
                  {open === instance.id && <Detail id={instance.id} act={act} />}
                </div>
              ))}
            </div>
          )}
          {agents.length > 0 && (
            <details className="instance-disclosure">
              <summary>Nova instância</summary>
              <AsyncForm
                label="Salvar instância"
                submit={async form => {
                  await api('instances', 'PUT', {
                    id: String(form.get('id')),
                    agent_id: String(form.get('agent')),
                    sources: String(form.get('sources'))
                      .split('\n')
                      .map(line => line.trim())
                      .filter(Boolean),
                    verify: String(form.get('verify')).split('\n').filter(Boolean),
                    interval_secs: Number(form.get('minutes')) * 60,
                    per_check_micros: Math.round(Number(form.get('check')) * 1_000_000),
                    daily_micros: Math.round(Number(form.get('daily')) * 1_000_000),
                    enabled: false,
                  });
                  toast('Instância salva', 'success');
                }}
              >
                <Field label="Identificador">
                  <input name="id" required pattern={idPattern} />
                </Field>
                <Field label="Agente (modelo HTTP)">
                  <select name="agent">
                    {agents.map(agent => (
                      <option key={agent.id} value={agent.id}>
                        {agent.name}
                      </option>
                    ))}
                  </select>
                </Field>
                <Field label="Fontes aprovadas, uma por linha">
                  <textarea name="sources" required />
                </Field>
                <Field label="Verificação das propostas, um argumento por linha">
                  <textarea name="verify" required />
                </Field>
                <div className="form-grid">
                  <Field label="Intervalo em minutos">
                    <input
                      name="minutes"
                      type="number"
                      min="1"
                      max="1440"
                      defaultValue="60"
                      required
                    />
                  </Field>
                  <Field label="Teto por verificação (USD)">
                    <input
                      name="check"
                      type="number"
                      min="0.01"
                      step="0.01"
                      defaultValue="0.10"
                      required
                    />
                  </Field>
                  <Field label="Teto diário UTC (USD)">
                    <input
                      name="daily"
                      type="number"
                      min="0.01"
                      step="0.01"
                      defaultValue="1"
                      required
                    />
                  </Field>
                </div>
              </AsyncForm>
            </details>
          )}
        </div>
      </section>

      <section className="panel">
        <div className="section-title">
          <h2>
            <FileText size={16} className="brand" />
            Notas do projeto
          </h2>
          <span>{notes?.length ?? 0}</span>
          <div className="section-action">
            <Button icon={Plus} onClick={() => setEditing('new')}>
              Nova nota
            </Button>
          </div>
        </div>
        <div className="padded-panel">
          <p className="panel-lead">
            Só notas marcadas entram no contexto dos agentes. Excluir remove do contexto e mantém o
            histórico.
          </p>
          {notes && notes.length > 0 && (
            <div className="instance-list">
              {notes.map(item => (
                <div className="instance-row" key={item.id}>
                  <div className="grow">
                    <button className="text-link" onClick={() => setEditing(item)}>
                      {item.id}
                    </button>
                    <p className="instance-meta">
                      revisão {item.revision} por {item.author}
                      {item.source_run_id ? ` (execução ${item.source_run_id})` : ''} ·{' '}
                      {item.selected ? 'no contexto' : 'fora do contexto'}
                    </p>
                  </div>
                  <Button tone="danger quiet" icon={Trash2} onClick={() => setConfirmNote(item)}>
                    Excluir
                  </Button>
                </div>
              ))}
            </div>
          )}
          {editing && (
            <div className="instance-editor">
              <AsyncForm
                key={note?.id ?? 'new'}
                label="Salvar nota"
                submit={async form => {
                  await api('memory', 'PUT', {
                    id: note?.id ?? String(form.get('id')),
                    content: String(form.get('content')),
                    selected: form.get('selected') === 'on',
                    expected_revision: note?.revision ?? null,
                  });
                  setEditing(null);
                  toast('Nota salva', 'success');
                }}
              >
                {!note && (
                  <Field label="Identificador">
                    <input name="id" required pattern={idPattern} />
                  </Field>
                )}
                <Field label="Conteúdo (até 8 KiB)">
                  <textarea name="content" required defaultValue={note?.content} />
                </Field>
                <label className="check">
                  <input type="checkbox" name="selected" defaultChecked={note?.selected} />
                  <span>Incluir no contexto</span>
                </label>
              </AsyncForm>
            </div>
          )}
        </div>
      </section>

      {confirmNote && (
        <ConfirmDialog
          title="Excluir nota"
          message={`Excluir a nota "${confirmNote.id}" do contexto? O histórico será mantido.`}
          confirmLabel="Excluir"
          tone="danger"
          onConfirm={() => {
            act(
              api(`memory/${confirmNote.id}?revision=${confirmNote.revision}`, 'DELETE'),
              'Nota excluída'
            );
          }}
          onClose={() => setConfirmNote(null)}
        />
      )}
    </div>
  );
}

function Detail({
  id,
  act,
}: {
  id: string;
  act: (work: Promise<unknown>, successMessage?: string) => void;
}) {
  const { data, error } = useResource<InstanceDetail>(`instances/${id}`, 3000);
  if (!data) return <ErrorBox message={error} />;
  return (
    <div className="instance-detail">
      <h3>Propostas</h3>
      {data.proposals.map(proposal => (
        <div className="instance-proposal" key={proposal.id}>
          <strong>{proposal.action.title}</strong> · {proposal.status} · teto{' '}
          {usd(proposal.action.cost_micros)}
          <pre>{proposal.action.prompt}</pre>
          <p className="mono">{JSON.stringify(proposal.action.verify)}</p>
          {proposal.status === 'pending' && (
            <div className="inline-actions">
              <Button
                tone="primary"
                onClick={() =>
                  act(
                    api(`proposals/${proposal.id}/approve`, 'POST', {
                      revision: proposal.revision,
                    }),
                    'Proposta aprovada'
                  )
                }
              >
                Aprovar e executar
              </Button>
              <Button
                onClick={() =>
                  act(
                    api(`proposals/${proposal.id}/reject`, 'POST', { revision: proposal.revision }),
                    'Proposta rejeitada'
                  )
                }
              >
                Rejeitar
              </Button>
            </div>
          )}
        </div>
      ))}
      <h3>Verificações</h3>
      <ul>
        {data.checkins.map(checkin => (
          <li key={checkin.id}>
            {new Date(checkin.created_at * 1000).toLocaleString('pt-BR')} ·{' '}
            {checkinSummary(checkin)} · {usd(checkin.spent_micros ?? checkin.reserved_micros)}
            {checkin.report && <pre>{checkin.report}</pre>}
          </li>
        ))}
      </ul>
    </div>
  );
}
