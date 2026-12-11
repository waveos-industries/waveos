import { existsSync, readFileSync, readdirSync } from 'node:fs';
import { join } from 'node:path';
import { execute, git, snapshot } from './workflow';

export type Fragment = {
  id: string;
  title: string;
  type: 'feature' | 'fix' | 'change' | 'breaking';
  migration?: string;
  body: string;
};
export function parseFragment(id: string, text: string): Fragment {
  if (!/^[a-z0-9]+(?:-[a-z0-9]+)*$/.test(id)) throw new Error(`Invalid fragment name: ${id}`);
  const match = text.replaceAll('\r\n', '\n').match(/^---\n([\s\S]*?)\n---\n([\s\S]+)$/);
  if (!match || !match[2].trim()) throw new Error(`Missing metadata/body: ${id}`);
  const fields: Record<string, string> = {};
  for (const line of match[1].split('\n')) {
    const field = line.match(/^(title|type|migration): (\S.*)$/);
    if (!field || fields[field[1]]) throw new Error(`Invalid or duplicate metadata: ${id}`);
    let value = field[2].trim();
    if (value.startsWith('"')) value = JSON.parse(value);
    if (typeof value !== 'string' || !value.trim() || /[\r\n]/.test(value))
      throw new Error(`Invalid metadata value: ${id}`);
    fields[field[1]] = value;
  }
  if (!fields.title || !['feature', 'fix', 'change', 'breaking'].includes(fields.type))
    throw new Error(`Invalid title/type: ${id}`);
  if (fields.type === 'breaking' && !fields.migration)
    throw new Error(`Breaking change requires migration guidance: ${id}`);
  return {
    id,
    title: fields.title,
    type: fields.type as Fragment['type'],
    migration: fields.migration,
    body: match[2].trim(),
  };
}
export function loadFragments(directory = '.release-notes'): Fragment[] {
  if (!existsSync(directory)) return [];
  return readdirSync(directory)
    .filter(name => name.endsWith('.md') && name !== 'README.md')
    .sort()
    .map(name => parseFragment(name.slice(0, -3), readFileSync(join(directory, name), 'utf8')));
}
export function versionParts(version: string): number[] {
  if (!/^(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)\.(?:0|[1-9]\d*)$/.test(version))
    throw new Error('Release version must be a stable major.minor.patch without a v prefix.');
  const parts = version.split('.').map(Number);
  if (!parts.every(Number.isSafeInteger))
    throw new Error('Version component exceeds safe integer range.');
  return parts;
}
export function render(version: string, fragments: Fragment[], previous?: string): string {
  const [major, minor, patch] = versionParts(version);
  if (!fragments.length) throw new Error('Release notes must contain at least one fragment.');
  if (new Set(fragments.map(f => f.id)).size !== fragments.length)
    throw new Error('Duplicate fragment identity.');
  if (previous) {
    const [oldMajor, oldMinor, oldPatch] = versionParts(previous);
    if (!(
      major > oldMajor ||
      (major === oldMajor && (minor > oldMinor || (minor === oldMinor && patch > oldPatch)))
    ))
      throw new Error('Release version must advance.');
    if (
      fragments.some(f => f.type === 'breaking') &&
      !(major > oldMajor || (major === 0 && oldMajor === 0 && minor > oldMinor))
    )
      throw new Error('Breaking changes require a major bump, or a minor bump before 1.0.');
  }
  return (
    `## ${version}\n\n` +
    [...fragments]
      .sort((a, b) => (a.id < b.id ? -1 : a.id > b.id ? 1 : 0))
      .map(
        f =>
          `- **${f.title}** (${f.type}; ${f.id})\n\n  ${f.body.replaceAll('\n', '\n  ')}${f.migration ? `\n\n  Migration: ${f.migration}` : ''}\n`
      )
      .join('\n')
  );
}
export function userVisible(paths: string[]): boolean {
  return paths.some(path => /^(?:crates\/|web\/|Cargo\.(?:toml|lock)$)/.test(path));
}
export function exempt(body: string): boolean {
  return /^Release-Note: none (?:—|-) \S.+$/m.test(body);
}
function check(baseRef: string, headRef: string): void {
  if (!baseRef || !headRef) throw new Error('BASE and HEAD are required.');
  const base = git(['rev-parse', '--verify', '--end-of-options', `${baseRef}^{commit}`]);
  const head = git(['rev-parse', '--verify', '--end-of-options', `${headRef}^{commit}`]);
  const comparison = git(['merge-base', base, head]);
  const paths = execute('git', ['diff', '--name-only', '--no-renames', '-z', comparison, head])
    .toString()
    .split('\0')
    .filter(Boolean);
  const added = execute('git', [
    'diff',
    '--name-only',
    '--no-renames',
    '--diff-filter=A',
    '-z',
    comparison,
    head,
  ])
    .toString()
    .split('\0')
    .filter(p => /^\.release-notes\/(?!README)[a-z0-9-]+\.md$/.test(p));
  const event = process.env.GITHUB_EVENT_PATH
    ? JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH, 'utf8'))
    : undefined;
  const body = event?.pull_request?.body ?? process.env.PR_BODY ?? '';
  snapshot(process.cwd(), head, directory => loadFragments(join(directory, '.release-notes')));
  if (userVisible(paths) && !added.length && !exempt(body))
    throw new Error(
      'Add a release-note fragment or reviewed Release-Note: none — <reason> declaration.'
    );
}
if (import.meta.main) {
  try {
    const [command, version, previous] = process.argv.slice(2);
    if (command === 'check') check(version, previous);
    else if (command === 'validate') loadFragments();
    else if (command === 'render') {
      const directory = existsSync(`.release-notes/archive/v${version}`)
        ? `.release-notes/archive/v${version}`
        : '.release-notes';
      console.log(render(version, loadFragments(directory), previous));
    } else
      throw new Error(
        'Usage: release-notes.ts validate | check BASE HEAD | render VERSION [PREVIOUS]'
      );
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
