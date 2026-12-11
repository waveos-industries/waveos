import { describe, expect, test } from 'bun:test';
import {
  command,
  filtered,
  loopStatus,
  references,
  usd,
  activeStates,
  firingSummary,
  checkinSummary,
  idPattern,
  instanceAgents,
} from '../src/model';
import type { Task } from '../src/types';

describe('host-controlled task inputs', () => {
  test('preserves explicit command arguments without shell interpretation', () => {
    expect(command('["printf","$(not-a-shell)"]')).toEqual(['printf', '$(not-a-shell)']);
  });
  test('rejects a shell string that is not an argv array', () => {
    expect(() => command('"cargo test"')).toThrow();
  });
  test('rejects empty and nonstring argv entries', () => {
    for (const invalid of ['[]', '[""]', '["cargo",123]']) expect(() => command(invalid)).toThrow();
  });
  test('searches task titles and ids with locale-insensitive casing', () => {
    const tasks = [
      { id: 'TASK-1', title: 'Revisar API', prompt: 'Critérios' },
      { id: 'TASK-2', title: 'Outro', prompt: '' },
    ] as Task[];
    expect(filtered(tasks, 'api').map(task => task.id)).toEqual(['TASK-1']);
    expect(filtered(tasks, 'TASK-2').map(task => task.id)).toEqual(['TASK-2']);
  });
  test('displays microdollars in dollars without claiming unmeasured savings', () => {
    expect(usd(500000)).toBe('$0.50');
    expect(activeStates).not.toContain('NeedsYou');
  });
});

describe('agent resource selection', () => {
  test('keeps every enabled resource when nothing is selected', () => {
    expect(references('  ')).toBeNull();
    expect(references('house/guide, house/lint,')).toEqual(['house/guide', 'house/lint']);
  });
});

describe('loop status', () => {
  test('never presents an unfinished Loop as completed', () => {
    expect(loopStatus({ status: 'waiting', outcome: null })).toBe('Aguardando você');
    expect(loopStatus({ status: 'finished', outcome: 'exhausted' })).toBe('Limite atingido');
  });
});

test('a firing history line shows disposition, retries and skipped times', () => {
  expect(
    firingSummary({ status: 'failed', missed: 2, attempts: 3, target_id: null, error: 'capacity' })
  ).toBe('Falhou · 3 tentativa(s) com falha · 2 horário(s) pulado(s) · capacity');
});

test('a failed check-in says its items will be read again', () => {
  expect(checkinSummary({ outcome: 'failed', items: ['inbox/a.md'] })).toBe(
    'Falhou; os itens serão lidos de novo · inbox/a.md'
  );
});

describe('identifier fields', () => {
  test('use a pattern the browser can compile and enforce', () => {
    const field = new RegExp(`^(?:${idPattern})$`, 'v');
    expect(field.test('github-trabalho_2')).toBe(true);
    expect(field.test('com espaço')).toBe(false);
  });
});

describe('recurring agent choices', () => {
  test('offers only published agents with an HTTP model', () => {
    const choices = instanceAgents([
      { id: 'fast', model: { transport: 'openai' } },
      { id: 'api', revision: 1, model: { transport: 'openai' } },
      { id: 'cli', revision: 1, model: { transport: 'acp' } },
    ]);
    expect(choices.map(agent => agent.id)).toEqual(['api']);
  });
});
