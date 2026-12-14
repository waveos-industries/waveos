import { useEffect, useMemo, useState } from 'react';
import {
  ExternalLink,
  Globe,
  Package,
  Plug,
  Plus,
  RefreshCw,
  ShieldAlert,
  SlidersHorizontal,
  Store,
  Trash2,
  Unlink,
} from 'lucide-react';
import { api } from '../../api/api';
import { Button, Empty, ErrorBox, PageHead } from '../../components/components';
import type {
  BrowsePage,
  CatalogEntry,
  ExtensionPreview,
  ExtensionProbeResult,
  ExtensionView,
  OAuthStatus,
  SectionsResponse,
  Snapshot,
} from '../../types';
import { MarketplaceBrowse } from './browse';
import { tierLabel } from './card';
import { ExtensionDetailDialog } from './detail';
import {
  ConfigureInputsDialog,
  InstallDialog,
  InstallSummaryDialog,
  ManualInstallDialog,
  type InstallSummary,
  type PendingInstall,
} from './install-dialog';
import { MarketplaceLogo, resolveIconUrl } from './logo';
import { MarketplaceSources } from './sources';

type MarketplaceTab = 'browse' | 'installed' | 'sources';

export function Marketplace({ data }: { data: Snapshot }) {
  const [tab, setTab] = useState<MarketplaceTab>('browse');
  const [query, setQuery] = useState('');
  const [category, setCategory] = useState('all');
  const [sourceFilter, setSourceFilter] = useState('all');
  const [sections, setSections] = useState<SectionsResponse | null>(null);
  const [page, setPage] = useState<BrowsePage | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [manualOpen, setManualOpen] = useState(false);
  const [pending, setPending] = useState<PendingInstall | null>(null);
  const [installSummary, setInstallSummary] = useState<InstallSummary | null>(null);
  const [configuring, setConfiguring] = useState<ExtensionView | null>(null);
  const [selectedEntry, setSelectedEntry] = useState<CatalogEntry | null>(null);
  const [selectedInstalled, setSelectedInstalled] = useState<ExtensionView | null>(null);
  const [probeResult, setProbeResult] = useState<ExtensionProbeResult | null>(null);
  const [testingName, setTestingName] = useState<string | null>(null);
  const [oauthStatuses, setOAuthStatuses] = useState<Record<string, OAuthStatus[]>>({});
  const [oauthBusy, setOAuthBusy] = useState<string | null>(null);

  const installedByName = useMemo(
    () => new Map(data.extensions.map(view => [view.extension.name, view])),
    [data.extensions]
  );

  const catalogByEntryId = useMemo(() => {
    const map = new Map<string, CatalogEntry>();
    for (const section of sections?.sections ?? []) {
      for (const entry of section.items) {
        if (!map.has(entry.entry_id)) map.set(entry.entry_id, entry);
      }
    }
    for (const entry of page?.items ?? []) {
      if (!map.has(entry.entry_id)) map.set(entry.entry_id, entry);
    }
    return map;
  }, [sections, page]);

  const oauthExtNames = data.extensions
    .filter(view => view.extension.manifest.mcp_servers.some(s => s.auth?.method === 'oauth'))
    .map(view => view.extension.name)
    .join(',');

  async function fetchOAuthStatuses(names: string[], profileId: string) {
    if (names.length === 0) return {};
    const entries = await Promise.all(
      names.map(async name => {
        try {
          const list = await api<OAuthStatus[]>(
            `extensions/${encodeURIComponent(name)}/oauth/status?profile_id=${encodeURIComponent(profileId)}`
          );
          return [name, list] as const;
        } catch {
          return [name, [] as OAuthStatus[]] as const;
        }
      })
    );
    return Object.fromEntries(entries);
  }

  async function loadOAuthStatuses() {
    const names = oauthExtNames ? oauthExtNames.split(',') : [];
    const statuses = await fetchOAuthStatuses(names, data.active_profile);
    setOAuthStatuses(statuses);
  }

  useEffect(() => {
    let cancelled = false;
    const names = oauthExtNames ? oauthExtNames.split(',') : [];
    const run = async () => {
      const statuses = await fetchOAuthStatuses(names, data.active_profile);
      if (!cancelled) setOAuthStatuses(statuses);
    };
    void run();
    const onFocus = () => {
      void run();
    };
    window.addEventListener('focus', onFocus);
    return () => {
      cancelled = true;
      window.removeEventListener('focus', onFocus);
    };
  }, [data.active_profile, oauthExtNames]);

  async function fetchCatalog(term: string, selectedCategory: string, selectedSource: string) {
    const trimmed = term.trim();
    const hasFilter = Boolean(trimmed || selectedCategory !== 'all' || selectedSource !== 'all');
    if (hasFilter) {
      const params = new URLSearchParams({ limit: '100' });
      if (trimmed) params.set('q', trimmed);
      if (selectedCategory !== 'all' && selectedCategory !== 'featured') {
        params.set('category', selectedCategory);
      }
      if (selectedSource !== 'all') params.set('source', selectedSource);
      const res = await api<BrowsePage>(`marketplace?${params.toString()}`);
      const items =
        selectedCategory === 'featured' ? res.items.filter(item => item.featured) : res.items;
      return {
        page: { ...res, items, total: items.length },
        sections: null,
      };
    }
    const res = await api<SectionsResponse>('marketplace/sections?per_section=6');
    return { page: null, sections: res };
  }

  async function reloadCatalog() {
    try {
      const result = await fetchCatalog(query, category, sourceFilter);
      setPage(result.page);
      setSections(result.sections);
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao carregar catálogo');
    }
  }

  const catalogVersion = data.marketplace_sources.reduce((sum, src) => sum + src.generation, 0);

  useEffect(() => {
    let cancelled = false;
    const run = async () => {
      try {
        const result = await fetchCatalog(query, category, sourceFilter);
        if (!cancelled) {
          setPage(result.page);
          setSections(result.sections);
          setError(null);
        }
      } catch (err) {
        if (!cancelled) {
          setError(err instanceof Error ? err.message : 'Falha ao carregar catálogo');
        }
      }
    };
    void run();
    return () => {
      cancelled = true;
    };
  }, [query, category, sourceFilter, data.marketplace_sources.length, catalogVersion]);

  async function refreshAll() {
    setBusy(true);
    setError(null);
    try {
      await api('marketplace/refresh', 'POST');
      await reloadCatalog();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao atualizar catálogo');
    } finally {
      setBusy(false);
    }
  }

  async function inspectEntry(entry: CatalogEntry) {
    const source = String(entry.payload.artifact_url ?? entry.payload.source ?? '').trim();
    if (!source) {
      setError(`Entrada ${entry.name} não informa artifact_url ou source.`);
      return;
    }
    setError(null);
    try {
      const preview = await api<ExtensionPreview>('extensions/preview-install', 'POST', {
        source,
        tier: entry.tier,
        expected_digest: entry.digest_sha256 || null,
      });
      setSelectedEntry(null);
      setPending({
        source,
        tier: entry.tier,
        origin_source: entry.source,
        origin_entry: entry.entry_id,
        expected_digest: entry.digest_sha256 || undefined,
        preview,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao inspecionar pacote');
    }
  }

  async function toggleExtension(view: ExtensionView) {
    setError(null);
    try {
      await api(`extensions/${encodeURIComponent(view.extension.name)}/enablement`, 'PUT', {
        profile_id: data.active_profile,
        enabled: !view.enabled_for_active,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao alterar estado da extensão');
    }
  }

  async function removeExtension(view: ExtensionView) {
    if (!window.confirm(`Remover a extensão "${view.extension.name}"?`)) return;
    setError(null);
    try {
      await api(`extensions/${encodeURIComponent(view.extension.name)}`, 'DELETE');
      setSelectedInstalled(null);
      setSelectedEntry(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao remover extensão');
    }
  }

  async function testExtension(view: ExtensionView) {
    setError(null);
    setTestingName(view.extension.name);
    try {
      const result = await api<ExtensionProbeResult>(
        `extensions/${encodeURIComponent(view.extension.name)}/test?profile_id=${encodeURIComponent(data.active_profile)}`,
        'POST'
      );
      setProbeResult(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao testar conexão MCP');
    } finally {
      setTestingName(null);
    }
  }

  async function connectOAuth(extName: string, serverName: string) {
    const key = `${extName}:${serverName}`;
    setError(null);
    setOAuthBusy(key);
    try {
      const res = await api<{ authorization_url: string }>(
        `extensions/${encodeURIComponent(extName)}/oauth/${encodeURIComponent(serverName)}/start?profile_id=${encodeURIComponent(data.active_profile)}`,
        'POST'
      );
      window.open(res.authorization_url, '_blank', 'noopener,noreferrer');
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao iniciar conexão OAuth');
    } finally {
      setOAuthBusy(null);
    }
  }

  async function disconnectOAuth(extName: string, serverName: string) {
    const key = `${extName}:${serverName}`;
    setError(null);
    setOAuthBusy(key);
    try {
      await api(
        `extensions/${encodeURIComponent(extName)}/oauth/${encodeURIComponent(serverName)}?profile_id=${encodeURIComponent(data.active_profile)}`,
        'DELETE'
      );
      await loadOAuthStatuses();
    } catch (err) {
      setError(err instanceof Error ? err.message : 'Falha ao desconectar OAuth');
    } finally {
      setOAuthBusy(null);
    }
  }

  const stale = Boolean(sections?.stale || page?.stale);
  const activeDetailInstalled =
    (selectedInstalled && installedByName.get(selectedInstalled.extension.name)) ||
    (selectedEntry && installedByName.get(selectedEntry.entry_id)) ||
    undefined;
  const activeDetailEntry =
    selectedEntry ||
    (selectedInstalled && catalogByEntryId.get(selectedInstalled.extension.name)) ||
    undefined;

  return (
    <div className="page-content">
      <PageHead title="Marketplace" eyebrow={`Perfil ativo · ${data.active_profile}`}>
        <div className="view-toggle">
          <button
            type="button"
            className={tab === 'browse' ? 'selected' : ''}
            onClick={() => setTab('browse')}
          >
            <Store size={14} />
            Catálogo
          </button>
          <button
            type="button"
            className={tab === 'installed' ? 'selected' : ''}
            onClick={() => setTab('installed')}
          >
            <Package size={14} />
            Instaladas ({data.extensions.length})
          </button>
          <button
            type="button"
            className={tab === 'sources' ? 'selected' : ''}
            onClick={() => setTab('sources')}
          >
            <Globe size={14} />
            Fontes ({data.marketplace_sources.length})
          </button>
        </div>
        <Button icon={RefreshCw} onClick={refreshAll} disabled={busy}>
          {busy ? 'Atualizando…' : 'Atualizar'}
        </Button>
        <Button icon={Plus} tone="primary" onClick={() => setManualOpen(true)}>
          Instalar pacote
        </Button>
      </PageHead>

      <ErrorBox message={error} />

      {stale && tab === 'browse' && (
        <section className="info-panel">
          <ShieldAlert size={18} />
          <div>
            <h3>Catálogo em cache (desatualizado)</h3>
            <p>
              Uma ou mais fontes estão desatualizadas ou indisponíveis. Clique em Atualizar ou
              verifique as fontes na aba Fontes.
            </p>
          </div>
        </section>
      )}

      {tab === 'browse' && (
        <MarketplaceBrowse
          query={query}
          onQueryChange={setQuery}
          category={category}
          onCategoryChange={setCategory}
          sourceFilter={sourceFilter}
          onSourceFilterChange={setSourceFilter}
          sources={data.marketplace_sources}
          sections={sections}
          page={page}
          installedByName={installedByName}
          oauthStatuses={oauthStatuses}
          onSelectEntry={entry => {
            setProbeResult(null);
            setSelectedInstalled(null);
            setSelectedEntry(entry);
          }}
          onInstallEntry={entry => void inspectEntry(entry)}
          onOpenSources={() => setTab('sources')}
        />
      )}

      {tab === 'installed' && (
        <section className="panel">
          <div className="section-title">
            <h2>Extensões instaladas</h2>
            <span>{data.extensions.length}</span>
          </div>
          {data.extensions.length === 0 ? (
            <Empty icon={Package} title="Nenhuma extensão instalada">
              Instale extensões pelo catálogo ou a partir de um diretório local com extension.toml
              ou plugin.json.
            </Empty>
          ) : (
            <div className="table-scroll">
              <table>
                <thead>
                  <tr>
                    <th>Extensão</th>
                    <th>Formato</th>
                    <th>Conteúdo</th>
                    <th>Status ({data.active_profile})</th>
                    <th>Ações</th>
                  </tr>
                </thead>
                <tbody>
                  {data.extensions.map(view => {
                    const matched = catalogByEntryId.get(view.extension.name);
                    return (
                      <tr key={view.extension.name}>
                        <td>
                          <button
                            type="button"
                            className="marketplace-installed-link"
                            onClick={() => {
                              setProbeResult(null);
                              setSelectedEntry(null);
                              setSelectedInstalled(view);
                            }}
                          >
                            <MarketplaceLogo
                              name={view.extension.name}
                              iconUrl={resolveIconUrl(matched?.payload)}
                              tier={view.extension.tier}
                              size="sm"
                            />
                            <span>
                              <strong>{matched?.name ?? view.extension.name}</strong>
                              <small className="mono">
                                {' '}
                                v{view.extension.version} · {tierLabel(view.extension.tier)}
                              </small>
                            </span>
                          </button>
                        </td>
                        <td className="mono">{view.extension.format}</td>
                        <td>
                          {view.extension.manifest.skills.length} skills ·{' '}
                          {view.extension.manifest.mcp_servers.length} MCPs
                          {view.missing_required_inputs.length > 0 && (
                            <small>
                              {' '}
                              · faltam inputs: {view.missing_required_inputs.join(', ')}
                            </small>
                          )}
                          {(oauthStatuses[view.extension.name] ?? []).map(st => (
                            <small key={st.server} className="mono">
                              {' '}
                              · OAuth {st.server}:{' '}
                              {st.status === 'connected'
                                ? 'conectado'
                                : st.status === 'expired'
                                  ? 'expirado'
                                  : 'desconectado'}
                            </small>
                          ))}
                        </td>
                        <td>{view.enabled_for_active ? 'Ativa' : 'Inativa'}</td>
                        <td>
                          <div className="inline-actions">
                            <Button onClick={() => void toggleExtension(view)}>
                              {view.enabled_for_active ? 'Desativar' : 'Ativar'}
                            </Button>
                            {view.extension.manifest.mcp_servers
                              .filter(server => server.auth?.method === 'oauth')
                              .map(server => {
                                const st = (oauthStatuses[view.extension.name] ?? []).find(
                                  item => item.server === server.name
                                );
                                const busyKey = `${view.extension.name}:${server.name}`;
                                if (st?.status === 'connected') {
                                  return (
                                    <Button
                                      key={server.name}
                                      icon={Unlink}
                                      onClick={() =>
                                        void disconnectOAuth(view.extension.name, server.name)
                                      }
                                      disabled={oauthBusy === busyKey}
                                    >
                                      Desconectar
                                    </Button>
                                  );
                                }
                                return (
                                  <Button
                                    key={server.name}
                                    icon={ExternalLink}
                                    onClick={() =>
                                      void connectOAuth(view.extension.name, server.name)
                                    }
                                    disabled={oauthBusy === busyKey}
                                  >
                                    {oauthBusy === busyKey
                                      ? 'Conectando…'
                                      : st?.status === 'expired'
                                        ? 'Reconectar'
                                        : 'Conectar'}
                                  </Button>
                                );
                              })}
                            {view.extension.manifest.mcp_servers.length > 0 && (
                              <Button
                                icon={Plug}
                                onClick={() => {
                                  setSelectedEntry(null);
                                  setSelectedInstalled(view);
                                  void testExtension(view);
                                }}
                                disabled={testingName === view.extension.name}
                              >
                                {testingName === view.extension.name ? 'Testando…' : 'Testar'}
                              </Button>
                            )}
                            {view.extension.manifest.inputs.length > 0 && (
                              <Button icon={SlidersHorizontal} onClick={() => setConfiguring(view)}>
                                Inputs
                              </Button>
                            )}
                            <Button icon={Trash2} onClick={() => void removeExtension(view)}>
                              Remover
                            </Button>
                          </div>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
          )}
        </section>
      )}

      {tab === 'sources' && (
        <MarketplaceSources
          sources={data.marketplace_sources}
          onChanged={reloadCatalog}
          onError={setError}
        />
      )}

      {(selectedEntry || selectedInstalled) && (
        <ExtensionDetailDialog
          entry={activeDetailEntry}
          installed={activeDetailInstalled}
          activeProfile={data.active_profile}
          oauthStatuses={
            activeDetailInstalled ? (oauthStatuses[activeDetailInstalled.extension.name] ?? []) : []
          }
          oauthBusy={oauthBusy}
          testing={testingName === activeDetailInstalled?.extension.name}
          probeResult={
            probeResult && probeResult.extension === activeDetailInstalled?.extension.name
              ? probeResult
              : null
          }
          onClose={() => {
            setSelectedEntry(null);
            setSelectedInstalled(null);
            setProbeResult(null);
          }}
          onInstall={activeDetailEntry ? () => void inspectEntry(activeDetailEntry) : undefined}
          onToggle={
            activeDetailInstalled ? () => void toggleExtension(activeDetailInstalled) : undefined
          }
          onConnectOAuth={
            activeDetailInstalled
              ? server => void connectOAuth(activeDetailInstalled.extension.name, server)
              : undefined
          }
          onDisconnectOAuth={
            activeDetailInstalled
              ? server => void disconnectOAuth(activeDetailInstalled.extension.name, server)
              : undefined
          }
          onProbe={
            activeDetailInstalled ? () => void testExtension(activeDetailInstalled) : undefined
          }
          onConfigureInputs={
            activeDetailInstalled ? () => setConfiguring(activeDetailInstalled) : undefined
          }
          onRemove={
            activeDetailInstalled ? () => void removeExtension(activeDetailInstalled) : undefined
          }
        />
      )}

      {manualOpen && (
        <ManualInstallDialog
          onClose={() => setManualOpen(false)}
          onPreviewReady={next => {
            setManualOpen(false);
            setPending(next);
          }}
        />
      )}

      {pending && (
        <InstallDialog
          pending={pending}
          activeProfile={data.active_profile}
          onClose={() => setPending(null)}
          onInstalled={summary => {
            setPending(null);
            if (summary.oauthServers.length > 0) {
              setInstallSummary(summary);
            } else {
              setTab('installed');
            }
          }}
        />
      )}

      {installSummary && (
        <InstallSummaryDialog
          summary={installSummary}
          oauthBusy={oauthBusy}
          onConnectOAuth={(ext, server) => void connectOAuth(ext, server)}
          onClose={() => {
            setInstallSummary(null);
            setTab('installed');
          }}
        />
      )}

      {configuring && (
        <ConfigureInputsDialog
          extensionView={configuring}
          activeProfile={data.active_profile}
          onClose={() => setConfiguring(null)}
        />
      )}
    </div>
  );
}
