import { describe, expect, test } from 'bun:test';
import { compactTokens, compactUsd, formatReviewComments } from '../src/utils/format';
import { parseDiffFiles } from '../src/screens/workspace';

describe('format helpers', () => {
  test('formats compact USD in Conductor style', () => {
    expect(compactUsd(0)).toBe('');
    expect(compactUsd(500_000)).toBe('< $1');
    expect(compactUsd(3_200_000)).toBe('$3');
  });

  test('formats compact tokens', () => {
    expect(compactTokens(500)).toBe('500');
    expect(compactTokens(15_000)).toBe('15k');
    expect(compactTokens(1_200_000)).toBe('1.2M');
  });

  test('formats review comments prefixed with file path, optional line, and old side', () => {
    const out = formatReviewComments(
      [
        { id: '1', path: 'web/src/app.tsx', line: 42, side: 'new', text: 'Ajustar foco' },
        { id: '2', path: 'web/src/app.tsx', line: 42, side: 'old', text: 'Por que removeu?' },
        { id: '3', path: 'web/src/styles.css', text: 'Simplificar padding' },
      ],
      'Revisar contraste',
      { path: 'web/src/styles.css', line: 10, side: 'new' }
    );
    expect(out).toBe(
      'web/src/app.tsx:42: Ajustar foco\n\nweb/src/app.tsx:42 (antiga): Por que removeu?\n\nweb/src/styles.css: Simplificar padding\n\nweb/src/styles.css:10: Revisar contraste'
    );
  });
});

describe('parseDiffFiles', () => {
  test('groups unified diff by file with folder and +/- counts', () => {
    const sample = [
      'diff --git a/web/src/app.tsx b/web/src/app.tsx',
      '@@ -1,2 +1,3 @@',
      ' const a = 1;',
      '-const b = 2;',
      '+const b = 3;',
      '+const c = 4;',
    ].join('\n');
    const files = parseDiffFiles(sample);
    expect(files).toHaveLength(1);
    expect(files[0].path).toBe('web/src/app.tsx');
    expect(files[0].folder).toBe('web/src');
    expect(files[0].name).toBe('app.tsx');
    expect(files[0].additions).toBe(2);
    expect(files[0].deletions).toBe(1);
  });
});
