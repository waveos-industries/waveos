export type TaskState =
  | 'Planned'
  | 'Slicing'
  | 'Routing'
  | 'InProgress'
  | 'Verifying'
  | 'NeedsYou'
  | 'Done'
  | 'Canceled';
export type Priority = 'low' | 'medium' | 'high' | 'urgent';
export type Tier = 'fast' | 'deep';
export type TrustTier = 'official' | 'community' | 'unverified';
export interface RuntimePreset {
  id: string;
  name: string;
  command: string[];
  pass_env: string[];
  auth_method: string | null;
  login_hint: string;
  model_flag: string | null;
  pi: { provider: string; default_model: string; api_key_env: string } | null;
}
export interface Model {
  transport: 'acp' | 'openai';
  name: string;
  runtime?: string;
  command: string[];
  endpoint: string;
  api_key_env: string;
  input_micros_per_million: number;
  output_micros_per_million: number;
  max_output_tokens: number;
}
export interface Config {
  workspace: { default_mode: string };
  policy: {
    max_attempts: number;
    timeout_secs: number;
    context_bytes: number;
    output_bytes: number;
    cost_ceiling_micros: number;
    token_budget: number;
    require_red: boolean;
    strict_budget: boolean;
  };
  models: { fast: Model; deep: Model };
  trust?: { allow_unverified: boolean };
}
export interface Task {
  archived?: boolean;
  id: string;
  title: string;
  prompt: string;
  state: TaskState;
  priority?: Priority;
  verify: string[];
  tier: Tier | null;
  mode: string | null;
  agent?: string | null;
  require_red?: boolean | null;
  sections: string[];
  adrs: string[];
  dependencies: string[];
  cost_ceiling_micros: number;
  token_budget: number;
  spent_micros: number;
  used_tokens: number;
  attempts: number;
  reason: string | null;
  workspace: string | null;
  permission_pending: string | null;
  follow_up?: string | null;
  forked_from?: string | null;
  parked?: boolean;
}
export interface Agent {
  id: string;
  name: string;
  description: string;
  tier: Tier;
  model: Model;
  revision?: number;
  profile_id?: string;
  instructions?: string;
  skills?: string[] | null;
  mcp_servers?: string[] | null;
  connections?: string[] | null;
  tool_policy?: { allowed: string[] | null; required: boolean };
  limits?: { max_attempts: number | null; timeout_secs: number | null };
}
export interface ScheduleFiring {
  id: string;
  source: 'schedule' | 'event';
  status: 'pending' | 'dispatched' | 'failed';
  scheduled_at: number;
  started_at: number | null;
  missed: number;
  attempts: number;
  target_id: string | null;
  error: string | null;
}
export interface ScheduleDelivery {
  delivery_id: string;
  status: 'accepted' | 'rejected';
  reason: string | null;
  received_at: number;
}
export interface ScheduleHistory {
  firings: ScheduleFiring[];
  deliveries: ScheduleDelivery[];
}
export interface Schedule {
  loop_id?: string;
  event?: { provider: 'github'; secret_env: string; events: string[] };
  id: string;
  title: string;
  task_id: string;
  interval_secs: number;
  enabled: boolean;
  max_runs: number;
  remaining_micros: number;
  runs: number;
  next_run: number;
  last_error: string | null;
}
export interface Profile {
  id: string;
  name: string;
  active: boolean;
  created_at: string;
  updated_at: string;
}
export interface ExtensionInputSpec {
  id: string;
  label: string;
  kind: 'string' | 'boolean' | 'secret';
  required: boolean;
  default_env: string | null;
}
export interface ExtensionSkill {
  name: string;
  path: string;
}
export interface ExtensionMcpAuth {
  method: string;
  registration: string;
  issuer_url: string | null;
  scopes: string[];
}
export interface ExtensionMcpServer {
  name: string;
  transport: unknown;
  auth?: ExtensionMcpAuth | null;
}
export interface ExtensionDiagnostic {
  component: string;
  message: string;
}
export interface ExtensionManifest {
  schema_version?: number;
  requires_waveos?: string | null;
  resources?: ExtensionResource[];
  name: string;
  version: string;
  description: string;
  format: 'wave' | 'agent-plugin';
  inputs: ExtensionInputSpec[];
  skills: ExtensionSkill[];
  mcp_servers: ExtensionMcpServer[];
  diagnostics: ExtensionDiagnostic[];
}
export interface ExtensionRecord {
  name: string;
  version: string;
  description: string;
  format: 'wave' | 'agent-plugin';
  tier: TrustTier;
  origin_source: string;
  origin_entry: string;
  artifact_digest: string;
  tree_digest: string;
  root_path: string;
  manifest: ExtensionManifest;
  installed_at: string;
  updated_at: string;
}
export interface ExtensionInstallation {
  profile_id: string;
  enabled: boolean;
}
export interface ExtensionInputValue {
  input_id: string;
  secret: boolean;
  value: string;
}
export interface ExtensionView {
  extension: ExtensionRecord;
  enabled_for_active: boolean;
  installations: ExtensionInstallation[];
  inputs: ExtensionInputValue[];
  missing_required_inputs: string[];
}
export interface ExtensionPreview {
  manifest: ExtensionManifest;
  tier: TrustTier;
  tree_digest: string;
  artifact_digest: string;
  review_digest: string;
  requires_unverified_opt_in: boolean;
  required_connections?: string[];
}
export interface ExtensionResource {
  kind: 'agent' | 'loop';
  id: string;
  digest: string;
}
export interface McpToolInfo {
  name: string;
  description: string;
}
export interface McpServerProbe {
  name: string;
  ok: boolean;
  protocol_version: string | null;
  server_name: string | null;
  tools: McpToolInfo[];
  error: string | null;
}
export interface ExtensionProbeResult {
  extension: string;
  ok: boolean;
  servers: McpServerProbe[];
}
export interface OAuthStatus {
  server: string;
  status: 'disconnected' | 'connected' | 'expired';
  client_id: string | null;
  scopes: string[];
  expires_at: number | null;
  refreshable: boolean;
}
export interface MarketplaceSource {
  name: string;
  kind: 'feed' | 'preset' | 'custom';
  location: string;
  enabled: boolean;
  created_at: string;
  fetched_at: number;
  stale: boolean;
  last_error: string;
  error_class: string;
  document_digest: string;
  entries: number;
  generation: number;
}
export interface CatalogEntry {
  source: string;
  entry_id: string;
  name: string;
  description: string;
  version: string;
  tier: TrustTier;
  category: string;
  featured: boolean;
  digest_sha256: string;
  payload: Record<string, unknown>;
}
export interface BrowsePage {
  items: CatalogEntry[];
  next_cursor: string | null;
  stale: boolean;
  total: number;
}
export interface CatalogSection {
  id: string;
  label: string;
  items: CatalogEntry[];
  total: number;
}
export interface SectionsResponse {
  sections: CatalogSection[];
  stale: boolean;
}
export interface Snapshot {
  version: string;
  project: { name: string; path: string };
  tasks: Task[];
  config: Config;
  agents: Agent[];
  schedules: Schedule[];
  profiles: Profile[];
  active_profile: string;
  extensions: ExtensionView[];
  marketplace_sources: MarketplaceSource[];
}
export interface Event {
  seq: number;
  kind: string;
  created_at: string;
  payload: unknown;
}
export interface Detail {
  task: Task;
  events: Event[];
  context: string | null;
  context_error: string | null;
}
export interface Evidence {
  task_id: string;
  phase: string;
  attempt: number;
  command: string[];
  cwd: string;
  exit_code: number | null;
  output: string;
  fingerprint: string;
}
export type View =
  | 'home'
  | 'sessions'
  | 'tasks'
  | 'agents'
  | 'marketplace'
  | 'loops'
  | 'connections'
  | 'operations'
  | 'automations'
  | 'worktrees'
  | 'files'
  | 'terminal'
  | 'budget'
  | 'settings';
export interface Tab {
  key: string;
  view: View;
  title: string;
  task?: string;
}
export type RunOutcome = 'done' | 'failed' | 'canceled' | 'uncertain';
export interface Run {
  id: string;
  task_id: string;
  profile_id: string;
  request_id: string;
  status: 'active' | 'finished';
  config_snapshot: Record<string, unknown> | null;
  workspace: string | null;
  started_at: string;
  finished_at: string | null;
  outcome: RunOutcome | null;
}
export interface ConversationSession {
  id: string;
  run_id: string;
  provider_session_id: string | null;
  resume_mode: 'none' | 'native';
  created_at: string;
  parent_session_id?: string | null;
  lineage_kind?: string | null;
}
export interface UsageEntry {
  attempt: number;
  cost_micros: number;
  tokens: number;
  created_at: string;
}
export interface RunHistory {
  task_id: string;
  runs: {
    run: Run;
    session: ConversationSession | null;
    usage: UsageEntry[];
    lease: {
      owner_id: string;
      generation: number;
      expires_at: number;
      heartbeat_at: number;
    } | null;
    health: { provider_event_at: number | null; warning: string | null } | null;
  }[];
}
export interface Turn {
  id: string;
  session_id: string;
  ordinal: number;
  status: 'active' | 'completed' | 'failed' | 'canceled' | 'uncertain';
  input: string;
  started_at: string;
  finished_at: string | null;
}
export interface TurnPage {
  turns: Turn[];
  next: number | null;
}
export interface LoopDefinition {
  id: string;
  name: string;
  prompt: string;
  verify: string[];
  agent: string | null;
  reviewer: string | null;
  human_approval: boolean;
  max_iterations: number;
  max_failures: number;
  cost_ceiling_micros: number;
  token_budget: number;
  context: string[];
  mode: string | null;
}
export interface LoopRevision extends LoopDefinition {
  revision: number;
}
export interface LoopRun {
  id: string;
  definition_id: string;
  definition: LoopDefinition;
  status: 'running' | 'waiting' | 'finished';
  phase: 'baseline' | 'implement' | 'review';
  outcome: 'done' | 'no_op' | 'blocked' | 'failed' | 'exhausted' | 'stalled' | 'canceled' | null;
  iteration: number;
  revision: number;
  reason: string | null;
  created_at: string;
}
export interface LoopIndex {
  definitions: LoopRevision[];
  runs: LoopRun[];
}
export interface LoopDetail {
  run: LoopRun;
  steps: {
    id: string;
    iteration: number;
    kind: 'implement' | 'verify' | 'review';
    status: string;
    task_id: string | null;
    detail: string | null;
  }[];
  balance: { limit: UsageAmount; available: UsageAmount };
}
export interface UsageAmount {
  cost_micros: number;
  tokens: number;
}
export type ConnectionState = 'disconnected' | 'connected' | 'expired' | 'degraded' | 'unsupported';
export interface Connection {
  id: string;
  extension: string;
  server: string;
  auth_mode: 'oauth' | 'environment' | 'none';
  status: ConnectionState;
  disabled: boolean;
}
export interface ConnectionStatus {
  connection: Connection;
  state: ConnectionState;
  guidance: string;
  tools: { name: string; description: string }[];
}
export interface ChildLink {
  parent_task_id: string;
  child_task_id: string;
}
export interface HandoffPreview {
  digest: string;
  context: string;
  unresolved_approvals: string[];
}
export interface AgentInstance {
  id: string;
  agent_id: string;
  definition_revision: number;
  sources: string[];
  daily_micros: number;
  per_check_micros: number;
  enabled: boolean;
}
export interface Checkin {
  id: string;
  items: string[];
  outcome: 'quiet' | 'reported' | 'proposed' | 'failed' | 'approved' | null;
  report: string | null;
  reserved_micros: number;
  spent_micros: number | null;
  created_at: number;
}
export interface Proposal {
  id: string;
  status: 'pending' | 'approved' | 'rejected';
  revision: number;
  action: { title: string; prompt: string; verify: string[]; cost_micros: number };
}
export interface InstanceDetail {
  instance: AgentInstance;
  checkins: Checkin[];
  proposals: Proposal[];
}
export interface MemoryNote {
  id: string;
  revision: number;
  author: string;
  source_run_id: string | null;
  content: string;
  selected: boolean;
}

export type Accent = 'orange' | 'emerald' | 'teal';
export interface MeInput {
  name: string;
  email: string;
  accent: Accent;
}
export interface Me extends MeInput {
  joined_at: number;
}
export interface UsageWindow {
  id: string;
  label: string;
  used_percent: number | null;
  duration_secs: number | null;
  resets_at: number | null;
}
export interface UsageSnapshot {
  runtime: string;
  source: string;
  plan: string | null;
  windows: UsageWindow[];
  balance_usd: number | null;
  spend_used_usd: number | null;
  spend_limit_usd: number | null;
  collected_at: number;
}
