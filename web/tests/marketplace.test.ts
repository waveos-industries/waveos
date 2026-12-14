import { describe, expect, test } from 'bun:test';
import { categoryLabel, tierLabel } from '../src/screens/marketplace/card';

describe('marketplace labels', () => {
  test('translates every catalog category shipped today', () => {
    for (const [id, label] of [
      ['mode', 'Modos'],
      ['model', 'Modelos'],
      ['ops', 'Operações'],
      ['plugins', 'Plugins'],
      ['tools', 'Ferramentas'],
      ['automation', 'Automação'],
      ['database', 'Bancos de dados'],
      ['deployment', 'Implantação'],
      ['design', 'Design'],
      ['learning', 'Aprendizado'],
      ['location', 'Localização'],
      ['math', 'Matemática'],
      ['migration', 'Migração'],
      ['monitoring', 'Monitoramento'],
      ['security', 'Segurança'],
      ['testing', 'Testes'],
    ])
      expect(categoryLabel(id)).toBe(label);
  });
  test('translates trust tiers', () => {
    expect(tierLabel('unverified')).toBe('Não verificado');
  });
});
