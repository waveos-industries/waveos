import { useState } from 'react';
import { Play, Plus, Repeat, Save } from 'lucide-react';
import { api, useResource } from '../api/api';
import {
  AsyncForm,
  Button,
  Dialog,
  Empty,
  ErrorBox,
  Field,
  Loading,
  PageHead,
} from '../components/components';
import { command, loopStatus, usd } from '../utils/model';
import type { LoopDetail, LoopIndex, LoopRevision, Snapshot } from '../types';

const stepNames = { implement: 'Implementação', verify: 'Verificação', review: 'Revisão' };

function Timeline({ id, close }: { id: string; close: () => void }) {
  const { data, error } = useResource<LoopDetail>(`loop-runs/${id}`, 2000);
  const [failure, setFailure] = useState<string | null>(null);
  const [findings, setFindings] = useState('');
  async function send(path: 'decide' | 'resume' | 'cancel', body?: unknown) {
    setFailure(null);
    try {
      await api(`loop-runs/${id}/${path}`, 'POST', body);
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    }
  }
  if (!data)
    return (
      <Dialog title="Loop" onClose={close} wide>
        {error ? <ErrorBox message={error} /> : <Loading />}
      </Dialog>
    );
  const { run, steps, balance } = data;
  const reviewing = run.status === 'waiting' && run.phase === 'review';
  return (
    <Dialog title={run.definition.name} onClose={close} wide>
      <div className="dialog-body">
        <ErrorBox message={failure ?? error} />
        <p>
          <strong>{loopStatus(run)}</strong> · iteração {run.iteration} de{' '}
          {run.definition.max_iterations}
        </p>
        <p className="muted">
          Orçamento restante: {usd(balance.available.cost_micros)} · {balance.available.tokens}{' '}
          tokens
        </p>
        {run.reason && <p>{run.reason}</p>}
        <ol>
          {steps.map(step => (
            <li key={step.id}>
              <strong>{stepNames[step.kind]}</strong> · iteração {step.iteration} · {step.status}
              {step.task_id && <span className="muted"> · {step.task_id}</span>}
              {step.detail && <pre className="mono">{step.detail}</pre>}
            </li>
          ))}
        </ol>
        {reviewing && (
          <>
            <Field label="Observações da revisão">
              <textarea
                rows={3}
                value={findings}
                onChange={event => setFindings(event.target.value)}
              />
            </Field>
            <div className="head-actions">
              <Button
                tone="primary"
                onClick={() =>
                  void send('decide', { revision: run.revision, action: 'approve', findings })
                }
              >
                Aprovar
              </Button>
              <Button
                onClick={() =>
                  void send('decide', { revision: run.revision, action: 'revise', findings })
                }
              >
                Pedir ajustes
              </Button>
              <Button
                tone="danger quiet"
                onClick={() =>
                  void send('decide', { revision: run.revision, action: 'reject', findings })
                }
              >
                Rejeitar
              </Button>
            </div>
          </>
        )}
        {run.status !== 'finished' && (
          <div className="head-actions">
            {!reviewing && (
              <Button icon={Play} onClick={() => void send('resume')}>
                Retomar
              </Button>
            )}
            <Button
              tone="danger quiet"
              onClick={() => {
                if (window.confirm('Cancelar este Loop?')) void send('cancel');
              }}
            >
              Cancelar Loop
            </Button>
          </div>
        )}
      </div>
    </Dialog>
  );
}

export function Loops({ data }: { data: Snapshot }) {
  const { data: index, error } = useResource<LoopIndex>('loops', 3000);
  const [editing, setEditing] = useState<LoopRevision | 'new' | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const current = editing === 'new' ? null : editing;
  async function start(id: string) {
    setFailure(null);
    try {
      const run = await api<{ id: string }>(`loops/${id}/start`, 'POST', {
        request_id: crypto.randomUUID(),
      });
      setSelected(run.id);
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    }
  }
  return (
    <div className="page-content">
      <PageHead title="Loops" eyebrow="Implementar, verificar e revisar">
        <Button tone="primary" icon={Plus} onClick={() => setEditing('new')}>
          Novo Loop
        </Button>
      </PageHead>
      <p className="page-description">
        Um ciclo termina apenas quando a verificação passa e a revisão aprova, ou quando atinge um
        limite.
      </p>
      <ErrorBox message={failure ?? error} />
      {!index ? (
        <Loading />
      ) : index.definitions.length ? (
        <div className="automation-list">
          {index.definitions.map(definition => (
            <section className="panel automation-card" key={definition.id}>
              <span className="automation-icon blue">
                <Repeat size={23} />
              </span>
              <div className="grow">
                <button className="text-link" onClick={() => setEditing(definition)}>
                  {definition.name}
                </button>
                <p>
                  Revisão {definition.revision} · até {definition.max_iterations} iterações · teto{' '}
                  {usd(definition.cost_ceiling_micros)}
                </p>
                {index.runs
                  .filter(run => run.definition_id === definition.id)
                  .slice(0, 5)
                  .map(run => (
                    <div key={run.id}>
                      <button className="text-link" onClick={() => setSelected(run.id)}>
                        {run.created_at} · {loopStatus(run)} · iteração {run.iteration}
                      </button>
                    </div>
                  ))}
              </div>
              <Button icon={Play} onClick={() => void start(definition.id)}>
                Iniciar
              </Button>
            </section>
          ))}
        </div>
      ) : (
        <Empty icon={Repeat} title="Nenhum Loop definido">
          Crie um Loop com um objetivo, um comando de verificação e um teto de gasto.
        </Empty>
      )}
      {editing && (
        <Dialog title={current?.name ?? 'Novo Loop'} onClose={() => setEditing(null)}>
          <AsyncForm
            label="Publicar revisão"
            icon={Save}
            submit={async form => {
              await api('loops', 'POST', {
                id: current?.id ?? `loop-${crypto.randomUUID().slice(0, 8)}`,
                name: String(form.get('name')),
                prompt: String(form.get('prompt')),
                verify: command(String(form.get('verify'))),
                agent: String(form.get('agent')) || null,
                reviewer: String(form.get('reviewer')) || null,
                human_approval: form.get('human') === 'on',
                max_iterations: Number(form.get('iterations')),
                max_failures: current?.max_failures ?? 2,
                cost_ceiling_micros: Math.round(Number(form.get('budget')) * 1_000_000),
                token_budget: Number(form.get('tokens')),
                context: current?.context ?? [],
                mode: current?.mode ?? null,
              });
              setEditing(null);
            }}
          >
            <Field label="Nome">
              <input name="name" required autoFocus defaultValue={current?.name} />
            </Field>
            <Field label="Objetivo">
              <textarea name="prompt" rows={4} required defaultValue={current?.prompt} />
            </Field>
            <Field label="Comando de verificação" hint="Lista JSON de argumentos, sem shell.">
              <input
                className="mono"
                name="verify"
                required
                defaultValue={current ? JSON.stringify(current.verify) : ''}
                placeholder='["cargo", "test"]'
              />
            </Field>
            <div className="form-grid">
              <Field label="Agente">
                <select name="agent" defaultValue={current?.agent ?? ''}>
                  <option value="">Roteamento padrão</option>
                  {data.agents.map(agent => (
                    <option key={agent.id} value={agent.id}>
                      {agent.name}
                    </option>
                  ))}
                </select>
              </Field>
              <Field label="Agente revisor">
                <select name="reviewer" defaultValue={current?.reviewer ?? ''}>
                  <option value="">Nenhum</option>
                  {data.agents.map(agent => (
                    <option key={agent.id} value={agent.id}>
                      {agent.name}
                    </option>
                  ))}
                </select>
              </Field>
            </div>
            <div className="form-grid">
              <Field label="Máximo de iterações">
                <input
                  name="iterations"
                  type="number"
                  min="1"
                  max="20"
                  required
                  defaultValue={current?.max_iterations ?? 3}
                />
              </Field>
              <Field label="Teto em USD">
                <input
                  name="budget"
                  type="number"
                  min="0.01"
                  step="0.01"
                  required
                  defaultValue={
                    (current?.cost_ceiling_micros ?? data.config.policy.cost_ceiling_micros) /
                    1_000_000
                  }
                />
              </Field>
              <Field label="Teto de tokens">
                <input
                  name="tokens"
                  type="number"
                  min="1"
                  required
                  defaultValue={current?.token_budget ?? data.config.policy.token_budget}
                />
              </Field>
            </div>
            <label className="check">
              <input
                type="checkbox"
                name="human"
                defaultChecked={current?.human_approval ?? true}
              />
              <span>Exigir aprovação humana</span>
            </label>
          </AsyncForm>
        </Dialog>
      )}
      {selected && <Timeline id={selected} close={() => setSelected(null)} />}
    </div>
  );
}
