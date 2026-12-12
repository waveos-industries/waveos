import { describe, expect, test } from 'bun:test';
import { sessionTree, shortId, subtasks, taskAvatarState } from '../src/utils/model';
import type { Task } from '../src/types';

const task = (id: string, extra: Partial<Task> = {}) =>
  ({ id, state: 'Planned', ...extra }) as Task;
const link = (parent_task_id: string, child_task_id: string) => ({
  parent_task_id,
  child_task_id,
});
const rows = (tree: ReturnType<typeof sessionTree>, part: 'needs' | 'rest' = 'rest') =>
  tree[part].map(row => `${row.depth}:${row.task.id}`);

describe('sessionTree', () => {
  test('indents children under the task that delegated them', () => {
    const tasks = [task('c'), task('a'), task('b'), task('d')];
    const tree = sessionTree(tasks, [link('a', 'b'), link('b', 'c')]);
    expect(rows(tree)).toEqual(['0:a', '1:b', '2:c', '0:d']);
  });
  test('pins decisions on top with their subtasks under them', () => {
    const tree = sessionTree([task('a', { state: 'NeedsYou' }), task('b')], [link('a', 'b')]);
    expect(rows(tree, 'needs')).toEqual(['0:a', '1:b']);
    expect(rows(tree)).toEqual([]);
  });
  test('leaves out archived, parked and canceled tasks, except the open one', () => {
    const tasks = [
      task('a', { archived: true }),
      task('b', { parked: true }),
      task('c', { state: 'Canceled' }),
      task('d', { state: 'Canceled' }),
    ];
    expect(rows(sessionTree(tasks, [], 'd'))).toEqual(['0:d']);
  });
});

describe('subtasks', () => {
  test('returns the children of a task in delegation order', () => {
    const tasks = [task('c'), task('b'), task('a')];
    const links = [link('a', 'b'), link('a', 'c'), link('b', 'x')];
    expect(subtasks('a', tasks, links).map(item => item.id)).toEqual(['b', 'c']);
  });
});

describe('taskAvatarState', () => {
  test('follows the state of one task', () => {
    expect(taskAvatarState(task('a', { state: 'NeedsYou' }))).toBe('needs');
    expect(taskAvatarState(task('a', { state: 'Verifying' }))).toBe('working');
    expect(taskAvatarState(task('a', { state: 'Done' }))).toBe('resting');
  });
});

test('shortens only long task ids', () => {
  expect(shortId('CHILD-3837d148f3be8acca749b90d2b31b168')).toBe('CHILD-3837…b168');
  expect(shortId('demo-release')).toBe('demo-release');
});
