import { describe, expect, test } from 'bun:test';
import {
  approvalNotice,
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
  spendSeries,
  eventTime,
  turnStatus,
  canHandoff,
  chosenAgent,
  localTime,
  formatShellArgv,
} from '../src/utils/model';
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

describe('event times', () => {
  test('reads store timestamps as UTC', () => {
    expect(eventTime('2026-12-12 13:04:05')).toBe(Date.UTC(2026, 11, 12, 13, 4, 5));
  });
  test('reads RFC 3339 timestamps', () => {
    expect(eventTime('2026-12-12T13:04:05Z')).toBe(Date.UTC(2026, 11, 12, 13, 4, 5));
    expect(eventTime('2026-12-12T10:04:05-03:00')).toBe(Date.UTC(2026, 11, 12, 13, 4, 5));
  });
});

describe('spend series', () => {
  const now = new Date(2026, 11, 12, 15, 0).getTime();

  test('fills the days without spend with zero, oldest first', () => {
    expect(spendSeries([{ day: '2026-12-11', cost_micros: 5 }], now, 3)).toEqual([
      { day: '2026-12-10', cost_micros: 0 },
      { day: '2026-12-11', cost_micros: 5 },
      { day: '2026-12-12', cost_micros: 0 },
    ]);
  });

  test('ignores days outside the range', () => {
    expect(spendSeries([{ day: '2026-11-01', cost_micros: 9 }], now, 1)).toEqual([
      { day: '2026-12-12', cost_micros: 0 },
    ]);
  });

  test('preserves daily token counts when present', () => {
    expect(spendSeries([{ day: '2026-12-12', cost_micros: 0, tokens: 4200 }], now, 2)).toEqual([
      { day: '2026-12-11', cost_micros: 0, tokens: 0 },
      { day: '2026-12-12', cost_micros: 0, tokens: 4200 },
    ]);
  });
});

describe('qa fixes', () => {
  test('explains invalid verify command JSON in Portuguese', () => {
    expect(() => command('["cargo"')).toThrow(
      'Use uma lista JSON de argumentos, como ["cargo", "test"].'
    );
  });
  test('translates run turn statuses', () => {
    expect(turnStatus('completed')).toBe('Concluído');
    expect(turnStatus('active')).toBe('Em andamento');
  });
  test('offers handoff only for planned tasks or tasks waiting on the user', () => {
    expect(canHandoff('Planned')).toBe(true);
    expect(canHandoff('NeedsYou')).toBe(true);
    for (const state of ['Done', 'Canceled', 'InProgress'] as const)
      expect(canHandoff(state)).toBe(false);
  });
  test('falls back to the first agent when the choice is missing or agents load later', () => {
    expect(chosenAgent([], '')).toBe('');
    expect(chosenAgent([{ id: 'a' }, { id: 'b' }], '')).toBe('a');
    expect(chosenAgent([{ id: 'a' }, { id: 'b' }], 'b')).toBe('b');
  });
  test('renders run start times in local time', () => {
    expect(localTime('2026-12-12 13:04:05')).toBe(
      new Date(Date.UTC(2026, 11, 12, 13, 4, 5)).toLocaleString('pt-BR')
    );
    expect(localTime('2026-12-12 13:04:05')).not.toContain('2026-12-12');
  });
  test('formats verify argv arrays as copyable single-line shell commands', () => {
    expect(formatShellArgv(['test', '-s', 'docs/marketplace-parity/duplicates.md'])).toBe(
      'test -s docs/marketplace-parity/duplicates.md'
    );
    expect(formatShellArgv(['sh', '-c', 'echo "hello world"'])).toBe(`sh -c 'echo "hello world"'`);
    expect(formatShellArgv(['grep', "don't", 'a.txt'])).toBe(`grep 'don'\\''t' a.txt`);
    expect(formatShellArgv([])).toBe('');
  });
});

describe('approvalNotice', () => {
  test('confirms the resumed run when it started', () => {
    expect(approvalNotice(null)).toEqual({
      message: 'Aprovado. Retomando a execução.',
      tone: 'success',
    });
    expect(approvalNotice(undefined).tone).toBe('success');
  });

  test('surfaces why the run did not start without hiding the approval', () => {
    const notice = approvalNotice('Limite de oito execuções simultâneas atingido');
    expect(notice.tone).toBe('attention');
    expect(notice.message).toContain('Aprovado, mas a execução não iniciou');
    expect(notice.message).toContain('Limite de oito');
  });
});
