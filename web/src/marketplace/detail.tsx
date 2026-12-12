import {
  Download,
  ExternalLink,
  Plug,
  ShieldAlert,
  ShieldCheck,
  SlidersHorizontal,
  Trash2,
  Unlink,
} from 'lucide-react';
import { Button, Dialog, ErrorBox } from '../components';
import { resourceIds } from '../model';
import type { CatalogEntry, ExtensionProbeResult, ExtensionView, OAuthStatus } from '../types';
import { categoryLabel, tierLabel } from './card';
import { MarketplaceLogo, resolveIconUrl } from './logo';

export function ExtensionDetailDialog({
  entry,
  installed,
  activeProfile,
  oauthStatuses,
  oauthBusy,
  testing,
  probeResult,
  onClose,
  onInstall,
  onToggle,
  onConnectOAuth,
  onDisconnectOAuth,
  onProbe,
  onConfigureInputs,
  onRemove,
}: {
  entry?: CatalogEntry;
  installed?: ExtensionView;
  activeProfile: string;
  oauthStatuses: OAuthStatus[];
  oauthBusy: string | null;
  testing: boolean;
  probeResult: ExtensionProbeResult | null;
  onClose: () => void;
  onInstall?: () => void;
  onToggle?: () => void;
  onConnectOAuth?: (serverName: string) => void;
  onDisconnectOAuth?: (serverName: string) => void;
  onProbe?: () => void;
  onConfigureInputs?: () => void;
  onRemove?: () => void;
}) {
  const title = entry?.name ?? installed?.extension.name ?? 'Extensão';
  const version = installed?.extension.version ?? entry?.version ?? '';
  const tier = installed?.extension.tier ?? entry?.tier ?? 'unverified';
  const description =
    installed?.extension.manifest.description || entry?.description || 'Sem descrição.';
  const iconUrl = resolveIconUrl(entry?.payload);
  const category = entry?.category;
  const source = entry?.source ?? installed?.extension.origin_source ?? 'manual';

  const manifest = installed?.extension.manifest;
  const rawInputs = Array.isArray(entry?.payload?.inputs)
    ? (entry.payload.inputs as { id: string; label?: string; type?: string; required?: boolean }[])
    : [];

  return (
    <Dialog title={title} onClose={onClose} wide>
      <div className="marketplace-detail-head">
        <MarketplaceLogo name={title} iconUrl={iconUrl} tier={tier} size="lg" />
        <div className="marketplace-detail-summary">
          <div className="catalog-title">
            <strong>{title}</strong>
            <span
              className={
                tier === 'official' ? 'catalog-badge catalog-badge-official' : 'catalog-badge'
              }
            >
              {tier === 'official' ? <ShieldCheck size={11} /> : <ShieldAlert size={11} />}
              {tierLabel(tier)}
            </span>
            {category && <span className="catalog-category">{categoryLabel(category)}</span>}
          </div>
          <p className="muted">{description}</p>
          <div className="catalog-meta">
            <span className="mono">fonte: {source}</span>
            {version && <span className="mono">v{version}</span>}
            {installed && (
              <span className="mono">
                perfil {activeProfile}: {installed.enabled_for_active ? 'ativa' : 'inativa'}
              </span>
            )}
          </div>
        </div>
      </div>

      <div className="inline-actions marketplace-detail-actions">
        {installed ? (
          <>
            {onToggle && (
              <Button onClick={onToggle}>
                {installed.enabled_for_active ? 'Desativar' : 'Ativar'}
              </Button>
            )}
            {manifest && manifest.mcp_servers.length > 0 && onProbe && (
              <Button icon={Plug} onClick={onProbe} disabled={testing}>
                {testing ? 'Testando…' : 'Testar MCP'}
              </Button>
            )}
            {manifest && manifest.inputs.length > 0 && onConfigureInputs && (
              <Button icon={SlidersHorizontal} onClick={onConfigureInputs}>
                Configurar inputs
              </Button>
            )}
            {onRemove && (
              <Button icon={Trash2} onClick={onRemove}>
                Remover
              </Button>
            )}
          </>
        ) : (
          onInstall && (
            <Button icon={Download} onClick={onInstall}>
              Instalar extensão
            </Button>
          )
        )}
      </div>

      {installed && installed.missing_required_inputs.length > 0 && (
        <section className="info-panel">
          <ShieldAlert size={16} />
          <div>
            <h3>Configuração pendente</h3>
            <p>
              Inputs obrigatórios ausentes:{' '}
              <code className="mono">{installed.missing_required_inputs.join(', ')}</code>.
            </p>
          </div>
        </section>
      )}

      {manifest && manifest.mcp_servers.length > 0 && (
        <section className="panel marketplace-detail-section">
          <div className="section-title">
            <h3>Servidores MCP</h3>
            <span>{manifest.mcp_servers.length}</span>
          </div>
          <div className="marketplace-server-list">
            {manifest.mcp_servers.map(server => {
              const st = oauthStatuses.find(item => item.server === server.name);
              const busyKey = `${installed.extension.name}:${server.name}`;
              const probed = probeResult?.servers.find(item => item.name === server.name);
              return (
                <div key={server.name} className="marketplace-server-row">
                  <div>
                    <strong>{server.name}</strong>
                    <div className="catalog-meta">
                      <span className="mono">
                        {server.auth?.method === 'oauth' ? 'HTTP · OAuth' : 'MCP'}
                      </span>
                      {st && (
                        <span className="mono">
                          status:{' '}
                          {st.status === 'connected'
                            ? 'conectado'
                            : st.status === 'expired'
                              ? 'expirado'
                              : 'desconectado'}
                        </span>
                      )}
                    </div>
                  </div>
                  <div className="inline-actions">
                    {server.auth?.method === 'oauth' &&
                      (st?.status === 'connected'
                        ? onDisconnectOAuth && (
                            <Button
                              icon={Unlink}
                              onClick={() => onDisconnectOAuth(server.name)}
                              disabled={oauthBusy === busyKey}
                            >
                              Desconectar
                            </Button>
                          )
                        : onConnectOAuth && (
                            <Button
                              icon={ExternalLink}
                              onClick={() => onConnectOAuth(server.name)}
                              disabled={oauthBusy === busyKey}
                            >
                              {oauthBusy === busyKey
                                ? 'Conectando…'
                                : st?.status === 'expired'
                                  ? 'Reconectar OAuth'
                                  : 'Conectar OAuth'}
                            </Button>
                          ))}
                  </div>
                  {probed && (
                    <div className="marketplace-probe-box">
                      {probed.ok ? (
                        <>
                          <p className="mono">
                            {probed.server_name || 'MCP'} · protocolo{' '}
                            {probed.protocol_version || 'desconhecido'} · {probed.tools.length}{' '}
                            ferramentas
                          </p>
                          {probed.tools.length > 0 && (
                            <div className="table-scroll">
                              <table>
                                <thead>
                                  <tr>
                                    <th>Ferramenta</th>
                                    <th>Descrição</th>
                                  </tr>
                                </thead>
                                <tbody>
                                  {probed.tools.map(tool => (
                                    <tr key={tool.name}>
                                      <td className="mono">{tool.name}</td>
                                      <td>{tool.description || '—'}</td>
                                    </tr>
                                  ))}
                                </tbody>
                              </table>
                            </div>
                          )}
                        </>
                      ) : (
                        <ErrorBox message={probed.error || 'Falha ao conectar ao servidor MCP.'} />
                      )}
                    </div>
                  )}
                </div>
              );
            })}
          </div>
        </section>
      )}

      {manifest ? (
        <section className="panel marketplace-detail-section">
          <div className="section-title">
            <h3>Recursos declarados</h3>
          </div>
          <dl className="about-list">
            <dt>Formato</dt>
            <dd className="mono">{installed.extension.format}</dd>
            <dt>Skills</dt>
            <dd>{manifest.skills.map(skill => skill.name).join(', ') || 'Nenhuma'}</dd>
            <dt>Agentes</dt>
            <dd>{resourceIds(manifest.resources, 'agent')}</dd>
            <dt>Loops</dt>
            <dd>{resourceIds(manifest.resources, 'loop')}</dd>
          </dl>
        </section>
      ) : (
        rawInputs.length > 0 && (
          <section className="panel marketplace-detail-section">
            <div className="section-title">
              <h3>Inputs necessários na instalação</h3>
              <span>{rawInputs.length}</span>
            </div>
            <ul className="marketplace-input-preview">
              {rawInputs.map(input => (
                <li key={input.id}>
                  <strong>{input.label || input.id}</strong>{' '}
                  <span className="mono">
                    ({input.type || 'string'}
                    {input.required ? ', obrigatório' : ', opcional'})
                  </span>
                </li>
              ))}
            </ul>
          </section>
        )
      )}
    </Dialog>
  );
}
