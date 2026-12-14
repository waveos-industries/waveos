import { Check, Download, ExternalLink, ShieldCheck } from 'lucide-react';
import { Button } from '../../components/components';
import type { CatalogEntry, ExtensionView, TrustTier } from '../../types';
import { MarketplaceLogo, resolveIconUrl } from './logo';

const CATEGORY_LABELS: Record<string, string> = {
  featured: 'Destaques',
  development: 'Desenvolvimento',
  productivity: 'Produtividade',
  data: 'Dados',
  research: 'Pesquisa',
  finance: 'Finanças',
  general: 'Geral',
  mode: 'Modos',
  model: 'Modelos',
  ops: 'Operações',
  plugins: 'Plugins',
  tools: 'Ferramentas',
  automation: 'Automação',
  database: 'Bancos de dados',
  deployment: 'Implantação',
  design: 'Design',
  learning: 'Aprendizado',
  location: 'Localização',
  math: 'Matemática',
  migration: 'Migração',
  monitoring: 'Monitoramento',
  security: 'Segurança',
  testing: 'Testes',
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
        <span className="catalog-title">
          <MarketplaceLogo name={entry.name} iconUrl={iconUrl} tier={entry.tier} />
          <strong title={entry.name}>{entry.name}</strong>
        </span>
        <span className="catalog-description">{entry.description || 'Sem descrição.'}</span>
        <span className="catalog-meta">
          <span>{categoryLabel(entry.category)}</span>
          <span className="mono">{entry.source}</span>
          {entry.version && <span className="mono">v{entry.version}</span>}
        </span>
      </button>
      <footer className="catalog-card-cta">
        <span className={`catalog-tier catalog-tier-${entry.tier}`}>
          {entry.tier === 'official' && <ShieldCheck size={12} />}
          {tierLabel(entry.tier)}
        </span>
        {installed ? (
          <Button icon={needsSetup ? ExternalLink : Check} onClick={onSelect}>
            {needsSetup ? 'Configurar' : 'Instalada'}
          </Button>
        ) : (
          <Button icon={Download} tone="accent" onClick={onInstall}>
            Instalar
          </Button>
        )}
      </footer>
    </article>
  );
}
