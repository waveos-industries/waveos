import { useState } from 'react';
import { GitBranch, List, Plus } from 'lucide-react';
import { api } from '../api/api';
import { Avatar } from '../components/avatar';
import { Button, ErrorBox } from '../components/components';
import { Wave, taskWave, type Activity } from '../components/wave';
import { sessionTree, stateNames, taskAvatarState } from '../utils/model';
import type { ChildLink, RunHistory, Snapshot, Task } from '../types';

export function agentName(data: Snapshot, task: Task) {
  if (task.agent) return data.agents.find(agent => agent.id === task.agent)?.name ?? task.agent;
  return task.tier === 'fast' ? 'Fast tier' : task.tier === 'deep' ? 'Deep tier' : 'Automático';
}

export function SessionList({
  data,
  current,
  links,
  activity,
  now,
  open,
  create,
}: {
  data: Snapshot;
  current: string;
  links: ChildLink[];
  activity: Activity;
  now: number;
  open: (task: Task) => void;
  create: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  const tree = sessionTree(data.tasks, links, current);
  const row = (task: Task, depth: number) => (
    <button
      type="button"
      key={task.id}
      className={`session-row ${task.id === current ? 'active' : ''}`}
      aria-current={task.id === current ? 'page' : undefined}
      style={{ paddingLeft: 12 + depth * 14 }}
      title={task.title}
      onClick={() => {
        setExpanded(false);
        if (task.id !== current) open(task);
      }}
    >
      <span className="session-row-top">
        <span className={`session-row-dot state-${task.state}`} aria-hidden="true" />
        <strong>{task.title}</strong>
        <span className="session-mini-wave">
          <Wave
            values={taskWave(activity[task.id] ?? [], task.state, 16, now)}
            state={task.state}
          />
        </span>
      </span>
      <span className="session-row-meta">
        <span>{stateNames[task.state]}</span>
        {task.mode === 'worktree' && task.workspace && (
          <span className="session-row-wt" title={task.workspace}>
            <GitBranch size={10} />
            worktree
          </span>
        )}
      </span>
    </button>
  );
  return (
    <nav className={`session-list ${expanded ? 'expanded' : ''}`} aria-label="Sessões">
      <div className="session-list-head">
        <button
          type="button"
          className="session-list-toggle"
          aria-label="Mostrar sessões"
          aria-expanded={expanded}
          onClick={() => setExpanded(value => !value)}
        >
          <List size={15} />
        </button>
        <span className="session-list-title">Sessões</span>
        <button
          type="button"
          className="session-new-btn"
          title="Nova tarefa"
          onClick={() => {
            setExpanded(false);
            create();
          }}
        >
          <Plus size={13} />
          <span>Nova tarefa</span>
        </button>
      </div>
      <div className="session-rows">
        {tree.needs.length > 0 && (
          <>
            <h3 className="attention">Sua vez</h3>
            {tree.needs.map(item => row(item.task, item.depth))}
          </>
        )}
        {tree.rest.length > 0 && (
          <>
            {tree.needs.length > 0 && <h3>Sessões</h3>}
            {tree.rest.map(item => row(item.task, item.depth))}
          </>
        )}
      </div>
    </nav>
  );
}

export function Crew({
  data,
  task,
  delegated,
  open,
}: {
  data: Snapshot;
  task: Task;
  delegated: Task[];
  open: (task: Task) => void;
}) {
  const [error, setError] = useState<string | null>(null);
  const pending = delegated.some(child => child.state !== 'Done' && child.state !== 'Canceled');
  const members = delegated.length ? delegated : [task];

  async function cancel() {
    if (!window.confirm('Cancelar as subtarefas e impedir novas delegações?')) return;
    setError(null);
    try {
      const history = await api<RunHistory>(`tasks/${encodeURIComponent(task.id)}/runs`);
      const run = history.runs.at(-1)?.run.id;
      if (run) await api(`runs/${run}/children/cancel`, 'POST');
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : String(failure));
    }
  }

  return (
    <>
      <h3>Tripulação</h3>
      <div className="crew">
        <ErrorBox message={error} />
        {members.map(member => (
          <button
            type="button"
            key={member.id}
            className="crew-row"
            disabled={member.id === task.id}
            title={member.title}
            onClick={() => open(member)}
          >
            <Avatar
              id={member.agent || member.tier || 'auto'}
              state={taskAvatarState(member)}
              size={32}
            />
            <span>
              <strong>{delegated.length ? member.title : agentName(data, member)}</strong>
              <small>
                {delegated.length ? `${agentName(data, member)} · ` : ''}
                {stateNames[member.state]}
              </small>
            </span>
          </button>
        ))}
      </div>
      {pending && (
        <Button tone="danger quiet" onClick={() => void cancel()}>
          Cancelar subtarefas
        </Button>
      )}
    </>
  );
}
