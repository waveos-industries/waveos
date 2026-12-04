export type TaskState = 'Planned' | 'Slicing' | 'Routing' | 'InProgress' | 'Verifying' | 'NeedsYou' | 'Done' | 'Canceled';
export type Tier = 'fast' | 'deep';
export interface Model { transport: 'acp' | 'openai'; name: string; command: string[]; endpoint: string; api_key_env: string; input_micros_per_million: number; output_micros_per_million: number; max_output_tokens: number }
export interface Config { workspace: { default_mode: string }; policy: { max_attempts: number; timeout_secs: number; context_bytes: number; output_bytes: number; cost_ceiling_micros: number; token_budget: number; require_red: boolean; strict_budget: boolean }; models: { fast: Model; deep: Model } }
export interface Task { archived?: boolean; id: string; title: string; prompt: string; state: TaskState; verify: string[]; tier: Tier | null; mode: string | null; agent?: string | null; require_red?: boolean | null; sections: string[]; adrs: string[]; dependencies: string[]; cost_ceiling_micros: number; token_budget: number; spent_micros: number; used_tokens: number; attempts: number; reason: string | null; workspace: string | null; permission_pending: string | null }
export interface Agent { id: string; name: string; description: string; tier: Tier; model: Model }
export interface Schedule { id: string; title: string; task_id: string; interval_secs: number; enabled: boolean; max_runs: number; remaining_micros: number; runs: number; next_run: number; last_error: string | null }
export interface TerminalEntry { id: string; command: string; cwd: string; output: string; exit_code: number | null; state: string }
export interface Snapshot { version: string; project: { name: string; path: string }; tasks: Task[]; config: Config; agents: Agent[]; schedules: Schedule[]; terminal: { active: boolean; history: TerminalEntry[] } }
export interface Event { seq: number; kind: string; created_at: string; payload: unknown }
export interface Detail { task: Task; events: Event[]; context: string | null; context_error: string | null }
export interface Evidence { task_id: string; phase: string; attempt: number; command: string[]; cwd: string; exit_code: number | null; output: string; fingerprint: string }
export type View = 'home' | 'sessions' | 'tasks' | 'agents' | 'automations' | 'worktrees' | 'files' | 'terminal' | 'budget' | 'settings';
export interface Tab { key: string; view: View; title: string; task?: string }
