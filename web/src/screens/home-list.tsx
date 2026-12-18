import { useState } from 'react';
import { ArrowRight, Bot, Inbox, Plus, RotateCcw, Search, Sparkles, Trash2 } from 'lucide-react';
import { api } from '../api/api';
import { Button, Empty, PageHead, PriorityBadge, toast } from '../components/components';
import { compactUsd } from '../utils/format';
import { activeStates, shortId } from '../utils/model';
import type { Snapshot, Task, TaskState, View } from '../types';

export type HomeFilter = 'all' | 'needs' | 'active' | 'done' | 'archived';

type HomeSort = 'relevance' | 'cost' | 'title';

const homeStateLabels: Record<TaskState, string> = {
  Planned: 'Planejada',
  Slicing: 'Em curso',
  Routing: 'Em curso',
  InProgress: 'Em curso',
  Verifying: 'Verificando',
  NeedsYou: 'Precisa de você',
  Done: 'Concluída',
  Canceled: 'Cancelada',
};

function stateTone(state: TaskState): string {
  if (state === 'NeedsYou') return 'needs';
  if (activeStates.includes(state)) return 'active';
  if (state === 'Done') return 'done';
  return 'muted';
}

function relevanceRank(task: Task): number {
  if (task.state === 'NeedsYou') return 0;
  if (activeStates.includes(task.state)) return 1;
  if (task.state === 'Planned') return 2;
  if (task.state === 'Done') return 3;
  return 4;
}

export function HomeList({
  data,
  open,
  navigate,
  create,
  plan,
  filter,
  onFilterChange,
}: {
  data: Snapshot;
  open: (task: Task) => void;
  navigate: (view: View) => void;
  create: () => void;
  plan?: () => void;
  filter: HomeFilter;
  onFilterChange: (filter: HomeFilter) => void;
}) {
  const [search, setSearch] = useState('');
  const [sort, setSort] = useState<HomeSort>('relevance');
  const [restoringId, setRestoringId] = useState<string | null>(null);

  const nonArchived = data.tasks.filter(task => !task.archived);
  const needsCount = nonArchived.filter(task => task.state === 'NeedsYou').length;
  const activeCount = nonArchived.filter(task => activeStates.includes(task.state)).length;
  const doneCount = nonArchived.filter(task => task.state === 'Done').length;
  const archivedCount = data.tasks.filter(task => Boolean(task.archived)).length;

  const configured = [data.config.models.fast, data.config.models.deep].some(model =>
    model.transport === 'acp'
      ? model.command.length > 0 || Boolean(model.runtime)
      : model.endpoint && model.name && model.input_micros_per_million > 0
  );

  const query = search.trim().toLocaleLowerCase();

  const matching = data.tasks
    .filter(task => {
      if (filter === 'archived') return Boolean(task.archived);
      if (task.archived) return false;
      if (filter === 'needs') return task.state === 'NeedsYou';
      if (filter === 'active') return activeStates.includes(task.state);
      if (filter === 'done') return task.state === 'Done';
      return true;
    })
    .filter(task => !query || task.title.toLocaleLowerCase().includes(query))
    .sort((a, b) => {
      if (sort === 'cost') return b.spent_micros - a.spent_micros;
      if (sort === 'title') return a.title.localeCompare(b.title, 'pt-BR');
      const diff = relevanceRank(a) - relevanceRank(b);
      return diff !== 0 ? diff : b.spent_micros - a.spent_micros;
    });

  const filters: { id: HomeFilter; label: string; count: number }[] = [
    { id: 'all', label: 'Todas', count: nonArchived.length },
    { id: 'needs', label: 'Precisam de você', count: needsCount },
    { id: 'active', label: 'Em curso', count: activeCount },
    { id: 'done', label: 'Concluídas', count: doneCount },
    { id: 'archived', label: 'Arquivadas', count: archivedCount },
  ];

  async function restore(task: Task) {
    setRestoringId(task.id);
    try {
      await api(`tasks/${encodeURIComponent(task.id)}/restore`, 'POST');
      toast('Tarefa restaurada', 'success');
    } catch (err) {
      toast(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setRestoringId(null);
    }
  }

  const summary = `${needsCount} precisam de você · ${activeCount} em curso · ${doneCount} concluídas`;

  return (
    <div className="page-content home-list-page">
      <PageHead title="Início" eyebrow={summary}>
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

      <div className="home-toolbar">
        <label className="search-box home-search">
          <Search size={15} />
          <input
            value={search}
            onChange={event => setSearch(event.target.value)}
            aria-label="Buscar tarefas por título"
            placeholder="Buscar por título…"
          />
        </label>
        <div className="home-filter-pills" role="group" aria-label="Filtrar por estado">
          {filters.map(item => (
            <button
              key={item.id}
              type="button"
              className={`home-filter-pill ${filter === item.id ? 'active' : ''}`}
              aria-pressed={filter === item.id}
              onClick={() => onFilterChange(item.id)}
            >
              <span>{item.label}</span>
              {item.count > 0 && <small>{item.count}</small>}
            </button>
          ))}
        </div>
        <select
          className="home-sort"
          aria-label="Ordenar tarefas"
          value={sort}
          onChange={event => setSort(event.target.value as HomeSort)}
        >
          <option value="relevance">Relevância</option>
          <option value="cost">Maior custo</option>
          <option value="title">Título</option>
        </select>
      </div>

      {matching.length > 0 ? (
        <div className="home-list" role="list" aria-label="Lista de tarefas">
          {matching.map(task => {
            const cost = compactUsd(task.spent_micros);
            return (
              <div
                className={`home-row ${task.archived ? 'archived' : ''}`}
                role="listitem"
                key={task.id}
              >
                <button type="button" className="home-row-main" onClick={() => open(task)}>
                  <span className={`home-state-dot ${stateTone(task.state)}`} aria-hidden="true">
                    {task.archived ? <Trash2 size={13} /> : <i />}
                  </span>
                  <span className="home-row-id mono">{shortId(task.id)}</span>
                  <span className="home-row-title">{task.title}</span>
                  <PriorityBadge priority={task.priority} />
                  {cost && <span className="home-cost-chip mono">{cost}</span>}
                  <span className={`home-state-label ${stateTone(task.state)}`}>
                    {homeStateLabels[task.state]}
                  </span>
                </button>
                {task.archived && (
                  <Button
                    icon={RotateCcw}
                    disabled={restoringId === task.id}
                    onClick={() => void restore(task)}
                  >
                    {restoringId === task.id ? 'Restaurando…' : 'Restaurar'}
                  </Button>
                )}
              </div>
            );
          })}
        </div>
      ) : (
        <Empty
          icon={Inbox}
          title={
            query || filter !== 'all'
              ? 'Nenhuma tarefa corresponde ao filtro'
              : 'Nenhuma tarefa neste projeto'
          }
          action={
            query || filter !== 'all' ? (
              <Button
                onClick={() => {
                  setSearch('');
                  onFilterChange('all');
                }}
              >
                Limpar filtros
              </Button>
            ) : (
              <Button icon={Plus} tone="primary" onClick={create}>
                Nova tarefa
              </Button>
            )
          }
        >
          {query || filter !== 'all'
            ? 'Ajuste a busca ou alterne o filtro de estado para ver outras tarefas.'
            : 'Crie sua primeira tarefa para acompanhar o trabalho dos agentes em uma lista única.'}
        </Empty>
      )}
    </div>
  );
}
