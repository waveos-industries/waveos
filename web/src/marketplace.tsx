import { useEffect, useState } from "react";
import {
  Check,
  Download,
  ExternalLink,
  Package,
  Plug,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Store,
  Trash2,
  Unlink,
} from "lucide-react";
import { api } from "./api";
import { AsyncForm, Button, Dialog, Empty, ErrorBox, Field, PageHead } from "./components";
import { resourceIds } from "./model";
import type {
  BrowsePage,
  CatalogEntry,
  ExtensionInputSpec,
  ExtensionPreview,
  ExtensionProbeResult,
  ExtensionView,
  OAuthStatus,
  SectionsResponse,
  Snapshot,
  TrustTier,
} from "./types";

interface PendingInstall {
  source: string;
  tier: TrustTier;
  origin_source: string;
  origin_entry: string;
  expected_digest?: string;
  preview: ExtensionPreview;
}

export function Marketplace({ data }: { data: Snapshot }) {
  const [tab, setTab] = useState<"browse" | "installed">("browse");
  const [query, setQuery] = useState("");
  const [sections, setSections] = useState<SectionsResponse | null>(null);
  const [page, setPage] = useState<BrowsePage | null>(null);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<PendingInstall | null>(null);
  const [manualOpen, setManualOpen] = useState(false);
  const [configuring, setConfiguring] = useState<ExtensionView | null>(null);
  const [testingName, setTestingName] = useState<string | null>(null);
  const [probeResult, setProbeResult] = useState<ExtensionProbeResult | null>(null);
  const [oauthStatuses, setOAuthStatuses] = useState<Record<string, OAuthStatus[]>>({});
  const [oauthBusy, setOAuthBusy] = useState<string | null>(null);

  const oauthExtNames = data.extensions
    .filter((view) => view.extension.manifest.mcp_servers.some((s) => s.auth?.method === "oauth"))
    .map((view) => view.extension.name)
    .join(",");

  async function loadOAuthStatuses() {
    const oauthViews = data.extensions.filter((view) =>
      view.extension.manifest.mcp_servers.some((s) => s.auth?.method === "oauth"),
    );
    if (oauthViews.length === 0) {
      setOAuthStatuses({});
      return;
    }
    const entries = await Promise.all(
      oauthViews.map(async (view) => {
        try {
          const list = await api<OAuthStatus[]>(
            `extensions/${encodeURIComponent(view.extension.name)}/oauth/status?profile_id=${encodeURIComponent(data.active_profile)}`,
          );
          return [view.extension.name, list] as const;
        } catch {
          return [view.extension.name, [] as OAuthStatus[]] as const;
        }
      }),
    );
    setOAuthStatuses(Object.fromEntries(entries));
  }

  useEffect(() => {
    if (tab !== "installed") return;
    void loadOAuthStatuses();
    const onFocus = () => {
      void loadOAuthStatuses();
    };
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [tab, data.active_profile, oauthExtNames]);

  async function loadCatalog(term: string) {
    try {
      if (term.trim()) {
        const res = await api<BrowsePage>(`marketplace?q=${encodeURIComponent(term.trim())}&limit=100`);
        setPage(res);
        setSections(null);
      } else {
        const res = await api<SectionsResponse>("marketplace/sections?per_section=6");
        setSections(res);
        setPage(null);
      }
      setError(null);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao carregar catálogo");
    }
  }

  useEffect(() => {
    void loadCatalog(query);
  }, [query, data.marketplace_sources.length]);

  async function refreshAll() {
    setBusy(true);
    setError(null);
    try {
      await api("marketplace/refresh", "POST");
      await loadCatalog(query);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao atualizar catálogo");
    } finally {
      setBusy(false);
    }
  }

  async function inspectEntry(entry: CatalogEntry) {
    setError(null);
    const artifact = typeof entry.payload.artifact_url === "string" ? entry.payload.artifact_url : "";
    if (!artifact) {
      setError(`Entrada ${entry.entry_id} não possui artifact_url instalável`);
      return;
    }
    try {
      const preview = await api<ExtensionPreview>("extensions/preview-install", "POST", {
        source: artifact,
        tier: entry.tier,
        expected_digest: entry.digest_sha256 || null,
      });
      setPending({
        source: artifact,
        tier: entry.tier,
        origin_source: entry.source,
        origin_entry: entry.entry_id,
        expected_digest: entry.digest_sha256 || undefined,
        preview,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao inspecionar extensão");
    }
  }

  async function toggleExtension(view: ExtensionView) {
    setError(null);
    try {
      await api(`extensions/${encodeURIComponent(view.extension.name)}/enablement`, "PUT", {
        profile_id: data.active_profile,
        enabled: !view.enabled_for_active,
      });
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao alterar estado da extensão");
    }
  }

  async function removeExtension(view: ExtensionView) {
    setError(null);
    try {
      await api(
        `extensions/${encodeURIComponent(view.extension.name)}?profile_id=${encodeURIComponent(data.active_profile)}`,
        "DELETE",
      );
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao remover extensão");
    }
  }

  async function testExtension(view: ExtensionView) {
    setError(null);
    setTestingName(view.extension.name);
    try {
      const result = await api<ExtensionProbeResult>(
        `extensions/${encodeURIComponent(view.extension.name)}/test?profile_id=${encodeURIComponent(data.active_profile)}`,
        "POST",
      );
      setProbeResult(result);
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao testar conexão MCP");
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
        "POST",
      );
      window.open(res.authorization_url, "_blank", "noopener,noreferrer");
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao iniciar conexão OAuth");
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
        "DELETE",
      );
      await loadOAuthStatuses();
    } catch (err) {
      setError(err instanceof Error ? err.message : "Falha ao desconectar OAuth");
    } finally {
      setOAuthBusy(null);
    }
  }

  const stale = Boolean(sections?.stale || page?.stale);

  return (
    <div className="page-content">
      <PageHead title="Marketplace" eyebrow={`Perfil ativo · ${data.active_profile}`}>
        <div className="view-toggle">
          <button className={tab === "browse" ? "selected" : ""} onClick={() => setTab("browse")}>
            <Store size={14} />
            Catálogo
          </button>
          <button className={tab === "installed" ? "selected" : ""} onClick={() => setTab("installed")}>
            <Package size={14} />
            Instaladas ({data.extensions.length})
          </button>
        </div>
        <Button icon={Plus} onClick={() => setManualOpen(true)}>
          Instalar pacote
        </Button>
        <Button icon={RefreshCw} onClick={refreshAll} disabled={busy}>
          {busy ? "Atualizando…" : "Atualizar"}
        </Button>
      </PageHead>
      <ErrorBox message={error} />
      {stale && tab === "browse" && (
        <section className="info-panel">
          <ShieldAlert size={18} />
          <div>
            <h3>Catálogo em cache (desatualizado)</h3>
            <p>
              Uma ou mais fontes estão desatualizadas ou indisponíveis. Clique em Atualizar ou verifique as fontes em
              Configurações.
            </p>
          </div>
        </section>
      )}
      {tab === "browse" ? (
        <>
          <div className="palette-search">
            <Search size={16} />
            <input
              aria-label="Buscar extensões no marketplace"
              placeholder="Buscar extensões, skills ou servidores MCP…"
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>
          {page ? (
            <section className="panel">
              <div className="section-title">
                <h2>Resultados</h2>
                <span>{page.total}</span>
              </div>
              {page.items.length === 0 ? (
                <Empty icon={Search} title="Nenhum item encontrado">
                  Tente outro termo ou atualize as fontes configuradas.
                </Empty>
              ) : (
                <div className="card-grid">
                  {page.items.map((entry) => (
                    <EntryCard
                      key={`${entry.source}:${entry.entry_id}`}
                      entry={entry}
                      onInspect={() => inspectEntry(entry)}
                    />
                  ))}
                </div>
              )}
            </section>
          ) : sections && sections.sections.length > 0 ? (
            sections.sections.map((section) => (
              <section className="panel" key={section.id}>
                <div className="section-title">
                  <h2>{section.label}</h2>
                  <span>{section.total}</span>
                </div>
                <div className="card-grid">
                  {section.items.map((entry) => (
                    <EntryCard
                      key={`${entry.source}:${entry.entry_id}`}
                      entry={entry}
                      onInspect={() => inspectEntry(entry)}
                    />
                  ))}
                </div>
              </section>
            ))
          ) : (
            <Empty icon={Store} title="Nenhuma fonte de catálogo carregada">
              Adicione uma fonte v3 ou marketplace.json em Configurações ou instale um pacote local diretamente.
            </Empty>
          )}
        </>
      ) : (
        <section className="panel">
          <div className="section-title">
            <h2>Extensões instaladas</h2>
            <span>{data.extensions.length}</span>
          </div>
          {data.extensions.length === 0 ? (
            <Empty icon={Package} title="Nenhuma extensão instalada">
              Instale extensões pelo catálogo ou a partir de um diretório local com extension.toml ou plugin.json.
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
                  {data.extensions.map((view) => (
                    <tr key={view.extension.name}>
                      <td>
                        <strong>{view.extension.name}</strong>
                        <small className="mono">
                          {" "}
                          v{view.extension.version} · {view.extension.tier}
                        </small>
                      </td>
                      <td className="mono">{view.extension.format}</td>
                      <td>
                        {view.extension.manifest.skills.length} skills · {view.extension.manifest.mcp_servers.length}{" "}
                        MCPs
                        {view.missing_required_inputs.length > 0 && (
                          <small> · faltam inputs: {view.missing_required_inputs.join(", ")}</small>
                        )}
                        {(oauthStatuses[view.extension.name] ?? []).map((st) => (
                          <small key={st.server} className="mono">
                            {" "}
                            · OAuth {st.server}:{" "}
                            {st.status === "connected"
                              ? "conectado"
                              : st.status === "expired"
                                ? "expirado"
                                : "desconectado"}
                          </small>
                        ))}
                      </td>
                      <td>{view.enabled_for_active ? "Ativa" : "Inativa"}</td>
                      <td>
                        <div className="inline-actions">
                          <Button onClick={() => toggleExtension(view)}>
                            {view.enabled_for_active ? "Desativar" : "Ativar"}
                          </Button>
                          {view.extension.manifest.mcp_servers
                            .filter((server) => server.auth?.method === "oauth")
                            .map((server) => {
                              const st = (oauthStatuses[view.extension.name] ?? []).find(
                                (item) => item.server === server.name,
                              );
                              const busyKey = `${view.extension.name}:${server.name}`;
                              if (st?.status === "connected") {
                                return (
                                  <Button
                                    key={server.name}
                                    icon={Unlink}
                                    onClick={() => disconnectOAuth(view.extension.name, server.name)}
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
                                  onClick={() => connectOAuth(view.extension.name, server.name)}
                                  disabled={oauthBusy === busyKey}
                                >
                                  {oauthBusy === busyKey
                                    ? "Conectando…"
                                    : st?.status === "expired"
                                      ? "Reconectar"
                                      : "Conectar"}
                                </Button>
                              );
                            })}
                          {view.extension.manifest.mcp_servers.length > 0 && (
                            <Button
                              icon={Plug}
                              onClick={() => testExtension(view)}
                              disabled={testingName === view.extension.name}
                            >
                              {testingName === view.extension.name ? "Testando…" : "Testar"}
                            </Button>
                          )}
                          {view.extension.manifest.inputs.length > 0 && (
                            <Button icon={SlidersHorizontal} onClick={() => setConfiguring(view)}>
                              Inputs
                            </Button>
                          )}
                          <Button icon={Trash2} onClick={() => removeExtension(view)}>
                            Remover
                          </Button>
                        </div>
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </section>
      )}
      {manualOpen && (
        <Dialog title="Inspecionar pacote local ou URL" onClose={() => setManualOpen(false)}>
          <AsyncForm
            label="Inspecionar"
            icon={Search}
            submit={async (form) => {
              const source = String(form.get("source")).trim();
              const tier = String(form.get("tier")) as TrustTier;
              const digest = String(form.get("digest") || "").trim() || undefined;
              const preview = await api<ExtensionPreview>("extensions/preview-install", "POST", {
                source,
                tier,
                expected_digest: digest ?? null,
              });
              setManualOpen(false);
              setPending({
                source,
                tier,
                origin_source: "manual",
                origin_entry: preview.manifest.name,
                expected_digest: digest,
                preview,
              });
            }}
          >
            <Field label="Caminho local, file:// ou URL HTTPS (.tar.gz)">
              <input name="source" required placeholder="/caminho/para/extensao" autoFocus />
            </Field>
            <Field label="Nível de confiança">
              <select name="tier" defaultValue="unverified">
                <option value="unverified">unverified (requer opt-in)</option>
                <option value="community">community</option>
                <option value="official">official</option>
              </select>
            </Field>
            <Field label="SHA-256 esperado (opcional)">
              <input name="digest" className="mono" placeholder="64 caracteres hex" />
            </Field>
          </AsyncForm>
        </Dialog>
      )}
      {pending && (
        <Dialog title={`Instalar ${pending.preview.manifest.name}`} onClose={() => setPending(null)} wide>
          <div className="dialog-body">
            <p>{pending.preview.manifest.description || "Sem descrição."}</p>
            <dl className="about-list">
              <dt>Versão / Formato</dt>
              <dd className="mono">
                {pending.preview.manifest.version} · {pending.preview.manifest.format}
              </dd>
              <dt>Skills</dt>
              <dd>{pending.preview.manifest.skills.map((s) => s.name).join(", ") || "Nenhuma"}</dd>
              <dt>Servidores MCP</dt>
              <dd>{pending.preview.manifest.mcp_servers.map((s) => s.name).join(", ") || "Nenhum"}</dd>
              <dt>Agentes</dt>
              <dd>{resourceIds(pending.preview.manifest.resources, "agent")}</dd>
              <dt>Loops</dt>
              <dd>{resourceIds(pending.preview.manifest.resources, "loop")}</dd>
              <dt>Conexões exigidas</dt>
              <dd>{pending.preview.required_connections?.join(", ") || "Nenhuma"}</dd>
              {pending.preview.manifest.requires_waveos && (
                <>
                  <dt>Requer WaveOS</dt>
                  <dd className="mono">{pending.preview.manifest.requires_waveos}</dd>
                </>
              )}
              <dt>Review digest</dt>
              <dd className="mono">{pending.preview.review_digest}</dd>
            </dl>
          </div>
          {pending.preview.manifest.diagnostics.length > 0 && (
            <section className="info-panel">
              <ShieldAlert size={16} />
              <div>
                <h3>Diagnósticos de ingestão</h3>
                {pending.preview.manifest.diagnostics.map((d, i) => (
                  <p key={i}>
                    <strong>{d.component}:</strong> {d.message}
                  </p>
                ))}
              </div>
            </section>
          )}
          <AsyncForm
            label="Confirmar instalação"
            icon={Download}
            submit={async (form) => {
              const inputs: Record<string, string> = {};
              const secrets: Record<string, string> = {};
              for (const spec of pending.preview.manifest.inputs) {
                const raw = String(form.get(`input:${spec.id}`) || "").trim();
                if (!raw) continue;
                if (spec.kind === "secret") {
                  const mode = String(form.get(`mode:${spec.id}`) || "secret");
                  if (mode === "secret") {
                    secrets[spec.id] = raw;
                  } else {
                    inputs[spec.id] = raw;
                  }
                } else {
                  inputs[spec.id] = raw;
                }
              }
              await api("extensions", "POST", {
                source: pending.source,
                tier: pending.tier,
                origin_source: pending.origin_source,
                origin_entry: pending.origin_entry,
                expected_digest: pending.expected_digest ?? null,
                confirm_review_digest: pending.preview.review_digest,
                allow_unverified: form.get("allow_unverified") === "on",
                profile_id: data.active_profile,
                enabled: true,
                inputs,
                secrets,
              });
              setPending(null);
              setTab("installed");
            }}
          >
            {pending.preview.manifest.inputs.map((spec) =>
              spec.kind === "secret" ? (
                <SecretInputField
                  key={spec.id}
                  spec={spec}
                  inputName={`input:${spec.id}`}
                  modeName={`mode:${spec.id}`}
                  currentValue={null}
                />
              ) : (
                <Field key={spec.id} label={`${spec.label}${spec.required ? " *" : ""}`}>
                  <input name={`input:${spec.id}`} required={spec.required} />
                </Field>
              ),
            )}
            {pending.preview.requires_unverified_opt_in && (
              <label className="setting-switch">
                <span>
                  <strong>Autorizar pacote não verificado</strong>
                  <small>Exige também trust.allow_unverified habilitado em Configurações.</small>
                </span>
                <input type="checkbox" name="allow_unverified" role="switch" />
              </label>
            )}
          </AsyncForm>
        </Dialog>
      )}
      {configuring && (
        <Dialog title={`Inputs · ${configuring.extension.name}`} onClose={() => setConfiguring(null)}>
          <AsyncForm
            label="Salvar inputs"
            icon={Check}
            submit={async (form) => {
              for (const spec of configuring.extension.manifest.inputs) {
                const raw = String(form.get(`cfg:${spec.id}`) || "").trim();
                if (!raw) continue;
                if (spec.kind === "secret") {
                  const mode = String(form.get(`cfg-mode:${spec.id}`) || "secret");
                  if (mode === "secret") {
                    await api(
                      `extensions/${encodeURIComponent(configuring.extension.name)}/secrets/${encodeURIComponent(spec.id)}`,
                      "PUT",
                      { profile_id: data.active_profile, value: raw },
                    );
                  } else {
                    await api(
                      `extensions/${encodeURIComponent(configuring.extension.name)}/inputs/${encodeURIComponent(spec.id)}`,
                      "PUT",
                      { profile_id: data.active_profile, value: raw },
                    );
                  }
                } else {
                  await api(
                    `extensions/${encodeURIComponent(configuring.extension.name)}/inputs/${encodeURIComponent(spec.id)}`,
                    "PUT",
                    { profile_id: data.active_profile, value: raw },
                  );
                }
              }
              setConfiguring(null);
            }}
          >
            {configuring.extension.manifest.inputs.map((spec) => {
              const current = configuring.inputs.find((i) => i.input_id === spec.id)?.value ?? null;
              if (spec.kind === "secret") {
                return (
                  <SecretInputField
                    key={spec.id}
                    spec={spec}
                    inputName={`cfg:${spec.id}`}
                    modeName={`cfg-mode:${spec.id}`}
                    currentValue={current}
                  />
                );
              }
              return (
                <Field key={spec.id} label={`${spec.label}${spec.required ? " *" : ""}`}>
                  <input name={`cfg:${spec.id}`} defaultValue={current ?? ""} />
                </Field>
              );
            })}
          </AsyncForm>
        </Dialog>
      )}
      {probeResult && (
        <Dialog title={`Conexão MCP · ${probeResult.extension}`} onClose={() => setProbeResult(null)} wide>
          {probeResult.servers.map((server) => (
            <section className="panel" key={server.name}>
              <div className="section-title">
                <strong>{server.name}</strong>
                <span className="mono">{server.ok ? "Conectado" : "Falha"}</span>
              </div>
              {server.ok ? (
                <>
                  <p className="mono">
                    {server.server_name || "MCP"} · protocolo {server.protocol_version || "desconhecido"} ·{" "}
                    {server.tools.length} ferramentas
                  </p>
                  {server.tools.length > 0 && (
                    <div className="table-scroll">
                      <table>
                        <thead>
                          <tr>
                            <th>Ferramenta</th>
                            <th>Descrição</th>
                          </tr>
                        </thead>
                        <tbody>
                          {server.tools.map((tool) => (
                            <tr key={tool.name}>
                              <td className="mono">{tool.name}</td>
                              <td>{tool.description || "—"}</td>
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  )}
                </>
              ) : (
                <ErrorBox message={server.error || "Não foi possível conectar ao servidor MCP."} />
              )}
            </section>
          ))}
        </Dialog>
      )}
    </div>
  );
}

function SecretInputField({
  spec,
  inputName,
  modeName,
  currentValue,
}: {
  spec: ExtensionInputSpec;
  inputName: string;
  modeName: string;
  currentValue: string | null;
}) {
  const isStoredSecret = Boolean(currentValue?.startsWith("secret:"));
  const [mode, setMode] = useState<"secret" | "env">(currentValue && !isStoredSecret ? "env" : "secret");
  return (
    <Field
      label={`${spec.label}${spec.required ? " *" : ""}`}
      hint={
        mode === "secret"
          ? isStoredSecret
            ? "Token salvo no Keychain. Preencha apenas para substituir."
            : "O valor será armazenado no Keychain do sistema (nunca salvo em texto puro no SQLite)."
          : "Informe apenas o NOME da variável de ambiente já exportada para o daemon."
      }
    >
      <div className="inline-actions">
        <select name={modeName} value={mode} onChange={(event) => setMode(event.target.value as "secret" | "env")}>
          <option value="secret">Keychain (token)</option>
          <option value="env">Variável de ambiente</option>
        </select>
        {mode === "secret" ? (
          <input
            name={inputName}
            type="password"
            autoComplete="off"
            placeholder={isStoredSecret ? "•••••••• (mantém atual se vazio)" : "Cole o token aqui"}
          />
        ) : (
          <input
            name={inputName}
            className="mono"
            defaultValue={(!isStoredSecret && currentValue) || spec.default_env || ""}
            placeholder={spec.default_env || "EXEMPLO_API_KEY"}
          />
        )}
      </div>
    </Field>
  );
}

function EntryCard({ entry, onInspect }: { entry: CatalogEntry; onInspect: () => void }) {
  return (
    <article className="panel">
      <div className="section-title">
        <strong>{entry.name}</strong>
        <span className="mono">{entry.version || "latest"}</span>
      </div>
      <p>{entry.description || "Sem descrição."}</p>
      <div className="inline-actions">
        <span className="mono">
          {entry.tier === "unverified" ? <ShieldAlert size={13} /> : <ShieldCheck size={13} />} {entry.tier}
        </span>
        <span className="mono">{entry.category}</span>
        <Button icon={Download} onClick={onInspect}>
          Instalar
        </Button>
      </div>
    </article>
  );
}
