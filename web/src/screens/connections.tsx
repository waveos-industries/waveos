import { useState } from 'react';
import { Cable, Plus, Save } from 'lucide-react';
import { api, useResource } from '../api/api';
import {
  AsyncForm,
  Button,
  Dialog,
  Empty,
  ErrorBox,
  Field,
  Loading,
  PageHead,
} from '../components/components';
import { connectionState, references, idPattern } from '../utils/model';
import type { Connection, ConnectionStatus, Snapshot } from '../types';

export function Connections({ data }: { data: Snapshot }) {
  const { data: index, error } = useResource<{ connections: Connection[] }>('connections', 3000);
  const [creating, setCreating] = useState(false);
  const [checked, setChecked] = useState<ConnectionStatus | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const servers = data.extensions
    .filter(view => view.enabled_for_active)
    .flatMap(view =>
      view.extension.manifest.mcp_servers.map(server => ({
        extension: view.extension.name,
        server: server.name,
        oauth: Boolean(server.auth),
      }))
    );
  async function attempt(action: () => Promise<void>) {
    setFailure(null);
    try {
      await action();
    } catch (error) {
      setFailure(error instanceof Error ? error.message : String(error));
    }
  }
  const inspect = (id: string) =>
    attempt(async () => {
      setChecked(await api<ConnectionStatus>(`connections/${id}`));
    });
  const authorize = (connection: Connection) =>
    attempt(async () => {
      const response = await api<{ authorization_url: string }>(
        `extensions/${connection.extension}/oauth/${connection.server}/start?profile_id=${encodeURIComponent(data.active_profile)}`,
        'POST'
      );
      window.open(response.authorization_url, '_blank', 'noopener');
    });
  const disconnect = (id: string) =>
    attempt(async () => {
      if (window.confirm('Desconectar esta conta? Ações já realizadas no app não são desfeitas.')) {
        await api(`connections/${id}`, 'DELETE');
        setChecked(null);
      }
    });
  return (
    <div className="page-content">
      <PageHead title="Conexões" eyebrow="Contas que os agentes podem usar">
        <Button
          tone="primary"
          icon={Plus}
          disabled={!servers.length}
          onClick={() => setCreating(true)}
        >
          Nova conexão
        </Button>
      </PageHead>
      <p className="page-description">
        Um servidor com conexão só fica disponível para os agentes que a selecionarem.
      </p>
      <ErrorBox message={failure ?? error} />
      {!index ? (
        <Loading />
      ) : index.connections.length ? (
        <div className="automation-list">
          {index.connections.map(connection => (
            <section className="panel automation-card" key={connection.id}>
              <span className="automation-icon blue">
                <Cable size={23} />
              </span>
              <div className="grow">
                <strong>{connection.id}</strong>
                <p>
                  {connection.extension}/{connection.server} · {connectionState(connection.status)}
                </p>
                {checked?.connection.id === connection.id && (
                  <small>
                    {checked.guidance}
                    {checked.tools.length > 0 &&
                      ` · Ferramentas: ${checked.tools.map(tool => tool.name).join(', ')}`}
                  </small>
                )}
              </div>
              <Button onClick={() => void inspect(connection.id)}>Verificar</Button>
              {connection.auth_mode === 'oauth' && !connection.disabled && (
                <Button onClick={() => void authorize(connection)}>Autorizar</Button>
              )}
              {!connection.disabled && (
                <Button tone="danger quiet" onClick={() => void disconnect(connection.id)}>
                  Desconectar
                </Button>
              )}
            </section>
          ))}
        </div>
      ) : (
        <Empty icon={Cable} title="Nenhuma conexão">
          Instale uma extensão com servidor MCP e crie uma conexão para ela.
        </Empty>
      )}
      {creating && (
        <Dialog title="Nova conexão" onClose={() => setCreating(false)}>
          <AsyncForm
            label="Salvar conexão"
            icon={Save}
            submit={async form => {
              const [extension, server] = String(form.get('server')).split('/');
              await api('connections', 'POST', {
                id: String(form.get('id')),
                extension,
                server,
                required_scopes: references(String(form.get('scopes') ?? '')) ?? [],
              });
              setCreating(false);
            }}
          >
            <Field label="Identificador">
              <input
                name="id"
                required
                autoFocus
                pattern={idPattern}
                placeholder="github-trabalho"
              />
            </Field>
            <Field label="Servidor MCP">
              <select name="server" required>
                {servers.map(item => (
                  <option
                    key={`${item.extension}/${item.server}`}
                    value={`${item.extension}/${item.server}`}
                  >
                    {item.extension}/{item.server}
                    {item.oauth ? ' (OAuth)' : ''}
                  </option>
                ))}
              </select>
            </Field>
            <Field label="Escopos exigidos" hint="Somente OAuth, separados por vírgula.">
              <input className="mono" name="scopes" />
            </Field>
          </AsyncForm>
        </Dialog>
      )}
    </div>
  );
}
