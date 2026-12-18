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

export interface ReviewComment {
  id: string;
  path: string;
  line?: number | null;
  text: string;
}

export function formatReviewComments(
  comments: readonly ReviewComment[],
  extraText?: string,
  target?: { path: string; line?: number | null } | null
): string {
  const blocks = comments.map(item => {
    const loc = item.line ? `${item.path}:${item.line}` : item.path;
    return `${loc}: ${item.text.trim()}`;
  });
  const trimmed = extraText?.trim();
  if (trimmed) {
    if (target) {
      const loc = target.line ? `${target.path}:${target.line}` : target.path;
      blocks.push(`${loc}: ${trimmed}`);
    } else {
      blocks.push(trimmed);
    }
  }
  return blocks.join('\n\n');
}
