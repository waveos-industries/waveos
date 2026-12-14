import { describe, expect, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { Avatar } from '../src/components/avatar';
import { agentState, agentWork, isPaused } from '../src/utils/model';
import type { Agent, AgentInstance, Task } from '../src/types';

const agent = { id: 'fast' } as Agent;
const task = (state: Task['state'], extra: Partial<Task> = {}) =>
  ({ state, tier: 'fast', ...extra }) as Task;
const draw = (id: string) => renderToStaticMarkup(createElement(Avatar, { id, state: 'working' }));

describe('Avatar', () => {
  test('draws the same agent the same way', () => {
    expect(draw('revisor')).toBe(draw('revisor'));
  });
  test('tells agents apart', () => {
    expect(new Set(['fast', 'deep', 'revisor', 'docs'].map(draw)).size).toBeGreaterThan(1);
  });
  test('combines every color with every crest', () => {
    const designs = Array.from({ length: 200 }, (_, index) => draw(`agent-${index}`));
    expect(new Set(designs).size).toBe(12);
  });
  test('keeps the agent drawing when no color or label is given', () => {
    const plain = draw('revisor');
    const explicit = renderToStaticMarkup(
      createElement(Avatar, { id: 'revisor', state: 'working', color: undefined, label: undefined })
    );
    expect(explicit).toBe(plain);
  });
  test('paints the crest with a given color and names it', () => {
    const html = renderToStaticMarkup(
      createElement(Avatar, { id: 'Ana', state: 'working', color: '#10b981', label: 'Ana' })
    );
    expect(html).toContain('fill="#10b981"');
    expect(html).toContain('aria-label="Ana"');
  });
  test('names each state in text', () => {
    const labels = {
      working: 'Trabalhando',
      needs: 'Sua vez',
      resting: 'Descansando',
      paused: 'Pausado',
    } as const;
    for (const [state, label] of Object.entries(labels)) {
      const html = renderToStaticMarkup(
        createElement(Avatar, { id: 'fast', state: state as keyof typeof labels })
      );
      expect(html).toContain(`aria-label="${label}"`);
      expect(html).toContain(`avatar-${state}`);
      expect(html.includes('avatar-ping')).toBe(state === 'needs');
    }
  });
});

describe('agentState', () => {
  test('is resting without work', () => {
    expect(agentState(agent, [task('Done'), task('Planned')])).toBe('resting');
  });
  test('is working with an active task', () => {
    expect(agentState(agent, [task('Verifying')])).toBe('working');
  });
  test('puts a decision before other work', () => {
    expect(agentState(agent, [task('InProgress'), task('NeedsYou')])).toBe('needs');
  });
  test('follows an explicit assignment over the tier', () => {
    expect(agentState(agent, [task('InProgress', { agent: 'revisor' })])).toBe('resting');
  });
  test('ignores archived tasks', () => {
    expect(agentState(agent, [task('NeedsYou', { archived: true })])).toBe('resting');
  });
  test('is paused only when there is nothing to do', () => {
    expect(agentState(agent, [], true)).toBe('paused');
    expect(agentState(agent, [task('InProgress')], true)).toBe('working');
  });
});

describe('agentWork', () => {
  test('picks the task waiting for a decision over the running one', () => {
    const work = agentWork(agent, [task('InProgress', { id: 'a' }), task('NeedsYou', { id: 'b' })]);
    expect(work.current?.id).toBe('b');
    expect(work.tasks.map(item => item.id)).toEqual(['a', 'b']);
  });
  test('has no current task while resting', () => {
    expect(agentWork(agent, [task('Done')]).current).toBeUndefined();
  });
});

describe('isPaused', () => {
  const instance = (agent_id: string, enabled: boolean) => ({ agent_id, enabled }) as AgentInstance;
  test('needs every recurring instance of the agent to be off', () => {
    expect(isPaused('fast', [instance('fast', false), instance('deep', true)])).toBe(true);
    expect(isPaused('fast', [instance('fast', false), instance('fast', true)])).toBe(false);
  });
  test('is false without instances', () => {
    expect(isPaused('fast', [])).toBe(false);
  });
});
