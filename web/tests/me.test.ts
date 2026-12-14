import { describe, expect, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { PersonCrest, accents } from '../src/components/me';

describe('PersonCrest', () => {
  test('uses the accent color and the person name', () => {
    const html = renderToStaticMarkup(
      createElement(PersonCrest, { me: { name: 'Ana', accent: 'teal' } })
    );
    expect(html).toContain('fill="#14b8a6"');
    expect(html).toContain('aria-label="Ana"');
  });
  test('offers the three accents in Portuguese', () => {
    expect(accents.map(([id, label]) => [id, label])).toEqual([
      ['orange', 'Laranja Coral'],
      ['emerald', 'Verde Esmeralda'],
      ['teal', 'Verde-Água (Teal)'],
    ]);
  });
});
