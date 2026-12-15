import { describe, expect, test } from 'bun:test';
import {
  closeTabInLayout,
  firstTab,
  isSessionTab,
  navigateLayout,
  normalizeLayout,
  openTabInLayout,
  shouldShowTabStrip,
} from '../src/utils/layout';
import type { Tab } from '../src/types';

const taskA: Tab = { key: 'task:a', view: 'sessions', task: 'a', title: 'Tarefa A' };
const taskB: Tab = { key: 'task:b', view: 'sessions', task: 'b', title: 'Tarefa B' };

describe('layout tabs', () => {
  test('replaces fixed sidebar screen instead of accumulating tabs', () => {
    let layout = { tabs: [firstTab], active: 'home', split: false };
    layout = navigateLayout(layout, 'agents', 'Agentes');
    layout = navigateLayout(layout, 'marketplace', 'Marketplace');
    layout = navigateLayout(layout, 'worktrees', 'Workspaces');
    expect(layout.tabs).toEqual([{ key: 'worktrees', view: 'worktrees', title: 'Workspaces' }]);
    expect(layout.active).toBe('worktrees');
    expect(shouldShowTabStrip(layout)).toBe(false);
  });

  test('keeps open task tabs when navigating sidebar screens', () => {
    let layout = { tabs: [firstTab], active: 'home', split: false };
    layout = openTabInLayout(layout, taskA);
    expect(shouldShowTabStrip(layout)).toBe(true);
    layout = navigateLayout(layout, 'agents', 'Agentes');
    expect(layout.tabs.map(tab => tab.key)).toEqual(['agents', 'task:a']);
    expect(layout.active).toBe('agents');
    layout = navigateLayout(layout, 'marketplace', 'Marketplace');
    expect(layout.tabs.map(tab => tab.key)).toEqual(['marketplace', 'task:a']);
  });

  test('hides tab strip again after closing the last task tab', () => {
    let layout = openTabInLayout({ tabs: [firstTab], active: 'home', split: false }, taskA);
    layout = closeTabInLayout(layout, 'task:a');
    expect(layout.tabs).toEqual([firstTab]);
    expect(shouldShowTabStrip(layout)).toBe(false);
  });

  test('keeps tab strip visible when a single task tab remains open', () => {
    let layout = openTabInLayout({ tabs: [firstTab], active: 'home', split: false }, taskA);
    layout = closeTabInLayout(layout, 'home');
    expect(layout.tabs).toEqual([taskA]);
    expect(shouldShowTabStrip(layout)).toBe(true);
    expect(isSessionTab(layout.tabs[0])).toBe(true);
  });

  test('normalizes persisted layout with many accumulated sidebar tabs', () => {
    const normalized = normalizeLayout(
      [
        firstTab,
        { key: 'agents', view: 'agents', title: 'Agentes' },
        { key: 'marketplace', view: 'marketplace', title: 'Marketplace' },
        taskA,
        taskB,
      ],
      'marketplace'
    );
    expect(normalized.tabs.map(tab => tab.key)).toEqual(['marketplace', 'task:a', 'task:b']);
    expect(normalized.active).toBe('marketplace');
  });
});
