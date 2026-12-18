import { describe, expect, test } from 'bun:test';
import {
  INSTRUCTIONS_LIMIT_BYTES,
  instructionsByteLength,
  readInstructionsFile,
  slugifyAgentName,
} from '../src/components/agent-picker';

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
