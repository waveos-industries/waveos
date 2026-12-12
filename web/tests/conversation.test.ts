import { describe, expect, test } from 'bun:test';
import {
  conversationEvents,
  conversationPrompts,
  followConversation,
} from '../src/utils/conversation';
import type { Event } from '../src/types';

const marker = '\n\n---\nFollow-up:\n';
const message = (payload: unknown, seq = 1): Event => ({
  seq,
  kind: 'user_message',
  payload,
  created_at: '2026-12-12T12:00:00Z',
});

describe('conversation prompts', () => {
  test('keeps the original request and removes follow-ups represented by events', () => {
    expect(
      conversationPrompts(`Original${marker}Next${marker}Last`, [
        message('Next'),
        message('Last', 2),
      ])
    ).toEqual(['Original']);
  });

  test('preserves inherited follow-ups without corresponding user messages', () => {
    expect(
      conversationPrompts(`Original${marker}Inherited${marker}Next`, [message('Next')])
    ).toEqual(['Original', 'Inherited']);
  });

  test('matches repeated instructions one occurrence at a time', () => {
    expect(conversationPrompts(`Original${marker}Again${marker}Again`, [message('Again')])).toEqual(
      ['Original', 'Again']
    );
  });

  test('does not use agent messages or partial matches to hide instructions', () => {
    expect(
      conversationPrompts(`Original${marker}Next step`, [
        { ...message('Next step'), kind: 'agent_chunk' },
        message('Next'),
        message({ text: 'Next step' }),
      ])
    ).toEqual(['Original', 'Next step']);
  });

  test('handles a message containing the follow-up marker without duplicating it', () => {
    expect(
      conversationPrompts(`Original${marker}Text${marker}Example`, [
        message(`Text${marker}Example`),
      ])
    ).toEqual(['Original']);
  });

  test('preserves prompts verbatim when there are no follow-ups', () => {
    expect(conversationPrompts('Original\n', [message('Original')])).toEqual(['Original\n']);
  });
});

describe('conversation following', () => {
  test('starts following when opening, switching tasks or returning to conversation', () => {
    expect(followConversation(false, { kind: 'open' })).toBe(true);
  });

  test('follows content growth only while following is enabled', () => {
    expect(followConversation(true, { kind: 'update' })).toBe(true);
    expect(followConversation(false, { kind: 'update' })).toBe(false);
  });

  test('pauses when reading older content and resumes near the bottom', () => {
    expect(
      followConversation(true, {
        kind: 'scroll',
        scrollTop: 100,
        scrollHeight: 1000,
        clientHeight: 300,
      })
    ).toBe(false);
    expect(
      followConversation(false, {
        kind: 'scroll',
        scrollTop: 690,
        scrollHeight: 1000,
        clientHeight: 300,
      })
    ).toBe(true);
    expect(
      followConversation(false, {
        kind: 'scroll',
        scrollTop: 0,
        scrollHeight: 100,
        clientHeight: 300,
      })
    ).toBe(true);
  });

  test('always resumes following on send', () => {
    expect(followConversation(false, { kind: 'send' })).toBe(true);
  });
});

describe('conversation summaries', () => {
  const event = (kind: string, payload: unknown): Event => ({ ...message(payload), kind });
  const chunk = (text: string) => event('agent_chunk', text);
  const summary = (text: string) => event('agent_summary', text);

  test.each([
    ['identical text', [chunk('Hello'), summary('Hello')], ['agent_chunk']],
    [
      'chunks separated by tools',
      [chunk('Hello '), event('tool_activity', 'Read'), chunk('world'), summary('Hello world')],
      ['agent_chunk', 'tool_activity', 'agent_chunk'],
    ],
    [
      'transport metadata',
      [chunk('Hello'), event('acp_session', { session_id: 'session' }), summary('Hello')],
      ['agent_chunk', 'acp_session'],
    ],
    [
      'new execution has its own summary',
      [
        chunk('First'),
        summary('First'),
        event('state', { state: 'InProgress' }),
        chunk('Second'),
        summary('First'),
      ],
      ['agent_chunk', 'state', 'agent_chunk', 'agent_summary'],
    ],
    ['summary only', [summary('Hello')], ['agent_summary']],
    ['additional text', [chunk('Hello'), summary('Hello world')], ['agent_chunk', 'agent_summary']],
    ['different text', [chunk('Hello'), summary('World')], ['agent_chunk', 'agent_summary']],
    [
      'truncated summary tail',
      [chunk('Olá mundo'), summary('[truncated]\nmundo')],
      ['agent_chunk'],
    ],
    [
      'truncated chunk missing text',
      [chunk('[truncated]\nmundo'), summary('Olá mundo')],
      ['agent_chunk', 'agent_summary'],
    ],
    [
      'matching truncated tails',
      [chunk('[truncated]\nmundo'), summary('[truncated]\nmundo')],
      ['agent_chunk'],
    ],
    [
      'gap between chunks',
      [chunk('Hello '), chunk('[truncated]\nworld'), summary('Hello world')],
      ['agent_chunk', 'agent_chunk', 'agent_summary'],
    ],
    ['tiny limit prefix', [chunk('Hello world'), summary('Hello')], ['agent_chunk']],
    [
      'tiny chunk prefix loses text',
      [chunk('Hello'), summary('Hello world')],
      ['agent_chunk', 'agent_summary'],
    ],
    ['matching redaction', [chunk('Key [REDACTED]'), summary('Key [REDACTED]')], ['agent_chunk']],
    [
      'redaction across chunk boundary',
      [chunk('Key fic'), chunk('tional'), summary('Key [REDACTED]')],
      ['agent_chunk', 'agent_chunk', 'agent_summary'],
    ],
    [
      'redaction cuts chunk',
      [chunk('[truncated]\nACTED]'), summary('[REDACTED]')],
      ['agent_chunk', 'agent_summary'],
    ],
    [
      'previous summary boundary',
      [chunk('Hello'), summary('Hello'), summary('Hello')],
      ['agent_chunk', 'agent_summary'],
    ],
    [
      'state boundary after failed execution',
      [chunk('Hello'), event('state', { state: 'NeedsYou' }), summary('Hello')],
      ['agent_chunk', 'state', 'agent_summary'],
    ],
    [
      'user message boundary',
      [chunk('Hello'), event('user_message', 'Again'), summary('Hello')],
      ['agent_chunk', 'user_message', 'agent_summary'],
    ],
    [
      'non-string summary',
      [chunk('Hello'), event('agent_summary', { text: 'Hello' })],
      ['agent_chunk', 'agent_summary'],
    ],
    [
      'non-string chunk',
      [event('agent_chunk', { text: 'Hello' }), summary('Hello')],
      ['agent_chunk', 'agent_summary'],
    ],
    ['empty summary without chunks', [summary('')], ['agent_summary']],
  ])('%s', (_name, events, kinds) => {
    const original = structuredClone(events);
    expect(conversationEvents(events as Event[]).map(item => item.kind)).toEqual(kinds);
    expect(events).toEqual(original);
  });
});
