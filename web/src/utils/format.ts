export function compactUsd(micros: number): string {
  if (micros <= 0) return '';
  if (micros < 1_000_000) return '< $1';
  return `$${Math.round(micros / 1_000_000)}`;
}
