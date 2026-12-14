import { writeFileSync } from 'node:fs';
import { join } from 'node:path';
import { expect, test } from 'bun:test';
import { renderFormula } from '../homebrew';
import { execute, temporary } from '../workflow';

const line = (target: string, digit: string) =>
  `${digit.repeat(64)}  waveos-v0.1.0-${target}.tar.gz\n`;
const sums = line('aarch64-apple-darwin', 'a') + line('x86_64-unknown-linux-gnu', 'b');

test('renders each target with its own archive and checksum', () => {
  const formula = renderFormula('0.1.0', sums);
  for (const [target, digit, indent] of [
    ['aarch64-apple-darwin', 'a', '  '],
    ['x86_64-unknown-linux-gnu', 'b', '      '],
  ])
    expect(formula).toContain(
      `/v0.1.0/waveos-v0.1.0-${target}.tar.gz"\n${indent}sha256 "${digit.repeat(64)}"`
    );
  expect(formula).toContain('bin.install "wave", "wave-daemon"');
  expect(formula).toContain('test do');
  if (Bun.which('ruby'))
    temporary(directory => {
      const path = join(directory, 'waveos.rb');
      writeFileSync(path, formula);
      expect(execute('ruby', ['-c', path]).toString().trim()).toBe('Syntax OK');
    });
});

test('refuses a missing target, another version or an invalid checksum', () => {
  expect(() => renderFormula('0.1.0', line('aarch64-apple-darwin', 'a'))).toThrow();
  expect(() => renderFormula('0.2.0', sums)).toThrow();
  expect(() => renderFormula('0.1.0', sums.replace('a'.repeat(64), 'a'.repeat(63)))).toThrow();
  expect(() => renderFormula('v0.1.0', sums)).toThrow();
});
