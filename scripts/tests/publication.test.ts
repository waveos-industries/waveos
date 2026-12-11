import { expect, test } from 'bun:test';
import { chmodSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { execute, temporary } from '../workflow';

const script = resolve(import.meta.dir, '../release.ts');
const commit = 'a'.repeat(40),
  version = '0.1.0';
function prepare(root: string) {
  mkdirSync(join(root, 'bin'));
  mkdirSync(join(root, 'remote'));
  const body = '## 0.1.0\n\n- **Fixture** (fix; fixture)\n\n  Local I/O fixture.\n';
  writeFileSync(join(root, 'RELEASE_BODY.md'), body);
  for (const target of ['x86_64-unknown-linux-gnu', 'aarch64-apple-darwin']) {
    const stage = join(root, target);
    mkdirSync(stage);
    for (const file of ['wave', 'wave-daemon', 'LICENSE'])
      writeFileSync(join(stage, file), 'fixture');
    writeFileSync(join(stage, 'RELEASE_NOTES.md'), body);
    const metadata = { commit, version, target, publishable: true };
    writeFileSync(join(stage, 'release.json'), JSON.stringify(metadata));
    const archive = `waveos-v${version}-${target}.tar.gz`;
    execute('tar', [
      '-czf',
      join(root, archive),
      '-C',
      stage,
      'wave',
      'wave-daemon',
      'LICENSE',
      'RELEASE_NOTES.md',
      'release.json',
    ]);
    const sha256 = new Bun.CryptoHasher('sha256')
      .update(readFileSync(join(root, archive)))
      .digest('hex');
    writeFileSync(
      join(root, `receipt-${target}.json`),
      JSON.stringify({ ...metadata, archive, sha256 })
    );
  }
  writeFileSync(join(root, 'state.json'), JSON.stringify({ tag: commit, release: null }));
  writeFileSync(
    join(root, 'bin/gh'),
    `#!/usr/bin/env bun
import {readFileSync,writeFileSync,copyFileSync} from 'node:fs';
import {join} from 'node:path';
const root=process.env.FIXTURE_REMOTE;
const path=join(root,'state.json');
const state=JSON.parse(readFileSync(path,'utf8'));
const args=process.argv.slice(2);
const option=name=>args[args.indexOf(name)+1];
if(args[0]==='api') {
 const route=args.at(-1);
 if(route.includes('/environments/')) console.log(JSON.stringify({protection_rules:[{type:'required_reviewers',reviewers:[{type:'Team'}]}]}));
 else if(route.includes('/git/ref/')) console.log(JSON.stringify({object:{type:'commit',sha:state.tag}}));
 else if(route.includes('/actions/')) console.log(JSON.stringify({workflow_runs:[{head_sha:'${commit}',head_branch:'main',event:'push',conclusion:'success'}]}));
 else console.log(JSON.stringify([state.release?[state.release]:[]]));
} else if(args[1]==='create') state.release={tag_name:args[2],target_commitish:option('--target'),body:readFileSync(option('--notes-file'),'utf8'),draft:true,assets:[]};
else if(args[1]==='upload') {const file=args[3].split('/').at(-1);copyFileSync(args[3],join(root,'remote',file));state.release.assets.push({name:file});}
else if(args[1]==='download') copyFileSync(join(root,'remote',option('--pattern')),join(option('--dir'),option('--pattern')));
else if(args[1]==='edit') state.release.draft=false;
else process.exit(1);
writeFileSync(path,JSON.stringify(state));
`
  );
  chmodSync(join(root, 'bin/gh'), 0o755);
}
function publish(root: string) {
  return Bun.spawnSync(['bun', script, 'publish', version, root, commit], {
    env: {
      ...process.env,
      PATH: join(root, 'bin') + ':' + process.env.PATH,
      GITHUB_REPOSITORY: 'fixture/repo',
      GITHUB_REF: 'refs/heads/main',
      RELEASE_PUBLISH: 'true',
      FIXTURE_REMOTE: root,
    },
    stdout: 'pipe',
    stderr: 'pipe',
  });
}

test('publication retries accept identical remote assets and reject changed bytes', () => {
  temporary(root => {
    prepare(root);
    const first = publish(root);
    expect(first.exitCode).toBe(0);
    const state = JSON.parse(readFileSync(join(root, 'state.json'), 'utf8'));
    expect(state.release.draft).toBe(false);
    expect(state.release.assets).toHaveLength(3);
    expect(publish(root).exitCode).toBe(0);
    writeFileSync(join(root, 'remote', state.release.assets[0].name), 'conflicting remote bytes');
    expect(publish(root).exitCode).toBe(1);
  });
});

test('publication rechecks a moved tag before creating any remote release', () => {
  temporary(root => {
    prepare(root);
    writeFileSync(join(root, 'state.json'), JSON.stringify({ tag: 'b'.repeat(40), release: null }));
    expect(publish(root).exitCode).toBe(1);
    expect(JSON.parse(readFileSync(join(root, 'state.json'), 'utf8')).release).toBeNull();
  });
});
