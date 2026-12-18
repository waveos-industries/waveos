import type { Agent, AgentInstance, ChildLink, RunOutcome, Task, TaskState, Turn } from '../types';
export const activeStates: TaskState[] = ['Slicing', 'Routing', 'InProgress', 'Verifying'];
export const stateNames: Record<TaskState, string> = {
  Planned: 'Na fila',
  Slicing: 'Preparando contexto',
  Routing: 'Selecionando agente',
  InProgress: 'Em curso',
  Verifying: 'Verificando',
  NeedsYou: 'Sua vez',
  Done: 'Entregue',
  Canceled: 'Cancelada',
};
export type AgentState = 'working' | 'needs' | 'resting' | 'paused';
export function agentWork(agent: Agent, all: Task[]) {
  const tasks = all.filter(task => !task.archived && (task.agent || task.tier) === agent.id);
  const current =
    tasks.find(task => task.state === 'NeedsYou') ??
    tasks.find(task => activeStates.includes(task.state));
  return { tasks, current };
}
export function agentState(agent: Agent, all: Task[], paused = false): AgentState {
  const { current } = agentWork(agent, all);
  if (current) return current.state === 'NeedsYou' ? 'needs' : 'working';
  return paused ? 'paused' : 'resting';
}
export function isPaused(agentId: string, instances: AgentInstance[]) {
  const own = instances.filter(instance => instance.agent_id === agentId);
  return own.length > 0 && own.every(instance => !instance.enabled);
}
export function taskAvatarState(task: Task): AgentState {
  if (task.state === 'NeedsYou') return 'needs';
  return activeStates.includes(task.state) ? 'working' : 'resting';
}
export function subtasks(parent: string, tasks: Task[], links: ChildLink[]) {
  return links
    .filter(link => link.parent_task_id === parent)
    .flatMap(link => tasks.filter(task => task.id === link.child_task_id));
}
export function sessionTree(tasks: Task[], links: ChildLink[], open?: string) {
  const visible = tasks.filter(
    task => task.id === open || (!task.archived && !task.parked && task.state !== 'Canceled')
  );
  const others = visible.filter(task => task.state !== 'NeedsYou');
  const childIds = new Set(
    links
      .filter(link => visible.some(task => task.id === link.parent_task_id))
      .map(link => link.child_task_id)
  );
  const walk = (task: Task, depth: number): { task: Task; depth: number }[] => [
    { task, depth },
    ...subtasks(task.id, others, links).flatMap(child => walk(child, depth + 1)),
  ];
  return {
    needs: visible.filter(task => task.state === 'NeedsYou').flatMap(task => walk(task, 0)),
    rest: others.filter(task => !childIds.has(task.id)).flatMap(task => walk(task, 0)),
  };
}
export const columns = [
  { id: 'attention', title: 'Sua vez', states: ['NeedsYou'], color: 'amber' },
  { id: 'working', title: 'Em curso', states: activeStates, color: 'blue' },
  { id: 'planned', title: 'Na fila', states: ['Planned'], color: 'neutral' },
  { id: 'done', title: 'Entregues', states: ['Done'], color: 'green' },
  { id: 'canceled', title: 'Canceladas', states: ['Canceled'], color: 'neutral' },
] as const;
export const usd = (micros: number) =>
  new Intl.NumberFormat('en-US', {
    style: 'currency',
    currency: 'USD',
    minimumFractionDigits: 2,
    maximumFractionDigits: 4,
  }).format(micros / 1_000_000);
export function filtered(tasks: Task[], search: string) {
  const term = search.trim().toLocaleLowerCase();
  return tasks.filter(task =>
    `${task.title} ${task.id} ${task.prompt}`.toLocaleLowerCase().includes(term)
  );
}
export function approvalNotice(startError: string | null | undefined): {
  message: string;
  tone: 'success' | 'attention';
} {
  return startError
    ? { message: `Aprovado, mas a execução não iniciou: ${startError}`, tone: 'attention' }
    : { message: 'Aprovado. Retomando a execução.', tone: 'success' };
}

export function command(value: string): string[] {
  let result: unknown;
  try {
    result = JSON.parse(value);
  } catch {
    result = null;
  }
  if (
    !Array.isArray(result) ||
    !result.length ||
    result.some(item => typeof item !== 'string') ||
    !result[0].trim()
  )
    throw new Error('Use uma lista JSON de argumentos, como ["cargo", "test"].');
  return result as string[];
}
export const runOutcome = (outcome: RunOutcome | null) =>
  outcome === null
    ? 'Em andamento'
    : {
        done: 'Verificada',
        failed: 'Falhou',
        canceled: 'Cancelada',
        uncertain: 'Incerta · revisar workspace',
      }[outcome];
export function references(value: string): string[] | null {
  const items = value
    .split(',')
    .map(item => item.trim())
    .filter(Boolean);
  return items.length ? items : null;
}
export const clockTime = (millis: number | null) =>
  millis ? new Date(millis).toLocaleString('pt-BR') : 'sem registro';
export const turnStatus = (status: Turn['status']) =>
  ({
    active: 'Em andamento',
    completed: 'Concluído',
    failed: 'Falhou',
    canceled: 'Cancelado',
    uncertain: 'Incerto',
  })[status];
export const canHandoff = (state: TaskState) => state === 'Planned' || state === 'NeedsYou';
export const chosenAgent = (agents: { id: string }[], chosen: string) =>
  agents.some(agent => agent.id === chosen) ? chosen : (agents[0]?.id ?? '');
const loopOutcomes = {
  done: 'Concluído',
  no_op: 'Já satisfeito',
  blocked: 'Rejeitado',
  failed: 'Falhou',
  exhausted: 'Limite atingido',
  stalled: 'Sem progresso',
  canceled: 'Cancelado',
};
export function loopStatus(run: {
  status: string;
  outcome: keyof typeof loopOutcomes | null;
}): string {
  if (run.outcome) return loopOutcomes[run.outcome];
  return run.status === 'waiting' ? 'Aguardando você' : 'Em curso';
}
export const connectionState = (state: string) =>
  (
    {
      disconnected: 'Desconectada',
      connected: 'Conectada',
      expired: 'Expirada · reconecte',
      degraded: 'Com problema',
      unsupported: 'Não suportada nesta plataforma',
    } as Record<string, string>
  )[state] ?? state;
export const resourceIds = (resources: { kind: string; id: string }[] | undefined, kind: string) =>
  resources
    ?.filter(resource => resource.kind === kind)
    .map(resource => resource.id)
    .join(', ') || 'Nenhum';
export const firingSummary = (firing: {
  status: string;
  missed: number;
  attempts: number;
  target_id: string | null;
  error: string | null;
}) =>
  [
    firing.status === 'dispatched'
      ? 'Iniciada'
      : firing.status === 'failed'
        ? 'Falhou'
        : 'Pendente',
    firing.target_id,
    firing.attempts ? `${firing.attempts} tentativa(s) com falha` : null,
    firing.missed ? `${firing.missed} horário(s) pulado(s)` : null,
    firing.error,
  ]
    .filter(Boolean)
    .join(' · ');
const checkinLabels: Record<string, string> = {
  quiet: 'Sem novidades',
  reported: 'Relatório',
  proposed: 'Proposta criada',
  failed: 'Falhou; os itens serão lidos de novo',
  approved: 'Proposta aprovada',
};
export const checkinSummary = (checkin: { outcome: string | null; items: string[] }) =>
  [
    checkin.outcome ? (checkinLabels[checkin.outcome] ?? checkin.outcome) : 'Interrompida',
    checkin.items.join(', '),
  ]
    .filter(Boolean)
    .join(' · ');
const phaseLabels = {
  pending: 'Pendente',
  active: 'Em andamento',
  waiting: 'Aguardando',
  finished: 'Encerrado',
};
const waitingLabels = { approval: 'sua aprovação', review: 'sua revisão', connection: 'conexão' };
const healthLabels = {
  healthy: 'sinal normal',
  quiet: 'agente em silêncio',
  lease_expired: 'responsável sem sinal',
};
export const statusSummary = (status: {
  phase: keyof typeof phaseLabels;
  waiting_on: keyof typeof waitingLabels | null;
  health: keyof typeof healthLabels | null;
  outcome: string | null;
}) =>
  [
    status.waiting_on
      ? `Aguardando ${waitingLabels[status.waiting_on]}`
      : phaseLabels[status.phase],
    status.outcome,
    status.health ? healthLabels[status.health] : null,
  ]
    .filter(Boolean)
    .join(' · ');
export const idPattern = '[A-Za-z0-9_\\-]+';
export const instanceAgents = <T extends { revision?: number; model: { transport: string } }>(
  agents: T[]
) => agents.filter(agent => agent.revision !== undefined && agent.model.transport === 'openai');
export const eventTime = (value: string) =>
  Date.parse(/(Z|[+-]\d\d:\d\d)$/.test(value) ? value : `${value.replace(' ', 'T')}Z`);
export const shortTime = (value: string) => {
  const time = eventTime(value);
  return Number.isNaN(time)
    ? ''
    : new Date(time).toLocaleTimeString('pt-BR', { hour: '2-digit', minute: '2-digit' });
};
export const localTime = (value: string) => clockTime(eventTime(value));

export interface DaySpend {
  day: string;
  cost_micros: number;
  tokens?: number;
}

export function spendSeries(days: DaySpend[], now: number, count: number): DaySpend[] {
  const byDay = new Map(days.map(item => [item.day, item]));
  const hasTokens = days.some(item => typeof item.tokens === 'number');
  return Array.from({ length: count }, (_, index) => {
    const date = new Date(now);
    date.setDate(date.getDate() - (count - 1 - index));
    const day = [
      date.getFullYear(),
      String(date.getMonth() + 1).padStart(2, '0'),
      String(date.getDate()).padStart(2, '0'),
    ].join('-');
    const entry = byDay.get(day);
    return hasTokens
      ? { day, cost_micros: entry?.cost_micros ?? 0, tokens: entry?.tokens ?? 0 }
      : { day, cost_micros: entry?.cost_micros ?? 0 };
  });
}

export function blockedNotice(frame: string): string | null {
  try {
    const value = JSON.parse(frame) as { blocked?: unknown } | null;
    return typeof value?.blocked === 'string' ? value.blocked : null;
  } catch {
    return null;
  }
}

export function terminalPath(task: string): string {
  return task ? `/api/terminal/pty?task=${encodeURIComponent(task)}` : '/api/terminal/pty';
}

export function shortId(id: string) {
  return id.length > 18 ? `${id.slice(0, 10)}…${id.slice(-4)}` : id;
}

export function formatShellArgv(argv: readonly string[]): string {
  return argv
    .map(arg => {
      if (arg === '') return "''";
      if (/^[a-zA-Z0-9_@%+=:,./-]+$/.test(arg)) return arg;
      return `'${arg.replace(/'/g, "'\\''")}'`;
    })
    .join(' ');
}
