import { useState } from 'react';
import { Globe, Plus, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react';
import { api } from '../api';
import { AsyncForm, Button, Dialog, Empty, Field } from '../components';
import type { MarketplaceSource } from '../types';

export function MarketplaceSources({
  sources,
  onChanged,
  onError,
}: {
  sources: MarketplaceSource[];
  onChanged: () => Promise<void>;
  onError: (message: string) => void;
}) {
  const [adding, setAdding] = useState(false);
  const [busyName, setBusyName] = useState<string | null>(null);

  const builtIn = sources.filter(item => item.kind !== 'custom');
  const custom = sources.filter(item => item.kind === 'custom');

  async function toggleSource(source: MarketplaceSource) {
    setBusyName(source.name);
    try {
      await api(`marketplace/sources/${encodeURIComponent(source.name)}`, 'PATCH', {
        enabled: !source.enabled,
      });
      if (!source.enabled) {
        await api(`marketplace/sources/${encodeURIComponent(source.name)}/refresh`, 'POST');
      }
      await onChanged();
    } catch (err) {
      onError(err instanceof Error ? err.message : 'Falha ao atualizar fonte');
    } finally {
      setBusyName(null);
    }
  }

  async function refreshSource(name: string) {
    setBusyName(name);
    try {
      await api(`marketplace/sources/${encodeURIComponent(name)}/refresh`, 'POST');
      await onChanged();
    } catch (err) {
      onError(err instanceof Error ? err.message : 'Falha ao sincronizar fonte');
    } finally {
      setBusyName(null);
    }
  }

  async function removeSource(name: string) {
    if (!window.confirm(`Remover a fonte personalizada "${name}"?`)) return;
    setBusyName(name);
    try {
      await api(`marketplace/sources/${encodeURIComponent(name)}`, 'DELETE');
      await onChanged();
    } catch (err) {
      onError(err instanceof Error ? err.message : 'Falha ao remover fonte');
    } finally {
      setBusyName(null);
    }
  }

  function renderRows(items: MarketplaceSource[], removable: boolean) {
    return (
      <div className="marketplace-server-list">
        {items.map(source => (
          <div key={source.name} className="marketplace-source-row">
            <div>
              <div className="catalog-title">
                <strong>{source.name}</strong>
                <span className="catalog-badge">{source.kind}</span>
                <span className="catalog-category">{source.entries} itens</span>
              </div>
              <p className="mono muted">{source.location}</p>
              {source.last_error && (
                <p className="marketplace-source-error">
                  <ShieldAlert size={13} />
                  {source.last_error}
                </p>
              )}
            </div>
            <div className="inline-actions">
              <Button
                icon={RefreshCw}
                disabled={busyName === source.name || !source.enabled}
                onClick={() => refreshSource(source.name)}
              >
                {busyName === source.name ? 'Sincronizando…' : 'Sincronizar'}
              </Button>
              <Button disabled={busyName === source.name} onClick={() => toggleSource(source)}>
                {source.enabled ? 'Desativar' : 'Ativar'}
              </Button>
              {removable && (
                <Button
                  icon={Trash2}
                  disabled={busyName === source.name}
                  onClick={() => removeSource(source.name)}
                >
                  Remover
                </Button>
              )}
            </div>
          </div>
        ))}
      </div>
    );
  }

  return (
    <>
      <section className="panel" style={{ marginBottom: 16 }}>
        <div className="section-title">
          <h2>Catálogo oficial e presets</h2>
          <span>{builtIn.length}</span>
        </div>
        {builtIn.length === 0 ? (
          <Empty icon={Globe} title="Nenhum preset registrado">
            O catálogo local e os presets aparecem aqui quando `catalog/v3/` está presente.
          </Empty>
        ) : (
          renderRows(builtIn, false)
        )}
      </section>

      <section className="panel">
        <div className="section-title">
          <h2>Fontes personalizadas</h2>
          <span>{custom.length}</span>
          <Button icon={Plus} onClick={() => setAdding(true)}>
            Adicionar fonte
          </Button>
        </div>
        {custom.length === 0 ? (
          <Empty icon={Globe} title="Nenhuma fonte personalizada">
            Adicione um repositório GitHub (`github:owner/repo` ou `https://github.com/owner/repo`),
            um feed v3 HTTPS ou um diretório local.
          </Empty>
        ) : (
          renderRows(custom, true)
        )}
      </section>

      {adding && (
        <Dialog title="Adicionar fonte de marketplace" onClose={() => setAdding(false)}>
          <AsyncForm
            label="Adicionar fonte"
            icon={Plus}
            submit={async form => {
              const name = String(form.get('name')).trim();
              const location = String(form.get('location')).trim();
              await api('marketplace/sources', 'POST', {
                name,
                location,
                kind: 'custom',
                enabled: true,
              });
              setAdding(false);
              await onChanged();
            }}
          >
            <Field label="Identificador da fonte">
              <input name="name" required placeholder="meu-catalogo" autoFocus />
            </Field>
            <Field
              label="Origem"
              hint="Aceita github:owner/repo, https://github.com/owner/repo, URL HTTPS de feed v3 ou caminho local."
            >
              <input name="location" required placeholder="github:owner/repo" />
            </Field>
          </AsyncForm>
        </Dialog>
      )}
    </>
  );
}
