import { useEffect, useRef, useState } from 'react';
import {
  ArrowRight,
  Bot,
  Check,
  CircleDollarSign,
  Download,
  FileJson,
  FolderGit2,
  Plug,
  Plus,
  RefreshCw,
  Save,
  Search,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Store,
  Trash2,
  UserRound,
  Users,
} from 'lucide-react';
import { api, useResource } from '../api/api';
import {
  AsyncForm,
  Button,
  Dialog,
  ErrorBox,
  Field,
  PageHead,
  toast,
} from '../components/components';
import { shortId, spendSeries, usd, type DaySpend } from '../utils/model';
import { useNow } from '../components/wave';
import { PersonCrest, useMe } from '../components/me';
import { MeFields } from './boarding';
import type { Accent, Snapshot, Task, View } from '../types';

export type SettingsSection =
  | 'me'
  | 'budget'
  | 'profiles'
  | 'agents'
  | 'mcp'
  | 'marketplace'
  | 'general';

export function Settings({
  data,
  initialSection = 'me',
  open,
  navigate,
}: {
  data: Snapshot;
  initialSection?: SettingsSection;
  open?: (task: Task) => void;
  navigate?: (view: View) => void;
}) {
  const [section, setSection] = useState<SettingsSection>(initialSection);
  const [query, setQuery] = useState('');
  const [saved, setSaved] = useState(false);
  const [sectionError, setSectionError] = useState<string | null>(null);
  const shellRef = useRef<HTMLDivElement>(null);
  const searchRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    function onKeyDown(event: KeyboardEvent) {
      if (
        (event.metaKey || event.ctrlKey) &&
        event.key.toLowerCase() === 'f' &&
        shellRef.current?.offsetParent
      ) {
        const pane = shellRef.current.closest('.app-window');
        if (pane && !pane.classList.contains('focused')) return;
        event.preventDefault();
        searchRef.current?.focus();
        searchRef.current?.select();
      }
    }
    window.addEventListener('keydown', onKeyDown);
    return () => window.removeEventListener('keydown', onKeyDown);
  }, []);

  const navGroups = [
    {
      label: 'Pessoal',
      items: [
        {
          id: 'me' as const,
          title: 'Você',
          icon: UserRound,
          keywords: 'perfil nome email accent cor conta',
        },
        {
          id: 'budget' as const,
          title: 'Uso e orçamento',
          icon: CircleDollarSign,
          keywords: 'gasto custo tokens consumo grafico exportar',
        },
        {
          id: 'profiles' as const,
          title: 'Perfis',
          icon: Users,
          keywords: 'perfis alternar criar renomear',
        },
      ],
    },
    {
      label: 'Agentes e ambiente',
      items: [
        {
          id: 'agents' as const,
          title: 'Agentes',
          icon: Bot,
          keywords: 'modelos tier fast deep acp openai runtime',
        },
        {
          id: 'mcp' as const,
          title: 'Servidores MCP',
          icon: Plug,
          keywords: 'mcp extensoes ferramentas servidores',
        },
        {
          id: 'marketplace' as const,
          title: 'Fontes do Marketplace',
          icon: Store,
          keywords: 'marketplace catalogo fontes plugins',
        },
      ],
    },
    {
      label: `Projeto: ${data.project.name}`,
      items: [
        {
          id: 'general' as const,
          title: 'Políticas e workspace',
          icon: FolderGit2,
          keywords: 'politicas orcamento estrito teto tokens timeout tentativas worktree branch',
        },
      ],
    },
  ];

  const term = query.trim().toLocaleLowerCase();
  const visibleGroups = navGroups
    .map(group => ({
      ...group,
      items: group.items.filter(
        item =>
          !term ||
          `${group.label} ${item.title} ${item.keywords}`.toLocaleLowerCase().includes(term)
      ),
    }))
    .filter(group => group.items.length > 0);

  return (
    <div className="settings-shell" ref={shellRef}>
      <aside className="settings-nav" aria-label="Seções de configurações">
        <label className="search-box settings-search">
          <Search size={14} />
          <input
            ref={searchRef}
            value={query}
            onChange={event => setQuery(event.target.value)}
            aria-label="Buscar configurações"
            placeholder="Buscar… (⌘F)"
          />
        </label>
        {visibleGroups.map(group => (
          <div className="settings-nav-group" key={group.label}>
            <p className="eyebrow">{group.label}</p>
            {group.items.map(item => (
              <button
                key={item.id}
                type="button"
                className={`settings-nav-item ${section === item.id ? 'active' : ''}`}
                aria-current={section === item.id ? 'page' : undefined}
                onClick={() => {
                  setSection(item.id);
                  setSectionError(null);
                }}
              >
                <item.icon size={15} />
                <span>{item.title}</span>
              </button>
            ))}
          </div>
        ))}
        {!visibleGroups.length && <p className="empty-table">Nenhuma seção encontrada.</p>}
      </aside>

      <div className="settings-pane">
        <div className="settings-page">
          {section !== 'budget' && (
            <PageHead
              title="Configurações"
              eyebrow={
                navGroups
                  .flatMap<{ id: string; title: string }>(group => group.items)
                  .find(item => item.id === section)?.title
              }
            />
          )}
          <ErrorBox message={sectionError} />
          {section === 'me' && <MeSection />}
          {section === 'budget' && <Budget data={data} open={open ?? (() => {})} />}
          {section === 'agents' && <AgentsSummarySection data={data} navigate={navigate} />}
          {section === 'general' && (
            <>
              {saved && (
                <div className="success-inline" role="status">
                  <Check size={16} />
                  Configurações salvas
                </div>
              )}
              <AsyncForm
                label="Salvar configurações"
                icon={Save}
                submit={async form => {
                  const config = {
                    ...data.config,
                    workspace: { default_mode: String(form.get('mode')) },
                    policy: {
                      ...data.config.policy,
                      strict_budget: form.get('strict') === 'on',
                      require_red: form.get('red') === 'on',
                      max_attempts: Number(form.get('attempts')),
                      timeout_secs: Number(form.get('timeout')),
                      context_bytes: Number(form.get('context')),
                      output_bytes: Number(form.get('output')),
                      cost_ceiling_micros: Math.round(Number(form.get('budget')) * 1_000_000),
                      token_budget: Number(form.get('tokens')),
                    },
                    trust: { allow_unverified: form.get('allow_unverified') === 'on' },
                  };
                  await api('config', 'PUT', config);
                  setSaved(true);
                  toast('Configurações salvas', 'success');
                }}
              >
                <section className="settings-section">
                  <h2>
                    <ShieldCheck size={17} />
                    Políticas de execução
                  </h2>
                  <label className="setting-switch">
                    <span>
                      <strong>Orçamento estrito</strong>
                      <small>
                        Exigir um executor que permita limitar o consumo antes da chamada. Agentes
                        ACP são recusados neste modo.
                      </small>
                    </span>
                    <input
                      type="checkbox"
                      name="strict"
                      role="switch"
                      defaultChecked={data.config.policy.strict_budget}
                    />
                  </label>
                  <label className="setting-switch">
                    <span>
                      <strong>Verificação inicial deve falhar</strong>
                      <small>
                        Usar como padrão para novas tarefas. Cada tarefa pode definir sua própria
                        política.
                      </small>
                    </span>
                    <input
                      type="checkbox"
                      name="red"
                      role="switch"
                      defaultChecked={data.config.policy.require_red}
                    />
                  </label>
                  <label className="setting-switch">
                    <span>
                      <strong>Permitir extensões não verificadas</strong>
                      <small>
                        Habilita a instalação de pacotes não verificados quando confirmados
                        explicitamente na tela de instalação.
                      </small>
                    </span>
                    <input
                      type="checkbox"
                      name="allow_unverified"
                      role="switch"
                      defaultChecked={Boolean(data.config.trust?.allow_unverified)}
                    />
                  </label>
                  <div className="form-grid">
                    <Field label="Tentativas por ciclo">
                      <input
                        name="attempts"
                        type="number"
                        min="1"
                        max="100"
                        defaultValue={data.config.policy.max_attempts}
                        required
                      />
                    </Field>
                    <Field label="Timeout (segundos)">
                      <input
                        name="timeout"
                        type="number"
                        min="1"
                        max="86400"
                        defaultValue={data.config.policy.timeout_secs}
                        required
                      />
                    </Field>
                  </div>
                </section>
                <section className="settings-section">
                  <h2>
                    <CircleDollarSign size={17} />
                    Padrões de orçamento
                  </h2>
                  <div className="form-grid">
                    <Field label="Orçamento por tarefa (USD)">
                      <input
                        name="budget"
                        type="number"
                        min="0"
                        step="0.01"
                        defaultValue={data.config.policy.cost_ceiling_micros / 1_000_000}
                        required
                      />
                    </Field>
                    <Field label="Tokens por tarefa">
                      <input
                        name="tokens"
                        type="number"
                        min="1"
                        defaultValue={data.config.policy.token_budget}
                        required
                      />
                    </Field>
                  </div>
                </section>
                <section className="settings-section">
                  <h2>
                    <SlidersHorizontal size={17} />
                    Workspace e contexto
                  </h2>
                  <Field label="Modo de workspace">
                    <select name="mode" defaultValue={data.config.workspace.default_mode}>
                      <option value="branch">Branch atual · um escritor por vez</option>
                      <option value="worktree">Worktree isolada por tarefa</option>
                    </select>
                  </Field>
                  <div className="form-grid">
                    <Field label="Contexto máximo (bytes)">
                      <input
                        name="context"
                        type="number"
                        min="1000"
                        defaultValue={data.config.policy.context_bytes}
                        required
                      />
                    </Field>
                    <Field label="Output registrado (bytes)">
                      <input
                        name="output"
                        type="number"
                        min="100"
                        defaultValue={data.config.policy.output_bytes}
                        required
                      />
                    </Field>
                  </div>
                </section>
                <section className="settings-section">
                  <h2>Sobre este projeto</h2>
                  <dl className="about-list">
                    <dt>Diretório</dt>
                    <dd className="mono">{data.project.path}</dd>
                    <dt>Persistência</dt>
                    <dd>SQLite local</dd>
                    <dt>Versão</dt>
                    <dd>{data.version}</dd>
                  </dl>
                </section>
              </AsyncForm>
            </>
          )}
          {section === 'profiles' && <ProfilesSection data={data} onError={setSectionError} />}
          {section === 'mcp' && <RuntimeMcpSection data={data} />}
          {section === 'marketplace' && (
            <MarketplaceSourcesSection data={data} onError={setSectionError} />
          )}
        </div>
      </div>
    </div>
  );
}

interface RuntimeMcpServer {
  runtime: string;
  name: string;
  transport: string;
  target: string;
  source_path: string;
  env_keys: string[];
}

function RuntimeMcpSection({ data: snapshot }: { data: Snapshot }) {
  const { data, error } = useResource<{ servers: RuntimeMcpServer[] }>('mcp/runtime');
  const [selectedRuntime, setSelectedRuntime] = useState<string>('all');
  const [importing, setImporting] = useState<string | null>(null);
  const servers = data?.servers ?? [];
  const installedOrigins = new Set(
    snapshot.extensions.map(ext => `${ext.extension.origin_source}:${ext.extension.origin_entry}`)
  );
  const runtimeCounts = new Map<string, number>();
  for (const server of servers) {
    runtimeCounts.set(server.runtime, (runtimeCounts.get(server.runtime) ?? 0) + 1);
  }
  const runtimes = Array.from(runtimeCounts.entries());
  const visible =
    selectedRuntime === 'all' ? servers : servers.filter(s => s.runtime === selectedRuntime);

  async function importServer(server: RuntimeMcpServer) {
    const key = `${server.runtime}:${server.source_path}:${server.name}`;
    setImporting(key);
    try {
      const res = await api<{ name: string }>('mcp/runtime/import', 'POST', {
        runtime: server.runtime,
        name: server.name,
        source_path: server.source_path,
      });
      toast(`MCP "${res.name}" importado para o WaveOS`, 'success');
    } catch (err) {
      toast(err instanceof Error ? err.message : String(err), 'error');
    } finally {
      setImporting(null);
    }
  }

  return (
    <section className="settings-section">
      <h2>
        <Plug size={17} />
        Servidores MCP detectados nas CLIs
      </h2>
      <p className="panel-lead" style={{ marginBottom: 14 }}>
        Leitura somente-leitura das configurações e plugins locais de Claude Code, Codex, Cursor,
        Gemini CLI, OpenCode, GitHub Copilot CLI e Antigravity (nenhum segredo é exibido).
      </p>
      <ErrorBox message={error} />
      {runtimes.length > 0 && (
        <div className="inline-actions" style={{ marginBottom: 14 }}>
          <Button
            tone={selectedRuntime === 'all' ? 'primary' : 'quiet'}
            onClick={() => setSelectedRuntime('all')}
          >
            Todos ({servers.length})
          </Button>
          {runtimes.map(([name, count]) => (
            <Button
              key={name}
              tone={selectedRuntime === name ? 'primary' : 'quiet'}
              onClick={() => setSelectedRuntime(name)}
            >
              {name} ({count})
            </Button>
          ))}
        </div>
      )}
      {visible.length ? (
        <div className="mcp-list">
          {visible.map(server => {
            const rowKey = `${server.runtime}:${server.source_path}:${server.name}`;
            const alreadyInstalled = installedOrigins.has(
              `runtime:${server.runtime}:${server.name}`
            );
            return (
              <div className="mcp-row" key={rowKey}>
                <span className="mcp-row-icon">
                  <Plug size={15} />
                </span>
                <div className="mcp-row-body">
                  <div className="mcp-row-head">
                    <strong className="mono">{server.name}</strong>
                    <span className="mcp-badge">{server.transport}</span>
                    {selectedRuntime === 'all' && (
                      <span className="mcp-badge">{server.runtime}</span>
                    )}
                  </div>
                  <p className="mcp-row-meta mono">
                    {server.target}
                    {server.env_keys.length > 0 && ` · ${server.env_keys.join(', ')}`}
                  </p>
                </div>
                <div className="mcp-row-action">
                  {alreadyInstalled ? (
                    <span className="connection-pill configured">
                      <i />
                      Instalado
                    </span>
                  ) : (
                    <Button
                      icon={Download}
                      disabled={importing === rowKey}
                      onClick={() => void importServer(server)}
                    >
                      {importing === rowKey ? 'Importando…' : 'Importar'}
                    </Button>
                  )}
                </div>
              </div>
            );
          })}
        </div>
      ) : (
        <p className="muted">Nenhum servidor MCP detectado nas CLIs locais.</p>
      )}
    </section>
  );
}

function ProfilesSection({
  data,
  onError,
}: {
  data: Snapshot;
  onError: (message: string | null) => void;
}) {
  return (
    <section className="settings-section">
      <h2>
        <Users size={17} />
        Perfis
      </h2>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th>ID</th>
              <th>Nome</th>
              <th>Status</th>
              <th>Ações</th>
            </tr>
          </thead>
          <tbody>
            {data.profiles.map(profile => (
              <tr key={profile.id}>
                <td className="mono">{profile.id}</td>
                <td>{profile.name}</td>
                <td>{profile.active ? 'Ativo' : 'Inativo'}</td>
                <td>
                  <div className="inline-actions">
                    {!profile.active && (
                      <Button
                        onClick={async () => {
                          onError(null);
                          try {
                            await api(
                              `profiles/${encodeURIComponent(profile.id)}/activate`,
                              'POST'
                            );
                          } catch (err) {
                            onError(err instanceof Error ? err.message : 'Falha ao ativar perfil');
                          }
                        }}
                      >
                        Ativar
                      </Button>
                    )}
                    {profile.id !== 'default' && !profile.active && (
                      <Button
                        icon={Trash2}
                        onClick={async () => {
                          onError(null);
                          try {
                            await api(`profiles/${encodeURIComponent(profile.id)}`, 'DELETE');
                          } catch (err) {
                            onError(err instanceof Error ? err.message : 'Falha ao excluir perfil');
                          }
                        }}
                      >
                        Excluir
                      </Button>
                    )}
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <AsyncForm
        label="Criar perfil"
        icon={Plus}
        submit={async form => {
          onError(null);
          await api('profiles', 'POST', {
            id: String(form.get('profile_id')).trim(),
            name: String(form.get('profile_name')).trim(),
          });
        }}
      >
        <div className="form-grid">
          <Field label="ID do perfil">
            <input name="profile_id" required className="mono" placeholder="work" />
          </Field>
          <Field label="Nome">
            <input name="profile_name" required placeholder="Trabalho" />
          </Field>
        </div>
      </AsyncForm>
    </section>
  );
}

function MarketplaceSourcesSection({
  data,
  onError,
}: {
  data: Snapshot;
  onError: (message: string | null) => void;
}) {
  return (
    <section className="settings-section">
      <h2>
        <Store size={17} />
        Fontes do Marketplace
      </h2>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th>Fonte</th>
              <th>Tipo</th>
              <th>Localização</th>
              <th>Estado</th>
              <th>Ações</th>
            </tr>
          </thead>
          <tbody>
            {data.marketplace_sources.map(src => (
              <tr key={src.name}>
                <td className="mono">{src.name}</td>
                <td className="mono">{src.kind}</td>
                <td className="mono">{src.location}</td>
                <td>
                  {src.entries} itens{src.stale ? ` · stale (${src.error_class || 'erro'})` : ''}
                </td>
                <td>
                  <div className="inline-actions">
                    <Button
                      icon={RefreshCw}
                      onClick={async () => {
                        onError(null);
                        try {
                          await api(
                            `marketplace/sources/${encodeURIComponent(src.name)}/refresh`,
                            'POST'
                          );
                        } catch (err) {
                          onError(err instanceof Error ? err.message : 'Falha ao atualizar fonte');
                        }
                      }}
                    >
                      Atualizar
                    </Button>
                    {src.kind !== 'feed' && (
                      <Button
                        onClick={async () => {
                          onError(null);
                          try {
                            await api(
                              `marketplace/sources/${encodeURIComponent(src.name)}`,
                              'PATCH',
                              { enabled: !src.enabled }
                            );
                          } catch (err) {
                            onError(err instanceof Error ? err.message : 'Falha ao alternar fonte');
                          }
                        }}
                      >
                        {src.enabled ? 'Desativar' : 'Ativar'}
                      </Button>
                    )}
                    {src.kind === 'custom' && (
                      <Button
                        icon={Trash2}
                        onClick={async () => {
                          onError(null);
                          try {
                            await api(
                              `marketplace/sources/${encodeURIComponent(src.name)}`,
                              'DELETE'
                            );
                          } catch (err) {
                            onError(err instanceof Error ? err.message : 'Falha ao remover fonte');
                          }
                        }}
                      >
                        Remover
                      </Button>
                    )}
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <AsyncForm
        label="Adicionar fonte"
        icon={Plus}
        submit={async form => {
          onError(null);
          await api('marketplace/sources', 'POST', {
            name: String(form.get('source_name')).trim(),
            location: String(form.get('source_location')).trim(),
            kind: 'custom',
            enabled: true,
          });
        }}
      >
        <div className="form-grid">
          <Field label="Nome da fonte">
            <input name="source_name" required className="mono" placeholder="team-catalog" />
          </Field>
          <Field label="URL v3, github:owner/repo ou file:///...">
            <input
              name="source_location"
              required
              className="mono"
              placeholder="github:org/plugins"
            />
          </Field>
        </div>
      </AsyncForm>
    </section>
  );
}

function formatCompactTokens(value: number): string {
  if (value >= 1_000_000) return `${(value / 1_000_000).toFixed(1).replace('.', ',')}M`;
  if (value >= 10_000) return `${Math.round(value / 1000)}k`;
  if (value >= 1000) return `${(value / 1000).toFixed(1).replace('.', ',')}k`;
  return String(value);
}

export function Budget({ data, open }: { data: Snapshot; open: (task: Task) => void }) {
  const spent = data.tasks.reduce((sum, task) => sum + task.spent_micros, 0);
  const tokens = data.tasks.reduce((sum, task) => sum + task.used_tokens, 0);
  const ceiling = data.tasks.reduce((sum, task) => sum + task.cost_ceiling_micros, 0);
  function download() {
    const url = URL.createObjectURL(
      new Blob(
        [
          JSON.stringify(
            data.tasks.map(task => ({
              id: task.id,
              title: task.title,
              spent_micros: task.spent_micros,
              cost_ceiling_micros: task.cost_ceiling_micros,
              used_tokens: task.used_tokens,
            })),
            null,
            2
          ),
        ],
        { type: 'application/json' }
      )
    );
    const anchor = document.createElement('a');
    anchor.href = url;
    anchor.download = 'waveos-consumo.json';
    anchor.click();
    URL.revokeObjectURL(url);
  }
  const [range, setRange] = useState(7);
  const [metricChoice, setMetricChoice] = useState<'cost' | 'tokens' | null>(null);
  const now = useNow();
  const [since] = useState(() => new Date(Date.now() - 31 * 86_400_000).toISOString());
  const spend = useResource<{ days: DaySpend[] }>(
    `spend?since=${encodeURIComponent(since)}`,
    5000
  ).data;
  const series = spendSeries(spend?.days ?? [], now, range);
  const hasDailySpend = series.some(item => item.cost_micros > 0);
  const hasDailyTokens = series.some(item => (item.tokens ?? 0) > 0);
  const metric =
    metricChoice ??
    (!hasDailySpend && spent === 0 && (hasDailyTokens || tokens > 0) ? 'tokens' : 'cost');
  const values = series.map(item => (metric === 'tokens' ? (item.tokens ?? 0) : item.cost_micros));
  const hasSeriesData = values.some(value => value > 0);
  const peak = Math.max(1, ...values);

  return (
    <div className="page-content">
      <PageHead title="Uso e orçamento">
        <div className="view-toggle">
          {[7, 30].map(days => (
            <button
              key={days}
              type="button"
              className={range === days ? 'selected' : ''}
              aria-pressed={range === days}
              onClick={() => setRange(days)}
            >
              {days} dias
            </button>
          ))}
        </div>
        <Button icon={Download} onClick={download}>
          Exportar consumo
        </Button>
      </PageHead>
      <div className="stat-row">
        <div>
          <span>Gasto registrado</span>
          <strong>{usd(spent)}</strong>
        </div>
        <div>
          <span>Orçamentos das tarefas</span>
          <strong>{usd(ceiling)}</strong>
        </div>
        <div>
          <span>Tokens registrados</span>
          <strong>{tokens.toLocaleString('pt-BR')}</strong>
        </div>
        <div>
          <span>Política</span>
          <strong>{data.config.policy.strict_budget ? 'Estrita' : 'Consultiva'}</strong>
        </div>
      </div>
      <figure className="spend-chart">
        <figcaption className="spend-chart-head">
          <span>{metric === 'tokens' ? 'Tokens por dia' : 'Gasto por dia'}</span>
          <div className="view-toggle" role="group" aria-label="Métrica do gráfico">
            <button
              type="button"
              className={metric === 'tokens' ? 'selected' : ''}
              aria-pressed={metric === 'tokens'}
              onClick={() => setMetricChoice('tokens')}
            >
              Tokens
            </button>
            <button
              type="button"
              className={metric === 'cost' ? 'selected' : ''}
              aria-pressed={metric === 'cost'}
              onClick={() => setMetricChoice('cost')}
            >
              Gasto
            </button>
          </div>
        </figcaption>
        {hasSeriesData ? (
          <ol>
            {series.map((item, index) => {
              const label = `${item.day.slice(8)}/${item.day.slice(5, 7)}`;
              const raw = values[index];
              const tooltip =
                metric === 'tokens'
                  ? `${label}: ${raw.toLocaleString('pt-BR')} tokens`
                  : `${label}: ${usd(raw)}`;
              const barHeight = raw > 0 ? Math.max(3, Math.round((raw / peak) * 100)) : 0;
              return (
                <li key={item.day} title={tooltip}>
                  <b>{raw > 0 && (metric === 'tokens' ? formatCompactTokens(raw) : usd(raw))}</b>
                  <i style={{ height: `${barHeight}px` }} />
                  <span>{range === 7 || (series.length - 1 - index) % 5 === 0 ? label : ''}</span>
                </li>
              );
            })}
          </ol>
        ) : (
          <div className="spend-chart-empty">
            <p className="muted">
              {metric === 'tokens'
                ? `Nenhum token registrado nos últimos ${range} dias.`
                : `Nenhum gasto registrado nos últimos ${range} dias.`}
            </p>
            {metric === 'cost' && hasDailyTokens && (
              <Button tone="quiet" onClick={() => setMetricChoice('tokens')}>
                Ver tokens por dia
              </Button>
            )}
          </div>
        )}
      </figure>
      <div className="table-scroll">
        <table>
          <thead>
            <tr>
              <th>Tarefa</th>
              <th>Gasto</th>
              <th>Orçamento</th>
              <th>Utilização</th>
              <th>Tokens</th>
            </tr>
          </thead>
          <tbody>
            {data.tasks.map(task => (
              <tr key={task.id}>
                <td>
                  <button className="table-link" onClick={() => open(task)}>
                    {task.title}
                    <small title={task.id}>{shortId(task.id)}</small>
                  </button>
                </td>
                <td className="mono">{usd(task.spent_micros)}</td>
                <td className="mono">{usd(task.cost_ceiling_micros)}</td>
                <td>
                  <div
                    className="budget-bar"
                    role="meter"
                    aria-label={`Orçamento de ${task.title}`}
                    aria-valuemin={0}
                    aria-valuemax={task.cost_ceiling_micros || 1}
                    aria-valuenow={task.spent_micros}
                  >
                    <span
                      style={{
                        width: `${Math.min(100, task.cost_ceiling_micros ? (task.spent_micros / task.cost_ceiling_micros) * 100 : 0)}%`,
                      }}
                    />
                  </div>
                </td>
                <td className="mono">{task.used_tokens.toLocaleString('pt-BR')}</td>
              </tr>
            ))}
          </tbody>
        </table>
        {!data.tasks.length && <p className="empty-table">Nenhuma tarefa registrada.</p>}
      </div>
      <p className="page-note">
        Consumo medido, sem estimativas de economia. Chamadas HTTP registram o uso informado pelo
        provedor. Em ACP, o consumo não está disponível e fica fora desses totais. Reservas sem
        confirmação são contabilizadas conservadoramente.
      </p>
    </div>
  );
}

export function PlanDialog({ close }: { close: () => void }) {
  const [mode, setMode] = useState<'generate' | 'import'>('generate');
  return (
    <Dialog title="Planejar um objetivo" onClose={close} wide>
      <div className="dialog-intro">
        <p>
          Gere um PRD e tarefas com dependências, ou importe um plano JSON. Os comandos de
          verificação serão apresentados para sua aprovação.
        </p>
        <div className="view-toggle">
          <button
            className={mode === 'generate' ? 'selected' : ''}
            onClick={() => setMode('generate')}
          >
            <Sparkles size={14} />
            Gerar plano
          </button>
          <button className={mode === 'import' ? 'selected' : ''} onClick={() => setMode('import')}>
            <FileJson size={14} />
            Importar JSON
          </button>
        </div>
      </div>
      <AsyncForm
        key={mode}
        label={mode === 'generate' ? 'Gerar plano' : 'Importar plano'}
        icon={mode === 'generate' ? Sparkles : FileJson}
        submit={async form => {
          const input =
            mode === 'generate'
              ? { objective: String(form.get('objective')) }
              : { plan: JSON.parse(String(form.get('json'))) };
          await api('plans', 'POST', input);
          close();
        }}
      >
        {mode === 'generate' ? (
          <Field
            label="Qual resultado você quer alcançar?"
            hint="Usa o Deep tier via HTTP e consome o orçamento configurado."
          >
            <textarea
              name="objective"
              required
              rows={6}
              autoFocus
              placeholder="Descreva o problema, os requisitos e os critérios de aceite."
            />
          </Field>
        ) : (
          <Field label="Plano JSON">
            <textarea
              name="json"
              required
              rows={12}
              className="mono"
              autoFocus
              placeholder='{"prd":"...","specification":"...","tasks":[...]}'
            />
          </Field>
        )}
      </AsyncForm>
    </Dialog>
  );
}

function AgentsSummarySection({
  data,
  navigate,
}: {
  data: Snapshot;
  navigate?: (view: View) => void;
}) {
  const tiers = [
    { label: 'Fast tier', model: data.config.models.fast },
    { label: 'Deep tier', model: data.config.models.deep },
  ];

  return (
    <section className="settings-section">
      <h2>
        <Bot size={17} />
        Agentes e modelos padrão
      </h2>
      <p className="muted">Resumo dos tiers padrão e dos agentes configurados neste projeto.</p>
      <div className="instance-list">
        {tiers.map(({ label, model }) => (
          <div className="instance-row" key={label}>
            <div className="grow">
              <strong>{label}</strong>
              <p className="instance-meta mono">
                {model.transport.toUpperCase()} ·{' '}
                {model.name || model.runtime || model.command.join(' ') || 'Não configurado'}
              </p>
            </div>
          </div>
        ))}
        {data.agents.map(agent => (
          <div className="instance-row" key={agent.id}>
            <div className="grow">
              <strong>{agent.name}</strong>
              <p className="instance-meta">
                {agent.description || `${agent.tier} tier · ${agent.model.transport.toUpperCase()}`}
              </p>
            </div>
          </div>
        ))}
      </div>
      {navigate && (
        <div>
          <Button icon={ArrowRight} onClick={() => navigate('agents')}>
            Gerenciar agentes
          </Button>
        </div>
      )}
    </section>
  );
}

function MeSection() {
  const { me, save } = useMe();
  const [draft, setDraft] = useState<{ name: string; email: string; accent: Accent | null }>(
    () => ({ name: me.name, email: me.email, accent: null })
  );
  const value = { ...draft, accent: draft.accent ?? me.accent };
  return (
    <AsyncForm
      label="Salvar"
      icon={Save}
      submit={async () => {
        await save(value);
        setDraft(previous => ({ ...previous, accent: null }));
        toast('Seus dados foram salvos', 'success');
      }}
    >
      <section className="settings-section me-section">
        <div className="me-summary">
          <PersonCrest me={value} size={56} />
          <span>
            <strong>{me.name}</strong>
            <small>A bordo desde {new Date(me.joined_at * 1000).toLocaleDateString('pt-BR')}</small>
          </span>
        </div>
        <MeFields
          value={value}
          onChange={next =>
            setDraft({ ...next, accent: next.accent === me.accent ? null : next.accent })
          }
        />
      </section>
    </AsyncForm>
  );
}
