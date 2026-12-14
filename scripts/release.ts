import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { execute, git, run, temporary } from './workflow';
import { loadFragments, render, versionParts } from './release-notes';

type Metadata = { version: string; commit: string; target: string; publishable: boolean };
type Receipt = Metadata & { archive: string; sha256: string };
const targets = ['x86_64-unknown-linux-gnu', 'aarch64-apple-darwin'];
const inventory = ['wave', 'wave-daemon', 'LICENSE', 'RELEASE_NOTES.md', 'release.json'];
function digest(path: string): string {
  return new Bun.CryptoHasher('sha256').update(readFileSync(path)).digest('hex');
}
function workspaceVersion(): string {
  const text = readFileSync('Cargo.toml', 'utf8');
  const section = text.split('[workspace.package]')[1]?.split('\n[')[0];
  const version = section?.match(/^version = "([^"]+)"$/m)?.[1];
  if (!version) throw new Error('Missing workspace package version.');
  return version;
}
export function validateIdentity(
  version: string,
  workspace: string,
  commit: string,
  tagged: string
): void {
  versionParts(version);
  if (version !== workspace || !/^[a-f0-9]{40}$/.test(commit) || tagged !== commit)
    throw new Error('Version/tag/commit identity mismatch.');
}
export function requireProtection(environment: {
  protection_rules?: { type: string; reviewers?: unknown[] }[];
}): void {
  if (
    !environment.protection_rules?.some(
      rule => rule.type === 'required_reviewers' && rule.reviewers?.length
    )
  )
    throw new Error(
      'Publication blocked: release environment must have required reviewers, verified through the GitHub API.'
    );
}
function nativeTarget(): string {
  if (process.platform === 'darwin' && process.arch === 'arm64') return targets[1];
  if (process.platform === 'linux' && process.arch === 'x64') return targets[0];
  throw new Error('Only native Linux x86_64 and macOS arm64 release builds are supported.');
}
function previousVersion(commit: string): string | undefined {
  try {
    return git(['describe', '--tags', '--abbrev=0', `${commit}^`]).replace(/^v/, '');
  } catch {
    return undefined;
  }
}
function notes(version: string, commit: string, publishable: boolean): string {
  const archive = `.release-notes/archive/v${version}`;
  if (publishable && !existsSync(archive))
    throw new Error(
      'Commit the versioned release-note archive in the release-preparation change first.'
    );
  return render(
    version,
    loadFragments(existsSync(archive) ? archive : '.release-notes'),
    previousVersion(commit)
  );
}
function identity(version: string, publishable: boolean): Metadata {
  const commit = git(['rev-parse', 'HEAD']);
  const tagged = publishable
    ? git(['rev-parse', '--verify', `refs/tags/v${version}^{commit}`])
    : commit;
  validateIdentity(version, workspaceVersion(), commit, tagged);
  if (publishable && git(['status', '--porcelain']).length)
    throw new Error('Publishable builds require a clean checkout.');
  return { version, commit, target: nativeTarget(), publishable };
}
function smoke(archive: string, version: string): void {
  temporary(directory => {
    const listing = execute('tar', ['-tzf', archive]).toString().trim().split('\n').sort();
    if (JSON.stringify(listing) !== JSON.stringify([...inventory].sort()))
      throw new Error('Unexpected archive inventory.');
    run('tar', ['-xzf', archive, '-C', directory]);
    const home = join(directory, 'home'),
      project = join(directory, 'project');
    mkdirSync(home);
    mkdirSync(project);
    const env: NodeJS.ProcessEnv = {
      PATH: process.env.PATH,
      HOME: home,
      XDG_CONFIG_HOME: home,
      TMPDIR: directory,
      GIT_CONFIG_GLOBAL: '/dev/null',
      GIT_CONFIG_NOSYSTEM: '1',
    };
    const invoke = (binary: string, args: string[], input?: string) =>
      execFileSync(binary, args, {
        cwd: project,
        env,
        input,
        encoding: 'utf8',
        timeout: 20_000,
        maxBuffer: 1024 * 1024,
      });
    for (const binary of ['wave', 'wave-daemon']) {
      const value = invoke(join(directory, binary), ['--version']).trim();
      if (value !== `${binary} ${version}`)
        throw new Error(`Packaged ${binary} has an unexpected version.`);
    }
    invoke('git', ['init', '--quiet']);
    invoke(join(directory, 'wave'), ['--root', project, 'init']);
    const replies = invoke(
      join(directory, 'wave-daemon'),
      ['--root', project, '--stdio'],
      '{"method":"ping"}\n{"method":"status"}\n{"method":"shutdown"}\n'
    )
      .trim()
      .split('\n')
      .map(line => JSON.parse(line));
    if (
      replies.length !== 3 ||
      replies.some(reply => reply.error || reply.ok !== true) ||
      replies[0].version !== version ||
      !Array.isArray(replies[1].tasks)
    )
      throw new Error('Packaged daemon smoke failed.');
  });
}
export function archiveStage(archivePath: string, stage: string, files = inventory): void {
  execFileSync('tar', ['-czf', archivePath, '-C', stage, ...files], {
    env: { ...process.env, COPYFILE_DISABLE: '1' },
    timeout: 900_000,
    stdio: 'inherit',
  });
}
function pack(version: string, output: string, publishable: boolean): void {
  const metadata = identity(version, publishable);
  const body = notes(version, metadata.commit, publishable);
  run('make', ['build']);
  const directory = resolve(output);
  mkdirSync(directory, { recursive: true });
  temporary(stage => {
    for (const binary of ['wave', 'wave-daemon'])
      run('cp', ['target/release/' + binary, join(stage, binary)]);
    run('cp', ['LICENSE', join(stage, 'LICENSE')]);
    writeFileSync(join(stage, 'RELEASE_NOTES.md'), body);
    writeFileSync(join(stage, 'release.json'), JSON.stringify(metadata, null, 2) + '\n');
    const archive = `waveos-v${version}-${metadata.target}.tar.gz`;
    const archivePath = join(directory, archive);
    if (existsSync(archivePath))
      throw new Error('Output already exists; preserve it or use a new output directory.');
    archiveStage(archivePath, stage);
    smoke(archivePath, version);
    const receipt: Receipt = { ...metadata, archive, sha256: digest(archivePath) };
    writeFileSync(
      join(directory, `receipt-${metadata.target}.json`),
      JSON.stringify(receipt, null, 2) + '\n'
    );
    writeFileSync(
      join(directory, `SHA256SUMS-${metadata.target}.txt`),
      `${receipt.sha256}  ${archive}\n`
    );
    writeFileSync(join(directory, 'RELEASE_BODY.md'), body);
    console.log(`Verified ${archive} (${receipt.sha256}); publishable=${publishable}`);
  });
}
export function verifyReceipt(
  directory: string,
  receipt: Receipt,
  version: string,
  commit: string,
  publishable: boolean
): void {
  validateIdentity(version, receipt.version, commit, receipt.commit);
  if (
    !targets.includes(receipt.target) ||
    receipt.archive !== `waveos-v${version}-${receipt.target}.tar.gz` ||
    !/^[a-f0-9]{64}$/.test(receipt.sha256)
  )
    throw new Error('Invalid release receipt.');
  if (publishable && receipt.publishable !== true)
    throw new Error('Rehearsal artifacts cannot be published.');
  const path = join(directory, receipt.archive);
  if (digest(path) !== receipt.sha256) throw new Error('Release artifact checksum mismatch.');
  const listing = execute('tar', ['-tzf', path]).toString().trim().split('\n').sort();
  if (JSON.stringify(listing) !== JSON.stringify([...inventory].sort()))
    throw new Error('Unexpected archive inventory.');
  const metadata = JSON.parse(execute('tar', ['-xOzf', path, 'release.json']).toString());
  if (
    ['version', 'commit', 'target', 'publishable'].some(
      field => metadata[field] !== receipt[field as keyof Receipt]
    )
  )
    throw new Error('Archive identity differs from receipt.');
}
function github(path: string): any {
  return JSON.parse(execute('gh', ['api', path]).toString());
}
function protection(): void {
  const repo = process.env.GITHUB_REPOSITORY;
  if (!repo || !/^[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error('GITHUB_REPOSITORY is required.');
  requireProtection(github(`repos/${repo}/environments/release`));
}
function requireSuccessfulCI(commit: string): void {
  const repo = process.env.GITHUB_REPOSITORY;
  if (!repo || !/^[\w.-]+\/[\w.-]+$/.test(repo)) throw new Error('GITHUB_REPOSITORY is required.');
  const runs = github(
    `repos/${repo}/actions/workflows/ci.yml/runs?head_sha=${commit}&status=success&per_page=100`
  ).workflow_runs;
  if (
    !runs.some(
      (run: any) =>
        run.head_sha === commit &&
        run.head_branch === 'main' &&
        ['push', 'workflow_dispatch'].includes(run.event) &&
        run.conclusion === 'success'
    )
  )
    throw new Error('No successful main CI workflow for this exact release commit.');
}
function requireCurrentTag(version: string, commit: string): void {
  const repo = process.env.GITHUB_REPOSITORY!;
  let object = github(`repos/${repo}/git/ref/tags/v${version}`).object;
  for (let depth = 0; object.type === 'tag' && depth < 8; depth++) {
    if (!/^[a-f0-9]{40}$/.test(object.sha)) throw new Error('Invalid tag identity.');
    object = github(`repos/${repo}/git/tags/${object.sha}`).object;
  }
  if (object.type !== 'commit' || object.sha !== commit)
    throw new Error('Release tag moved or does not identify the verified commit.');
}
function preflight(version: string): void {
  versionParts(version);
  if (process.env.GITHUB_REF !== 'refs/heads/main')
    throw new Error('Release dispatch must use main.');
  const commit = git(['rev-parse', '--verify', `refs/tags/v${version}^{commit}`]);
  execute('git', ['merge-base', '--is-ancestor', commit, 'origin/main']);
  if (process.env.RELEASE_PUBLISH === 'true') protection();
  requireSuccessfulCI(commit);
  const path = process.env.GITHUB_OUTPUT;
  if (!path) throw new Error('GITHUB_OUTPUT is required.');
  writeFileSync(path, `commit=${commit}\n`, { flag: 'a' });
}
function publish(version: string, directory: string, commit: string): void {
  if (process.env.GITHUB_REF !== 'refs/heads/main' || process.env.RELEASE_PUBLISH !== 'true')
    throw new Error('Publication needs explicit main dispatch authorization.');
  versionParts(version);
  protection();
  requireCurrentTag(version, commit);
  requireSuccessfulCI(commit);
  const receipts = readdirSync(directory)
    .filter(name => /^receipt-.+\.json$/.test(name))
    .map(name => JSON.parse(readFileSync(join(directory, name), 'utf8')) as Receipt);
  if (receipts.length !== 2 || new Set(receipts.map(r => r.target)).size !== 2)
    throw new Error('Both native target receipts are required.');
  for (const receipt of receipts) verifyReceipt(directory, receipt, version, commit, true);
  const body = readFileSync(join(directory, 'RELEASE_BODY.md'), 'utf8');
  if (!body.startsWith(`## ${version}\n`) || !body.includes('\n- **'))
    throw new Error('Missing or invalid release body.');
  for (const receipt of receipts)
    if (
      execute('tar', ['-xOzf', join(directory, receipt.archive), 'RELEASE_NOTES.md']).toString() !==
      body
    )
      throw new Error('Release body differs from packaged notes.');
  const repo = process.env.GITHUB_REPOSITORY!;
  const tag = `v${version}`;
  const releases = JSON.parse(
    execute('gh', [
      'api',
      '--paginate',
      '--slurp',
      `repos/${repo}/releases?per_page=100`,
    ]).toString()
  ).flat();
  const matching = releases.filter((release: any) => release.tag_name === tag);
  if (matching.length > 1) throw new Error('Ambiguous existing release identity.');
  const existing = matching[0];
  const sums = receipts
    .map(r => `${r.sha256}  ${r.archive}\n`)
    .sort()
    .join('');
  writeFileSync(join(directory, 'SHA256SUMS.txt'), sums);
  const files = [...receipts.map(r => r.archive), 'SHA256SUMS.txt'];
  if (existing) {
    if (existing.target_commitish !== commit || existing.body?.trim() !== body.trim())
      throw new Error('Existing version has a different identity or release body.');
    const names = new Set(existing.assets.map((asset: any) => asset.name));
    if ([...names].some(name => !files.includes(name as string)))
      throw new Error('Existing release has unexpected assets.');
    for (const file of files)
      if (names.has(file))
        temporary(download => {
          run('gh', [
            'release',
            'download',
            tag,
            '--repo',
            repo,
            '--pattern',
            file,
            '--dir',
            download,
          ]);
          if (digest(join(download, file)) !== digest(join(directory, file)))
            throw new Error(`Existing artifact conflicts: ${file}`);
        });
    if (!existing.draft && files.some(file => !names.has(file)))
      throw new Error('Published version has incomplete inventory; refusing modification.');
    for (const file of files.filter(file => !names.has(file)))
      run('gh', ['release', 'upload', tag, join(directory, file), '--repo', repo]);
    if (!existing.draft) {
      console.log('Identical release already published.');
      return;
    }
  } else {
    run('gh', [
      'release',
      'create',
      tag,
      '--repo',
      repo,
      '--verify-tag',
      '--target',
      commit,
      '--draft',
      '--title',
      tag,
      '--notes-file',
      join(directory, 'RELEASE_BODY.md'),
    ]);
    for (const file of files)
      run('gh', ['release', 'upload', tag, join(directory, file), '--repo', repo]);
  }
  requireCurrentTag(version, commit);
  run('gh', ['release', 'edit', tag, '--repo', repo, '--draft=false']);
}
if (import.meta.main) {
  try {
    const [command, version, directory, commit] = process.argv.slice(2);
    switch (command) {
      case 'version':
        console.log(workspaceVersion());
        break;
      case 'check':
        pack(version, directory || `.artifacts/rehearsal-${Date.now()}`, false);
        break;
      case 'pack':
        pack(version, directory || '.artifacts/release', true);
        break;
      case 'smoke':
        smoke(resolve(version), directory);
        break;
      case 'preflight':
        preflight(version);
        break;
      case 'publish':
        publish(version, resolve(directory), commit);
        break;
      default:
        throw new Error(
          'Usage: release.ts version | check VERSION [OUT] | pack VERSION [OUT] | smoke ARCHIVE VERSION | preflight VERSION | publish VERSION DIR COMMIT'
        );
    }
  } catch (error) {
    console.error(error instanceof Error ? error.message : error);
    process.exitCode = 1;
  }
}
