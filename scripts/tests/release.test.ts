import { expect, test } from 'bun:test';
import { mkdirSync, writeFileSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { execute, temporary } from '../workflow';
import { archiveStage, validateIdentity, verifyReceipt, requireProtection } from '../release';

test('release identity rejects version and commit mismatch', () => {
  expect(() => validateIdentity('0.1.0', '0.1.0', 'a'.repeat(40), 'a'.repeat(40))).not.toThrow();
  expect(() => validateIdentity('0.1.1', '0.1.0', 'a'.repeat(40), 'a'.repeat(40))).toThrow();
  expect(() => validateIdentity('0.1.0', '0.1.0', 'a'.repeat(40), 'b'.repeat(40))).toThrow();
});

test('publication requires actual required reviewers and cannot trust a boolean variable', () => {
  expect(() => requireProtection({ protection_rules: [] })).toThrow();
  expect(() =>
    requireProtection({ protection_rules: [{ type: 'required_reviewers', reviewers: [] }] })
  ).toThrow();
  expect(() =>
    requireProtection({
      protection_rules: [{ type: 'required_reviewers', reviewers: [{ type: 'Team' }] }],
    })
  ).not.toThrow();
});

test('receipt verification rejects corrupt archives, identity mismatch and rehearsal artifacts', () => {
  temporary(root => {
    const stage = join(root, 'stage');
    mkdirSync(stage);
    for (const file of ['wave', 'wave-daemon', 'LICENSE', 'RELEASE_NOTES.md'])
      writeFileSync(join(stage, file), 'fixture');
    const commit = 'a'.repeat(40),
      version = '0.1.0',
      target = 'x86_64-unknown-linux-gnu';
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
    const receipt = { ...metadata, archive, sha256 };
    expect(() => verifyReceipt(root, receipt, version, commit, true)).not.toThrow();
    expect(() =>
      verifyReceipt(root, { ...receipt, publishable: false }, version, commit, true)
    ).toThrow();
    expect(() => verifyReceipt(root, receipt, version, 'b'.repeat(40), true)).toThrow();
    writeFileSync(join(root, archive), 'corrupt');
    expect(() => verifyReceipt(root, receipt, version, commit, true)).toThrow();
  });
});

test('release tooling exposes the workspace version without requiring a prepared tag', () => {
  temporary(root => {
    writeFileSync(join(root, 'Cargo.toml'), '[workspace.package]\nversion = "0.3.0"\n');
    const script = resolve(import.meta.dir, '../release.ts');
    const result = Bun.spawnSync(['bun', script, 'version'], {
      cwd: root,
      stdout: 'pipe',
      stderr: 'pipe',
    });
    expect(result.exitCode).toBe(0);
    expect(result.stdout.toString().trim()).toBe('0.3.0');
  });
});

test('packing leaves no AppleDouble entries for files with extended attributes', () => {
  temporary(root => {
    writeFileSync(join(root, 'wave'), 'fixture');
    if (process.platform === 'darwin')
      execute('xattr', ['-w', 'com.waveos.test', '1', 'wave'], root);
    const archive = join(root, 'out.tar.gz');
    archiveStage(archive, root, ['wave']);
    const raw = Buffer.from(Bun.gunzipSync(readFileSync(archive)));
    expect(raw.includes('._wave')).toBe(false);
  });
});
