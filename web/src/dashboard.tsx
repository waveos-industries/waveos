import {
  ArrowRight,
  ArrowUpRight,
  Bot,
  Check,
  CircleDollarSign,
  FolderGit2,
  Inbox,
  Plus,
  ShieldCheck,
  Waves,
} from 'lucide-react';
import { Button, Empty, PageHead, TaskRow } from './components';
import { activeStates, usd } from './model';
import type { Snapshot, Task, View } from './types';

export function Dashboard({
  data,
  open,
  navigate,
  create,
}: {
  data: Snapshot;
  open: (task: Task) => void;
  navigate: (view: View) => void;
  create: () => void;
}) {
  const attention = data.tasks.filter(task => task.state === 'NeedsYou');
  const active = data.tasks.filter(task => activeStates.includes(task.state));
  const done = data.tasks.filter(task => task.state === 'Done');
  const spent = data.tasks.reduce((sum, task) => sum + task.spent_micros, 0);
  const configured = [data.config.models.fast, data.config.models.deep].some(model =>
    model.transport === 'acp'
      ? model.command.length > 0 || Boolean(model.runtime)
      : model.endpoint && model.name && model.input_micros_per_million > 0
  );
  return (
    <div className="page-content dashboard">
      <PageHead eyebrow={data.project.name} title="Seu espaço de trabalho">
        <Button icon={Plus} tone="primary" onClick={create}>
          Nova tarefa
        </Button>
      </PageHead>
      <div className="kpi-strip">
        {[
          {
            label: 'Precisam de você',
            value: attention.length,
            icon: ShieldCheck,
            color: 'amber',
            view: 'sessions' as const,
          },
          {
            label: 'Em execução',
            value: active.length,
            icon: Waves,
            color: 'blue',
            view: 'sessions' as const,
          },
          {
            label: 'Concluídas',
            value: done.length,
            icon: Check,
            color: 'green',
            view: 'tasks' as const,
          },
          {
            label: 'Gasto registrado',
            value: usd(spent),
            icon: CircleDollarSign,
            color: '',
            view: 'budget' as const,
          },
        ].map(item => (
          <button className="kpi" key={item.label} onClick={() => navigate(item.view)}>
            <span>
              <item.icon size={15} className={item.color} />
              {item.label}
              <ArrowUpRight size={12} />
            </span>
            <strong>{item.value}</strong>
          </button>
        ))}
      </div>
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
      <div className="dashboard-grid">
        <section className="panel">
          <div className="section-title">
            <h2>
              <ShieldCheck size={16} className="amber" />
              Precisa de você
            </h2>
            <span>{attention.length}</span>
            <button onClick={() => navigate('sessions')}>
              Ver quadro
              <ArrowUpRight size={12} />
            </button>
          </div>
          {attention.length ? (
            attention
              .slice(0, 6)
              .map(task => <TaskRow key={task.id} task={task} onOpen={() => open(task)} />)
          ) : (
            <Empty compact icon={Inbox} title="Tudo em dia">
              Quando um agente precisar de uma decisão, ela aparecerá aqui.
            </Empty>
          )}
        </section>
        <section className="panel">
          <div className="section-title">
            <h2>
              <Waves size={16} className="blue" />
              Trabalhando agora
            </h2>
            <span>{active.length}</span>
          </div>
          {active.length ? (
            active.map(task => <TaskRow key={task.id} task={task} onOpen={() => open(task)} />)
          ) : (
            <Empty
              compact
              icon={Bot}
              title="Nenhum agente em execução"
              action={
                <Button icon={Plus} onClick={create}>
                  Criar tarefa
                </Button>
              }
            >
              Defina o objetivo. Acompanhe o progresso por aqui.
            </Empty>
          )}
        </section>
      </div>
      <section className="panel">
        <div className="section-title">
          <h2>
            <FolderGit2 size={16} />
            Trabalho recente
          </h2>
          <button onClick={() => navigate('tasks')}>
            Todas as tarefas
            <ArrowUpRight size={12} />
          </button>
        </div>
        {data.tasks.length ? (
          data.tasks
            .filter(task => !task.archived)
            .slice(-6)
            .reverse()
            .map(task => <TaskRow key={task.id} task={task} onOpen={() => open(task)} />)
        ) : (
          <div className="first-task">
            <div className="wave-illustration">
              <Waves size={70} strokeWidth={0.8} />
              <span />
            </div>
            <h2>Um objetivo. Um fluxo de trabalho.</h2>
            <p>
              Planeje, execute e revise o trabalho dos seus agentes
              <br />
              sem perder o contexto.
            </p>
            <Button icon={Plus} tone="primary" onClick={create}>
              Criar primeira tarefa
            </Button>
          </div>
        )}
      </section>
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
