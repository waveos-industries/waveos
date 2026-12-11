import { expect, test } from 'bun:test';
import {
  parseBunAudit,
  parseCargoAudit,
  assertPatchPaths,
  assertManifestUpdate,
} from '../security-audit';

test('Bun reports distinguish a clean lock, vulnerable packages and unavailable registry', () => {
  expect(parseBunAudit('{}', 0)).toEqual([]);
  expect(
    parseBunAudit(
      JSON.stringify({ lodash: [{ severity: 'high', vulnerable_versions: '<4.17.21' }] }),
      1
    )
  ).toEqual(['lodash']);
  expect(() => parseBunAudit('<html>unavailable</html>', 1)).toThrow();
  expect(() => parseBunAudit('{"error":"unavailable"}', 1)).toThrow();
  expect(() => parseBunAudit('{}', 1)).toThrow();
});

test('full-lock RustSec reports detect optional locked packages and fail closed on errors', () => {
  const clean = JSON.stringify({ vulnerabilities: { found: false, count: 0, list: [] } });
  expect(parseCargoAudit(clean, 0)).toBe(false);
  const vulnerability = {
    advisory: { id: 'RUSTSEC-2026-0185' },
    package: { name: 'quinn-proto', version: '0.11.14' },
  };
  const affected = JSON.stringify({
    vulnerabilities: { found: true, count: 1, list: [vulnerability] },
  });
  expect(parseCargoAudit(affected, 1)).toBe(true);
  expect(() => parseCargoAudit('failed to fetch database', 1)).toThrow();
  expect(() => parseCargoAudit(clean, 1)).toThrow();
  expect(() => parseCargoAudit('{"error":"invalid config"}', 1)).toThrow();
  expect(() =>
    parseCargoAudit('{"vulnerabilities":{"found":false,"count":1,"list":[]}}', 0)
  ).toThrow();
});

test('privileged publisher only accepts dependency data, generated assets and its release fragment', () => {
  expect(() =>
    assertPatchPaths([
      'Cargo.lock',
      'web/bun.lock',
      'crates/wave-daemon/assets/app.js',
      '.release-notes/security-dependencies-aaaaaaaaaaaa.md',
    ])
  ).not.toThrow();
  for (const path of [
    '.github/workflows/ci.yml',
    'scripts/security-audit.ts',
    '.env',
    '../escape',
    'Cargo.toml',
  ])
    expect(() => assertPatchPaths([path])).toThrow();
  expect(() => assertPatchPaths([])).toThrow();
});

test('manifest updates preserve scripts, runtime pins and package sources', () => {
  const before = {
    packageManager: 'bun@1.4.5',
    scripts: { test: 'bun test' },
    dependencies: { example: '1.0.0' },
  };
  expect(() =>
    assertManifestUpdate(before, { ...before, dependencies: { example: '1.0.1' } })
  ).not.toThrow();
  expect(() =>
    assertManifestUpdate(before, { ...before, scripts: { test: 'run something else' } })
  ).toThrow();
  expect(() =>
    assertManifestUpdate(before, {
      ...before,
      dependencies: { example: 'git+https://example.invalid/repo' },
    })
  ).toThrow();
  expect(() =>
    assertManifestUpdate(before, {
      ...before,
      dependencies: { example: '1.0.1', injected: '1.0.0' },
    })
  ).toThrow();
});

test('repair produces a validated data-only patch and never a receipt when verification fails', async () => {
  const { chmodSync, mkdirSync, readFileSync, writeFileSync, existsSync } = await import('node:fs');
  const { join, resolve } = await import('node:path');
  const { execute, temporary } = await import('../workflow');
  const script = resolve(import.meta.dir, '../security-audit.ts');
  for (const fail of [false, true])
    temporary(directory => {
      const root = join(directory, 'repo'),
        bin = join(directory, 'bin');
      mkdirSync(root);
      mkdirSync(bin);
      const files: Record<string, string> = {
        '.gitignore': '.artifacts/\n',
        'package.json': '{"name":"fixture","dependencies":{"example":"1.0.0"}}\n',
        'bun.lock': 'vulnerable\n',
        'web/package.json': '{"name":"fixture-web"}\n',
        'web/bun.lock': 'safe\n',
        'Cargo.lock': 'vulnerable\n',
        'crates/wave-daemon/assets/app.js': 'old\n',
        'crates/wave-daemon/assets/app.css': 'fixture\n',
        'crates/wave-daemon/assets/index.html': 'fixture\n',
      };
      for (const [path, content] of Object.entries(files)) {
        mkdirSync(join(root, path, '..'), { recursive: true });
        writeFileSync(join(root, path), content);
      }
      const git = (...args: string[]) =>
        execute('git', ['-c', 'core.hooksPath=/dev/null', ...args], root)
          .toString()
          .trim();
      git('init', '--quiet');
      git('add', '--all');
      git(
        '-c',
        'user.name=Fixture',
        '-c',
        'user.email=fixture@example.invalid',
        'commit',
        '--quiet',
        '-m',
        'test: fixture'
      );
      const tool = `#!${process.execPath}
import {readFileSync,writeFileSync} from 'node:fs';
import {basename} from 'node:path';
const tool=basename(process.argv[1]),args=process.argv.slice(2);
if(tool==='bun') {
 if(args[0]!=='audit') process.exit(2);
 if(args[1]==='fix') {writeFileSync('bun.lock','safe\\n');const p=JSON.parse(readFileSync('package.json','utf8'));p.dependencies.example='1.0.1';writeFileSync('package.json',JSON.stringify(p));}
 const vulnerable=readFileSync('bun.lock','utf8').includes('vulnerable');
 console.log(JSON.stringify(vulnerable?{example:[{severity:'high',vulnerable_versions:'<1.0.1'}]}:{}));process.exit(vulnerable?1:0);
} else if(tool==='cargo') {
 if(args[0]==='update') {writeFileSync('Cargo.lock','safe\\n');process.exit(0);}
 const vulnerable=readFileSync('Cargo.lock','utf8').includes('vulnerable');
 if(args[0]==='audit') console.log(JSON.stringify({vulnerabilities:{found:vulnerable,count:vulnerable?1:0,list:vulnerable?[{package:{name:'example'}}]:[]}}));
 else if(args[0]==='deny') console.log(JSON.stringify({type:'summary',fields:{advisories:{errors:vulnerable?1:0}}}));
 else process.exit(2);
 process.exit(vulnerable?1:0);
} else if(tool==='make') {
 if(args[0]==='web') writeFileSync('crates/wave-daemon/assets/app.js','rebuilt safely\\n');
 if(args[0]==='verify' && process.env.FIXTURE_FAIL==='true') process.exit(1);
} else process.exit(2);
`;
      for (const name of ['bun', 'cargo', 'make']) {
        writeFileSync(join(bin, name), tool);
        chmodSync(join(bin, name), 0o755);
      }
      const result = Bun.spawnSync([process.execPath, script, 'repair'], {
        cwd: root,
        env: {
          ...process.env,
          PATH: bin + ':' + process.env.PATH,
          FIXTURE_FAIL: String(fail),
          GITHUB_OUTPUT: undefined,
        },
        stdout: 'pipe',
        stderr: 'pipe',
      });
      expect(result.exitCode).toBe(fail ? 1 : 0);
      const receipt = join(root, '.artifacts/security-remediation/receipt.json');
      expect(existsSync(receipt)).toBe(!fail);
      if (!fail) {
        const value = JSON.parse(readFileSync(receipt, 'utf8'));
        expect(value.verified).toBe(true);
        expect(value.files).toContain('Cargo.lock');
        expect(value.files).toContain('package.json');
        const patch = readFileSync(join(root, '.artifacts/security-remediation/fix.patch'), 'utf8');
        expect(patch).toContain('+safe');
        expect(patch).toContain('security-dependencies-');
      }
    });
});

test('automatic manifest corrections cannot cross a major or pre-1.0 minor boundary', () => {
  expect(() =>
    assertManifestUpdate(
      { dependencies: { example: '1.0.0' } },
      { dependencies: { example: '2.0.0' } }
    )
  ).toThrow();
  expect(() =>
    assertManifestUpdate(
      { dependencies: { example: '0.1.0' } },
      { dependencies: { example: '0.2.0' } }
    )
  ).toThrow();
});

test('a forged receipt cannot make the privileged publisher apply a workflow patch', async () => {
  const { mkdirSync, writeFileSync, existsSync } = await import('node:fs');
  const { join, resolve } = await import('node:path');
  const { execute, temporary } = await import('../workflow');
  const script = resolve(import.meta.dir, '../security-audit.ts');
  temporary(root => {
    mkdirSync(join(root, 'web'));
    writeFileSync(join(root, '.gitignore'), '.artifacts/\n');
    writeFileSync(join(root, 'package.json'), '{"name":"fixture"}\n');
    writeFileSync(join(root, 'web/package.json'), '{"name":"fixture-web"}\n');
    writeFileSync(join(root, 'bun.lock'), 'fixture\n');
    const git = (...args: string[]) =>
      execute('git', ['-c', 'core.hooksPath=/dev/null', ...args], root)
        .toString()
        .trim();
    git('init', '--quiet');
    git('add', '--all');
    git(
      '-c',
      'user.name=Fixture',
      '-c',
      'user.email=fixture@example.invalid',
      'commit',
      '--quiet',
      '-m',
      'test: fixture'
    );
    const patch =
      'diff --git a/.github/workflows/injected.yml b/.github/workflows/injected.yml\nnew file mode 100644\n--- /dev/null\n+++ b/.github/workflows/injected.yml\n@@ -0,0 +1 @@\n+name: injected\n';
    mkdirSync(join(root, '.artifacts/security-remediation'), { recursive: true });
    writeFileSync(join(root, '.artifacts/security-remediation/fix.patch'), patch);
    writeFileSync(
      join(root, '.artifacts/security-remediation/receipt.json'),
      JSON.stringify({
        base: git('rev-parse', 'HEAD'),
        digest: new Bun.CryptoHasher('sha256').update(patch).digest('hex'),
        files: ['bun.lock'],
        verified: true,
      })
    );
    const result = Bun.spawnSync([process.execPath, script, 'publish'], {
      cwd: root,
      env: {
        ...process.env,
        GITHUB_REPOSITORY: 'fixture/repo',
        GITHUB_REF: 'refs/heads/main',
        GITHUB_EVENT_NAME: 'schedule',
      },
      stdout: 'pipe',
      stderr: 'pipe',
    });
    expect(result.exitCode).toBe(1);
    expect(existsSync(join(root, '.github/workflows/injected.yml'))).toBe(false);
  });
});

test('verified patch publication creates an unsigned-message proposal and explicitly dispatches CI', async () => {
  const { chmodSync, mkdirSync, writeFileSync, readFileSync } = await import('node:fs');
  const { join, resolve } = await import('node:path');
  const { execute, temporary } = await import('../workflow');
  const script = resolve(import.meta.dir, '../security-audit.ts');
  temporary(directory => {
    const root = join(directory, 'repo'),
      bin = join(directory, 'bin');
    mkdirSync(root);
    mkdirSync(bin);
    mkdirSync(join(root, 'web'));
    writeFileSync(join(root, '.gitignore'), '.artifacts/\n');
    writeFileSync(join(root, 'package.json'), '{"name":"fixture"}\n');
    writeFileSync(join(root, 'web/package.json'), '{"name":"fixture-web"}\n');
    writeFileSync(join(root, 'bun.lock'), 'old\n');
    const git = (...args: string[]) =>
      execute('git', ['-c', 'core.hooksPath=/dev/null', ...args], root)
        .toString()
        .trim();
    git('init', '--quiet');
    git('add', '--all');
    git(
      '-c',
      'user.name=Fixture',
      '-c',
      'user.email=fixture@example.invalid',
      'commit',
      '--quiet',
      '-m',
      'test: fixture'
    );
    const base = git('rev-parse', 'HEAD');
    writeFileSync(join(root, 'bun.lock'), 'fixed\n');
    const patch = execute('git', ['diff', '--binary', 'HEAD'], root).toString();
    writeFileSync(join(root, 'bun.lock'), 'old\n');
    git('update-index', '--refresh');
    mkdirSync(join(root, '.artifacts/security-remediation'), { recursive: true });
    writeFileSync(join(root, '.artifacts/security-remediation/fix.patch'), patch);
    writeFileSync(
      join(root, '.artifacts/security-remediation/receipt.json'),
      JSON.stringify({
        base,
        digest: new Bun.CryptoHasher('sha256').update(patch).digest('hex'),
        files: ['bun.lock'],
        verified: true,
      })
    );
    const statePath = join(directory, 'state.json');
    writeFileSync(statePath, JSON.stringify({ commits: [], refs: [], prs: [], dispatches: [] }));
    writeFileSync(
      join(bin, 'gh'),
      `#!${process.execPath}
import {readFileSync,writeFileSync} from 'node:fs';
const args=process.argv.slice(2),method=args[args.indexOf('--method')+1],path=args[args.indexOf('--method')+2];
const data=args.includes('--input')?JSON.parse(readFileSync(0,'utf8')):null;
const file=process.env.FIXTURE_STATE,state=JSON.parse(readFileSync(file,'utf8'));let response;
if(method==='GET' && path.includes('/pulls?')) response=[];
else if(method==='GET' && path.includes('/git/commits/')) response={tree:{sha:'base-tree'}};
else if(method==='GET' && path.includes('/git/ref/')) {console.log(JSON.stringify({status:404}));process.exit(1);}
else if(path.endsWith('/git/blobs')) response={sha:'blob'};
else if(path.endsWith('/git/trees')) response={sha:'updated-tree'};
else if(path.endsWith('/git/commits')) {state.commits.push(data);response={sha:'updated-commit'};}
else if(path.endsWith('/git/refs')) {state.refs.push(data);response={};}
else if(path.endsWith('/pulls')) {state.prs.push(data);response={html_url:'https://github.com/fixture/repo/pull/1'};}
else if(path.endsWith('/dispatches')) {state.dispatches.push(data);response=null;}
else process.exit(2);
writeFileSync(file,JSON.stringify(state));if(response!==null) console.log(JSON.stringify(response));
`
    );
    chmodSync(join(bin, 'gh'), 0o755);
    const result = Bun.spawnSync([process.execPath, script, 'publish'], {
      cwd: root,
      env: {
        ...process.env,
        PATH: bin + ':' + process.env.PATH,
        FIXTURE_STATE: statePath,
        GITHUB_REPOSITORY: 'fixture/repo',
        GITHUB_REF: 'refs/heads/main',
        GITHUB_EVENT_NAME: 'schedule',
        GITHUB_RUN_ID: '1',
      },
      stdout: 'pipe',
      stderr: 'pipe',
    });
    expect(result.exitCode).toBe(0);
    const state = JSON.parse(readFileSync(statePath, 'utf8'));
    expect(state.commits).toHaveLength(1);
    expect(state.commits[0].message).toBe('fix: apply audited dependency security updates');
    expect(state.commits[0].parents).toEqual([base]);
    expect(state.prs).toHaveLength(1);
    expect(state.prs[0].base).toBe('main');
    expect(state.dispatches).toEqual([{ ref: state.prs[0].head }]);
    expect(state.refs[0].sha).toBe('updated-commit');
  });
});
