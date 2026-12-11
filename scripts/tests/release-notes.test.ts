import { afterEach, expect, test } from 'bun:test';
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

const script = resolve(import.meta.dir, '../release-notes.ts');
const roots: string[] = [];
function fixture() {
  const root = mkdtempSync(join(tmpdir(), 'wave-notes-'));
  roots.push(root);
  mkdirSync(join(root, '.release-notes'));
  return root;
}
function fixtureEnv(extra: Record<string, string> = {}) {
  const env = { ...process.env, ...extra };
  delete env.GITHUB_EVENT_PATH;
  return env;
}
function invoke(root: string, ...args: string[]) {
  return Bun.spawnSync(['bun', script, ...args], {
    cwd: root,
    env: fixtureEnv(),
    stdout: 'pipe',
    stderr: 'pipe',
  });
}
function fragment(root: string, name = 'example', type = 'feature', migration = '') {
  writeFileSync(
    join(root, `.release-notes/${name}.md`),
    `---\ntitle: Example\ntype: ${type}\n${migration ? `migration: ${migration}\n` : ''}---\n\nUser-visible behavior.\n`
  );
}
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

test('valid fragments render deterministically without mutating input', () => {
  const root = fixture();
  fragment(root, 'z-last');
  fragment(root, 'a-first', 'fix');
  const before = readFileSync(join(root, '.release-notes/z-last.md'), 'utf8');
  const first = invoke(root, 'render', '0.2.0'),
    second = invoke(root, 'render', '0.2.0');
  expect(first.exitCode).toBe(0);
  expect(first.stdout.toString()).toBe(second.stdout.toString());
  expect(first.stdout.toString()).toContain('## 0.2.0');
  expect(first.stdout.toString().indexOf('a-first')).toBeLessThan(
    first.stdout.toString().indexOf('z-last')
  );
  expect(readFileSync(join(root, '.release-notes/z-last.md'), 'utf8')).toBe(before);
});

test('invalid metadata, empty body and missing migration fail', () => {
  const root = fixture();
  for (const invalid of [
    '---\ntitle: X\ntype: unknown\n---\nBody',
    '---\ntitle: X\ntype: fix\n---\n',
    '---\ntitle: X\ntitle: Duplicate\ntype: fix\n---\nBody',
    '---\ntitle: X\ntype: breaking\n---\nBody',
  ]) {
    writeFileSync(join(root, '.release-notes/x.md'), invalid);
    expect(invoke(root, 'validate').exitCode).toBe(1);
  }
});

test('breaking notes reject patch releases and require the pre-1.0 minor bump', () => {
  const root = fixture();
  fragment(root, 'breaking', 'breaking', 'Update your configuration.');
  expect(invoke(root, 'render', '0.1.1', '0.1.0').exitCode).toBe(1);
  expect(invoke(root, 'render', '0.2.0', '0.1.0').exitCode).toBe(0);
  expect(invoke(root, 'render', '1.2.1', '1.2.0').exitCode).toBe(1);
  expect(invoke(root, 'render', '2.0.0', '1.2.0').exitCode).toBe(0);
});

test('duplicate fragment identities cannot be rendered', async () => {
  const { parseFragment, render } = await import('../release-notes');
  const note = parseFragment('same', '---\ntitle: Example\ntype: fix\n---\nBody');
  expect(() => render('0.1.0', [note, note])).toThrow('Duplicate');
});

test('release-note exemptions require a reason and external text is never executable', async () => {
  const { exempt, userVisible } = await import('../release-notes');
  expect(exempt('Release-Note: none — internal refactor with unchanged behavior')).toBe(true);
  expect(exempt('Release-Note: none')).toBe(false);
  expect(exempt('Release-Note: none — ')).toBe(false);
  expect(exempt('Release-Note: none — $(touch /not-executed)')).toBe(true);
  expect(userVisible(['docs/guide.md', '.github/workflows/ci.yml'])).toBe(false);
  expect(userVisible(['crates/wave-core/src/engine.rs'])).toBe(true);
});

test('PR range policy reads the proposed commit and requires a newly added fragment', async () => {
  const { execFileSync } = await import('node:child_process');
  const root = fixture();
  const git = (...args: string[]) =>
    execFileSync('git', args, {
      cwd: root,
      encoding: 'utf8',
      env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
    }).trim();
  git('init', '--quiet');
  git('config', 'user.name', 'Fixture');
  git('config', 'user.email', 'fixture@example.invalid');
  mkdirSync(join(root, 'crates'));
  writeFileSync(join(root, 'crates/example.rs'), 'old');
  git('add', '--all');
  git('commit', '--quiet', '-m', 'test: fixture');
  const base = git('rev-parse', 'HEAD');
  writeFileSync(join(root, 'crates/example.rs'), 'new');
  git('add', '--all');
  git('commit', '--quiet', '-m', 'fix: fixture');
  const missing = git('rev-parse', 'HEAD');
  expect(invoke(root, 'check', base, missing).exitCode).toBe(1);
  fragment(root);
  git('add', '--all');
  git('commit', '--quiet', '-m', 'docs: fragment');
  const valid = git('rev-parse', 'HEAD');
  writeFileSync(join(root, '.release-notes/example.md'), 'invalid unstaged work');
  expect(invoke(root, 'check', base, valid).exitCode).toBe(0);
  const exempt = Bun.spawnSync(['bun', script, 'check', base, missing], {
    cwd: root,
    env: fixtureEnv({ PR_BODY: 'Release-Note: none — $(echo harmless text)' }),
    stdout: 'pipe',
    stderr: 'pipe',
  });
  expect(exempt.exitCode).toBe(0);
});

test('docs-only PRs are compared from merge-base when main has advanced', async () => {
  const { execFileSync } = await import('node:child_process');
  const root = fixture();
  const git = (...args: string[]) =>
    execFileSync('git', args, {
      cwd: root,
      encoding: 'utf8',
      env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
    }).trim();
  git('init', '--quiet');
  git('config', 'user.name', 'Fixture');
  git('config', 'user.email', 'fixture@example.invalid');
  writeFileSync(join(root, 'README.md'), 'base');
  git('add', '--all');
  git('commit', '--quiet', '-m', 'docs: base');
  const common = git('rev-parse', 'HEAD');
  mkdirSync(join(root, 'crates'));
  writeFileSync(join(root, 'crates/new.rs'), 'main change');
  git('add', '--all');
  git('commit', '--quiet', '-m', 'feat: main');
  const main = git('rev-parse', 'HEAD');
  git('checkout', '--quiet', '--detach', common);
  writeFileSync(join(root, 'README.md'), 'docs-only branch');
  git('add', '--all');
  git('commit', '--quiet', '-m', 'docs: update');
  const head = git('rev-parse', 'HEAD');
  expect(invoke(root, 'check', main, head).exitCode).toBe(0);
});
