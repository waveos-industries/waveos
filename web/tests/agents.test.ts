import { describe, expect, test } from 'bun:test';
import { createElement } from 'react';
import { renderToStaticMarkup } from 'react-dom/server';
import { AgentForm } from '../src/screens/agents';
import type { Agent, Snapshot } from '../src/types';

const model = {
  transport: 'acp',
  name: '',
  runtime: '',
  command: ['agent'],
  endpoint: '',
  api_key_env: '',
  input_micros_per_million: 0,
  output_micros_per_million: 0,
  max_output_tokens: 1000,
};
const saved = {
  id: 'agent-saved',
  name: 'Salvo',
  description: '',
  tier: 'deep',
  model,
} as unknown as Agent;
const data = {
  agents: [saved],
  config: { models: { fast: model, deep: model }, policy: {} },
} as unknown as Snapshot;
const render = (agent: Agent) =>
  renderToStaticMarkup(createElement(AgentForm, { data, agent, close: () => {} }));

describe('agent form', () => {
  test('offers deletion only for a saved agent', () => {
    expect(render(saved)).toContain('Excluir agente');
    expect(render({ ...saved, id: 'agent-new', name: '' })).not.toContain('Excluir agente');
  });

  test('offers a markdown attachment for custom agents only', () => {
    expect(render(saved)).toContain('Anexar .md');
    expect(render({ ...saved, id: 'deep' })).not.toContain('Anexar .md');
  });
});
