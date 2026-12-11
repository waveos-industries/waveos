import { execFileSync } from 'node:child_process';
import {
  existsSync,
  lstatSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  symlinkSync,
} from 'node:fs';
import { tmpdir } from 'node:os';
import { join, resolve } from 'node:path';

export function execute(
  command: string,
  args: string[],
  cwd = process.cwd(),
  input?: string | Uint8Array
): Buffer {
  return execFileSync(command, args, {
    cwd,
    input,
    timeout: 900_000,
    maxBuffer: 256 * 1024 * 1024,
    stdio: ['pipe', 'pipe', 'pipe'],
  });
}
export function git(args: string[], cwd = process.cwd()): string {
  return execute('git', args, cwd).toString().trimEnd();
}
export function root(): string {
  return git(['rev-parse', '--show-toplevel']);
}
export function run(command: string, args: string[], cwd = process.cwd()): void {
  execFileSync(command, args, { cwd, timeout: 900_000, stdio: 'inherit' });
}
export function temporary<T>(action: (directory: string) => T): T {
  const directory = mkdtempSync(join(tmpdir(), 'wave-workflow-'));
  try {
    return action(directory);
  } finally {
    rmSync(directory, { recursive: true, force: true });
  }
}
function inventory(directory: string, prefix = ''): string[] {
  return readdirSync(directory)
    .sort()
    .flatMap(name => {
      const relative = prefix + name;
      const stat = lstatSync(join(directory, name));
      if (stat.isSymbolicLink()) throw new Error(`Asset symlink is forbidden: ${relative}`);
      return stat.isDirectory() ? inventory(join(directory, name), relative + '/') : [relative];
    });
}
export function compareAssets(expected: string, actual: string): void {
  const files = inventory(expected);
  if (JSON.stringify(files) !== JSON.stringify(inventory(actual)))
    throw new Error('Embedded asset inventory differs; run make web and review generated assets.');
  for (const file of files)
    if (!readFileSync(join(expected, file)).equals(readFileSync(join(actual, file))))
      throw new Error(`Embedded asset differs: ${file}; run make web and review it.`);
}
export function validateMessage(message: string, ordinaryOnly = false): void {
  if (/^(?:co-authored-by|signed-off-by)\s*:|generated\s+(?:with|by)|🤖/im.test(message))
    throw new Error('Commit attribution/signature is not permitted.');
  const first = message.split(/\r?\n/, 1)[0] ?? '';
  if (
    !ordinaryOnly &&
    /^(?:Merge (?:branch|pull request|remote-tracking branch) .+|Revert ".+"|(?:fixup|squash|amend)! .+)$/.test(
      first
    )
  )
    return;
  if (!/^(?:feat|fix|refactor|perf|docs|test|build|ci|chore|revert): \S.*$/.test(first))
    throw new Error(
      'Use type: subject (feat, fix, refactor, perf, docs, test, build, ci, chore, revert).'
    );
}
export function classify(paths: string[]): { rust: boolean; web: boolean; tooling: boolean } {
  const broad = paths.some(
    p =>
      /^(?:Cargo\.(?:toml|lock)|rust-toolchain\.toml|Makefile|package\.json|bun\.lock|deny\.toml|\.oxlintrc\.json|\.oxfmtrc\.json|\.commitlintrc\.yaml|knip\.json|\.bun-version)$/.test(
        p
      ) || /^(?:scripts\/|\.github\/|\.husky\/)/.test(p)
  );
  return {
    rust:
      broad ||
      paths.some(p => p.startsWith('crates/') && !p.startsWith('crates/wave-daemon/assets/')),
    web: broad || paths.some(p => /^(?:web\/|crates\/wave-daemon\/assets\/)/.test(p)),
    tooling: broad,
  };
}
function cleanGitEnvironment<T>(action: () => T): T {
  const saved = Object.fromEntries(
    Object.entries(process.env).filter(([key]) => key.startsWith('GIT_'))
  );
  for (const key of Object.keys(saved)) delete process.env[key];
  try {
    return action();
  } finally {
    Object.assign(process.env, saved);
  }
}
function linkDependencies(source: string, target: string, scope: 'web' | 'all'): void {
  for (const prefix of scope === 'web' ? ['web'] : ['', 'web']) {
    const from = join(source, prefix, 'node_modules');
    if (!existsSync(from) || !existsSync(join(target, prefix, 'package.json'))) continue;
    for (const file of ['package.json', 'bun.lock']) {
      const a = join(source, prefix, file),
        b = join(target, prefix, file);
      if (
        existsSync(a) !== existsSync(b) ||
        (existsSync(a) && !readFileSync(a).equals(readFileSync(b)))
      )
        throw new Error(
          `Dependencies differ from snapshot (${prefix}/${file}); verify that commit separately. Explicit bypass: HUSKY=0. CI remains authoritative.`
        );
    }
    symlinkSync(from, join(target, prefix, 'node_modules'), 'dir');
  }
}
export function snapshot<T>(
  source: string,
  revision: string | undefined,
  action: (directory: string) => T,
  dependencies: 'none' | 'web' | 'all' = 'none'
): T {
  return temporary(directory => {
    if (revision)
      execute(
        'tar',
        ['-xf', '-', '-C', directory],
        source,
        execute('git', ['archive', '--format=tar', revision], source)
      );
    else execute('git', ['checkout-index', '--all', `--prefix=${directory}/`], source);
    return cleanGitEnvironment(() => {
      if (dependencies !== 'none') linkDependencies(source, directory, dependencies);
      run('git', ['init', '--quiet', directory]);
      run('git', ['-C', directory, 'add', '--all']);
      return action(directory);
    });
  });
}
function preCommit(): void {
  const source = root();
  const paths = execute(
    'git',
    ['diff', '--cached', '--name-only', '--no-renames', '-z', '--diff-filter=ACMRD'],
    source
  )
    .toString()
    .split('\0')
    .filter(Boolean);
  execute('git', ['diff', '--cached', '--check'], source);
  if (!paths.length) return;
  const checkWeb = paths.some(p => /^(?:web\/.*\.(?:tsx?|json)|web\/bun\.lock)$/.test(p));
  const checkFormat = paths.filter(p =>
    /^(?:web|scripts)\/.*\.(?:tsx?|jsx?|css|html|json)$/.test(p)
  );
  const checkLint = paths.filter(p => /^(?:web|scripts)\/.*\.(?:tsx?|jsx?)$/.test(p));
  const needsRootDeps =
    (checkFormat.length > 0 || checkLint.length > 0) && existsSync(join(source, 'node_modules'));
  snapshot(
    source,
    undefined,
    directory => {
      for (const file of paths.filter(p => p.endsWith('.rs') && existsSync(join(directory, p))))
        run(
          'rustfmt',
          ['--check', '--edition', '2024', '--config', 'skip_children=true', join(directory, file)],
          directory
        );
      const existingFormat = checkFormat.filter(p => existsSync(join(directory, p)));
      if (existingFormat.length && existsSync(join(directory, 'node_modules/.bin/oxfmt')))
        run('bunx', ['--no-install', 'oxfmt', '--check', ...existingFormat], directory);
      const existingLint = checkLint.filter(p => existsSync(join(directory, p)));
      if (existingLint.length && existsSync(join(directory, 'node_modules/.bin/oxlint')))
        run('bunx', ['--no-install', 'oxlint', '--deny-warnings', ...existingLint], directory);
      if (checkWeb) run('bun', ['run', '--cwd', 'web', 'typecheck'], directory);
      if (existsSync(join(directory, 'scripts/release-notes.ts')))
        run('bun', ['scripts/release-notes.ts', 'validate'], directory);
    },
    needsRootDeps ? 'all' : checkWeb ? 'web' : 'none'
  );
}
export function pushedUpdates(
  input: string
): { local: string; remote: string; remoteRef: string }[] {
  return input
    .split('\n')
    .filter(Boolean)
    .flatMap(line => {
      const fields = line.trim().split(/\s+/);
      if (
        fields.length !== 4 ||
        !/^[a-f0-9]{40,64}$/.test(fields[1]) ||
        !/^[a-f0-9]{40,64}$/.test(fields[3])
      )
        throw new Error('Malformed pre-push update.');
      return /^0+$/.test(fields[1])
        ? []
        : [{ local: fields[1], remote: fields[3], remoteRef: fields[2] }];
    });
}
function prePush(remoteName: string, input: string): void {
  const source = root(),
    seen = new Set<string>();
  for (const update of pushedUpdates(input)) {
    const range = `${update.local}:${update.remote}`;
    if (seen.has(range)) continue;
    seen.add(range);
    let base: string | undefined;
    try {
      let remote = update.remote;
      if (/^0+$/.test(remote))
        remote = git(['symbolic-ref', `refs/remotes/${remoteName}/HEAD`], source);
      base = git(['merge-base', update.local, remote], source);
    } catch {
      base = undefined;
    }
    const paths = base
      ? execute('git', ['diff', '--name-only', '--no-renames', '-z', base, update.local], source)
          .toString()
          .split('\0')
          .filter(Boolean)
      : [];
    const selected = base ? classify(paths) : { rust: true, web: true, tooling: true };
    if (!base) console.error('pre-push: no trustworthy base; full checks without fetching.');
    if (!Object.values(selected).some(Boolean)) continue;
    snapshot(
      source,
      update.local,
      directory =>
        run(
          'make',
          [
            ...(selected.rust ? ['fmt', 'lint'] : []),
            ...(selected.web
              ? ['web-fmt', 'web-lint', 'web-typecheck', 'web-test', 'assets-check']
              : []),
            ...(selected.tooling ? ['hooks-check'] : []),
          ],
          directory
        ),
      selected.tooling || selected.web ? 'all' : 'none'
    );
  }
}
function installHooks(uninstall: boolean): void {
  const directory = root();
  let worktreeConfig = false;
  try {
    worktreeConfig =
      git(['config', '--local', '--get', 'extensions.worktreeConfig'], directory) === 'true';
  } catch {}
  const worktrees = git(['worktree', 'list', '--porcelain'], directory)
    .split('\n')
    .filter(line => line.startsWith('worktree '));
  if (worktrees.length > 1 && !worktreeConfig)
    throw new Error(
      'Enable extensions.worktreeConfig explicitly before installing hooks in a shared worktree repository.'
    );
  const scope = worktreeConfig ? '--worktree' : '--local';
  let current = '';
  try {
    current = git(['config', scope, '--get', 'core.hooksPath'], directory);
  } catch {}
  if (current && current !== '.husky/_')
    throw new Error('Custom local core.hooksPath exists; obtain approval before replacing it.');
  if (uninstall) {
    if (current === '.husky/_')
      execute('git', ['config', scope, '--unset', 'core.hooksPath'], directory);
    return;
  }
  let inherited = '';
  try {
    inherited = git(['config', '--get', 'core.hooksPath'], directory);
  } catch {}
  if (!current && inherited && inherited !== '.husky/_')
    throw new Error('Inherited core.hooksPath exists; obtain approval before overriding it.');
  const previous = process.env.GIT_CONFIG;
  if (worktreeConfig)
    process.env.GIT_CONFIG = resolve(
      directory,
      git(['rev-parse', '--git-path', 'config.worktree'], directory)
    );
  try {
    run('bun', ['node_modules/husky/bin.js', '.husky'], directory);
  } finally {
    if (previous === undefined) delete process.env.GIT_CONFIG;
    else process.env.GIT_CONFIG = previous;
  }
  if (git(['config', scope, '--get', 'core.hooksPath'], directory) !== '.husky/_')
    throw new Error('Husky did not install; check HUSKY and local Git permissions.');
}
export function gate(results: Record<string, { result: string }>): void {
  if (
    JSON.stringify(Object.keys(results).sort()) !== JSON.stringify(['rust', 'security', 'web']) ||
    Object.values(results).some(job => job.result !== 'success')
  )
    throw new Error('A required job failed, was canceled or was skipped.');
}
if (import.meta.main) {
  try {
    const [command, ...args] = process.argv.slice(2);
    switch (command) {
      case 'toolchain': {
        const expected = JSON.parse(readFileSync('package.json', 'utf8')).packageManager;
        if (`bun@${Bun.version}` !== expected)
          throw new Error(`Use ${expected}; found bun@${Bun.version}.`);
        break;
      }
      case 'compare-assets':
        compareAssets(resolve(args[0]), resolve(args[1]));
        break;
      case 'assets-check':
        temporary(directory => {
          run('bun', ['run', '--cwd', 'web', 'build', '--outdir', directory]);
          compareAssets('crates/wave-daemon/assets', directory);
        });
        break;
      case 'commit-message':
        validateMessage(readFileSync(args[0], 'utf8'));
        break;
      case 'pr-title':
        validateMessage(
          JSON.parse(readFileSync(process.env.GITHUB_EVENT_PATH!, 'utf8')).pull_request.title,
          true
        );
        break;
      case 'pre-commit':
        preCommit();
        break;
      case 'pre-push':
        prePush(args[0], readFileSync(0, 'utf8'));
        break;
      case 'hooks-install':
        installHooks(false);
        break;
      case 'hooks-uninstall':
        installHooks(true);
        break;
      case 'ci-gate':
        gate(JSON.parse(readFileSync(args[0], 'utf8')));
        break;
      default:
        throw new Error(`Unknown workflow command: ${command}`);
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
