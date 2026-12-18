import { useState } from 'react';
import {
  ArrowRight,
  ArrowUpRight,
  Bot,
  FolderGit2,
  Plus,
  ShieldCheck,
  Sparkles,
} from 'lucide-react';
import { useResource } from '../api/api';
import { Button, PageHead, StateBadge } from '../components/components';
import { activeStates, eventTime, shortId, usd } from '../utils/model';
import type { Detail, Evidence, Snapshot, Task, View } from '../types';
import { Wave, buildWave, useActivity, useNow, type ActivityEvent } from '../components/wave';

const BUCKETS = 40;
const DAY = 86_400_000;
const ROWS = 8;

const rank = (task: Task) =>
  task.state === 'NeedsYou'
    ? 0
    : activeStates.includes(task.state)
      ? 1
      : task.state === 'Planned'
        ? 2
        : 3;

const plural = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

function startOfDay() {
  const now = new Date();
  return new Date(now.getFullYear(), now.getMonth(), now.getDate()).getTime();
}

export function Dashboard({
  data,
  open,
  navigate,
  create,
  plan,
}: {
  data: Snapshot;
  open: (task: Task) => void;
  navigate: (view: View) => void;
  create: () => void;
  plan?: () => void;
}) {
  const [range, setRange] = useState<'today' | 'week'>('today');
  const [today] = useState(startOfDay);
  const since = range === 'today' ? today : today - 6 * DAY;
  const activity = useActivity(new Date(since).toISOString());
  const now = useNow();

  const tasks = data.tasks.filter(task => !task.archived && task.state !== 'Canceled');
  const attention = tasks.filter(task => task.state === 'NeedsYou');
  const active = tasks.filter(task => activeStates.includes(task.state));
  const done = tasks.filter(task => task.state === 'Done');
  const rows = [...tasks].sort((a, b) => rank(a) - rank(b));
  const configured = [data.config.models.fast, data.config.models.deep].some(model =>
    model.transport === 'acp'
      ? model.command.length > 0 || Boolean(model.runtime)
      : model.endpoint && model.name && model.input_micros_per_million > 0
  );

  const visibleRows = rows.slice(0, ROWS);
  const hasActivity = visibleRows.some(task => (activity[task.id]?.length ?? 0) > 0);
  const starts = Object.values(activity)
    .flat()
    .map(event => eventTime(event.at));
  const from =
    range === 'week' ? since : Math.max(since, Math.min(now - 3_600_000, ...starts) - 60_000);
  const ticks = [0, 1, 2, 3, 4, 5].map(index => {
    const time = new Date(from + ((now - from) * index) / 6);
    return range === 'week'
      ? time.toLocaleDateString('pt-BR', { day: '2-digit', month: '2-digit' })
      : time.toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
  });
  const summary = [
    `${attention.length} na sua vez`,
    `${active.length} em curso`,
    plural(done.length, 'verificada', 'verificadas'),
  ].join(', ');

  return (
    <div className="page-content dashboard">
      <PageHead title="Visão geral" eyebrow={summary}>
        <div className="view-toggle">
          <button className={range === 'today' ? 'selected' : ''} onClick={() => setRange('today')}>
            Hoje
          </button>
          <button className={range === 'week' ? 'selected' : ''} onClick={() => setRange('week')}>
            Semana
          </button>
        </div>
        {plan && (
          <Button icon={Sparkles} onClick={plan}>
            Planejar
          </Button>
        )}
        <Button icon={Plus} tone="primary" onClick={create}>
          Nova tarefa
        </Button>
      </PageHead>

      {!configured && (
        <section className="setup-banner">
          <div className="setup-mark">
            <Bot size={25} strokeWidth={1.5} />
          </div>
          <div>
            <h2>Conecte seu primeiro agente</h2>
            <p>Configure sua CLI ACP ou um provedor HTTP para começar a executar tarefas.</p>
          </div>
          <Button icon={ArrowRight} onClick={() => navigate('agents')}>
            Configurar agentes
          </Button>
        </section>
      )}

      {rows.length ? (
        <div className={`timeline-table ${hasActivity ? '' : 'timeline-quiet'}`}>
          <div className="timeline-row timeline-head">
            <span>Tarefa</span>
            {hasActivity ? (
              <span className="timeline-ticks mono">
                {ticks.map((tick, index) => (
                  <span key={index}>{tick}</span>
                ))}
              </span>
            ) : (
              <span className="timeline-quiet-label">
                {range === 'today' ? 'Sem atividade hoje' : 'Sem atividade na semana'}
              </span>
            )}
            <span className="timeline-end">Gasto e situação</span>
          </div>
          {visibleRows.map(task => (
            <button className="timeline-row" key={task.id} onClick={() => open(task)}>
              <span className="timeline-task">
                <strong title={task.title}>{task.title}</strong>
                <small title={task.id}>
                  {shortId(task.id)}
                  {task.agent ? `, ${task.agent}` : ''}
                </small>
              </span>
              <Wave
                values={buildWave(
                  (activity[task.id] ?? []).map(event => event.at),
                  from,
                  now,
                  hasActivity ? BUCKETS : 16
                )}
                state={task.state}
              />
              <span className="timeline-end">
                <span className="mono muted">{usd(task.spent_micros)}</span>
                <StateBadge task={task} />
              </span>
            </button>
          ))}
          <button className="timeline-more" onClick={() => navigate('tasks')}>
            {rows.length > ROWS ? `Mais ${rows.length - ROWS} em Tarefas` : 'Todas as tarefas'}
            <ArrowUpRight size={12} />
          </button>
        </div>
      ) : (
        <div className="first-task">
          <Wave values={buildWave([], 0, 1, BUCKETS)} state="Planned" />
          <h2>Um objetivo. Um fluxo de trabalho.</h2>
          <p>Planeje, execute e revise o trabalho dos seus agentes sem perder o contexto.</p>
          <Button icon={Plus} tone="primary" onClick={create}>
            Criar primeira tarefa
          </Button>
        </div>
      )}

      <div className="overview-foot">
        <Attention
          task={attention[0]}
          events={activity[attention[0]?.id ?? '']}
          now={now}
          open={open}
        />
        <section>
          {done.length ? (
            <Proof key={done[done.length - 1].id} task={done[done.length - 1]} />
          ) : (
            <>
              <h2>Prova</h2>
              <p className="muted">A verificação da próxima tarefa concluída aparece aqui.</p>
            </>
          )}
        </section>
        <Budget tasks={tasks} navigate={navigate} />
      </div>

      <footer className="dashboard-foot">
        <span>
          <FolderGit2 size={13} />
          {data.project.path}
        </span>
        <span>WaveOS {data.version} · Local</span>
      </footer>
    </div>
  );
}

function Attention({
  task,
  events,
  now,
  open,
}: {
  task?: Task;
  events?: ActivityEvent[];
  now: number;
  open: (task: Task) => void;
}) {
  const last = events?.[events.length - 1];
  const minutes = last ? Math.max(0, Math.round((now - eventTime(last.at)) / 60_000)) : null;
  return (
    <section className={task ? 'needs' : ''}>
      <h2>Sua vez</h2>
      {task ? (
        <>
          <code className="command-box">
            {task.permission_pending || task.reason || task.title}
          </code>
          <p className="muted">
            {task.id}
            {minutes === null ? '' : `, parada há ${minutes} min`}. {task.title}
          </p>
          <div>
            <Button icon={ShieldCheck} tone="attention" onClick={() => open(task)}>
              Revisar
            </Button>
          </div>
        </>
      ) : (
        <p className="muted">Quando um agente precisar de uma decisão, ela aparecerá aqui.</p>
      )}
    </section>
  );
}

function Proof({ task }: { task: Task }) {
  const { data } = useResource<Detail>(`tasks/${encodeURIComponent(task.id)}`);
  const evidence = (data?.events ?? [])
    .filter(event => event.kind === 'evidence')
    .map(event => event.payload as Evidence);
  const before = evidence.find(item => item.phase === 'before');
  const after = evidence.filter(item => item.phase !== 'before').at(-1);
  const last = after ?? before;
  return (
    <>
      <h2>Prova da {task.id}</h2>
      {last ? (
        <>
          <div className="proof">
            {[
              ['Antes', before],
              ['Depois', after],
            ].map(
              ([label, item]) =>
                item &&
                typeof item === 'object' && (
                  <span
                    key={label as string}
                    className={item.exit_code === 0 ? 'passed' : 'failed'}
                  >
                    <strong>
                      {label as string}: {item.exit_code === 0 ? 'passou' : 'falhou'}
                    </strong>
                    <code>exit {item.exit_code ?? 'interrompido'}</code>
                  </span>
                )
            )}
          </div>
          <code className="muted break">{last.command.join(' ')}</code>
          <code className="muted">repo sha256 {last.fingerprint.slice(0, 12)}</code>
        </>
      ) : (
        <p className="muted">{data ? 'Nenhuma evidência registrada.' : 'Carregando…'}</p>
      )}
    </>
  );
}

function Budget({ tasks, navigate }: { tasks: Task[]; navigate: (view: View) => void }) {
  const spent = tasks.reduce((sum, task) => sum + task.spent_micros, 0);
  const ceiling = tasks.reduce((sum, task) => sum + task.cost_ceiling_micros, 0);
  const reserved = tasks
    .filter(task => activeStates.includes(task.state))
    .reduce((sum, task) => sum + Math.max(0, task.cost_ceiling_micros - task.spent_micros), 0);
  const share = (value: number) => (ceiling ? Math.min(100, (value / ceiling) * 100) : 0);
  return (
    <section>
      <h2>
        <button className="text-link" onClick={() => navigate('budget')}>
          Orçamento
        </button>
      </h2>
      <strong className="budget-total">{usd(spent)}</strong>
      <div className="budget-split">
        <span style={{ width: `${share(spent)}%` }} />
        <span style={{ width: `${share(reserved)}%` }} />
      </div>
      <p className="muted">De {usd(ceiling)}. A faixa clara é o que está reservado.</p>
    </section>
  );
}
