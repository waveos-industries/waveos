import { lstatSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { execute, git, run } from './workflow';

type Report = { base: string; root: string[]; web: string[]; cargo: boolean; vulnerable: boolean };
type Receipt = { base: string; digest: string; files: string[]; verified: boolean };
const auditDirectory = '.artifacts/security-audit';
const repairDirectory = '.artifacts/security-remediation';
const manifests = ['package.json', 'web/package.json'];
const dataPaths = [
  'Cargo.lock',
  'package.json',
  'bun.lock',
  'web/package.json',
  'web/bun.lock',
  'crates/wave-daemon/assets/app.js',
  'crates/wave-daemon/assets/app.css',
  'crates/wave-daemon/assets/index.html',
];
function hash(data: string): string {
  return new Bun.CryptoHasher('sha256').update(data).digest('hex');
}
export function parseBunAudit(text: string, status: number): string[] {
  const report = JSON.parse(text);
  if (!report || typeof report !== 'object' || Array.isArray(report))
    throw new Error('Invalid Bun audit response.');
  const packages = Object.entries(report).map(([name, advisories]) => {
    if (
      !Array.isArray(advisories) ||
      !advisories.length ||
      advisories.some(
        advisory =>
          !['low', 'moderate', 'high', 'critical'].includes(advisory.severity) ||
          typeof advisory.vulnerable_versions !== 'string'
      )
    )
      throw new Error('Registry response is not an advisory report.');
    return name;
  });
  if (status !== 0 && !packages.length)
    throw new Error('Bun audit failed without an advisory report.');
  return packages.sort();
}
export function parseCargoAudit(text: string, status: number): boolean {
  const report = JSON.parse(text);
  const vulnerabilities = report?.vulnerabilities;
  if (
    !vulnerabilities ||
    typeof vulnerabilities.found !== 'boolean' ||
    !Array.isArray(vulnerabilities.list) ||
    vulnerabilities.count !== vulnerabilities.list.length ||
    vulnerabilities.found !== vulnerabilities.list.length > 0
  )
    throw new Error('Full-lock RustSec audit did not produce a complete report.');
  if (status !== 0 && !vulnerabilities.found)
    throw new Error('RustSec audit failed without vulnerability diagnostics.');
  return vulnerabilities.found;
}
export function assertPatchPaths(paths: string[]): void {
  if (
    !paths.length ||
    paths.some(
      path =>
        !dataPaths.includes(path) &&
        !/^\.release-notes\/security-dependencies-[a-f0-9]{12}\.md$/.test(path)
    )
  )
    throw new Error('Security remediation contains an empty or forbidden change set.');
}
export function assertManifestUpdate(
  before: Record<string, any>,
  after: Record<string, any>
): void {
  const fields = [
    'dependencies',
    'devDependencies',
    'optionalDependencies',
    'peerDependencies',
    'overrides',
  ];
  const strip = (value: Record<string, any>) =>
    Object.fromEntries(Object.entries(value).filter(([key]) => !fields.includes(key)));
  if (JSON.stringify(strip(before)) !== JSON.stringify(strip(after)))
    throw new Error('Security update changed non-dependency manifest settings.');
  for (const field of fields) {
    const oldValues = before[field] ?? {},
      newValues = after[field] ?? {};
    if (
      JSON.stringify(Object.keys(oldValues).sort()) !==
      JSON.stringify(Object.keys(newValues).sort())
    )
      throw new Error('Security update added or removed dependency declarations.');
    for (const [name, version] of Object.entries(newValues)) {
      if (version === oldValues[name]) continue;
      const pattern = /^[~^]?(\d+)\.(\d+)\.(\d+)(?:-[\w.-]+)?$/;
      const oldVersion =
        typeof oldValues[name] === 'string' ? oldValues[name].match(pattern) : null;
      const nextVersion = typeof version === 'string' ? version.match(pattern) : null;
      if (!oldVersion || !nextVersion)
        throw new Error('Security update introduced a non-version dependency source.');
      if (
        oldVersion[1] !== nextVersion[1] ||
        (oldVersion[1] === '0' && oldVersion[2] !== nextVersion[2])
      )
        throw new Error('Automatic security updates cannot cross a breaking version boundary.');
    }
  }
}
function audit(command: string[], directory = process.cwd()) {
  const result = Bun.spawnSync(command, {
    cwd: directory,
    stdout: 'pipe',
    stderr: 'pipe',
    timeout: 180_000,
  });
  if (result.signalCode || result.exitCode === null)
    throw new Error('Audit command did not complete.');
  return {
    status: result.exitCode,
    stdout: result.stdout.toString(),
    stderr: result.stderr.toString(),
  };
}
function output(name: string, value: string) {
  if (process.env.GITHUB_OUTPUT)
    writeFileSync(process.env.GITHUB_OUTPUT, `${name}=${value}\n`, { flag: 'a' });
}
export function scan(): Report {
  const root = audit(['bun', 'audit', '--json']);
  const web = audit(['bun', 'audit', '--json'], resolve('web'));
  const cargo = audit(['cargo', 'audit', '--file', 'Cargo.lock', '--json']);
  const report: Report = {
    base: git(['rev-parse', 'HEAD']),
    root: parseBunAudit(root.stdout, root.status),
    web: parseBunAudit(web.stdout, web.status),
    cargo: parseCargoAudit(cargo.stdout, cargo.status),
    vulnerable: false,
  };
  report.vulnerable = !!(report.root.length || report.web.length || report.cargo);
  mkdirSync(auditDirectory, { recursive: true });
  writeFileSync(join(auditDirectory, 'report.json'), JSON.stringify(report, null, 2) + '\n');
  output('vulnerable', String(report.vulnerable));
  console.log(JSON.stringify(report));
  return report;
}
function changed(): string[] {
  return execute('git', ['diff', 'HEAD', '--name-only', '--no-renames', '-z'])
    .toString()
    .split('\0')
    .filter(Boolean)
    .sort();
}
function repair(): void {
  if (git(['status', '--porcelain']))
    throw new Error('Repair requires an initially clean disposable checkout.');
  const before = Object.fromEntries(
    manifests.map(path => [path, JSON.parse(readFileSync(path, 'utf8'))])
  );
  const report = scan();
  output('changed', 'false');
  if (!report.vulnerable) return;
  if (report.root.length) run('bun', ['audit', 'fix', '--ignore-scripts']);
  if (report.web.length) run('bun', ['audit', 'fix', '--ignore-scripts'], resolve('web'));
  if (report.cargo) run('cargo', ['update']);
  if (scan().vulnerable)
    throw new Error(
      'No fully safe update within existing constraints; manual remediation is required.'
    );
  for (const path of manifests)
    assertManifestUpdate(before[path], JSON.parse(readFileSync(path, 'utf8')));
  if (
    !changed().some(path => ['Cargo.lock', ...manifests, 'bun.lock', 'web/bun.lock'].includes(path))
  )
    return;
  run('make', ['web']);
  const fragment = `.release-notes/security-dependencies-${report.base.slice(0, 12)}.md`;
  mkdirSync('.release-notes', { recursive: true });
  writeFileSync(
    fragment,
    '---\ntitle: Update dependencies affected by security advisories\ntype: fix\n---\n\nDependency updates address advisories detected by the scheduled Bun and RustSec audits. The updated lockfiles passed the complete validation suite before this proposal was created.\n'
  );
  run('make', ['verify']);
  run('cargo', ['deny', 'check', 'advisories', 'bans', 'licenses', 'sources']);
  if (scan().vulnerable) throw new Error('Advisories remain after verification.');
  execute('git', ['add', '--', ...dataPaths, fragment]);
  const files = changed();
  assertPatchPaths(files);
  const patch = execute('git', ['diff', '--binary', 'HEAD', '--', ...files]).toString();
  mkdirSync(repairDirectory, { recursive: true });
  writeFileSync(join(repairDirectory, 'fix.patch'), patch);
  const receipt: Receipt = { base: report.base, digest: hash(patch), files, verified: true };
  writeFileSync(join(repairDirectory, 'receipt.json'), JSON.stringify(receipt, null, 2) + '\n');
  output('changed', 'true');
}
function api(method: string, path: string, data?: unknown, optional = false): any {
  const args = ['api', '--method', method, path, ...(data === undefined ? [] : ['--input', '-'])];
  const result = Bun.spawnSync(['gh', ...args], {
    stdin: data === undefined ? undefined : Buffer.from(JSON.stringify(data)),
    stdout: 'pipe',
    stderr: 'pipe',
    timeout: 60_000,
  });
  const text = result.stdout.toString();
  if (result.exitCode !== 0) {
    if (optional) {
      try {
        if (JSON.parse(text).status === 404) return null;
      } catch {}
    }
    throw new Error(`GitHub request failed (${method} ${path}): ${result.stderr.toString()}`);
  }
  return text.trim() ? JSON.parse(text) : null;
}
function publish(directory: string): void {
  const repo = process.env.GITHUB_REPOSITORY;
  if (
    !repo ||
    !/^[\w.-]+\/[\w.-]+$/.test(repo) ||
    process.env.GITHUB_REF !== 'refs/heads/main' ||
    !['schedule', 'workflow_dispatch'].includes(process.env.GITHUB_EVENT_NAME!)
  )
    throw new Error(
      'Security PR creation is allowed only from a trusted main schedule or manual run.'
    );
  const receipt = JSON.parse(readFileSync(join(directory, 'receipt.json'), 'utf8')) as Receipt;
  const patch = readFileSync(join(directory, 'fix.patch'), 'utf8');
  if (
    receipt.verified !== true ||
    receipt.base !== git(['rev-parse', 'HEAD']) ||
    hash(patch) !== receipt.digest ||
    !/^[a-f0-9]{40}$/.test(receipt.base)
  )
    throw new Error('Security patch identity or validation receipt mismatch.');
  assertPatchPaths(receipt.files);
  const before = Object.fromEntries(
    manifests.map(path => [path, JSON.parse(readFileSync(path, 'utf8'))])
  );
  const patchFiles = execute('git', ['apply', '--numstat', '-z', join(directory, 'fix.patch')])
    .toString()
    .split('\0')
    .filter(Boolean)
    .map(record => {
      const fields = record.split('\t');
      if (fields.length !== 3) throw new Error('Unsupported patch path encoding.');
      return fields[2];
    })
    .sort();
  assertPatchPaths(patchFiles);
  if (JSON.stringify(patchFiles) !== JSON.stringify([...receipt.files].sort()))
    throw new Error('Patch inventory differs from the validation receipt.');
  execute('git', ['apply', '--check', join(directory, 'fix.patch')]);
  execute('git', ['apply', '--index', join(directory, 'fix.patch')]);
  const files = changed();
  assertPatchPaths(files);
  if (JSON.stringify(files) !== JSON.stringify([...receipt.files].sort()))
    throw new Error('Applied patch changed an unexpected file inventory.');
  for (const path of files)
    if (!lstatSync(path).isFile())
      throw new Error('Security patch must contain ordinary files only.');
  for (const path of manifests)
    assertManifestUpdate(before[path], JSON.parse(readFileSync(path, 'utf8')));
  const branch = `security/dependencies-${receipt.digest.slice(0, 16)}`;
  const open = api('GET', `repos/${repo}/pulls?state=open&per_page=100`);
  const existing = open.find((pr: any) => pr.head.ref === branch);
  if (existing) {
    api('POST', `repos/${repo}/actions/workflows/ci.yml/dispatches`, { ref: branch });
    console.log(`Security PR already open: ${existing.html_url}; CI dispatched.`);
    return;
  }
  if (open.filter((pr: any) => pr.head.ref.startsWith('security/dependencies-')).length >= 3)
    throw new Error('Review the existing security PRs before opening more.');
  const base = api('GET', `repos/${repo}/git/commits/${receipt.base}`);
  const tree = files.map(path => {
    if (!lstatSync(path).isFile())
      throw new Error('Security patch must contain ordinary files only.');
    const blob = api('POST', `repos/${repo}/git/blobs`, {
      content: readFileSync(path).toString('base64'),
      encoding: 'base64',
    });
    return { path, mode: '100644', type: 'blob', sha: blob.sha };
  });
  const createdTree = api('POST', `repos/${repo}/git/trees`, { base_tree: base.tree.sha, tree });
  const ref = api('GET', `repos/${repo}/git/ref/heads/${branch}`, undefined, true);
  if (ref) {
    const previous = api('GET', `repos/${repo}/git/commits/${ref.object.sha}`);
    if (previous.tree.sha !== createdTree.sha)
      throw new Error('Existing security branch differs; refusing to overwrite it.');
  } else {
    const commit = api('POST', `repos/${repo}/git/commits`, {
      message: 'fix: apply audited dependency security updates',
      tree: createdTree.sha,
      parents: [receipt.base],
      author: {
        name: 'github-actions[bot]',
        email: '41898282+github-actions[bot]@users.noreply.github.com',
      },
    });
    api('POST', `repos/${repo}/git/refs`, { ref: `refs/heads/${branch}`, sha: commit.sha });
  }
  const body = `Scheduled security audits detected vulnerable dependencies. This proposal contains only dependency data, generated web assets and a release fragment.\n\nThe remediation job re-audited the locks, ran make verify and passed the dependency policy before generating this patch. No automatic merge or approval is configured.\n\nSource: ${receipt.base}\nPatch: ${receipt.digest}\nAudit run: https://github.com/${repo}/actions/runs/${process.env.GITHUB_RUN_ID}`;
  const pr = api('POST', `repos/${repo}/pulls`, {
    title: 'fix: apply audited dependency security updates',
    head: branch,
    base: 'main',
    body,
  });
  api('POST', `repos/${repo}/actions/workflows/ci.yml/dispatches`, { ref: branch });
  console.log(`Created ${pr.html_url}; explicitly dispatched CI for the generated head.`);
}
if (import.meta.main) {
  try {
    const [command, directory] = process.argv.slice(2);
    if (command === 'scan') {
      if (scan().vulnerable) process.exitCode = 1;
    } else if (command === 'repair') repair();
    else if (command === 'publish') publish(resolve(directory || repairDirectory));
    else throw new Error('Usage: security-audit.ts scan | repair | publish [DIR]');
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
