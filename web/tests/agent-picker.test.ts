import { describe, expect, test } from 'bun:test';
import {
  INSTRUCTIONS_LIMIT_BYTES,
  buildPickerGroups,
  instructionsByteLength,
  readInstructionsFile,
  slugifyAgentName,
} from '../src/components/agent-picker';
import type { Model, RuntimePreset, Snapshot } from '../src/types';

describe('slugifyAgentName', () => {
  test('converte nome com espaços e pontuação em slug', () => {
    expect(slugifyAgentName('Engenheiro Backend!')).toBe('engenheiro-backend');
  });

  test('remove diacríticos e colapsa separadores', () => {
    expect(slugifyAgentName('São  Paulo -- Dev')).toBe('sao-paulo-dev');
  });

  test('preserva underscores válidos', () => {
    expect(slugifyAgentName('meu_agente top')).toBe('meu_agente-top');
  });

  test('apara separadores das bordas', () => {
    expect(slugifyAgentName('  --Backend--  ')).toBe('backend');
  });

  test('nome sem caracteres válidos vira vazio', () => {
    expect(slugifyAgentName('!!!')).toBe('');
    expect(slugifyAgentName('   ')).toBe('');
  });
});

describe('instructionsByteLength', () => {
  test('conta bytes, não caracteres', () => {
    expect(instructionsByteLength('abc')).toBe(3);
    expect(instructionsByteLength('é')).toBe(2);
    expect(instructionsByteLength('')).toBe(0);
  });
});

describe('readInstructionsFile', () => {
  test('lê .md válido e sugere o nome do arquivo', async () => {
    const file = new File(['# Backend\nSeja conciso.'], 'backend.md', {
      type: 'text/markdown',
    });
    const result = await readInstructionsFile(file);
    expect(result.text).toBe('# Backend\nSeja conciso.');
    expect(result.suggestedName).toBe('backend');
  });

  test('aceita .markdown e preserva o nome original', async () => {
    const file = new File(['texto'], 'Minha Persona.markdown');
    const result = await readInstructionsFile(file);
    expect(result.suggestedName).toBe('Minha Persona');
  });

  test('rejeita arquivo vazio ou só com espaços', async () => {
    await expect(readInstructionsFile(new File([''], 'vazio.md'))).rejects.toThrow('vazio');
    await expect(readInstructionsFile(new File(['  \n '], 'branco.md'))).rejects.toThrow('vazio');
  });

  test('aceita exatamente o limite de bytes', async () => {
    const file = new File(['a'.repeat(INSTRUCTIONS_LIMIT_BYTES)], 'limite.md');
    const result = await readInstructionsFile(file);
    expect(instructionsByteLength(result.text)).toBe(INSTRUCTIONS_LIMIT_BYTES);
  });

  test('rejeita acima do limite medido em bytes, não caracteres', async () => {
    const file = new File(['é'.repeat(INSTRUCTIONS_LIMIT_BYTES / 2 + 1)], 'grande.md');
    await expect(readInstructionsFile(file)).rejects.toThrow('muito grande');
  });

  test('rejeita conteúdo que não é UTF-8', async () => {
    const file = new File([new Uint8Array([0xff, 0xfe, 0xfd])], 'binario.md');
    await expect(readInstructionsFile(file)).rejects.toThrow('UTF-8');
  });
});

const preset = (id: string, name = id, pi: RuntimePreset['pi'] = null) =>
  ({
    id,
    name,
    command: [],
    pass_env: [],
    auth_method: null,
    login_hint: '',
    model_flag: null,
    pi,
  }) as RuntimePreset;
const acp = { transport: 'acp', name: '', runtime: '', command: ['x'] } as unknown as Model;
const snapshot = {
  config: { models: { fast: { ...acp, name: 'haiku' }, deep: { ...acp, runtime: 'claude' } } },
  agents: [
    { id: 'backend', name: 'Backend', model: { ...acp, name: 'opus' } },
    { id: 'front', name: 'Frontend', model: { ...acp, runtime: 'codex' } },
  ],
} as unknown as Snapshot;
const catalog = [
  preset('xai', 'xAI', { provider: 'xai', default_model: 'grok-4', api_key_env: 'K' }),
  preset('antigravity', 'Google Antigravity'),
  preset('codex', 'Codex'),
  preset('gemini', 'Gemini'),
  preset('claude', 'Claude Code'),
];

describe('buildPickerGroups', () => {
  test('fixa claude, codex e antigravity no topo sem duplicar e mantém a ordem da API no resto', () => {
    const ids = buildPickerGroups(snapshot, catalog, '').presets.map(item => item.preset?.id);
    expect(ids).toEqual(['claude', 'codex', 'antigravity', 'xai', 'gemini']);
  });

  test('ignora fixo ausente do catálogo sem inventar item', () => {
    const ids = buildPickerGroups(snapshot, [preset('xai'), preset('codex')], '').presets.map(
      item => item.preset?.id
    );
    expect(ids).toEqual(['codex', 'xai']);
  });

  test('mantém tiers antes e personalizados na ordem do snapshot', () => {
    const groups = buildPickerGroups(snapshot, catalog, '');
    expect(groups.direct.map(item => item.label)).toEqual(['Automático', 'Fast tier', 'Deep tier']);
    expect(groups.agents.map(item => item.label)).toEqual(['Backend', 'Frontend']);
  });

  test('deriva a meta do modelo, do preset ou do padrão ACP', () => {
    const groups = buildPickerGroups(snapshot, catalog, '');
    expect(groups.direct.map(item => item.meta)).toEqual([
      'Escolhe o tier',
      'haiku',
      'Claude Code',
    ]);
    expect(groups.agents.map(item => item.meta)).toEqual(['opus', 'Codex']);
    expect(groups.presets.map(item => item.meta)).toEqual([
      'CLI · ACP',
      'CLI · ACP',
      'CLI · ACP',
      'grok-4',
      'CLI · ACP',
    ]);
  });

  test('busca sem diferenciar caixa nem acento, nos três grupos', () => {
    const groups = buildPickerGroups(snapshot, catalog, 'AUTOMATICO');
    expect(groups.direct.map(item => item.label)).toEqual(['Automático']);
    expect(groups.presets).toEqual([]);
    const byMeta = buildPickerGroups(snapshot, catalog, 'codex');
    expect(byMeta.presets.map(item => item.preset?.id)).toEqual(['codex']);
    expect(byMeta.agents.map(item => item.label)).toEqual(['Frontend']);
  });
});
