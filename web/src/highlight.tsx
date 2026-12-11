import type { ReactNode } from 'react';

type TokenKind = 'plain' | 'comment' | 'string' | 'keyword' | 'type' | 'number' | 'fn' | 'attr';

interface Token {
  kind: TokenKind;
  text: string;
}

const RUST_KEYWORDS = new Set([
  'as',
  'async',
  'await',
  'break',
  'const',
  'continue',
  'crate',
  'dyn',
  'else',
  'enum',
  'extern',
  'false',
  'fn',
  'for',
  'if',
  'impl',
  'in',
  'let',
  'loop',
  'match',
  'mod',
  'move',
  'mut',
  'pub',
  'ref',
  'return',
  'self',
  'Self',
  'static',
  'struct',
  'super',
  'trait',
  'true',
  'type',
  'unsafe',
  'use',
  'where',
  'while',
]);

const JS_KEYWORDS = new Set([
  'as',
  'async',
  'await',
  'break',
  'case',
  'catch',
  'class',
  'const',
  'continue',
  'default',
  'delete',
  'do',
  'else',
  'enum',
  'export',
  'extends',
  'false',
  'finally',
  'for',
  'from',
  'function',
  'if',
  'implements',
  'import',
  'in',
  'instanceof',
  'interface',
  'let',
  'new',
  'null',
  'of',
  'private',
  'protected',
  'public',
  'readonly',
  'return',
  'static',
  'super',
  'switch',
  'this',
  'throw',
  'true',
  'try',
  'type',
  'typeof',
  'undefined',
  'var',
  'void',
  'while',
  'yield',
]);

const SQL_KEYWORDS = new Set([
  'SELECT',
  'FROM',
  'WHERE',
  'INSERT',
  'INTO',
  'VALUES',
  'UPDATE',
  'SET',
  'DELETE',
  'CREATE',
  'TABLE',
  'INDEX',
  'IF',
  'NOT',
  'EXISTS',
  'PRIMARY',
  'KEY',
  'FOREIGN',
  'REFERENCES',
  'NULL',
  'DEFAULT',
  'UNIQUE',
  'CHECK',
  'ON',
  'CASCADE',
  'ALTER',
  'ADD',
  'COLUMN',
  'DROP',
  'JOIN',
  'LEFT',
  'RIGHT',
  'INNER',
  'OUTER',
  'GROUP',
  'BY',
  'ORDER',
  'ASC',
  'DESC',
  'LIMIT',
  'OFFSET',
  'AND',
  'OR',
  'AS',
  'INTEGER',
  'TEXT',
  'REAL',
  'BLOB',
  'BOOLEAN',
  'TIMESTAMP',
  'WITHOUT',
  'ROWID',
  'PRAGMA',
]);

const SHELL_KEYWORDS = new Set([
  'if',
  'then',
  'else',
  'elif',
  'fi',
  'for',
  'in',
  'do',
  'done',
  'while',
  'case',
  'esac',
  'function',
  'return',
  'exit',
  'export',
  'local',
  'readonly',
  'set',
  'unset',
  'true',
  'false',
]);

function detectLang(path: string): string {
  const ext = path.split('.').pop()?.toLowerCase() ?? '';
  if (ext === 'rs') return 'rust';
  if (ext === 'tsx' || ext === 'jsx') return 'jsx';
  if (['ts', 'js', 'mjs', 'cjs'].includes(ext)) return 'js';
  if (ext === 'json') return 'json';
  if (ext === 'sql') return 'sql';
  if (ext === 'css') return 'css';
  if (['toml', 'yaml', 'yml'].includes(ext)) return 'config';
  if (['sh', 'bash', 'zsh'].includes(ext)) return 'shell';
  if (['html', 'htm', 'xml', 'svg'].includes(ext)) return 'markup';
  return 'plain';
}

function tokenizeLine(line: string, lang: string): Token[] {
  if (lang === 'plain' || !line) return [{ kind: 'plain', text: line }];

  const tokens: Token[] = [];
  let i = 0;

  const push = (kind: TokenKind, text: string) => {
    if (!text) return;
    const prev = tokens[tokens.length - 1];
    if (prev && prev.kind === kind) {
      prev.text += text;
    } else {
      tokens.push({ kind, text });
    }
  };

  while (i < line.length) {
    const rest = line.slice(i);

    if (lang === 'markup' && rest.startsWith('<!--')) {
      const end = rest.indexOf('-->', 4);
      const slice = end === -1 ? rest : rest.slice(0, end + 3);
      push('comment', slice);
      i += slice.length;
      continue;
    }

    if (lang === 'markup' && /^<!doctype\b[^>]*>/i.test(rest)) {
      const match = rest.match(/^<!doctype\b[^>]*>/i);
      if (match) {
        push('keyword', match[0]);
        i += match[0].length;
        continue;
      }
    }

    if (
      (lang === 'rust' || lang === 'js' || lang === 'jsx' || lang === 'css') &&
      rest.startsWith('//')
    ) {
      push('comment', rest);
      break;
    }
    if ((lang === 'config' || lang === 'shell') && rest.startsWith('#')) {
      push('comment', rest);
      break;
    }
    if (lang === 'sql' && rest.startsWith('--')) {
      push('comment', rest);
      break;
    }
    if (lang !== 'markup' && rest.startsWith('/*')) {
      const end = rest.indexOf('*/', 2);
      const slice = end === -1 ? rest : rest.slice(0, end + 2);
      push('comment', slice);
      i += slice.length;
      continue;
    }

    if (lang === 'rust' && rest.startsWith('#[')) {
      const end = rest.indexOf(']');
      const slice = end === -1 ? rest : rest.slice(0, end + 1);
      push('attr', slice);
      i += slice.length;
      continue;
    }

    if (lang === 'markup' || lang === 'jsx') {
      const tagMatch = rest.match(/^(<\/?)([a-zA-Z][a-zA-Z0-9._:-]*)(?=[\s/>]|$)/);
      if (tagMatch) {
        const [, bracket, tagName] = tagMatch;
        const isLower = /^[a-z]/.test(tagName);
        push('plain', bracket);
        push(lang === 'jsx' && !isLower ? 'type' : 'keyword', tagName);
        i += tagMatch[0].length;
        continue;
      }

      const attrMatch = rest.match(/^([a-zA-Z_:][a-zA-Z0-9_.:-]*)(?==(?!=))/);
      if (attrMatch && (i === 0 || /\s/.test(line[i - 1]))) {
        push('attr', attrMatch[1]);
        i += attrMatch[1].length;
        continue;
      }
    }

    const ch = line[i];
    if (ch === '"' || ch === "'" || (ch === '`' && (lang === 'js' || lang === 'jsx'))) {
      let j = i + 1;
      while (j < line.length) {
        if (line[j] === '\\') {
          j += 2;
          continue;
        }
        if (line[j] === ch) {
          j++;
          break;
        }
        j++;
      }
      const slice = line.slice(i, j);
      if (lang === 'json' && line.slice(j).trimStart().startsWith(':')) {
        push('attr', slice);
      } else {
        push('string', slice);
      }
      i = j;
      continue;
    }

    if (lang === 'css' && ch === '-' && line[i + 1] === '-') {
      const match = rest.match(/^--[a-zA-Z0-9_-]+/);
      if (match) {
        push('attr', match[0]);
        i += match[0].length;
        continue;
      }
    }

    if (lang === 'config' && i === 0) {
      const section = rest.match(/^\[+[^\]]+\]+/);
      if (section) {
        push('type', section[0]);
        i += section[0].length;
        continue;
      }
      const keyMatch = rest.match(/^([a-zA-Z0-9_.-]+)(\s*[:=])/);
      if (keyMatch) {
        push('attr', keyMatch[1]);
        push('plain', keyMatch[2]);
        i += keyMatch[0].length;
        continue;
      }
    }

    const numMatch = rest.match(/^(?:0x[0-9a-fA-F_]+|\d[\d_]*(?:\.[\d_]+)?)/);
    if (numMatch && (i === 0 || !/[a-zA-Z0-9_$]/.test(line[i - 1]))) {
      push('number', numMatch[0]);
      i += numMatch[0].length;
      continue;
    }

    const wordMatch = rest.match(/^[a-zA-Z_$][a-zA-Z0-9_$]*/);
    if (wordMatch) {
      const word = wordMatch[0];
      const after = line[i + word.length];
      let kind: TokenKind = 'plain';

      if (lang === 'rust') {
        if (RUST_KEYWORDS.has(word)) kind = 'keyword';
        else if (/^[A-Z]/.test(word)) kind = 'type';
        else if (after === '(' || after === '!') kind = 'fn';
      } else if (lang === 'js' || lang === 'jsx') {
        if (JS_KEYWORDS.has(word)) kind = 'keyword';
        else if (/^[A-Z]/.test(word)) kind = 'type';
        else if (after === '(') kind = 'fn';
      } else if (lang === 'sql') {
        if (SQL_KEYWORDS.has(word.toUpperCase())) kind = 'keyword';
      } else if (lang === 'shell') {
        if (SHELL_KEYWORDS.has(word)) kind = 'keyword';
      } else if (lang === 'json') {
        if (word === 'true' || word === 'false' || word === 'null') kind = 'keyword';
      } else if (lang === 'css') {
        if (after === ':') kind = 'attr';
      }

      push(kind, word);
      i += word.length;
      continue;
    }

    push('plain', ch);
    i++;
  }

  return tokens;
}

export function highlightLine(line: string, path: string): ReactNode {
  if (!line) return ' ';
  const lang = detectLang(path);
  const tokens = tokenizeLine(line, lang);
  if (tokens.length === 1 && tokens[0].kind === 'plain') {
    return line;
  }
  return tokens.map((token, index) =>
    token.kind === 'plain' ? (
      token.text
    ) : (
      <span key={index} className={`hl-${token.kind}`}>
        {token.text}
      </span>
    )
  );
}
