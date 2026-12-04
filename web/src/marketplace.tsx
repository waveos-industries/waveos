import { useEffect, useState } from "react";
import {
  Check,
  Download,
  Package,
  Plus,
  RefreshCw,
  Search,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Store,
  Trash2,
} from "lucide-react";
import { api } from "./api";
import { AsyncForm, Button, Dialog, Empty, ErrorBox, Field, PageHead } from "./components";
import type {
  BrowsePage,
  CatalogEntry,
  ExtensionPreview,
  ExtensionView,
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
                      </td>
                      <td>{view.enabled_for_active ? "Ativa" : "Inativa"}</td>
                      <td>
                        <div className="inline-actions">
                          <Button onClick={() => toggleExtension(view)}>
                            {view.enabled_for_active ? "Desativar" : "Ativar"}
                          </Button>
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
            <dt>Review digest</dt>
            <dd className="mono">{pending.preview.review_digest}</dd>
          </dl>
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
              for (const spec of pending.preview.manifest.inputs) {
                const raw = String(form.get(`input:${spec.id}`) || "").trim();
                if (raw) inputs[spec.id] = raw;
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
              });
              setPending(null);
              setTab("installed");
            }}
          >
            {pending.preview.manifest.inputs.map((spec) => (
              <Field
                key={spec.id}
                label={`${spec.label}${spec.required ? " *" : ""}`}
                hint={
                  spec.kind === "secret"
                    ? "Informe apenas o NOME da variável de ambiente (nunca o valor do segredo)."
                    : undefined
                }
              >
                <input
                  name={`input:${spec.id}`}
                  defaultValue={spec.default_env ?? ""}
                  required={spec.required && !spec.default_env}
                  className={spec.kind === "secret" ? "mono" : undefined}
                  placeholder={spec.kind === "secret" ? "EXEMPLO_API_KEY" : ""}
                />
              </Field>
            ))}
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
                if (raw) {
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
              const current = configuring.inputs.find((i) => i.input_id === spec.id)?.value ?? spec.default_env ?? "";
              return (
                <Field
                  key={spec.id}
                  label={`${spec.label}${spec.required ? " *" : ""}`}
                  hint={spec.kind === "secret" ? "Somente o nome da variável de ambiente." : undefined}
                >
                  <input
                    name={`cfg:${spec.id}`}
                    defaultValue={current}
                    className={spec.kind === "secret" ? "mono" : undefined}
                  />
                </Field>
              );
            })}
          </AsyncForm>
        </Dialog>
      )}
    </div>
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
