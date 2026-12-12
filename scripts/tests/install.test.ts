import { execFileSync, spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { expect, test } from 'bun:test';
import { temporary } from '../workflow';

const script = resolve(import.meta.dir, '../install.sh');
const target = process.platform === 'darwin' ? 'aarch64-apple-darwin' : 'x86_64-unknown-linux-gnu';

function install(tamper: boolean, check: (status: number | null, bin: string) => void): void {
  temporary(directory => {
    const release = join(directory, 'release');
    const stage = join(directory, 'stage');
    const bin = join(directory, 'bin');
    mkdirSync(release);
    mkdirSync(stage);
    for (const name of ['wave', 'wave-daemon'])
      writeFileSync(join(stage, name), `#!/bin/sh\necho ${name} 9.9.9\n`, { mode: 0o755 });
    const archive = `waveos-v9.9.9-${target}.tar.gz`;
    execFileSync('tar', ['-czf', join(release, archive), '-C', stage, 'wave', 'wave-daemon']);
    const sha = new Bun.CryptoHasher('sha256')
      .update(readFileSync(join(release, archive)))
      .digest('hex');
    writeFileSync(
      join(release, 'SHA256SUMS.txt'),
      `${tamper ? '0'.repeat(64) : sha}  ${archive}\n`
    );
    const result = spawnSync('sh', [script], {
      env: { PATH: process.env.PATH, WAVE_BASE_URL: `file://${release}`, WAVE_INSTALL_DIR: bin },
    });
    check(result.status, bin);
  });
}

test('installs both binaries from a verified release', () => {
  install(false, (status, bin) => {
    expect(status).toBe(0);
    for (const name of ['wave', 'wave-daemon'])
      expect(execFileSync(join(bin, name)).toString()).toBe(`${name} 9.9.9\n`);
  });
});

test('installs nothing when the checksum differs', () => {
  install(true, (status, bin) => {
    expect(status).not.toBe(0);
    expect(existsSync(join(bin, 'wave'))).toBe(false);
  });
});
