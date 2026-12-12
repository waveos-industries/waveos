import { describe, expect, test } from 'bun:test';
import { conversationPrompts, followConversation } from '../src/conversation';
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
