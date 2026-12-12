import { useState } from 'react';
import { Globe, Plus, RefreshCw, ShieldAlert, Trash2 } from 'lucide-react';
import { api } from '../../api/api';
import {
  AsyncForm,
  Button,
  Dialog,
  Field,
  LineItem,
  SectionHead,
} from '../../components/components';
import type { MarketplaceSource } from '../../types';

const KIND_LABELS: Record<MarketplaceSource['kind'], string> = {
  feed: 'Catálogo',
  preset: 'Preset',
  custom: 'Personalizada',
};

function sourceStatus(source: MarketplaceSource): { label: string; tone: string } {
  if (!source.enabled) return { label: 'Inativa', tone: 'off' };
  if (source.last_error) return { label: 'Com erro', tone: 'error' };
  if (source.stale) return { label: 'Desatualizada', tone: 'stale' };
  return { label: 'Em dia', tone: 'ok' };
}

function syncedAt(seconds: number): string {
  return new Date(seconds * 1000).toLocaleString('pt-BR', {
    day: '2-digit',
    month: '2-digit',
    hour: '2-digit',
    minute: '2-digit',
  });
}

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

  function renderTable(items: MarketplaceSource[], label: string, removable: boolean) {
    return (
      <div className="source-table" role="table" aria-label={label}>
        <div className="source-row source-head" role="row">
          <span role="columnheader">Fonte</span>
          <span role="columnheader">Tipo</span>
          <span role="columnheader">Itens</span>
          <span role="columnheader">Situação</span>
          <span role="columnheader">Ativa</span>
          <span role="columnheader">Ações</span>
        </div>
        {items.map(source => {
          const busy = busyName === source.name;
          const status = sourceStatus(source);
          return (
            <div key={source.name} className="source-row" role="row">
              <span role="cell" className="source-name">
                <strong title={source.name}>{source.name}</strong>
                <small className="mono" title={source.location}>
                  {source.location}
                </small>
                {source.last_error && (
                  <small className="marketplace-source-error">
                    <ShieldAlert size={13} />
                    {source.last_error}
                  </small>
                )}
              </span>
              <span role="cell">{KIND_LABELS[source.kind]}</span>
              <span role="cell" className="mono">
                {source.entries}
              </span>
              <span role="cell" className="source-status">
                <span className={`source-state source-state-${status.tone}`}>{status.label}</span>
                {source.fetched_at > 0 && <small>{syncedAt(source.fetched_at)}</small>}
              </span>
              <span role="cell">
                <input
                  type="checkbox"
                  role="switch"
                  aria-label={`Ativar ${source.name}`}
                  checked={source.enabled}
                  disabled={busy}
                  onChange={() => void toggleSource(source)}
                />
              </span>
              <span role="cell" className="source-actions">
                <Button
                  icon={RefreshCw}
                  disabled={busy || !source.enabled}
                  onClick={() => void refreshSource(source.name)}
                >
                  {busy ? 'Sincronizando…' : 'Sincronizar'}
                </Button>
                {removable && (
                  <Button
                    tone="danger quiet"
                    icon={Trash2}
                    title={`Remover ${source.name}`}
                    disabled={busy}
                    onClick={() => void removeSource(source.name)}
                  />
                )}
              </span>
            </div>
          );
        })}
      </div>
    );
  }

  return (
    <>
      <div className="source-section">
        <SectionHead title="Catálogo oficial e presets" count={builtIn.length} />
      </div>
      {builtIn.length === 0 ? (
        <LineItem
          icon={Globe}
          title="Nenhum preset registrado"
          detail="O catálogo local e os presets aparecem aqui quando catalog/v3/ está presente."
        />
      ) : (
        renderTable(builtIn, 'Catálogo oficial e presets', false)
      )}

      <div className="source-section">
        <SectionHead title="Fontes personalizadas" count={custom.length}>
          <Button icon={Plus} onClick={() => setAdding(true)}>
            Adicionar fonte
          </Button>
        </SectionHead>
      </div>
      {custom.length === 0 ? (
        <LineItem
          icon={Globe}
          title="Nenhuma fonte personalizada"
          detail={
            <>
              Adicione um repositório GitHub (<code>github:owner/repo</code>), um feed v3 HTTPS ou
              um diretório local.
            </>
          }
        />
      ) : (
        renderTable(custom, 'Fontes personalizadas', true)
      )}

      {adding && (
        <Dialog title="Adicionar fonte de marketplace" onClose={() => setAdding(false)}>
          <AsyncForm
            label="Adicionar fonte"
            icon={Plus}
            tone="accent"
            cancel={() => setAdding(false)}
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
