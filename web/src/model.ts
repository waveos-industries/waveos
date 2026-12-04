import type { Task, TaskState } from './types';
export const activeStates: TaskState[] = ['Slicing', 'Routing', 'InProgress', 'Verifying'];
export const stateNames: Record<TaskState, string> = { Planned: 'Planejada', Slicing: 'Preparando contexto', Routing: 'Selecionando agente', InProgress: 'Em execução', Verifying: 'Verificando', NeedsYou: 'Precisa de você', Done: 'Concluída', Canceled: 'Cancelada' };
export const columns = [
  { id: 'attention', title: 'Precisa de você', states: ['NeedsYou'], color: 'amber' },
  { id: 'working', title: 'Em execução', states: activeStates, color: 'blue' },
  { id: 'planned', title: 'Planejadas', states: ['Planned'], color: 'neutral' },
  { id: 'done', title: 'Concluídas', states: ['Done'], color: 'green' },
  { id: 'canceled', title: 'Canceladas', states: ['Canceled'], color: 'neutral' },
] as const;
export const usd = (micros: number) => new Intl.NumberFormat('en-US', { style: 'currency', currency: 'USD', minimumFractionDigits: 2, maximumFractionDigits: 4 }).format(micros / 1_000_000);
export function filtered(tasks: Task[], search: string) { const term = search.trim().toLocaleLowerCase(); return tasks.filter(task => `${task.title} ${task.id} ${task.prompt}`.toLocaleLowerCase().includes(term)); }
export function command(value: string): string[] { const result: unknown = JSON.parse(value); if (!Array.isArray(result) || !result.length || result.some(item => typeof item !== 'string') || !result[0].trim()) throw new Error('Use uma lista JSON de argumentos, como ["cargo", "test"].'); return result as string[]; }
