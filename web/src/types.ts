export type TaskState = 'Planned' | 'Slicing' | 'Routing' | 'InProgress' | 'Verifying' | 'NeedsYou' | 'Done' | 'Canceled';
export type Tier = 'fast' | 'deep';
export type TrustTier = 'official' | 'community' | 'unverified';
export interface Model { transport: 'acp' | 'openai'; name: string; command: string[]; endpoint: string; api_key_env: string; input_micros_per_million: number; output_micros_per_million: number; max_output_tokens: number }
export interface Config { workspace: { default_mode: string }; policy: { max_attempts: number; timeout_secs: number; context_bytes: number; output_bytes: number; cost_ceiling_micros: number; token_budget: number; require_red: boolean; strict_budget: boolean }; models: { fast: Model; deep: Model }; trust?: { allow_unverified: boolean } }
export interface Task { archived?: boolean; id: string; title: string; prompt: string; state: TaskState; verify: string[]; tier: Tier | null; mode: string | null; agent?: string | null; require_red?: boolean | null; sections: string[]; adrs: string[]; dependencies: string[]; cost_ceiling_micros: number; token_budget: number; spent_micros: number; used_tokens: number; attempts: number; reason: string | null; workspace: string | null; permission_pending: string | null }
export interface Agent { id: string; name: string; description: string; tier: Tier; model: Model }
export interface Schedule { id: string; title: string; task_id: string; interval_secs: number; enabled: boolean; max_runs: number; remaining_micros: number; runs: number; next_run: number; last_error: string | null }
export interface TerminalEntry { id: string; command: string; cwd: string; output: string; exit_code: number | null; state: string }
export interface Profile { id: string; name: string; active: boolean; created_at: string; updated_at: string }
export interface ExtensionInputSpec { id: string; label: string; kind: 'string' | 'boolean' | 'secret'; required: boolean; default_env: string | null }
export interface ExtensionSkill { name: string; path: string }
export interface ExtensionMcpAuth { method: string; registration: string; issuer_url: string | null; scopes: string[] }
export interface ExtensionMcpServer { name: string; transport: unknown; auth?: ExtensionMcpAuth | null }
export interface ExtensionDiagnostic { component: string; message: string }
export interface ExtensionManifest { name: string; version: string; description: string; format: 'wave' | 'agent-plugin'; inputs: ExtensionInputSpec[]; skills: ExtensionSkill[]; mcp_servers: ExtensionMcpServer[]; diagnostics: ExtensionDiagnostic[] }
export interface ExtensionRecord { name: string; version: string; description: string; format: 'wave' | 'agent-plugin'; tier: TrustTier; origin_source: string; origin_entry: string; artifact_digest: string; tree_digest: string; root_path: string; manifest: ExtensionManifest; installed_at: string; updated_at: string }
export interface ExtensionInstallation { profile_id: string; enabled: boolean }
export interface ExtensionInputValue { input_id: string; secret: boolean; value: string }
export interface ExtensionView { extension: ExtensionRecord; enabled_for_active: boolean; installations: ExtensionInstallation[]; inputs: ExtensionInputValue[]; missing_required_inputs: string[] }
export interface ExtensionPreview { manifest: ExtensionManifest; tier: TrustTier; tree_digest: string; artifact_digest: string; review_digest: string; requires_unverified_opt_in: boolean }
export interface McpToolInfo { name: string; description: string }
export interface McpServerProbe { name: string; ok: boolean; protocol_version: string | null; server_name: string | null; tools: McpToolInfo[]; error: string | null }
export interface ExtensionProbeResult { extension: string; ok: boolean; servers: McpServerProbe[] }
export interface OAuthStatus { server: string; status: 'disconnected' | 'connected' | 'expired'; client_id: string | null; scopes: string[]; expires_at: number | null; refreshable: boolean }
export interface MarketplaceSource { name: string; kind: 'feed' | 'preset' | 'custom'; location: string; enabled: boolean; created_at: string; fetched_at: number; stale: boolean; last_error: string; error_class: string; document_digest: string; entries: number; generation: number }
export interface CatalogEntry { source: string; entry_id: string; name: string; description: string; version: string; tier: TrustTier; category: string; featured: boolean; digest_sha256: string; payload: Record<string, unknown> }
export interface BrowsePage { items: CatalogEntry[]; next_cursor: string | null; stale: boolean; total: number }
export interface CatalogSection { id: string; label: string; items: CatalogEntry[]; total: number }
export interface SectionsResponse { sections: CatalogSection[]; stale: boolean }
export interface Snapshot { version: string; project: { name: string; path: string }; tasks: Task[]; config: Config; agents: Agent[]; schedules: Schedule[]; terminal: { active: boolean; history: TerminalEntry[] }; profiles: Profile[]; active_profile: string; extensions: ExtensionView[]; marketplace_sources: MarketplaceSource[] }
export interface Event { seq: number; kind: string; created_at: string; payload: unknown }
export interface Detail { task: Task; events: Event[]; context: string | null; context_error: string | null }
export interface Evidence { task_id: string; phase: string; attempt: number; command: string[]; cwd: string; exit_code: number | null; output: string; fingerprint: string }
export type View = 'home' | 'sessions' | 'tasks' | 'agents' | 'marketplace' | 'automations' | 'worktrees' | 'files' | 'terminal' | 'budget' | 'settings';
export interface Tab { key: string; view: View; title: string; task?: string }
