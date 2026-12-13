import { existsSync, mkdirSync, readFileSync, readdirSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';

export const base = 'https://raw.githubusercontent.com/waveos-industries/waveos/main/catalog';

type Entry = { entry_id: string; version: string; artifact_url: string; icon?: string };

function header(name: string, size: number): Buffer {
  if (Buffer.byteLength(name) > 100) throw new Error(`Path too long for archive: ${name}`);
  const block = Buffer.alloc(512);
  const octal = (value: number, offset: number, width: number) =>
    block.write(`${value.toString(8).padStart(width - 1, '0')}\0`, offset);
  block.write(name, 0);
  octal(0o644, 100, 8);
  octal(0, 108, 8);
  octal(0, 116, 8);
  octal(size, 124, 12);
  octal(0, 136, 12);
  block.fill(' ', 148, 156);
  block.write('0', 156);
  block.write('ustar\x0000', 257);
  const checksum = block.reduce((sum, byte) => sum + byte, 0);
  block.write(`${checksum.toString(8).padStart(6, '0')}\0 `, 148);
  return block;
}

function tar(directory: string): Buffer {
  const files = readdirSync(directory, { recursive: true, encoding: 'utf8' })
    .filter(name => !name.endsWith('.DS_Store') && statSync(join(directory, name)).isFile())
    .sort();
  const blocks = files.flatMap(name => {
    const data = readFileSync(join(directory, name));
    return [header(name, data.length), data, Buffer.alloc((512 - (data.length % 512)) % 512)];
  });
  return Buffer.concat([...blocks, Buffer.alloc(1024)]);
}

export function publish(catalog: string): string[] {
  const changed: string[] = [];
  const document = JSON.parse(readFileSync(join(catalog, 'v3/extensions.json'), 'utf8'));
  mkdirSync(join(catalog, 'artifacts'), { recursive: true });
  const entries = document.entries.map((entry: Entry) => {
    const artifact = `artifacts/${entry.entry_id}-v${entry.version}.tar.gz`;
    const path = join(catalog, artifact);
    const content = tar(join(catalog, entry.artifact_url));
    if (!existsSync(path) || !content.equals(Bun.gunzipSync(readFileSync(path)))) {
      const archive = Bun.gzipSync(content);
      archive[9] = 255;
      writeFileSync(path, archive);
      changed.push(artifact);
    }
    return {
      ...entry,
      artifact_url: `${base}/${artifact}`,
      digest_sha256: new Bun.CryptoHasher('sha256').update(readFileSync(path)).digest('hex'),
      ...(entry.icon ? { icon: `${base}/${entry.icon}` } : {}),
    };
  });
  const feed = `${JSON.stringify({ ...document, entries }, null, 2)}\n`;
  const target = join(catalog, 'v3/feed.json');
  if (!existsSync(target) || readFileSync(target, 'utf8') !== feed) {
    writeFileSync(target, feed);
    changed.push('v3/feed.json');
  }
  return changed;
}

if (import.meta.main) {
  for (const path of publish(resolve(import.meta.dir, '../catalog'))) console.log(path);
}
