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

export type DiffLineSide = 'old' | 'new';

export interface ReviewComment {
  id: string;
  path: string;
  line?: number | null;
  side?: DiffLineSide;
  text: string;
}

function formatCommentLocation(path: string, line?: number | null, side?: DiffLineSide): string {
  if (!line) return path;
  return side === 'old' ? `${path}:${line} (antiga)` : `${path}:${line}`;
}

export function formatReviewComments(
  comments: readonly ReviewComment[],
  extraText?: string,
  target?: { path: string; line?: number | null; side?: DiffLineSide } | null
): string {
  const blocks = comments.map(item => {
    const loc = formatCommentLocation(item.path, item.line, item.side);
    return `${loc}: ${item.text.trim()}`;
  });
  const trimmed = extraText?.trim();
  if (trimmed) {
    if (target) {
      const loc = formatCommentLocation(target.path, target.line, target.side);
      blocks.push(`${loc}: ${trimmed}`);
    } else {
      blocks.push(trimmed);
    }
  }
  return blocks.join('\n\n');
}
