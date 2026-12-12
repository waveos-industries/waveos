import { useState } from 'react';
import { Package, ShieldAlert } from 'lucide-react';
import type { TrustTier } from '../../types';

export function resolveIconUrl(payload?: Record<string, unknown>): string | null {
  const raw = payload?.icon;
  if (typeof raw !== 'string') return null;
  const trimmed = raw.trim();
  if (!trimmed) return null;
  if (trimmed.startsWith('/api/marketplace/icons/') || trimmed.startsWith('https://')) {
    return trimmed;
  }
  return null;
}

export function MarketplaceLogo({
  name,
  iconUrl,
  tier,
  size = 'md',
}: {
  name: string;
  iconUrl?: string | null;
  tier?: TrustTier;
  size?: 'sm' | 'md' | 'lg';
}) {
  const [failed, setFailed] = useState(false);
  const className = `catalog-icon catalog-icon-${size}`;

  if (iconUrl && !failed) {
    return (
      <div className={className}>
        <img
          src={iconUrl}
          alt={name}
          loading="lazy"
          decoding="async"
          onError={() => setFailed(true)}
        />
      </div>
    );
  }

  return (
    <div className={className}>
      {tier === 'unverified' ? (
        <ShieldAlert size={size === 'lg' ? 22 : 18} />
      ) : (
        <Package size={size === 'lg' ? 22 : 18} />
      )}
    </div>
  );
}
