import { Check, Download, ExternalLink, ShieldCheck } from 'lucide-react';
import { Button } from '../components';
import type { CatalogEntry, ExtensionView, TrustTier } from '../types';
import { MarketplaceLogo, resolveIconUrl } from './logo';

const CATEGORY_LABELS: Record<string, string> = {
  featured: 'Destaques',
  development: 'Desenvolvimento',
  productivity: 'Produtividade',
  data: 'Dados',
  research: 'Pesquisa',
  finance: 'Finanças',
  general: 'Geral',
};

const TIER_LABELS: Record<TrustTier, string> = {
  official: 'Oficial',
  community: 'Comunidade',
  unverified: 'Não verificado',
};

export function categoryLabel(category: string): string {
  return CATEGORY_LABELS[category] ?? category;
}

export function tierLabel(tier: TrustTier): string {
  return TIER_LABELS[tier] ?? tier;
}

export function EntryCard({
  entry,
  installed,
  needsSetup,
  onSelect,
  onInstall,
}: {
  entry: CatalogEntry;
  installed?: ExtensionView;
  needsSetup?: boolean;
  onSelect: () => void;
  onInstall: () => void;
}) {
  const iconUrl = resolveIconUrl(entry.payload);

  return (
    <article className="catalog-card">
      <button type="button" className="catalog-card-main" onClick={onSelect}>
        <MarketplaceLogo name={entry.name} iconUrl={iconUrl} tier={entry.tier} />
        <div className="catalog-body">
          <div className="catalog-title">
            <strong>{entry.name}</strong>
            {entry.tier === 'official' && (
              <span className="catalog-badge catalog-badge-official" title={tierLabel(entry.tier)}>
                <ShieldCheck size={11} />
                {tierLabel(entry.tier)}
              </span>
            )}
            <span className="catalog-category">{categoryLabel(entry.category)}</span>
          </div>
          <p>{entry.description || 'Sem descrição.'}</p>
          <div className="catalog-meta">
            <span className="mono">{entry.source}</span>
            {entry.version && <span className="mono">v{entry.version}</span>}
          </div>
        </div>
      </button>
      <div className="catalog-card-cta">
        {installed ? (
          <Button icon={needsSetup ? ExternalLink : Check} onClick={onSelect}>
            {needsSetup ? 'Configurar' : 'Instalada'}
          </Button>
        ) : (
          <Button icon={Download} onClick={onInstall}>
            Instalar
          </Button>
        )}
      </div>
    </article>
  );
}
