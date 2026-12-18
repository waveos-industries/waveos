export function compactUsd(micros: number): string {
  if (micros <= 0) return '';
  if (micros < 1_000_000) return '< $1';
  return `$${Math.round(micros / 1_000_000)}`;
}

export function compactTokens(tokens: number): string {
  if (tokens >= 1_000_000) {
    const value = tokens / 1_000_000;
    return `${Number.isInteger(value) ? value : value.toFixed(1)}M`;
  }
  if (tokens >= 1_000) {
    const value = tokens / 1_000;
    return `${value >= 100 || Number.isInteger(value) ? Math.round(value) : value.toFixed(1)}k`;
  }
  return String(tokens);
}
