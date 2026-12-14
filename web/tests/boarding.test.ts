import { describe, expect, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { Boarding, MeFields } from '../src/screens/boarding';

describe('Boarding', () => {
  test('asks who is in command and keeps everything local', () => {
    const html = renderToStaticMarkup(createElement(Boarding, { save: async () => {} }));
    expect(html).toContain('Quem está no comando?');
    expect(html).toContain('Tudo fica nesta máquina.');
    expect(html).toMatch(/<button[^>]*disabled=""[^>]*>[^<]*(<[^>]+>)*[^<]*Embarcar/);
  });
});

describe('MeFields', () => {
  test('edits name, e-mail and the three accents', () => {
    const html = renderToStaticMarkup(
      createElement(MeFields, {
        value: { name: 'Ana', email: 'ana@example.com', accent: 'emerald' },
        onChange: () => {},
      })
    );
    expect(html).toContain('value="Ana"');
    expect(html).toContain('value="ana@example.com"');
    for (const label of ['Laranja Coral', 'Verde Esmeralda', 'Verde-Água (Teal)'])
      expect(html).toContain(`aria-label="${label}"`);
    expect(html).toMatch(/aria-checked="true"[^>]*aria-label="Verde Esmeralda"/);
  });
});
