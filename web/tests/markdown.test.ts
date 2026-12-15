import { describe, expect, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { Markdown, resolveRepoFilePath } from '../src/components/markdown';

describe('resolveRepoFilePath', () => {
  test('accepts relative repository file paths and normalizes leading dot-slash and anchors', () => {
    expect(resolveRepoFilePath('docs/marketplace-parity/duplicates.md')).toBe(
      'docs/marketplace-parity/duplicates.md'
    );
    expect(resolveRepoFilePath('./web/src/app.tsx')).toBe('web/src/app.tsx');
    expect(resolveRepoFilePath('web/src/app.tsx#L10-L20')).toBe('web/src/app.tsx');
    expect(resolveRepoFilePath('web/src/app.tsx:42')).toBe('web/src/app.tsx');
    expect(resolveRepoFilePath('README.md:10')).toBe('README.md');
    expect(resolveRepoFilePath('Makefile:42')).toBe('Makefile');
    expect(resolveRepoFilePath('Makefile:42:5')).toBe('Makefile');
    expect(resolveRepoFilePath('README.md:10-20')).toBe('README.md');
  });

  test('blocks traversal, absolute paths, backslashes, and dangerous schemes', () => {
    for (const bad of [
      '',
      '../secret.txt',
      'docs/../../etc/passwd',
      'docs/%2e%2e/secret.txt',
      'docs\\secret.txt',
      '/etc/passwd',
      '//evil.com/file.js',
      '~/secret.txt',
      'javascript:alert(1)',
      'javascript:123',
      'data:text/html,<script>alert(1)</script>',
      'data:123',
      'tel:12345',
      'vbscript:msgbox(1)',
      'file:///etc/passwd',
      'https://example.com/doc.md',
      'C:123',
      'foo:bar',
    ]) {
      expect(resolveRepoFilePath(bad)).toBeNull();
    }
  });
});

describe('Markdown links', () => {
  test('renders safe relative file links as clickable buttons when onOpenFile is provided', () => {
    const html = renderToStaticMarkup(
      createElement(Markdown, {
        content: 'Veja [`duplicates.md`](docs/marketplace-parity/duplicates.md)',
        onOpenFile: () => {},
      })
    );
    expect(html).toContain('class="md-file-link"');
    expect(html).toContain('title="Abrir docs/marketplace-parity/duplicates.md"');
    expect(html).toContain('duplicates.md');
  });

  test('does not render clickable elements for blocked schemes or traversal paths', () => {
    const html = renderToStaticMarkup(
      createElement(Markdown, {
        content: '[xss](javascript:alert(1)) e [leak](../secret.txt) e [proto](//evil.com/a)',
        onOpenFile: () => {},
      })
    );
    expect(html).not.toContain('<a ');
    expect(html).not.toContain('md-file-link');
  });

  test('keeps https links as safe external anchors', () => {
    const html = renderToStaticMarkup(
      createElement(Markdown, {
        content: '[WaveOS](https://example.com/waveos)',
        onOpenFile: () => {},
      })
    );
    expect(html).toContain('href="https://example.com/waveos"');
    expect(html).toContain('target="_blank"');
    expect(html).toContain('rel="noreferrer noopener"');
  });
});
