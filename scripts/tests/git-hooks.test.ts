import { afterEach, expect, test } from 'bun:test';
import { execFileSync } from 'node:child_process';
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';
import { classify, pushedUpdates } from '../workflow';

const repo = resolve(import.meta.dir, '../..');
const script = join(repo, 'scripts/workflow.ts');
const roots: string[] = [];
function git(root: string, ...args: string[]) {
  return execFileSync('git', args, {
    cwd: root,
    encoding: 'utf8',
    env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' },
  }).trim();
}
function fixture() {
  const root = mkdtempSync(join(tmpdir(), 'wave-hook-test-'));
  roots.push(root);
  git(root, 'init', '--quiet');
  git(root, 'config', 'user.name', 'Fixture');
  git(root, 'config', 'user.email', 'fixture@example.invalid');
  return root;
}
function invoke(root: string, command: string, args: string[] = [], stdin = '') {
  return Bun.spawnSync(['bun', script, command, ...args], {
    cwd: root,
    stdin: Buffer.from(stdin),
    stdout: 'pipe',
    stderr: 'pipe',
    env: { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1', HUSKY: '' },
  });
}
function commit(root: string) {
  git(root, 'add', '--all');
  git(root, '-c', 'core.hooksPath=/dev/null', 'commit', '--quiet', '-m', 'test: fixture');
  return git(root, 'rev-parse', 'HEAD');
}
afterEach(() => {
  for (const root of roots.splice(0)) rmSync(root, { recursive: true, force: true });
});

test('pre-commit checks staged Rust and preserves partially staged files and index', () => {
  const root = fixture(),
    path = join(root, 'file with spaces.rs');
  writeFileSync(path, 'fn main() {}\n');
  commit(root);
  writeFileSync(path, 'fn main(){println!("staged");}\n');
  git(root, 'add', '--all');
  writeFileSync(path, 'fn main() {\n    println!("working");\n}\n');
  const before = git(root, 'ls-files', '--stage');
  expect(invoke(root, 'pre-commit').exitCode).toBe(1);
  expect(git(root, 'ls-files', '--stage')).toBe(before);
  expect(readFileSync(path, 'utf8')).toContain('working');
  git(root, 'add', '--all');
  writeFileSync(path, 'fn main(){broken unstaged}\n');
  const validIndex = git(root, 'ls-files', '--stage');
  expect(invoke(root, 'pre-commit').exitCode).toBe(0);
  expect(git(root, 'ls-files', '--stage')).toBe(validIndex);
  expect(readFileSync(path, 'utf8')).toContain('broken unstaged');
});

test('Husky install/uninstall is local and idempotent and protects custom settings', () => {
  const root = fixture();
  mkdirSync(join(root, '.husky'));
  symlinkSync(join(repo, 'node_modules'), join(root, 'node_modules'), 'dir');
  expect(invoke(root, 'hooks-install').exitCode).toBe(0);
  expect(git(root, 'config', '--local', '--get', 'core.hooksPath')).toBe('.husky/_');
  expect(existsSync(join(root, '.husky/_/pre-commit'))).toBe(true);
  expect(invoke(root, 'hooks-install').exitCode).toBe(0);
  expect(invoke(root, 'hooks-uninstall').exitCode).toBe(0);
  expect(invoke(root, 'hooks-uninstall').exitCode).toBe(0);
  git(root, 'config', 'core.hooksPath', 'custom-hooks');
  expect(invoke(root, 'hooks-install').exitCode).toBe(1);
  expect(invoke(root, 'hooks-uninstall').exitCode).toBe(1);
  expect(git(root, 'config', '--local', '--get', 'core.hooksPath')).toBe('custom-hooks');
});

test('classification includes deleted, renamed and global inputs', () => {
  expect(classify(['web/deleted.ts', 'docs/renamed.md']).web).toBe(true);
  for (const path of [
    'Cargo.lock',
    'rust-toolchain.toml',
    'bun.lock',
    '.github/workflows/ci.yml',
    'scripts/a.ts',
    'Makefile',
  ])
    expect(classify([path])).toEqual({ rust: true, web: true, tooling: true });
  expect(classify(['docs/example.md'])).toEqual({ rust: false, web: false, tooling: false });
});

test('push parser ignores deleted refs and preserves all other updates', () => {
  const a = 'a'.repeat(40),
    b = 'b'.repeat(40),
    zero = '0'.repeat(40);
  expect(
    pushedUpdates(
      `refs/heads/feature ${a} refs/heads/review ${b}\n(delete) ${zero} refs/heads/old ${b}\nrefs/heads/new ${b} refs/heads/new ${zero}\n`
    )
  ).toHaveLength(2);
  expect(() => pushedUpdates('malformed')).toThrow();
});

test('pre-push checks committed content of every ref and falls back without history', () => {
  const root = fixture();
  mkdirSync(join(root, 'web'));
  writeFileSync(
    join(root, 'Makefile'),
    '.PHONY: fmt lint web-fmt web-lint web-typecheck web-test assets-check hooks-check\nfmt lint web-fmt web-lint web-typecheck web-test assets-check hooks-check:\n\t@test -f committed-only\n'
  );
  writeFileSync(join(root, 'committed-only'), 'yes');
  writeFileSync(join(root, 'web/a.ts'), 'first');
  const a = commit(root);
  writeFileSync(join(root, 'web/a.ts'), 'second');
  const b = commit(root);
  rmSync(join(root, 'committed-only'));
  expect(
    invoke(root, 'pre-push', ['origin'], `refs/heads/feature ${b} refs/heads/review ${a}\n`)
      .exitCode
  ).toBe(0);
  expect(
    invoke(root, 'pre-push', ['origin'], `refs/heads/new ${b} refs/heads/new ${'0'.repeat(40)}\n`)
      .exitCode
  ).toBe(0);
  writeFileSync(
    join(root, 'Makefile'),
    '.PHONY: fmt lint web-fmt web-lint web-typecheck web-test assets-check hooks-check\nfmt lint web-fmt web-lint web-typecheck web-test assets-check hooks-check:\n\t@exit 1\n'
  );
  const c = commit(root);
  expect(
    invoke(
      root,
      'pre-push',
      ['origin'],
      `refs/heads/one ${b} refs/heads/one ${a}\nrefs/heads/two ${c} refs/heads/two ${a}\n`
    ).exitCode
  ).toBe(1);
  expect(
    invoke(root, 'pre-push', ['origin'], `(delete) ${'0'.repeat(40)} refs/heads/old ${a}\n`)
      .exitCode
  ).toBe(0);
});

test('documentation-only staged checks ignore unrelated unstaged dependency changes', () => {
  const root = fixture();
  writeFileSync(join(root, 'package.json'), '{"name":"fixture"}\n');
  writeFileSync(join(root, 'README.md'), 'original\n');
  commit(root);
  mkdirSync(join(root, 'node_modules'));
  writeFileSync(join(root, 'README.md'), 'staged docs\n');
  git(root, 'add', 'README.md');
  writeFileSync(join(root, 'package.json'), '{"name":"unstaged"}\n');
  expect(invoke(root, 'pre-commit').exitCode).toBe(0);
});

test('Husky setup in a configured worktree does not change sibling hook settings', () => {
  const root = fixture();
  writeFileSync(join(root, 'README.md'), 'fixture\n');
  commit(root);
  git(root, 'config', 'extensions.worktreeConfig', 'true');
  const linked = root + '-linked';
  roots.push(linked);
  git(root, 'worktree', 'add', '--quiet', '--detach', linked);
  mkdirSync(join(linked, '.husky'));
  symlinkSync(join(repo, 'node_modules'), join(linked, 'node_modules'), 'dir');
  expect(invoke(linked, 'hooks-install').exitCode).toBe(0);
  expect(git(linked, 'config', '--worktree', '--get', 'core.hooksPath')).toBe('.husky/_');
  expect(() => git(root, 'config', '--local', '--get', 'core.hooksPath')).toThrow();
  expect(invoke(linked, 'hooks-uninstall').exitCode).toBe(0);
});

test('pre-commit typechecks staged TypeScript while preserving invalid unstaged content', () => {
  const root = fixture();
  mkdirSync(join(root, 'web'));
  const packageText = '{"name":"fixture-web","scripts":{"typecheck":"tsc --noEmit"}}\n';
  writeFileSync(join(root, 'web/package.json'), packageText);
  writeFileSync(
    join(root, 'web/tsconfig.json'),
    '{"compilerOptions":{"strict":true,"skipLibCheck":true,"types":[]},"include":["*.ts"]}\n'
  );
  writeFileSync(join(root, 'web/example.ts'), 'const value: string = "valid";\n');
  commit(root);
  symlinkSync(join(repo, 'web/node_modules'), join(root, 'web/node_modules'), 'dir');
  writeFileSync(join(root, 'web/example.ts'), 'const value: string = 123;\n');
  git(root, 'add', 'web/example.ts');
  writeFileSync(join(root, 'web/example.ts'), 'const value: string = "working";\n');
  const indexPath = join(root, '.git/index'),
    before = readFileSync(indexPath);
  expect(invoke(root, 'pre-commit').exitCode).toBe(1);
  expect(readFileSync(indexPath).equals(before)).toBe(true);
  git(root, 'add', 'web/example.ts');
  writeFileSync(join(root, 'web/example.ts'), 'const value: string = 123;\n');
  expect(invoke(root, 'pre-commit').exitCode).toBe(0);
  expect(readFileSync(join(root, 'web/example.ts'), 'utf8')).toContain('123');
});

test('the same local commit pushed against different bases cannot skip the second range', () => {
  const root = fixture();
  writeFileSync(join(root, 'README.md'), 'base\n');
  const base = commit(root);
  mkdirSync(join(root, 'web'));
  writeFileSync(join(root, 'web/example.ts'), 'changed\n');
  writeFileSync(
    join(root, 'Makefile'),
    '.PHONY: fmt lint web-fmt web-lint web-typecheck web-test assets-check hooks-check\nfmt lint web-fmt web-lint web-typecheck web-test assets-check hooks-check:\n\t@exit 1\n'
  );
  const recent = commit(root);
  writeFileSync(join(root, 'README.md'), 'docs only since recent\n');
  const head = commit(root);
  const result = invoke(
    root,
    'pre-push',
    ['origin'],
    `refs/heads/one ${head} refs/heads/one ${recent}\nrefs/heads/two ${head} refs/heads/two ${base}\n`
  );
  expect(result.exitCode).toBe(1);
});

test('missing selected tooling fails with the command identified instead of skipping', () => {
  const root = fixture();
  writeFileSync(join(root, 'example.rs'), 'fn main() {}\n');
  git(root, 'add', 'example.rs');
  mkdirSync(join(root, 'bin'));
  const gitExecutable = execFileSync('which', ['git'], { encoding: 'utf8' }).trim();
  symlinkSync(gitExecutable, join(root, 'bin/git'));
  const result = Bun.spawnSync([process.execPath, script, 'pre-commit'], {
    cwd: root,
    env: {
      ...process.env,
      PATH: join(root, 'bin'),
      GIT_CONFIG_GLOBAL: '/dev/null',
      GIT_CONFIG_NOSYSTEM: '1',
    },
    stdout: 'pipe',
    stderr: 'pipe',
  });
  expect(result.exitCode).toBe(1);
  expect(result.stderr.toString()).toContain('rustfmt');
});
