import { describe, expect, test } from 'bun:test';
import { blockedNotice, terminalPath } from '../src/utils/model';

describe('terminal protocol', () => {
  test('reads the reason when the server blocks typing', () => {
    expect(blockedNotice('{"blocked":"Aguarde os agentes"}')).toBe('Aguarde os agentes');
  });
  test('ignores frames that are not a block notice', () => {
    expect(blockedNotice('{"other":1}')).toBeNull();
    expect(blockedNotice('not json')).toBeNull();
  });
  test('asks for the worktree of the selected task', () => {
    expect(terminalPath('')).toBe('/api/terminal/pty');
    expect(terminalPath('TASK 1')).toBe('/api/terminal/pty?task=TASK%201');
  });
});
