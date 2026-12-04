import { describe, expect, test } from 'bun:test';
import { command, filtered, usd, activeStates } from '../src/model';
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
    const tasks = [{ id: 'TASK-1', title: 'Revisar API', prompt: 'Critérios' }, { id: 'TASK-2', title: 'Outro', prompt: '' }] as Task[];
    expect(filtered(tasks, 'api').map(task => task.id)).toEqual(['TASK-1']);
    expect(filtered(tasks, 'TASK-2').map(task => task.id)).toEqual(['TASK-2']);
  });
  test('displays microdollars in dollars without claiming unmeasured savings', () => {
    expect(usd(500000)).toBe('$0.50');
    expect(activeStates).not.toContain('NeedsYou');
  });
});
