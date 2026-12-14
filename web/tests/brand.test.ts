import { describe, expect, test } from 'bun:test';
import { readFileSync } from 'node:fs';
import { join } from 'node:path';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { WaveMark } from '../src/components/components';

describe('brand mark', () => {
  test('draws the favicon W with the current theme colour', () => {
    const favicon = decodeURIComponent(
      readFileSync(join(import.meta.dir, '../index.html'), 'utf8')
    ).match(/<path d='([^']+)'/)?.[1];
    const mark = renderToStaticMarkup(createElement(WaveMark, { size: 19 }));
    expect(favicon).toBeTruthy();
    expect(mark).toContain(`d="${favicon}"`);
    expect(mark).toContain('stroke="currentColor"');
  });
});
