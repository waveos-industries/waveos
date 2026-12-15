import { useState } from 'react';
import { Clock3, Plus, Save, Timer, Trash2 } from 'lucide-react';
import { api, useResource } from '../api/api';
import {
  AsyncForm,
  Button,
  ConfirmDialog,
  Dialog,
  Empty,
  ErrorBox,
  Field,
  PageHead,
  toast,
} from '../components/components';
import { firingSummary, usd } from '../utils/model';
import { buildWave, useNow, Wave } from '../components/wave';
import type { Schedule, ScheduleHistory, Snapshot } from '../types';

function countLabel(schedules: Schedule[]): string {
  const active = schedules.filter(item => item.enabled).length;
  return `${schedules.length} ${schedules.length === 1 ? 'cadastrada' : 'cadastradas'}, ${active} ${active === 1 ? 'ativa' : 'ativas'}`;
}

function interval(schedule: Schedule): string {
  if (schedule.event) return 'evento do GitHub';
  return schedule.interval_secs >= 3600
    ? `a cada ${schedule.interval_secs / 3600} h`
    : `a cada ${schedule.interval_secs / 60} min`;
}

function ScheduleRow({
  schedule,
  edit,
  history,
  toggle,
}: {
  schedule: Schedule;
  edit: () => void;
  history: () => void;
  toggle: () => void;
}) {
  const firings =
    useResource<ScheduleHistory>(`schedules/${schedule.id}/history`, 10_000).data?.firings ?? [];
  const now = useNow();
  const times = firings.map(firing => (firing.started_at ?? firing.scheduled_at) * 1000);
  const from = times.length ? Math.min(...times) : now;

  return (
    <>
      <div className="automation-row" role="row">
        <span role="cell" className="automation-name">
          <button className="text-link" title={schedule.title} onClick={edit}>
            {schedule.title}
          </button>
          <small>
            {schedule.loop_id ? `Loop ${schedule.loop_id}, ` : ''}
            {schedule.runs} / {schedule.max_runs} execuções,{' '}
            {schedule.enabled
              ? `próxima ${new Date(schedule.next_run * 1000).toLocaleString('pt-BR')}`
              : 'pausada'}
          </small>
        </span>
        <span role="cell">{interval(schedule)}</span>
        <span role="cell" className="mono">
          {usd(schedule.remaining_micros)}
        </span>
        <span role="cell" className="automation-runs">
          <Wave
            values={buildWave(
              times.map(time => new Date(time).toISOString()),
              from,
              now,
              40
            )}
            state={times.length ? 'InProgress' : 'Planned'}
          />
          <Button icon={Clock3} title="Histórico" onClick={history} />
        </span>
        <span role="cell">
          <input
            type="checkbox"
            role="switch"
            aria-label={`Ativar ${schedule.title}`}
            checked={schedule.enabled}
            onChange={toggle}
          />
        </span>
      </div>
      {schedule.last_error && <ErrorBox message={schedule.last_error} />}
    </>
  );
}

export function Automations({ data }: { data: Snapshot }) {
  const [editing, setEditing] = useState<Schedule | null>(null);
  const [confirmDelete, setConfirmDelete] = useState<Schedule | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [history, setHistory] = useState<{ title: string; data: ScheduleHistory } | null>(null);

  async function showHistory(schedule: Schedule) {
    try {
      setHistory({
        title: schedule.title,
        data: await api<ScheduleHistory>(`schedules/${schedule.id}/history`),
      });
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast(message, 'error');
    }
  }

  async function toggle(schedule: Schedule) {
    try {
      await api(`schedules/${schedule.id}/toggle`, 'POST', { enabled: !schedule.enabled });
      toast(schedule.enabled ? 'Automação pausada' : 'Automação ativada', 'success');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setError(message);
      toast(message, 'error');
    }
  }

  function create() {
    setEditing({
      id: `schedule-${crypto.randomUUID().slice(0, 8)}`,
      title: '',
      task_id: data.tasks[0]?.id ?? '',
      interval_secs: 3600,
      enabled: false,
      max_runs: 3,
      remaining_micros: data.config.policy.cost_ceiling_micros * 3,
      runs: 0,
      next_run: 0,
      last_error: null,
    });
  }

  return (
    <div className="page-content">
      <PageHead title="Automações" eyebrow={countLabel(data.schedules)}>
        <Button tone="primary" icon={Plus} onClick={create} disabled={!data.tasks.length}>
          Nova automação
        </Button>
      </PageHead>
      <ErrorBox message={error} />
      {data.schedules.length ? (
        <div className="automation-table" role="table" aria-label="Automações">
          <div className="automation-row automation-head" role="row">
            <span role="columnheader">Automação</span>
            <span role="columnheader">Intervalo</span>
            <span role="columnheader">Reserva</span>
            <span role="columnheader">Últimas execuções</span>
            <span role="columnheader">Ativa</span>
          </div>
          {data.schedules.map(schedule => (
            <ScheduleRow
              key={schedule.id}
              schedule={schedule}
              edit={() => setEditing(schedule)}
              history={() => void showHistory(schedule)}
              toggle={() => void toggle(schedule)}
            />
          ))}
        </div>
      ) : (
        <Empty
          icon={Timer}
          title="Seu trabalho pode continuar no horário certo"
          action={
            <Button icon={Plus} onClick={create} disabled={!data.tasks.length}>
              Criar automação
            </Button>
          }
        >
          {data.tasks.length
            ? 'Use uma tarefa existente como modelo e defina quando ela deve voltar a executar.'
            : 'Crie uma tarefa primeiro. Ela será o modelo das próximas execuções.'}
        </Empty>
      )}

      <p className="page-note">
        As automações funcionam enquanto o daemon do WaveOS estiver em execução.
      </p>

      {editing && (
        <Dialog title={editing.title || 'Nova automação'} onClose={() => setEditing(null)}>
          <AsyncForm
            label="Salvar automação"
            icon={Save}
            submit={async form => {
              await api(`schedules/${editing.id}`, 'PUT', {
                ...editing,
                title: String(form.get('title')),
                task_id: editing.loop_id ? '' : String(form.get('task')),
                interval_secs: Number(form.get('minutes')) * 60,
                max_runs: Number(form.get('runs')),
                remaining_micros: Math.round(Number(form.get('budget')) * 1_000_000),
                enabled: form.get('enabled') === 'on',
              });
              setEditing(null);
              toast('Automação salva', 'success');
            }}
          >
            <Field label="Nome">
              <input
                name="title"
                required
                autoFocus
                defaultValue={editing.title}
                placeholder="Ex.: verificar regressões"
              />
            </Field>
            {!editing.loop_id && (
              <Field label="Tarefa modelo">
                <select name="task" defaultValue={editing.task_id} required>
                  {data.tasks.map(task => (
                    <option key={task.id} value={task.id}>
                      {task.title}
                    </option>
                  ))}
                </select>
              </Field>
            )}
            <div className="form-grid">
              <Field label="Intervalo em minutos">
                <input
                  name="minutes"
                  type="number"
                  min="1"
                  max="1440"
                  required
                  defaultValue={editing.interval_secs / 60}
                />
              </Field>
              <Field label="Máximo de execuções">
                <input
                  name="runs"
                  type="number"
                  min={Math.max(1, editing.runs)}
                  max="1000"
                  required
                  defaultValue={editing.max_runs}
                />
              </Field>
            </div>
            <Field
              label="Reserva disponível (USD)"
              hint="Cada execução desconta o teto completo da tarefa antes de começar."
            >
              <input
                name="budget"
                type="number"
                min="0"
                step="0.01"
                required
                defaultValue={editing.remaining_micros / 1_000_000}
              />
            </Field>
            <label className="check">
              <input type="checkbox" name="enabled" defaultChecked={editing.enabled} />
              <span>Ativar execução automática com estas condições</span>
            </label>
            <p className="muted">
              As repetições não exigem um teste inicial falhando. O comando da tarefa modelo será
              executado novamente.
            </p>
            {data.schedules.some(schedule => schedule.id === editing.id) && (
              <Button tone="danger quiet" icon={Trash2} onClick={() => setConfirmDelete(editing)}>
                Excluir automação
              </Button>
            )}
          </AsyncForm>
        </Dialog>
      )}

      {confirmDelete && (
        <ConfirmDialog
          title="Excluir automação"
          message={`Excluir a automação "${confirmDelete.title || confirmDelete.id}"?`}
          confirmLabel="Excluir"
          tone="danger"
          onConfirm={async () => {
            try {
              await api(`schedules/${confirmDelete.id}`, 'DELETE');
              setEditing(null);
              toast('Automação excluída', 'success');
            } catch (err) {
              const message = err instanceof Error ? err.message : String(err);
              setError(message);
              toast(message, 'error');
            }
          }}
          onClose={() => setConfirmDelete(null)}
        />
      )}

      {history && (
        <Dialog title={`Histórico · ${history.title}`} onClose={() => setHistory(null)} wide>
          <div className="form">
            {history.data.firings.length ? (
              <ul>
                {history.data.firings.map(firing => (
                  <li key={firing.id}>
                    <strong>{new Date(firing.scheduled_at * 1000).toLocaleString('pt-BR')}</strong>{' '}
                    {firingSummary(firing)}
                    {firing.started_at
                      ? ` · início ${new Date(firing.started_at * 1000).toLocaleString('pt-BR')}`
                      : ''}
                  </li>
                ))}
              </ul>
            ) : (
              <p className="muted">Nenhum disparo registrado.</p>
            )}
            {history.data.deliveries
              .filter(delivery => delivery.status === 'rejected')
              .map(delivery => (
                <p key={delivery.delivery_id}>
                  Entrega {delivery.delivery_id} recusada: {delivery.reason}
                </p>
              ))}
          </div>
        </Dialog>
      )}
    </div>
  );
}
