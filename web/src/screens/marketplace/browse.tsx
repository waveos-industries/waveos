import { ArrowRight, Search, Store } from 'lucide-react';
import { Button, Empty } from '../../components/components';
import type {
  BrowsePage,
  CatalogEntry,
  ExtensionView,
  MarketplaceSource,
  OAuthStatus,
  SectionsResponse,
} from '../../types';
import { EntryCard, categoryLabel } from './card';

const CATEGORIES = [
  { id: 'all', label: 'Todas' },
  { id: 'featured', label: 'Destaques' },
  { id: 'development', label: 'Desenvolvimento' },
  { id: 'productivity', label: 'Produtividade' },
  { id: 'data', label: 'Dados' },
  { id: 'research', label: 'Pesquisa' },
  { id: 'finance', label: 'Finanças' },
];

export function MarketplaceBrowse({
  query,
  onQueryChange,
  category,
  onCategoryChange,
  sourceFilter,
  onSourceFilterChange,
  sources,
  sections,
  page,
  installedByName,
  oauthStatuses,
  onSelectEntry,
  onInstallEntry,
  onOpenSources,
}: {
  query: string;
  onQueryChange: (next: string) => void;
  category: string;
  onCategoryChange: (next: string) => void;
  sourceFilter: string;
  onSourceFilterChange: (next: string) => void;
  sources: MarketplaceSource[];
  sections: SectionsResponse | null;
  page: BrowsePage | null;
  installedByName: Map<string, ExtensionView>;
  oauthStatuses: Record<string, OAuthStatus[]>;
  onSelectEntry: (entry: CatalogEntry) => void;
  onInstallEntry: (entry: CatalogEntry) => void;
  onOpenSources: () => void;
}) {
  const enabledSources = sources.filter(item => item.enabled);
  const showingFiltered = Boolean(query.trim() || category !== 'all' || sourceFilter !== 'all');

  function entryNeedsSetup(view?: ExtensionView): boolean {
    if (!view) return false;
    if (view.missing_required_inputs.length > 0) return true;
    const oauthServers = view.extension.manifest.mcp_servers.filter(
      server => server.auth?.method === 'oauth'
    );
    if (oauthServers.length === 0) return false;
    const statuses = oauthStatuses[view.extension.name] ?? [];
    return oauthServers.some(
      server => statuses.find(st => st.server === server.name)?.status !== 'connected'
    );
  }

  return (
    <>
      <div className="marketplace-toolbar">
        <div className="marketplace-chips" role="tablist" aria-label="Categorias do marketplace">
          {CATEGORIES.map(item => (
            <button
              key={item.id}
              type="button"
              role="tab"
              aria-selected={category === item.id}
              className={category === item.id ? 'marketplace-chip active' : 'marketplace-chip'}
              onClick={() => onCategoryChange(item.id)}
            >
              {item.label}
            </button>
          ))}
        </div>
        <div className="catalog-search">
          <Search size={15} />
          <input
            aria-label="Buscar extensões no marketplace"
            placeholder="Buscar extensões, skills ou servidores MCP…"
            value={query}
            onChange={event => onQueryChange(event.target.value)}
          />
        </div>
        {enabledSources.length > 1 && (
          <select
            aria-label="Filtrar por fonte do marketplace"
            className="marketplace-source-select"
            value={sourceFilter}
            onChange={event => onSourceFilterChange(event.target.value)}
          >
            <option value="all">Todas as fontes ({enabledSources.length})</option>
            {enabledSources.map(src => (
              <option key={src.name} value={src.name}>
                {src.name} ({src.entries})
              </option>
            ))}
          </select>
        )}
      </div>

      {showingFiltered && page ? (
        <section className="catalog-section">
          <div className="catalog-section-head">
            <h2>{category === 'all' ? 'Resultados' : categoryLabel(category)}</h2>
            <span>{page.total}</span>
            {(category !== 'all' || sourceFilter !== 'all' || query.trim()) && (
              <button
                type="button"
                className="catalog-section-link"
                onClick={() => {
                  onQueryChange('');
                  onCategoryChange('all');
                  onSourceFilterChange('all');
                }}
              >
                Limpar filtros
              </button>
            )}
          </div>
          {page.items.length === 0 ? (
            <Empty icon={Search} title="Nenhum item encontrado">
              Tente outro termo, outra categoria ou atualize as fontes na aba Fontes.
            </Empty>
          ) : (
            <div className="card-grid">
              {page.items.map(entry => {
                const installed = installedByName.get(entry.entry_id);
                return (
                  <EntryCard
                    key={`${entry.source}:${entry.entry_id}`}
                    entry={entry}
                    installed={installed}
                    needsSetup={entryNeedsSetup(installed)}
                    onSelect={() => onSelectEntry(entry)}
                    onInstall={() => onInstallEntry(entry)}
                  />
                );
              })}
            </div>
          )}
        </section>
      ) : sections && sections.sections.length > 0 ? (
        sections.sections.map(section => (
          <section className="catalog-section" key={section.id}>
            <div className="catalog-section-head">
              <h2>{categoryLabel(section.id)}</h2>
              <span>{section.total}</span>
              {section.total > section.items.length && (
                <button
                  type="button"
                  className="catalog-section-link"
                  onClick={() => onCategoryChange(section.id)}
                >
                  Ver todos
                  <ArrowRight size={12} />
                </button>
              )}
            </div>
            <div className="card-grid">
              {section.items.map(entry => {
                const installed = installedByName.get(entry.entry_id);
                return (
                  <EntryCard
                    key={`${entry.source}:${entry.entry_id}`}
                    entry={entry}
                    installed={installed}
                    needsSetup={entryNeedsSetup(installed)}
                    onSelect={() => onSelectEntry(entry)}
                    onInstall={() => onInstallEntry(entry)}
                  />
                );
              })}
            </div>
          </section>
        ))
      ) : (
        <Empty icon={Store} title="Nenhuma fonte de catálogo carregada">
          <p>Ative uma fonte preset ou adicione um catálogo externo na aba Fontes.</p>
          <Button onClick={onOpenSources}>Gerenciar fontes</Button>
        </Empty>
      )}
    </>
  );
}
