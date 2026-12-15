import { useState, type ReactNode } from 'react';
import { Check, Copy } from 'lucide-react';
import { toast } from './components';

interface CodeBlock {
  kind: 'code';
  lang: string;
  code: string;
}

interface HeadingBlock {
  kind: 'heading';
  level: number;
  text: string;
}

interface ListBlock {
  kind: 'list';
  ordered: boolean;
  items: string[];
}

interface QuoteBlock {
  kind: 'quote';
  lines: string[];
}

interface ParagraphBlock {
  kind: 'paragraph';
  text: string;
}

type Block = CodeBlock | HeadingBlock | ListBlock | QuoteBlock | ParagraphBlock;

function parseBlocks(source: string): Block[] {
  const lines = source.replace(/\r\n/g, '\n').split('\n');
  const blocks: Block[] = [];
  let i = 0;

  while (i < lines.length) {
    const line = lines[i];

    if (!line.trim()) {
      i++;
      continue;
    }

    const fence = line.match(/^```([^\s`]*)\s*$/);
    if (fence) {
      const lang = fence[1] || '';
      const codeLines: string[] = [];
      i++;
      while (i < lines.length && !lines[i].match(/^```\s*$/)) {
        codeLines.push(lines[i]);
        i++;
      }
      if (i < lines.length) i++;
      blocks.push({ kind: 'code', lang, code: codeLines.join('\n') });
      continue;
    }

    const heading = line.match(/^(#{1,4})\s+(.+)$/);
    if (heading) {
      blocks.push({ kind: 'heading', level: heading[1].length, text: heading[2].trim() });
      i++;
      continue;
    }

    if (line.startsWith('> ')) {
      const quoteLines: string[] = [];
      while (i < lines.length && lines[i].startsWith('> ')) {
        quoteLines.push(lines[i].slice(2));
        i++;
      }
      blocks.push({ kind: 'quote', lines: quoteLines });
      continue;
    }

    const unordered = line.match(/^\s*[-*]\s+(.+)$/);
    if (unordered) {
      const items: string[] = [];
      while (i < lines.length) {
        const match = lines[i].match(/^\s*[-*]\s+(.+)$/);
        if (!match) break;
        items.push(match[1]);
        i++;
      }
      blocks.push({ kind: 'list', ordered: false, items });
      continue;
    }

    const ordered = line.match(/^\s*\d+\.\s+(.+)$/);
    if (ordered) {
      const items: string[] = [];
      while (i < lines.length) {
        const match = lines[i].match(/^\s*\d+\.\s+(.+)$/);
        if (!match) break;
        items.push(match[1]);
        i++;
      }
      blocks.push({ kind: 'list', ordered: true, items });
      continue;
    }

    const paragraphLines: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() &&
      !lines[i].match(/^```/) &&
      !lines[i].match(/^#{1,4}\s+/) &&
      !lines[i].startsWith('> ') &&
      !lines[i].match(/^\s*[-*]\s+/) &&
      !lines[i].match(/^\s*\d+\.\s+/)
    ) {
      paragraphLines.push(lines[i]);
      i++;
    }
    blocks.push({ kind: 'paragraph', text: paragraphLines.join('\n') });
  }

  return blocks;
}

function isSafeHref(href: string): boolean {
  return (
    href.startsWith('https://') ||
    href.startsWith('http://') ||
    (href.startsWith('/') && !href.startsWith('//'))
  );
}

function hasControlOrBackslash(value: string): boolean {
  for (let i = 0; i < value.length; i++) {
    const code = value.charCodeAt(i);
    if (code <= 0x1f || code === 0x7f || code === 0x5c) return true;
  }
  return false;
}

const blockedSchemes = new Set([
  'about',
  'blob',
  'chrome',
  'data',
  'edge',
  'file',
  'ftp',
  'http',
  'https',
  'javascript',
  'mailto',
  'sms',
  'tel',
  'urn',
  'vbscript',
  'view-source',
  'ws',
  'wss',
]);

export function resolveRepoFilePath(href: string): string | null {
  const trimmed = href.trim();
  if (!trimmed) return null;
  if (hasControlOrBackslash(trimmed)) return null;
  if (trimmed.startsWith('/') || trimmed.startsWith('~') || trimmed.includes('?')) return null;

  const withoutHash = trimmed.split('#')[0] ?? '';
  if (!withoutHash) return null;

  const lineMatch = withoutHash.match(/^(.+?):(\d+)(?::\d+|-\d+)?$/);
  const candidate = lineMatch ? lineMatch[1] : withoutHash;
  if (!candidate) return null;
  if (lineMatch && !candidate.includes('/')) {
    if (candidate.length <= 1 || blockedSchemes.has(candidate.toLowerCase())) return null;
  }
  if (/^[a-zA-Z][a-zA-Z0-9+.-]*:/.test(candidate) || candidate.includes(':')) return null;

  let decoded: string;
  try {
    decoded = decodeURIComponent(candidate);
  } catch {
    return null;
  }
  if (hasControlOrBackslash(decoded) || decoded.startsWith('/') || decoded.includes(':')) {
    return null;
  }

  const rawSegments = candidate.split('/');
  const decodedSegments = decoded.split('/');
  if (
    rawSegments.some(segment => segment === '..') ||
    decodedSegments.some(segment => segment === '..')
  ) {
    return null;
  }

  const normalized: string[] = [];
  for (const segment of decodedSegments) {
    if (segment === '' || segment === '.') {
      if (segment === '.' && normalized.length === 0) continue;
      return null;
    }
    normalized.push(segment);
  }

  return normalized.length ? normalized.join('/') : null;
}

function renderLinkLabel(label: string): ReactNode {
  if (label.length >= 2 && label.startsWith('`') && label.endsWith('`')) {
    return <code className="md-inline-code">{label.slice(1, -1)}</code>;
  }
  return label;
}

function renderInline(text: string, onOpenFile?: (path: string) => void): ReactNode[] {
  const nodes: ReactNode[] = [];
  const pattern = /(`[^`]+`|\*\*[^*]+\*\*|\*[^*]+\*|\[[^\]]+\]\([^)]+\))/g;
  let lastIndex = 0;
  let key = 0;
  let match: RegExpExecArray | null;

  while ((match = pattern.exec(text)) !== null) {
    if (match.index > lastIndex) {
      nodes.push(text.slice(lastIndex, match.index));
    }
    const token = match[0];
    if (token.startsWith('`') && token.endsWith('`')) {
      nodes.push(
        <code key={key++} className="md-inline-code">
          {token.slice(1, -1)}
        </code>
      );
    } else if (token.startsWith('**') && token.endsWith('**')) {
      nodes.push(<strong key={key++}>{token.slice(2, -2)}</strong>);
    } else if (token.startsWith('*') && token.endsWith('*')) {
      nodes.push(<em key={key++}>{token.slice(1, -1)}</em>);
    } else if (token.startsWith('[')) {
      const linkMatch = token.match(/^\[([^\]]+)\]\(([^)]+)\)$/);
      if (linkMatch) {
        const [, rawLabel, href] = linkMatch;
        if (isSafeHref(href)) {
          nodes.push(
            <a key={key++} href={href} target="_blank" rel="noreferrer noopener">
              {renderLinkLabel(rawLabel)}
            </a>
          );
        } else {
          const repoPath = resolveRepoFilePath(href);
          if (repoPath && onOpenFile) {
            nodes.push(
              <button
                key={key++}
                type="button"
                className="md-file-link"
                title={`Abrir ${repoPath}`}
                onClick={() => onOpenFile(repoPath)}
              >
                {renderLinkLabel(rawLabel)}
              </button>
            );
          } else if (repoPath) {
            nodes.push(
              <code key={key++} className="md-inline-code">
                {rawLabel.replace(/^`|`$/g, '')}
              </code>
            );
          } else {
            nodes.push(token);
          }
        }
      } else {
        nodes.push(token);
      }
    }
    lastIndex = pattern.lastIndex;
  }

  if (lastIndex < text.length) {
    nodes.push(text.slice(lastIndex));
  }

  return nodes;
}

function CodeFence({ lang, code }: { lang: string; code: string }) {
  const [copied, setCopied] = useState(false);

  async function handleCopy() {
    try {
      await navigator.clipboard.writeText(code);
      setCopied(true);
      toast('Código copiado', 'success', 2000);
      setTimeout(() => setCopied(false), 1800);
    } catch {
      toast('Não foi possível copiar o código', 'error');
    }
  }

  return (
    <div className="md-code-block">
      <div className="md-code-head">
        <span>{lang || 'código'}</span>
        <button
          type="button"
          className="md-copy"
          onClick={() => void handleCopy()}
          aria-label="Copiar código"
        >
          {copied ? <Check size={13} /> : <Copy size={13} />}
          {copied ? 'Copiado' : 'Copiar'}
        </button>
      </div>
      <pre>
        <code>{code}</code>
      </pre>
    </div>
  );
}

export function Markdown({
  content,
  onOpenFile,
}: {
  content: string;
  onOpenFile?: (path: string) => void;
}) {
  const blocks = parseBlocks(content);

  return (
    <div className="md">
      {blocks.map((block, index) => {
        if (block.kind === 'code') {
          return <CodeFence key={index} lang={block.lang} code={block.code} />;
        }
        if (block.kind === 'heading') {
          const Tag = block.level === 1 ? 'h2' : block.level === 2 ? 'h3' : 'h4';
          return <Tag key={index}>{renderInline(block.text, onOpenFile)}</Tag>;
        }
        if (block.kind === 'quote') {
          return (
            <blockquote key={index}>
              {block.lines.map((line, lineIndex) => (
                <p key={lineIndex}>{renderInline(line, onOpenFile)}</p>
              ))}
            </blockquote>
          );
        }
        if (block.kind === 'list') {
          const ListTag = block.ordered ? 'ol' : 'ul';
          return (
            <ListTag key={index}>
              {block.items.map((item, itemIndex) => (
                <li key={itemIndex}>{renderInline(item, onOpenFile)}</li>
              ))}
            </ListTag>
          );
        }
        return <p key={index}>{renderInline(block.text, onOpenFile)}</p>;
      })}
    </div>
  );
}
