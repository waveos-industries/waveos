import { useState } from 'react';
import { Check, Download, ExternalLink, Search, ShieldAlert } from 'lucide-react';
import { api } from '../../api/api';
import { AsyncForm, Button, Dialog, Field } from '../../components/components';
import { resourceIds } from '../../utils/model';
import type { ExtensionInputSpec, ExtensionPreview, ExtensionView, TrustTier } from '../../types';
import { tierLabel } from './card';

export interface PendingInstall {
  source: string;
  tier: TrustTier;
  origin_source: string;
  origin_entry: string;
  expected_digest?: string;
  preview: ExtensionPreview;
}

export interface InstallSummary {
  name: string;
  oauthServers: string[];
}

export function ManualInstallDialog({
  onClose,
  onPreviewReady,
}: {
  onClose: () => void;
  onPreviewReady: (pending: PendingInstall) => void;
}) {
  return (
    <Dialog title="Inspecionar pacote local ou URL" onClose={onClose}>
      <AsyncForm
        label="Inspecionar"
        icon={Search}
        submit={async form => {
          const source = String(form.get('source')).trim();
          const tier = String(form.get('tier')) as TrustTier;
          const digest = String(form.get('digest') || '').trim() || undefined;
          const preview = await api<ExtensionPreview>('extensions/preview-install', 'POST', {
            source,
            tier,
            expected_digest: digest ?? null,
          });
          onPreviewReady({
            source,
            tier,
            origin_source: 'manual',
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
            <option value="unverified">{tierLabel('unverified')} (requer opt-in)</option>
            <option value="community">{tierLabel('community')}</option>
            <option value="official">{tierLabel('official')}</option>
          </select>
        </Field>
        <Field label="SHA-256 esperado (opcional)">
          <input name="digest" className="mono" placeholder="64 caracteres hex" />
        </Field>
      </AsyncForm>
    </Dialog>
  );
}

export function InstallDialog({
  pending,
  activeProfile,
  onClose,
  onInstalled,
}: {
  pending: PendingInstall;
  activeProfile: string;
  onClose: () => void;
  onInstalled: (summary: InstallSummary) => void;
}) {
  const needsTrustAck = pending.tier !== 'official';
  const [trustAck, setTrustAck] = useState(!needsTrustAck);

  return (
    <Dialog title={`Instalar ${pending.preview.manifest.name}`} onClose={onClose} wide>
      <div className="dialog-body">
        <p className="muted">{pending.preview.manifest.description || 'Sem descrição.'}</p>
        <dl className="about-list">
          <dt>Versão / Formato</dt>
          <dd className="mono">
            {pending.preview.manifest.version} · {pending.preview.manifest.format} ·{' '}
            {tierLabel(pending.tier)}
          </dd>
          <dt>Skills</dt>
          <dd>{pending.preview.manifest.skills.map(s => s.name).join(', ') || 'Nenhuma'}</dd>
          <dt>Servidores MCP</dt>
          <dd>{pending.preview.manifest.mcp_servers.map(s => s.name).join(', ') || 'Nenhum'}</dd>
          <dt>Agentes</dt>
          <dd>{resourceIds(pending.preview.manifest.resources, 'agent')}</dd>
          <dt>Loops</dt>
          <dd>{resourceIds(pending.preview.manifest.resources, 'loop')}</dd>
          <dt>Conexões exigidas</dt>
          <dd>{pending.preview.required_connections?.join(', ') || 'Nenhuma'}</dd>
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

      {needsTrustAck && (
        <section className="info-panel">
          <ShieldAlert size={16} />
          <div>
            <h3>Extensão de terceiros ({tierLabel(pending.tier)})</h3>
            <p>
              Revise o review digest, os servidores MCP e os recursos declarados acima antes de
              confirmar a instalação.
            </p>
          </div>
        </section>
      )}

      {pending.preview.manifest.diagnostics.length > 0 && (
        <section className="info-panel">
          <ShieldAlert size={16} />
          <div>
            <h3>Diagnósticos de ingestão</h3>
            {pending.preview.manifest.diagnostics.map((d, index) => (
              <p key={`${d.component}-${index}`}>
                <strong>{d.component}:</strong> {d.message}
              </p>
            ))}
          </div>
        </section>
      )}

      <AsyncForm
        label="Confirmar instalação"
        icon={Download}
        tone="accent"
        cancel={onClose}
        submit={async form => {
          if (needsTrustAck && !trustAck) {
            throw new Error('Confirme que revisou a origem desta extensão antes de instalar.');
          }
          const inputs: Record<string, string> = {};
          const secrets: Record<string, string> = {};
          for (const spec of pending.preview.manifest.inputs) {
            const raw = String(form.get(`input:${spec.id}`) || '').trim();
            if (!raw) continue;
            if (spec.kind === 'secret') {
              const mode = String(form.get(`mode:${spec.id}`) || 'secret');
              if (mode === 'secret') {
                secrets[spec.id] = raw;
              } else {
                inputs[spec.id] = raw;
              }
            } else {
              inputs[spec.id] = raw;
            }
          }
          await api('extensions', 'POST', {
            source: pending.source,
            tier: pending.tier,
            origin_source: pending.origin_source,
            origin_entry: pending.origin_entry,
            expected_digest: pending.expected_digest ?? null,
            confirm_review_digest: pending.preview.review_digest,
            allow_unverified: form.get('allow_unverified') === 'on',
            profile_id: activeProfile,
            enabled: true,
            inputs,
            secrets,
          });
          const oauthServers = pending.preview.manifest.mcp_servers
            .filter(server => server.auth?.method === 'oauth')
            .map(server => server.name);
          onInstalled({ name: pending.preview.manifest.name, oauthServers });
        }}
      >
        {pending.preview.manifest.inputs.map(spec =>
          spec.kind === 'secret' ? (
            <SecretInputField
              key={spec.id}
              spec={spec}
              inputName={`input:${spec.id}`}
              modeName={`mode:${spec.id}`}
              currentValue={null}
            />
          ) : (
            <Field key={spec.id} label={`${spec.label}${spec.required ? ' *' : ''}`}>
              <input name={`input:${spec.id}`} required={spec.required} />
            </Field>
          )
        )}
        {needsTrustAck && (
          <label className="setting-switch">
            <span>
              <strong>Confirmo que revisei esta extensão de terceiros</strong>
              <small>Extensões da comunidade e não verificadas executam sob o perfil local.</small>
            </span>
            <input
              type="checkbox"
              checked={trustAck}
              onChange={event => setTrustAck(event.target.checked)}
              role="switch"
            />
          </label>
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
  );
}

export function InstallSummaryDialog({
  summary,
  oauthBusy,
  onConnectOAuth,
  onClose,
}: {
  summary: InstallSummary;
  oauthBusy: string | null;
  onConnectOAuth: (extName: string, serverName: string) => void;
  onClose: () => void;
}) {
  return (
    <Dialog title={`${summary.name} instalada`} onClose={onClose}>
      <div className="dialog-body">
        <p>
          A extensão <strong>{summary.name}</strong> foi instalada e ativada no perfil atual.
        </p>
        {summary.oauthServers.length > 0 && (
          <section className="info-panel">
            <ExternalLink size={16} />
            <div>
              <h3>Conecte sua conta via OAuth</h3>
              <p>
                Esta extensão usa servidor MCP hospedado. Autorize o acesso abaixo para liberar as
                ferramentas aos seus agentes.
              </p>
              <div className="inline-actions" style={{ marginTop: 10 }}>
                {summary.oauthServers.map(server => {
                  const busyKey = `${summary.name}:${server}`;
                  return (
                    <Button
                      key={server}
                      icon={ExternalLink}
                      disabled={oauthBusy === busyKey}
                      onClick={() => onConnectOAuth(summary.name, server)}
                    >
                      {oauthBusy === busyKey ? 'Conectando…' : `Conectar ${server}`}
                    </Button>
                  );
                })}
              </div>
            </div>
          </section>
        )}
        <div className="inline-actions" style={{ marginTop: 14 }}>
          <Button icon={Check} onClick={onClose}>
            Concluir
          </Button>
        </div>
      </div>
    </Dialog>
  );
}

export function ConfigureInputsDialog({
  extensionView,
  activeProfile,
  onClose,
}: {
  extensionView: ExtensionView;
  activeProfile: string;
  onClose: () => void;
}) {
  return (
    <Dialog title={`Inputs · ${extensionView.extension.name}`} onClose={onClose}>
      <AsyncForm
        label="Salvar inputs"
        icon={Check}
        submit={async form => {
          for (const spec of extensionView.extension.manifest.inputs) {
            const raw = String(form.get(`cfg:${spec.id}`) || '').trim();
            if (!raw) continue;
            if (spec.kind === 'secret') {
              const mode = String(form.get(`cfg-mode:${spec.id}`) || 'secret');
              if (mode === 'secret') {
                await api(
                  `extensions/${encodeURIComponent(extensionView.extension.name)}/secrets/${encodeURIComponent(spec.id)}`,
                  'PUT',
                  { profile_id: activeProfile, value: raw }
                );
              } else {
                await api(
                  `extensions/${encodeURIComponent(extensionView.extension.name)}/inputs/${encodeURIComponent(spec.id)}`,
                  'PUT',
                  { profile_id: activeProfile, value: raw }
                );
              }
            } else {
              await api(
                `extensions/${encodeURIComponent(extensionView.extension.name)}/inputs/${encodeURIComponent(spec.id)}`,
                'PUT',
                { profile_id: activeProfile, value: raw }
              );
            }
          }
          onClose();
        }}
      >
        {extensionView.extension.manifest.inputs.map(spec => {
          const current = extensionView.inputs.find(i => i.input_id === spec.id)?.value ?? null;
          if (spec.kind === 'secret') {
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
            <Field key={spec.id} label={`${spec.label}${spec.required ? ' *' : ''}`}>
              <input name={`cfg:${spec.id}`} defaultValue={current ?? ''} />
            </Field>
          );
        })}
      </AsyncForm>
    </Dialog>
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
  const isStoredSecret = Boolean(currentValue?.startsWith('secret:'));
  const [mode, setMode] = useState<'secret' | 'env'>(
    currentValue && !isStoredSecret ? 'env' : 'secret'
  );
  return (
    <Field
      label={`${spec.label}${spec.required ? ' *' : ''}`}
      hint={
        mode === 'secret'
          ? isStoredSecret
            ? 'Token salvo no Keychain. Preencha apenas para substituir.'
            : 'O valor será armazenado no Keychain do sistema (nunca salvo em texto puro no SQLite).'
          : 'Informe apenas o NOME da variável de ambiente já exportada para o daemon.'
      }
    >
      <div className="inline-actions">
        <select
          name={modeName}
          value={mode}
          onChange={event => setMode(event.target.value as 'secret' | 'env')}
        >
          <option value="secret">Keychain (token)</option>
          <option value="env">Variável de ambiente</option>
        </select>
        {mode === 'secret' ? (
          <input
            name={inputName}
            type="password"
            autoComplete="off"
            placeholder={isStoredSecret ? '•••••••• (mantém atual se vazio)' : 'Cole o token aqui'}
          />
        ) : (
          <input
            name={inputName}
            className="mono"
            defaultValue={(!isStoredSecret && currentValue) || spec.default_env || ''}
            placeholder={spec.default_env || 'EXEMPLO_API_KEY'}
          />
        )}
      </div>
    </Field>
  );
}
