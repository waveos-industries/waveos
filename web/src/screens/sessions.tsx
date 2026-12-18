import {
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
} from 'react';
import {
  Archive,
  Bot,
  Check,
  ChevronDown,
  ChevronRight,
  Code2,
  Copy,
  FileCheck2,
  FileCode2,
  GitBranch,
  GitCompareArrows,
  GitFork,
  History,
  Info,
  List,
  Maximize2,
  MessageSquare,
  PanelRightClose,
  PanelRightOpen,
  Pencil,
  Play,
  Plus,
  RotateCcw,
  Search,
  Send,
  ShieldCheck,
  Sparkles,
  Square,
  Terminal as TerminalIcon,
  Trash2,
  Undo2,
  Wrench,
  X,
} from 'lucide-react';
import { api, useResource } from '../api/api';
import { Crew, SessionList, agentName } from './crew';
import {
  AsyncForm,
  Button,
  ConfirmDialog,
  Dialog,
  Empty,
  ErrorBox,
  Field,
  Loading,
  PriorityBadge,
  StateBadge,
  toast,
} from '../components/components';
import { Markdown } from '../components/markdown';
import { PersonCrest, useMe } from '../components/me';
import { Shell } from '../components/shell';
import { StatusStrip } from '../components/status-strip';
import { conversationEvents, conversationPrompts, followConversation } from '../utils/conversation';
import { Runs } from './runs';
import {
  Diff,
  WorkspaceFilesPanel,
  type DiffReviewTarget,
  type FileOpenOptions,
} from './workspace';
import { formatReviewComments, type ReviewComment } from '../utils/format';
import {
  activeStates,
  approvalNotice,
  columns,
  filtered,
  formatShellArgv,
  shortTime,
  stateNames,
  subtasks,
  usd,
  shortId,
} from '../utils/model';
import type { ChildLink, Detail, Event, Evidence, Priority, Snapshot, Task } from '../types';
import { Wave, taskWave, useActivity, useNow, type ActivityEvent } from '../components/wave';

const priorityWeight: Record<Priority, number> = {
  urgent: 4,
  high: 3,
  medium: 2,
  low: 1,
};

function byPriority(a: Task, b: Task) {
  return (
    (priorityWeight[b.priority ?? 'medium'] ?? 2) - (priorityWeight[a.priority ?? 'medium'] ?? 2)
  );
}

export function transformTimelineEvents(events: readonly Event[]): Event[] {
  const result: Event[] = [];

  for (let index = 0; index < events.length; index++) {
    const event = events[index];
    const previous = result[result.length - 1];

    if (
      event.kind === 'tool_activity' &&
      event.payload === 'Ferramenta em execução' &&
      (previous?.kind === 'tool_activity' || events[index + 1]?.kind === 'tool_activity')
    ) {
      continue;
    }

    if (
      event.kind === 'agent_chunk' &&
      events[index - 1]?.kind === 'agent_chunk' &&
      previous?.kind === 'agent_chunk' &&
      typeof previous.payload === 'string' &&
      typeof event.payload === 'string'
    ) {
      result[result.length - 1] = {
        ...previous,
        payload: previous.payload + event.payload,
        created_at: event.created_at,
      };
    } else {
      result.push({ ...event });
    }
  }

  return result;
}

export function Sessions({
  data,
  open,
  create,
  plan,
  list = false,
}: {
  data: Snapshot;
  open: (task: Task) => void;
  create: () => void;
  plan?: () => void;
  list?: boolean;
}) {
  const [search, setSearch] = useState('');
  const [isList, setList] = useState(list);
  const [onlyOpen, setOnlyOpen] = useState(true);
  const [showArchived, setShowArchived] = useState(false);
  const [statusFilter, setStatusFilter] = useState<
    'all' | 'attention' | 'active' | 'blocked' | 'done' | 'parked'
  >('all');

  const [since] = useState(() => new Date(Date.now() - 7 * 86_400_000).toISOString());
  const activity = useActivity(since);
  const now = useNow();

  const doneIds = new Set(data.tasks.filter(t => t.state === 'Done').map(t => t.id));
  const pendingDeps = (task: Task) => task.dependencies.filter(dep => !doneIds.has(dep)).length;

  const baseTasks = filtered(data.tasks, search)
    .filter(task => (showArchived || !task.archived) && (!onlyOpen || task.state !== 'Canceled'))
    .sort(byPriority);

  const visibleTasks = baseTasks.filter(task => !task.parked);
  const parkedTasks = baseTasks.filter(task => task.parked);

  const tasks = isList
    ? (statusFilter === 'parked' ? parkedTasks : visibleTasks).filter(task => {
        if (statusFilter === 'attention') return task.state === 'NeedsYou';
        if (statusFilter === 'active') return activeStates.includes(task.state);
        if (statusFilter === 'blocked') return task.state === 'Planned' && pendingDeps(task) > 0;
        if (statusFilter === 'done') return task.state === 'Done';
        return true;
      })
    : visibleTasks;

  const listGroups = [
    {
      id: 'attention',
      title: 'Sua vez',
      tone: 'attn',
      items: tasks.filter(t => t.state === 'NeedsYou'),
    },
    {
      id: 'active',
      title: 'Em curso',
      tone: 'brand',
      items: tasks.filter(t => activeStates.includes(t.state)),
    },
    {
      id: 'blocked',
      title: 'Bloqueadas por dependência',
      tone: 'attn',
      items: tasks.filter(t => t.state === 'Planned' && pendingDeps(t) > 0),
    },
    {
      id: 'planned',
      title: 'Na fila',
      tone: 'neutral',
      items: tasks.filter(t => t.state === 'Planned' && pendingDeps(t) === 0),
    },
    {
      id: 'done',
      title: 'Entregues',
      tone: 'success',
      items: tasks.filter(t => t.state === 'Done'),
    },
    {
      id: 'canceled',
      title: 'Canceladas',
      tone: 'neutral',
      items: tasks.filter(t => t.state === 'Canceled'),
    },
  ].filter(group => group.items.length > 0);

  return (
    <section className="sessions-page">
      <div className="listing-toolbar">
        <div className="page-title">
          <h1>{list ? 'Tarefas' : 'Sessões'}</h1>
        </div>
        <div className="view-toggle">
          <button
            className={!isList ? 'selected' : ''}
            onClick={() => setList(false)}
            aria-label="Visualização em quadro"
          >
            <GitBranch size={15} /> Quadro
          </button>
          <button className={isList ? 'selected' : ''} onClick={() => setList(true)}>
            <List size={15} /> Lista
          </button>
        </div>
        <label className="search-box">
          <Search size={15} />
          <input
            value={search}
            onChange={event => setSearch(event.target.value)}
            aria-label="Buscar tarefas"
            placeholder="Buscar tarefas…"
          />
        </label>
        <span className="spacer" />
        <label className="compact-check">
          <input
            type="checkbox"
            checked={onlyOpen}
            onChange={event => setOnlyOpen(event.target.checked)}
          />
          Ocultar canceladas
        </label>
        <label className="compact-check">
          <input
            type="checkbox"
            checked={showArchived}
            onChange={event => setShowArchived(event.target.checked)}
          />
          Arquivadas
        </label>
        {plan && (
          <Button icon={Sparkles} onClick={plan}>
            Planejar
          </Button>
        )}
        <Button icon={Plus} tone="primary" onClick={create}>
          Nova tarefa
        </Button>
      </div>

      {isList ? (
        <div
          className="task-list"
          style={
            {
              '--id-width': `${Math.max(8, ...tasks.map(task => shortId(task.id).length))}ch`,
            } as CSSProperties
          }
        >
          <div className="task-filter-bar" role="tablist" aria-label="Filtrar por estado">
            {(
              [
                ['all', `Todas (${visibleTasks.length})`],
                [
                  'attention',
                  `Sua vez (${visibleTasks.filter(t => t.state === 'NeedsYou').length})`,
                ],
                [
                  'active',
                  `Em curso (${visibleTasks.filter(t => activeStates.includes(t.state)).length})`,
                ],
                [
                  'blocked',
                  `Bloqueadas (${visibleTasks.filter(t => t.state === 'Planned' && pendingDeps(t) > 0).length})`,
                ],
                ['done', `Entregues (${visibleTasks.filter(t => t.state === 'Done').length})`],
                ['parked', `Depois (${parkedTasks.length})`],
              ] as const
            ).map(([key, label]) => (
              <button
                key={key}
                type="button"
                role="tab"
                aria-selected={statusFilter === key}
                className={`filter-pill ${statusFilter === key ? 'active' : ''}`}
                onClick={() => setStatusFilter(key)}
              >
                {label}
              </button>
            ))}
          </div>
          {listGroups.length ? (
            <div>
              {listGroups.map(group => (
                <section className="task-group" key={group.id}>
                  <header className="group-head">
                    <span className={`group-dot ${group.tone}`} />
                    <h2>{group.title}</h2>
                    <span>{group.items.length}</span>
                  </header>
                  {group.items.map(task => (
                    <TaskLine
                      key={task.id}
                      task={task}
                      waiting={task.state === 'Planned' ? pendingDeps(task) : 0}
                      events={activity[task.id] ?? []}
                      now={now}
                      onOpen={() => open(task)}
                    />
                  ))}
                </section>
              ))}
            </div>
          ) : (
            <Empty
              icon={MessageSquare}
              title={search ? 'Nenhuma tarefa encontrada' : 'Seu trabalho, em um só lugar'}
              action={
                <Button icon={Plus} onClick={create}>
                  Criar tarefa
                </Button>
              }
            >
              Crie uma tarefa com um objetivo e um comando de verificação.
            </Empty>
          )}
        </div>
      ) : (
        <div className="board">
          {columns
            .filter(column => !onlyOpen || column.id !== 'canceled')
            .map(column => {
              const items = tasks.filter(task =>
                (column.states as readonly string[]).includes(task.state)
              );
              return (
                <section className={`board-column ${column.color}`} key={column.id}>
                  <header>
                    <h2>{column.title}</h2>
                    <span className="count">{items.length}</span>
                    {column.id === 'planned' && (
                      <button aria-label="Criar tarefa na fila" onClick={create}>
                        <Plus size={14} />
                      </button>
                    )}
                  </header>
                  <div className="column-body">
                    {items.map(task => (
                      <button key={task.id} className="session-card" onClick={() => open(task)}>
                        <div className="card-eyebrow">
                          <span className="card-context" title={task.id}>
                            <GitBranch size={11} />
                            {task.mode === 'worktree'
                              ? `Worktree ${shortId(task.id)}`
                              : 'Branch local'}
                          </span>
                          <span className="spacer" />
                          <PriorityBadge priority={task.priority} />
                        </div>
                        <h3 title={task.title}>{task.title}</h3>
                        <p>{task.reason || task.prompt}</p>
                        <Wave
                          values={taskWave(activity[task.id] ?? [], task.state, 20, now)}
                          state={task.state}
                        />
                        <div className="card-footer">
                          <span className="card-agent">
                            <Bot size={13} />
                            {agentName(data, task)}
                          </span>
                          <span>{task.attempts ? `${task.attempts} tent.` : 'Aguardando'}</span>
                        </div>
                      </button>
                    ))}
                    {!items.length && (
                      <div className="column-empty">
                        {column.id === 'attention' ? (
                          <>
                            <Check size={17} />
                            Nenhuma decisão pendente
                          </>
                        ) : column.id === 'planned' ? (
                          <button onClick={create}>
                            <Plus size={15} />
                            Criar uma tarefa
                          </button>
                        ) : (
                          <span>Nenhuma tarefa</span>
                        )}
                      </div>
                    )}
                  </div>
                </section>
              );
            })}
        </div>
      )}
    </section>
  );
}

function TaskLine({
  task,
  waiting,
  events,
  now,
  onOpen,
}: {
  task: Task;
  waiting: number;
  events: ActivityEvent[];
  now: number;
  onOpen: () => void;
}) {
  return (
    <button className="task-line" onClick={onOpen}>
      <span className="mono muted task-line-id" title={task.id}>
        {shortId(task.id)}
      </span>
      <span className="task-line-title">
        <strong title={task.title}>{task.title}</strong>
        <PriorityBadge priority={task.priority} />
        {waiting > 0 && (
          <span className="dep-pill">
            Aguardando {waiting} {waiting === 1 ? 'tarefa' : 'tarefas'}
          </span>
        )}
      </span>
      <Wave values={taskWave(events, task.state, 30, now)} state={task.state} />
      <span>
        <StateBadge task={task} />
      </span>
      <span className="mono muted">{usd(task.spent_micros)}</span>
      <ChevronRight size={14} className="muted" />
    </button>
  );
}

function Turn({
  who,
  at,
  tone,
  children,
}: {
  who?: ReactNode;
  at?: string;
  tone: string;
  children: ReactNode;
}) {
  return (
    <article className="turn">
      <time className="mono">{at ? shortTime(at) : ''}</time>
      <span className={`turn-node ${tone}`} />
      <div className="turn-body">
        {who && <strong>{who}</strong>}
        {children}
      </div>
    </article>
  );
}

function EvidenceCard({ evidence }: { evidence: Evidence }) {
  return (
    <details className={`evidence ${evidence.exit_code === 0 ? 'passed' : 'failed'}`}>
      <summary>
        <FileCheck2 size={16} />
        <span>
          {evidence.phase === 'before'
            ? 'Verificação inicial'
            : `Verificação · tentativa ${evidence.attempt}`}
        </span>
        <span className="spacer" />
        <span>
          {evidence.exit_code === 0 ? 'Passou' : `Saída ${evidence.exit_code ?? 'interrompida'}`}
        </span>
        <ChevronDown size={14} />
      </summary>
      <div>
        <code>{formatShellArgv(evidence.command)}</code>
        <pre>{evidence.output || 'O comando não produziu saída.'}</pre>
        <small className="break">SHA-256 {evidence.fingerprint}</small>
      </div>
    </details>
  );
}

function extractToolSummary(payload: unknown): { title: string; subtitle?: string; body: string } {
  if (typeof payload === 'string') {
    const firstLine = payload.split('\n')[0]?.trim() || 'Atividade de ferramenta';
    return {
      title: firstLine.length > 72 ? `${firstLine.slice(0, 72)}…` : firstLine,
      body: payload,
    };
  }
  if (payload && typeof payload === 'object') {
    const record = payload as Record<string, unknown>;
    const name =
      (typeof record.tool === 'string' && record.tool) ||
      (typeof record.name === 'string' && record.name) ||
      (typeof record.kind === 'string' && record.kind) ||
      'Ferramenta';
    const detail =
      (typeof record.summary === 'string' && record.summary) ||
      (typeof record.path === 'string' && record.path) ||
      (typeof record.command === 'string' && record.command) ||
      (typeof record.status === 'string' && record.status) ||
      undefined;
    return {
      title: name,
      subtitle: detail,
      body: JSON.stringify(payload, null, 2),
    };
  }
  return { title: 'Ferramenta', body: String(payload ?? '') };
}

function ToolCallCard({ payload }: { payload: unknown }) {
  const { title, subtitle, body } = extractToolSummary(payload);
  return (
    <details className="tool-call-card">
      <summary>
        <span className="tool-call-icon">
          <Wrench size={13} />
        </span>
        <strong>{title}</strong>
        {subtitle && <span className="tool-call-sub">{subtitle}</span>}
        <span className="spacer" />
        <ChevronDown size={14} className="tool-call-chevron" />
      </summary>
      <div className="tool-call-body">
        <pre>{body}</pre>
      </div>
    </details>
  );
}

function ConversationTimeline({ children, sent }: { children: ReactNode; sent: number }) {
  const timeline = useRef<HTMLDivElement>(null);
  const content = useRef<HTMLDivElement>(null);
  const following = useRef(followConversation(false, { kind: 'open' }));
  const lastSent = useRef(sent);

  useLayoutEffect(() => {
    const element = timeline.current;
    if (!element) return;
    following.current = followConversation(following.current, {
      kind: lastSent.current === sent ? 'update' : 'send',
    });
    lastSent.current = sent;
    if (following.current) element.scrollTop = element.scrollHeight;
  });

  useLayoutEffect(() => {
    const element = timeline.current;
    const inner = content.current;
    if (!element || !inner) return;
    const observer = new ResizeObserver(() => {
      if (following.current) element.scrollTop = element.scrollHeight;
    });
    observer.observe(inner);
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  return (
    <div
      className="timeline"
      ref={timeline}
      onScroll={event => {
        const element = event.currentTarget;
        following.current = followConversation(following.current, {
          kind: 'scroll',
          scrollTop: element.scrollTop,
          scrollHeight: element.scrollHeight,
          clientHeight: element.clientHeight,
        });
      }}
    >
      <div className="timeline-inner" ref={content}>
        {children}
      </div>
    </div>
  );
}

export function SessionDetail({
  id,
  data,
  visible = true,
  edit,
  openFiles,
  followup,
  open,
  create,
}: {
  open: (task: Task) => void;
  create: () => void;
  id: string;
  data: Snapshot;
  visible?: boolean;
  edit: (task: Task) => void;
  openFiles: (task: Task, options?: FileOpenOptions) => void;
  followup: (task: Task) => void;
}) {
  const { me } = useMe();
  const person = (
    <span className="turn-person">
      <PersonCrest me={me} size={18} />
      {me.name}
    </span>
  );
  const [detail, setDetail] = useState<Detail | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [tab, setTab] = useState<'conversation' | 'changes' | 'evidence' | 'context' | 'runs'>(
    'conversation'
  );
  const [changesOpen, setChangesOpen] = useState(false);
  const [activeDiffFile, setActiveDiffFile] = useState<string | null>(null);
  const [viewedFiles, setViewedFiles] = useState<Record<string, boolean>>({});
  const [reviewComments, setReviewComments] = useState<ReviewComment[]>([]);
  const [reviewTarget, setReviewTarget] = useState<DiffReviewTarget | null>(null);
  const reviewCommentSeq = useRef(0);
  const [inspectorOpen, setInspectorOpen] = useState(true);
  const [inspectorTab, setInspectorTab] = useState<'details' | 'files' | 'diff' | 'verify'>(
    'details'
  );
  const [inspectorFile, setInspectorFile] = useState<string | null>(null);
  const [compactSession, setCompactSession] = useState(false);
  const [drawerOpen, setDrawerOpen] = useState(false);
  const [terminalOpen, setTerminalOpen] = useState(false);
  const [verifyCopied, setVerifyCopied] = useState(false);
  const [busy, setBusy] = useState(false);
  const [actionError, setActionError] = useState<string | null>(null);
  const [approve, setApprove] = useState(false);
  const [confirmArchive, setConfirmArchive] = useState(false);
  const [draft, setDraft] = useState('');
  const [sending, setSending] = useState(false);
  const [sent, setSent] = useState(0);
  const [rewindSeq, setRewindSeq] = useState<number | null>(null);
  const [since] = useState(() => new Date(Date.now() - 7 * 86_400_000).toISOString());
  const sessionRef = useRef<HTMLDivElement>(null);
  const activity = useActivity(since, visible);
  const now = useNow(5000, visible);
  const { data: links } = useResource<ChildLink[]>('delegations', 3000, visible);

  useEffect(() => {
    const element = sessionRef.current;
    if (!element) return;
    const sync = () => {
      const width = element.getBoundingClientRect().width;
      if (width > 0) setCompactSession(width <= 1000);
    };
    sync();
    const observer = new ResizeObserver(sync);
    observer.observe(element);
    return () => observer.disconnect();
  }, [detail?.task.id, visible]);

  useEffect(() => {
    function toggleTerminal(event: KeyboardEvent) {
      if (!event.ctrlKey || event.code !== 'Backquote' || !sessionRef.current?.offsetParent) return;
      const pane = sessionRef.current.closest('.app-window');
      if (pane && !pane.classList.contains('focused')) return;
      event.preventDefault();
      setTerminalOpen(value => !value);
    }
    window.addEventListener('keydown', toggleTerminal);
    return () => window.removeEventListener('keydown', toggleTerminal);
  }, []);

  useEffect(() => {
    const controller = new AbortController();
    let disposed = false;
    api<Detail>(`tasks/${encodeURIComponent(id)}`, 'GET', undefined, controller.signal)
      .then(next => {
        if (!disposed) {
          setDetail(next);
          setError(null);
        }
      })
      .catch(err => {
        if (!disposed && !(err instanceof DOMException && err.name === 'AbortError')) {
          setError(err instanceof Error ? err.message : 'Falha ao carregar sessão');
        }
      });
    return () => {
      disposed = true;
      controller.abort();
    };
  }, [id, data]);

  if (!detail || detail.task.id !== id) return error ? <ErrorBox message={error} /> : <Loading />;
  const task = data.tasks.find(item => item.id === id) ?? detail.task;
  const events = transformTimelineEvents(detail.events);
  const contextUsage = [...detail.events].reverse().find(event => event.kind === 'context_usage')
    ?.payload as { used: number; size: number; percent: number } | undefined;
  const canRewind = !activeStates.includes(task.state) && task.state !== 'Canceled';

  const delegated = subtasks(id, data.tasks, links ?? []);

  async function action(name: 'run' | 'cancel') {
    setBusy(true);
    setActionError(null);
    try {
      await api(`tasks/${id}/${name}`, 'POST');
      if (name === 'run') toast('Execução iniciada', 'success');
      if (name === 'cancel') toast('Tarefa cancelada', 'attention');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    } finally {
      setBusy(false);
    }
  }

  async function toggleArchive() {
    try {
      await api(
        task.archived ? `tasks/${id}/restore` : `tasks/${id}`,
        task.archived ? 'POST' : 'DELETE'
      );
      toast(task.archived ? 'Tarefa restaurada' : 'Tarefa arquivada', 'success');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    }
  }

  async function forkTask() {
    setBusy(true);
    setActionError(null);
    try {
      const created = await api<Task>(`tasks/${id}/fork`, 'POST', { run: false });
      toast(`Bifurcada em ${created.id}`, 'success');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    } finally {
      setBusy(false);
    }
  }

  async function togglePark() {
    try {
      await api(`tasks/${id}/park`, 'POST', { parked: !task.parked });
      toast(task.parked ? 'Tarefa retomada' : 'Tarefa deixada para depois', 'success');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    }
  }

  async function rewindTo(seq: number) {
    setBusy(true);
    setActionError(null);
    try {
      await api(`tasks/${id}/rewind`, 'POST', { seq });
      setRewindSeq(null);
      toast('Conversa revertida; os arquivos do workspace não foram alterados', 'attention');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    } finally {
      setBusy(false);
    }
  }

  async function sendMessage(mode: 'steer' | 'queue' = 'steer') {
    const text = draft.trim();
    if (!text || sending) return;
    setSent(value => value + 1);
    const running = activeStates.includes(task.state);
    setSending(true);
    setActionError(null);
    try {
      await api(`tasks/${id}/message`, 'POST', { text, run: true, mode });
      setDraft('');
      toast(
        running
          ? mode === 'queue'
            ? 'Mensagem na fila; será enviada quando a execução terminar'
            : 'Mensagem enviada ao turno em andamento'
          : 'Instrução enviada ao agente',
        'success'
      );
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    } finally {
      setSending(false);
    }
  }

  const verifyCommand = formatShellArgv(task.verify);
  const terminalTask = task.workspace && task.mode === 'worktree' ? task.id : '';
  const terminalCwd = task.workspace ?? data.project.path;

  function openAllChanges(path?: string) {
    setChangesOpen(true);
    if (path !== undefined) setActiveDiffFile(path);
    setTab('changes');
  }

  function closeAllChanges() {
    setChangesOpen(false);
    setReviewTarget(null);
    if (tab === 'changes') setTab('conversation');
  }

  function toggleViewed(path: string) {
    setViewedFiles(previous => ({ ...previous, [path]: !previous[path] }));
  }

  function addReviewComment(target: DiffReviewTarget, text: string) {
    reviewCommentSeq.current += 1;
    setReviewComments(previous => [
      ...previous,
      {
        id: `rc-${reviewCommentSeq.current}`,
        path: target.path,
        line: target.line,
        side: target.side,
        text,
      },
    ]);
  }

  function removeReviewComment(commentId: string) {
    setReviewComments(previous => previous.filter(item => item.id !== commentId));
  }

  async function sendReviewComments() {
    const formatted = formatReviewComments(reviewComments, draft, reviewTarget);
    if (!formatted || sending) return;
    if (task.state === 'Canceled') {
      followup({ ...task, prompt: formatted });
      setReviewComments([]);
      setDraft('');
      setReviewTarget(null);
      return;
    }
    setSent(value => value + 1);
    setSending(true);
    setActionError(null);
    try {
      await api(`tasks/${id}/message`, 'POST', { text: formatted, run: true, mode: 'steer' });
      setReviewComments([]);
      setDraft('');
      setReviewTarget(null);
      setTab('conversation');
      toast('Comentários de revisão enviados', 'success');
    } catch (err) {
      const message = err instanceof Error ? err.message : String(err);
      setActionError(message);
      toast(message, 'error');
    } finally {
      setSending(false);
    }
  }

  function openInspectorDiff() {
    setInspectorTab('diff');
    if (compactSession) {
      setDrawerOpen(true);
    } else {
      setInspectorOpen(true);
    }
  }

  function openInspectorFile(path: string) {
    setInspectorFile(path);
    setInspectorTab('files');
    if (compactSession) {
      setDrawerOpen(true);
    } else {
      setInspectorOpen(true);
    }
  }

  async function copyVerify() {
    if (!verifyCommand) return;
    try {
      await navigator.clipboard.writeText(verifyCommand);
      setVerifyCopied(true);
      toast('Comando copiado', 'success', 2000);
      setTimeout(() => setVerifyCopied(false), 1800);
    } catch {
      toast('Não foi possível copiar o comando', 'error');
    }
  }

  const details = (
    <>
      <Crew data={data} task={task} delegated={delegated} open={open} />
      <h3>Detalhes</h3>
      <dl>
        <dt>Estado</dt>
        <dd>
          <StateBadge task={task} />
        </dd>
        <dt>Agente</dt>
        <dd>
          {task.agent
            ? (data.agents.find(agent => agent.id === task.agent)?.name ?? task.agent)
            : task.tier === 'fast'
              ? 'Fast tier'
              : task.tier === 'deep'
                ? 'Deep tier'
                : 'Automático'}
        </dd>
        <dt>Workspace</dt>
        <dd>
          <GitBranch size={13} />
          {task.mode || data.config.workspace.default_mode}
        </dd>
        {contextUsage && (
          <>
            <dt>Contexto</dt>
            <dd>
              {contextUsage.percent}% ({contextUsage.used.toLocaleString('pt-BR')} /{' '}
              {contextUsage.size.toLocaleString('pt-BR')})
            </dd>
          </>
        )}
        {task.forked_from && (
          <>
            <dt>Bifurcada de</dt>
            <dd>{task.forked_from}</dd>
          </>
        )}
        <dt>Tentativas</dt>
        <dd>
          {task.attempts} / {data.config.policy.max_attempts}
        </dd>
        <dt>Gasto registrado</dt>
        <dd>{usd(task.spent_micros)}</dd>
        <dt>Orçamento</dt>
        <dd>{usd(task.cost_ceiling_micros)}</dd>
        <dt>Tokens registrados</dt>
        <dd>
          {task.used_tokens.toLocaleString('pt-BR')} / {task.token_budget.toLocaleString('pt-BR')}
        </dd>
      </dl>

      <h3>Verificação</h3>
      {verifyCommand ? (
        <div className="verify-cmd">
          <code>{verifyCommand}</code>
          <button
            type="button"
            className="verify-copy"
            aria-label="Copiar comando de verificação"
            title="Copiar comando"
            onClick={() => void copyVerify()}
          >
            {verifyCopied ? <Check size={13} /> : <Copy size={13} />}
          </button>
        </div>
      ) : (
        <p className="muted">Nenhum comando configurado</p>
      )}

      <h3>Arquivos de contexto</h3>
      {task.adrs.length ? (
        task.adrs.map(path => (
          <button
            type="button"
            key={path}
            className="path-row path-row-button"
            title={`Abrir ${path}`}
            onClick={() => openInspectorFile(path)}
          >
            <code>{path}</code>
          </button>
        ))
      ) : (
        <p className="muted">Nenhum arquivo selecionado</p>
      )}

      <h3>Dependências</h3>
      {task.dependencies.length ? (
        task.dependencies.map(depId => <code key={depId}>{depId}</code>)
      ) : (
        <p className="muted">Nenhuma</p>
      )}

      {task.workspace && (
        <>
          <h3>Diretório</h3>
          <code className="break muted">{task.workspace}</code>
        </>
      )}

      {(task.state === 'Planned' || task.state === 'NeedsYou') && (
        <Button tone="danger quiet" icon={X} disabled={busy} onClick={() => void action('cancel')}>
          Cancelar tarefa
        </Button>
      )}

      {(task.state === 'Done' || task.state === 'Canceled') && (
        <Button
          tone="danger quiet"
          icon={Trash2}
          onClick={() => {
            if (task.archived) {
              void toggleArchive();
            } else {
              setConfirmArchive(true);
            }
          }}
        >
          {task.archived ? 'Restaurar tarefa' : 'Arquivar tarefa'}
        </Button>
      )}
    </>
  );

  const latestEvidence = events
    .filter(event => event.kind === 'evidence')
    .map(event => event.payload as Evidence)
    .at(-1);

  const cycleLabel =
    task.state === 'NeedsYou'
      ? 'Precisa de você'
      : task.state === 'Verifying'
        ? 'Verificando'
        : task.state === 'Done'
          ? 'Concluída'
          : task.state === 'Canceled'
            ? 'Cancelada'
            : task.state === 'Planned'
              ? 'Planejada'
              : 'Em curso';

  const cycleTone =
    task.state === 'NeedsYou'
      ? 'needs'
      : task.state === 'Done'
        ? 'done'
        : activeStates.includes(task.state)
          ? 'active'
          : 'muted';

  const inspectorPanel = (
    <>
      <div className="inspector-head">
        <div className="inspector-tabs" role="tablist" aria-label="Painel da tarefa">
          {(
            [
              ['details', 'Detalhes', Info],
              ['files', 'Arquivos', FileCode2],
              ['diff', 'Alterações', GitCompareArrows],
              ['verify', 'Verificação', FileCheck2],
            ] as const
          ).map(([key, label, Icon]) => (
            <button
              key={key}
              type="button"
              role="tab"
              aria-selected={inspectorTab === key}
              className={inspectorTab === key ? 'selected' : ''}
              onClick={() => setInspectorTab(key)}
            >
              <Icon size={13} />
              <span>{label}</span>
            </button>
          ))}
        </div>
        {(inspectorTab === 'files' || inspectorTab === 'diff') && (
          <button
            type="button"
            className="icon-button inspector-action"
            aria-label="Abrir arquivos em aba própria"
            title="Abrir em aba própria"
            onClick={() =>
              openFiles(
                task,
                inspectorTab === 'diff' ? { mode: 'diff' } : { mode: 'files', file: inspectorFile }
              )
            }
          >
            <Maximize2 size={14} />
          </button>
        )}
      </div>
      {inspectorTab === 'details' ? (
        <div className="inspector-scroll">{details}</div>
      ) : inspectorTab === 'files' ? (
        <div className="inspector-pane">
          <WorkspaceFilesPanel
            task={task}
            selected={inspectorFile}
            onSelect={setInspectorFile}
            enabled={visible}
          />
        </div>
      ) : inspectorTab === 'diff' ? (
        <div className="inspector-pane">
          <Diff
            task={task}
            enabled={visible}
            mode="summary"
            activeFile={activeDiffFile}
            viewed={viewedFiles}
            comments={reviewComments}
            onSelectFile={openAllChanges}
          />
        </div>
      ) : (
        <div className="inspector-scroll">
          <VerificationPanel
            task={task}
            evidence={latestEvidence}
            verifyCommand={verifyCommand}
            verifyCopied={verifyCopied}
            onCopyVerify={() => void copyVerify()}
            enabled={visible}
          />
        </div>
      )}
    </>
  );

  return (
    <div className="session-detail" ref={sessionRef}>
      <SessionList
        data={data}
        current={id}
        links={links ?? []}
        activity={activity}
        now={now}
        open={open}
        create={create}
      />
      <section className="conversation">
        <div className="session-heading">
          <div className="session-title">
            <h1 title={task.title}>{task.title}</h1>
            <div className="session-meta">
              <StateBadge task={task} />
              <button
                type="button"
                className="session-id mono muted"
                title={`Copiar ${id}`}
                aria-label={`Copiar ID ${id}`}
                onClick={() => {
                  void navigator.clipboard.writeText(id).then(() => toast('ID copiado', 'success'));
                }}
              >
                {shortId(id)}
                <Copy size={12} />
              </button>
            </div>
          </div>
          <div className="head-actions">
            {(task.state === 'Planned' || task.state === 'NeedsYou') && (
              <Button icon={Pencil} title="Editar tarefa" onClick={() => edit(task)} />
            )}
            {!activeStates.includes(task.state) && task.attempts > 0 && (
              <Button
                icon={GitFork}
                title="Bifurcar esta conversa em outra tarefa"
                disabled={busy}
                onClick={() => void forkTask()}
              >
                Bifurcar
              </Button>
            )}
            {!activeStates.includes(task.state) && (
              <Button
                icon={History}
                title="Tirar do quadro principal"
                onClick={() => void togglePark()}
              >
                {task.parked ? 'Retomar' : 'Depois'}
              </Button>
            )}
            {task.state === 'Planned' && (
              <Button icon={Play} tone="primary" disabled={busy} onClick={() => void action('run')}>
                Executar
              </Button>
            )}
            {task.state === 'NeedsYou' && (
              <Button icon={ShieldCheck} tone="attention" onClick={() => setApprove(true)}>
                Revisar
              </Button>
            )}
            {activeStates.includes(task.state) && (
              <Button
                icon={Square}
                tone="danger"
                disabled={busy}
                onClick={() => void action('cancel')}
              >
                Parar
              </Button>
            )}
            <Button
              icon={TerminalIcon}
              tone={terminalOpen ? 'selected' : undefined}
              title={terminalOpen ? 'Ocultar terminal (⌃`)' : 'Abrir terminal do worktree (⌃`)'}
              onClick={() => setTerminalOpen(value => !value)}
            >
              <kbd>⌃`</kbd>
            </Button>
            <span className="inspector-toggle-wrap">
              <Button
                icon={inspectorOpen ? PanelRightClose : PanelRightOpen}
                title={inspectorOpen ? 'Recolher painel direito' : 'Expandir painel direito'}
                onClick={() => setInspectorOpen(value => !value)}
              />
            </span>
          </div>
        </div>

        <div className="session-cycle-bar" role="region" aria-label="Ciclo da tarefa">
          <span className={`session-cycle-chip ${cycleTone}`}>
            <i aria-hidden="true" />
            {cycleLabel}
          </span>
          <span className="spacer" />
          {task.state === 'NeedsYou' && (
            <Button icon={GitCompareArrows} tone="primary" onClick={openInspectorDiff}>
              Revisar alterações
            </Button>
          )}
          {task.state === 'Done' && (
            <Button
              icon={task.archived ? RotateCcw : Archive}
              tone="primary"
              onClick={() => {
                if (task.archived) {
                  void toggleArchive();
                } else {
                  setConfirmArchive(true);
                }
              }}
            >
              {task.archived ? 'Restaurar' : 'Arquivar'}
            </Button>
          )}
          {task.state === 'Canceled' && task.archived && (
            <Button icon={RotateCcw} onClick={() => void toggleArchive()}>
              Restaurar
            </Button>
          )}
        </div>

        <div className={`session-wave ${task.attempts ? '' : 'idle'}`}>
          <Wave
            values={taskWave(
              detail.events.map(event => ({ at: event.created_at, kind: event.kind })),
              task.state,
              60,
              now
            )}
            state={task.state}
          />
        </div>

        <div className="inner-tabs">
          {(
            [
              ['conversation', 'Conversa', MessageSquare],
              ['evidence', 'Evidências', ShieldCheck],
              ['context', 'Contexto', Code2],
              ['runs', 'Execuções', History],
            ] as const
          ).map(([key, label, Icon]) => (
            <button key={key} className={tab === key ? 'selected' : ''} onClick={() => setTab(key)}>
              <Icon size={14} />
              {label}
            </button>
          ))}
          {changesOpen && (
            <div className={`inner-tab-closable ${tab === 'changes' ? 'selected' : ''}`}>
              <button type="button" onClick={() => setTab('changes')}>
                <GitCompareArrows size={14} />
                Todas as alterações
                {reviewComments.length > 0 && (
                  <span className="inner-tab-badge">{reviewComments.length}</span>
                )}
              </button>
              <button
                type="button"
                className="inner-tab-close"
                aria-label="Fechar Todas as alterações"
                onClick={closeAllChanges}
              >
                <X size={12} />
              </button>
            </div>
          )}
        </div>

        <ErrorBox message={actionError || error} />

        {tab === 'conversation' && (
          <ConversationTimeline key={id} sent={sent}>
            {conversationPrompts(task.prompt, detail.events).map((prompt, index) => (
              <Turn who={person} tone="user" key={index}>
                <Markdown content={prompt} onOpenFile={openInspectorFile} />
              </Turn>
            ))}

            {conversationEvents(events)
              .filter(event =>
                ['user_message', 'agent_summary', 'agent_chunk', 'tool_activity'].includes(
                  event.kind
                )
              )
              .map(event =>
                event.kind === 'user_message' ? (
                  <Turn who={person} tone="user" at={event.created_at} key={event.seq}>
                    <Markdown
                      content={
                        typeof event.payload === 'string'
                          ? event.payload
                          : JSON.stringify(event.payload)
                      }
                      onOpenFile={openInspectorFile}
                    />
                    {canRewind && (
                      <div className="inline-actions">
                        {rewindSeq === event.seq ? (
                          <>
                            <Button
                              tone="danger"
                              disabled={busy}
                              onClick={() => void rewindTo(event.seq)}
                            >
                              Confirmar (não restaura arquivos)
                            </Button>
                            <Button tone="quiet" onClick={() => setRewindSeq(null)}>
                              Cancelar
                            </Button>
                          </>
                        ) : (
                          <Button icon={Undo2} tone="quiet" onClick={() => setRewindSeq(event.seq)}>
                            Voltar até aqui
                          </Button>
                        )}
                      </div>
                    )}
                  </Turn>
                ) : event.kind === 'tool_activity' ? (
                  <Turn tone="tool" at={event.created_at} key={event.seq}>
                    <ToolCallCard payload={event.payload} />
                  </Turn>
                ) : (
                  <Turn who="Agente" tone="agent" at={event.created_at} key={event.seq}>
                    <div className="message-content">
                      <Markdown
                        content={
                          typeof event.payload === 'string'
                            ? event.payload
                            : `\`\`\`json\n${JSON.stringify(event.payload, null, 2)}\n\`\`\``
                        }
                        onOpenFile={openInspectorFile}
                      />
                    </div>
                  </Turn>
                )
              )}

            {delegated.length > 0 && (
              <p className="delegation-note">
                {delegated.length === 1
                  ? '1 subtarefa delegada'
                  : `${delegated.length} subtarefas delegadas`}
                . Acompanhe na tripulação.
              </p>
            )}

            {task.reason && (
              <div className={`attention-panel ${task.state === 'NeedsYou' ? '' : 'neutral'}`}>
                <ShieldCheck size={19} />
                <div>
                  <strong>
                    {task.state === 'NeedsYou'
                      ? 'Uma decisão precisa de você'
                      : stateNames[task.state]}
                  </strong>
                  <p>{task.reason}</p>
                  {task.permission_pending && (
                    <code className="break">{task.permission_pending}</code>
                  )}
                  {task.state === 'NeedsYou' && (
                    <Button icon={ShieldCheck} tone="attention" onClick={() => setApprove(true)}>
                      Revisar e aprovar
                    </Button>
                  )}
                </div>
              </div>
            )}

            {activeStates.includes(task.state) && (
              <div className="working-indicator">
                <i />
                {stateNames[task.state]}
                <span>O trabalho continua mesmo se você trocar de aba.</span>
              </div>
            )}

            {task.state === 'Done' && (
              <div className="success-panel">
                <Check size={18} />
                <div>
                  <strong>Trabalho verificado</strong>
                  <p>Confira as alterações e as evidências antes de integrar.</p>
                </div>
                <Button icon={GitCompareArrows} onClick={openInspectorDiff}>
                  Ver alterações
                </Button>
              </div>
            )}

            {task.state === 'Planned' && (
              <Empty compact icon={Play} title="Pronta para começar">
                A execução usará o contexto selecionado e o orçamento desta tarefa.
              </Empty>
            )}
          </ConversationTimeline>
        )}

        {tab === 'changes' && (
          <div className="timeline session-changes-view">
            <Diff
              task={task}
              enabled={visible}
              mode="full"
              activeFile={activeDiffFile}
              viewed={viewedFiles}
              onToggleViewed={toggleViewed}
              comments={reviewComments}
              selectedTarget={reviewTarget}
              onSelectTarget={setReviewTarget}
              onAddComment={addReviewComment}
              onRemoveComment={removeReviewComment}
            />
          </div>
        )}

        {tab === 'evidence' && (
          <div className="timeline">
            {events.filter(event => event.kind === 'evidence').length ? (
              events
                .filter(event => event.kind === 'evidence')
                .map(event => <EvidenceCard key={event.seq} evidence={event.payload as Evidence} />)
            ) : (
              <Empty icon={FileCheck2} title="Ainda não há evidências">
                Os resultados dos comandos de verificação aparecerão aqui.
              </Empty>
            )}
            <details className="raw-events">
              <summary>Histórico de eventos</summary>
              <pre>{JSON.stringify(events, null, 2)}</pre>
            </details>
          </div>
        )}

        {tab === 'context' && (
          <div className="timeline">
            <ErrorBox message={detail.context_error} />
            <pre className="context-code">{detail.context || 'Nenhum contexto disponível.'}</pre>
          </div>
        )}

        {tab === 'runs' && (
          <div className="timeline">
            <Runs taskId={id} taskState={task.state} agents={data.agents} />
          </div>
        )}

        {compactSession && (
          <details
            className="session-drawer"
            open={drawerOpen}
            onToggle={event => setDrawerOpen(event.currentTarget.open)}
          >
            <summary>Detalhes, arquivos, alterações e verificação</summary>
            {drawerOpen && <div className="inspector">{inspectorPanel}</div>}
          </details>
        )}

        {(tab === 'conversation' || tab === 'changes') && (
          <div className="session-composer-wrap">
            <StatusStrip task={task} events={detail.events} data={data} />
            {(task.state !== 'Canceled' || tab === 'changes') && (
              <div className="session-composer">
                {(tab === 'changes' || changesOpen) && (
                  <div className="composer-target-bar">
                    <span>
                      {tab === 'changes'
                        ? 'Enviando para: Revisão de alterações'
                        : 'Enviando para: Conversa'}
                    </span>
                    {tab === 'changes' && reviewComments.length > 0 && (
                      <span className="muted">
                        {reviewComments.length}{' '}
                        {reviewComments.length === 1 ? 'comentário' : 'comentários'}
                      </span>
                    )}
                  </div>
                )}
                <textarea
                  rows={2}
                  aria-label={
                    tab === 'changes'
                      ? 'Comentário de revisão de alterações'
                      : 'Enviar instrução para o agente'
                  }
                  placeholder={
                    tab === 'changes'
                      ? 'Adicione uma nota geral de revisão ou envie os comentários marcados… (⌘↵ para enviar)'
                      : activeStates.includes(task.state)
                        ? 'Agente em execução… envie para guiar o turno atual ou enfileire para depois.'
                        : 'Envie uma nova instrução ou ajuste para continuar nesta sessão… (⌘↵ para enviar)'
                  }
                  disabled={sending}
                  value={draft}
                  onChange={event => setDraft(event.target.value)}
                  onKeyDown={event => {
                    if ((event.metaKey || event.ctrlKey) && event.key === 'Enter') {
                      event.preventDefault();
                      if (tab === 'changes') {
                        void sendReviewComments();
                      } else {
                        void sendMessage();
                      }
                    }
                  }}
                />
                <div className="session-composer-bar">
                  <span className="muted">
                    <ShieldCheck size={13} />
                    {data.config.policy.strict_budget ? 'Orçamento estrito' : 'ACP consultivo'}
                  </span>
                  <div className="inline-actions">
                    {tab === 'changes' ? (
                      <Button
                        icon={Send}
                        tone="accent"
                        disabled={sending || (!reviewComments.length && !draft.trim())}
                        onClick={() => void sendReviewComments()}
                      >
                        {sending ? 'Enviando…' : 'Enviar comentários'}
                      </Button>
                    ) : (
                      <>
                        {task.state === 'Done' && (
                          <Button icon={Plus} tone="quiet" onClick={() => followup(task)}>
                            Nova tarefa
                          </Button>
                        )}
                        {activeStates.includes(task.state) && (
                          <Button
                            disabled={sending || !draft.trim()}
                            onClick={() => void sendMessage('queue')}
                          >
                            Enfileirar
                          </Button>
                        )}
                        <Button
                          icon={Send}
                          tone="accent"
                          disabled={sending || !draft.trim()}
                          onClick={() => void sendMessage()}
                        >
                          {sending ? 'Enviando…' : 'Enviar'}
                        </Button>
                      </>
                    )}
                  </div>
                </div>
              </div>
            )}
          </div>
        )}

        {terminalOpen && (
          <div className="session-terminal">
            <div className="session-terminal-head">
              <TerminalIcon size={13} />
              <strong>Terminal</strong>
              <span className="session-terminal-cwd mono" title={terminalCwd}>
                {task.mode === 'worktree' && task.workspace
                  ? `worktree · ${shortId(task.id)}`
                  : data.project.name}
              </span>
              <span className="spacer" />
              <kbd>⌃`</kbd>
              <button
                type="button"
                className="icon-button"
                aria-label="Fechar terminal"
                title="Fechar terminal (⌃`)"
                onClick={() => setTerminalOpen(false)}
              >
                <X size={14} />
              </button>
            </div>
            <Shell
              project={data.project.path}
              task={terminalTask}
              cwd={terminalCwd}
              docked
              scope={`session:${id}`}
            />
          </div>
        )}
      </section>

      {!compactSession && inspectorOpen && (
        <aside
          className={`inspector ${inspectorTab === 'details' || inspectorTab === 'verify' ? '' : 'inspector-wide'}`}
        >
          {inspectorPanel}
        </aside>
      )}

      {approve && (
        <Dialog title="Revisar e aprovar" onClose={() => setApprove(false)}>
          <div className="dialog-intro">
            <p>{task.reason}</p>
            <p>Verificação que será executada:</p>
            <code>{verifyCommand || JSON.stringify(task.verify)}</code>
          </div>
          <AsyncForm
            label="Aprovar continuidade"
            icon={ShieldCheck}
            submit={async form => {
              const result = await api<{ start_error: string | null }>(
                `tasks/${id}/approve`,
                'POST',
                {
                  permission: task.permission_pending,
                  extra_micros: Math.round(Number(form.get('budget')) * 1_000_000),
                  extra_tokens: Number(form.get('tokens')),
                }
              );
              setApprove(false);
              const notice = approvalNotice(result.start_error);
              toast(notice.message, notice.tone);
            }}
          >
            <div className="form-grid">
              <Field label="Crédito adicional (USD)">
                <input name="budget" type="number" min="0" step="0.01" defaultValue="0" required />
              </Field>
              <Field label="Tokens adicionais">
                <input name="tokens" type="number" min="0" defaultValue="0" required />
              </Field>
            </div>
            {task.permission_pending && (
              <div className="permission">
                <strong>Permissão para uma ação</strong>
                <code>{task.permission_pending}</code>
                <p>A autorização vale uma vez, para esta ação neste workspace.</p>
              </div>
            )}
            <p className="muted">Ao aprovar, a execução é retomada automaticamente.</p>
          </AsyncForm>
        </Dialog>
      )}

      {confirmArchive && (
        <ConfirmDialog
          title="Arquivar tarefa"
          message="Arquivar esta tarefa? Os arquivos, evidências e o consumo serão preservados."
          confirmLabel="Arquivar"
          tone="danger"
          onConfirm={toggleArchive}
          onClose={() => setConfirmArchive(false)}
        />
      )}
    </div>
  );
}

function VerificationPanel({
  task,
  evidence,
  verifyCommand,
  verifyCopied,
  onCopyVerify,
  enabled,
}: {
  task: Task;
  evidence?: Evidence;
  verifyCommand: string;
  verifyCopied: boolean;
  onCopyVerify: () => void;
  enabled: boolean;
}) {
  const { data: listing } = useResource<{ root: string; files: string[] }>(
    `files?task=${encodeURIComponent(task.id)}`,
    0,
    enabled
  );
  const prTemplatePath = listing?.files.find(path =>
    /^(?:\.github\/)?pull_request_template\.md$/i.test(path)
  );
  const status = !evidence ? 'never' : evidence.exit_code === 0 ? 'passed' : 'failed';
  const statusLabel =
    status === 'passed' ? 'Aprovado' : status === 'failed' ? 'Falhou' : 'Nunca executado';
  const commandText = evidence ? formatShellArgv(evidence.command) : verifyCommand;
  const outputTail = evidence?.output
    ? evidence.output.split('\n').slice(-80).join('\n').trim()
    : '';

  return (
    <div className="verify-panel">
      <div className="verify-panel-status">
        <span className={`verify-badge ${status}`}>{statusLabel}</span>
        {evidence && (
          <span className="muted mono">
            Tentativa {evidence.attempt} · exit {evidence.exit_code ?? '—'}
          </span>
        )}
      </div>

      <h3>Comando de verificação</h3>
      {commandText ? (
        <div className="verify-cmd">
          <code>{commandText}</code>
          <button
            type="button"
            className="verify-copy"
            aria-label="Copiar comando de verificação"
            title="Copiar comando"
            onClick={onCopyVerify}
          >
            {verifyCopied ? <Check size={13} /> : <Copy size={13} />}
          </button>
        </div>
      ) : (
        <p className="muted">Nenhum comando configurado</p>
      )}

      <h3>Última saída</h3>
      {evidence ? (
        <pre className="verify-output mono">{outputTail || '(sem saída textual)'}</pre>
      ) : (
        <p className="muted">O comando de verificação ainda não foi executado nesta tarefa.</p>
      )}

      {prTemplatePath && <PrTemplateSection path={prTemplatePath} taskId={task.id} />}
    </div>
  );
}

function PrTemplateSection({ path, taskId }: { path: string; taskId: string }) {
  const { data } = useResource<{ path: string; content: string; redacted: boolean }>(
    `file?path=${encodeURIComponent(path)}&task=${encodeURIComponent(taskId)}`
  );
  if (!data?.content.trim()) return null;
  return (
    <div className="verify-pr-template">
      <h3>Template de PR</h3>
      <code className="muted">{path}</code>
      <div className="verify-pr-body">
        <Markdown content={data.content} />
      </div>
    </div>
  );
}
