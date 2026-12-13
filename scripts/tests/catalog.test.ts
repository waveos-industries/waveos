import { cpSync, readFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { expect, test } from 'bun:test';
import { base, publish } from '../catalog';
import { temporary } from '../workflow';

const catalog = resolve(import.meta.dir, '../../catalog');
const read = (path: string) => JSON.parse(readFileSync(join(catalog, path), 'utf8'));

test('published feed and artifacts match the catalog packages', () => {
  temporary(directory => {
    cpSync(catalog, directory, { recursive: true });
    expect(publish(directory)).toEqual([]);
  });
});

test('every entry points at a verifiable remote artifact', () => {
  const source = read('v3/extensions.json').entries;
  const feed = read('v3/feed.json').entries;
  expect(feed.length).toBe(source.length);
  for (const [index, entry] of feed.entries()) {
    const artifact = `artifacts/${entry.entry_id}-v${entry.version}.tar.gz`;
    const digest = new Bun.CryptoHasher('sha256')
      .update(readFileSync(join(catalog, artifact)))
      .digest('hex');
    expect(entry.artifact_url).toBe(`${base}/${artifact}`);
    expect(entry.digest_sha256).toBe(digest);
    expect(entry.icon).toBe(source[index].icon && `${base}/${source[index].icon}`);
  }
});
