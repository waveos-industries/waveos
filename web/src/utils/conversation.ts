import type { Event } from '../types';

export function conversationPrompts(prompt: string, events: readonly Event[]): string[] {
  const marker = '\n\n---\nFollow-up:\n';
  const [original, ...followups] = prompt.split(marker);
  const messages = events
    .filter(event => event.kind === 'user_message' && typeof event.payload === 'string')
    .map(event => (event.payload as string).trim());
  const result = [original];
  for (let index = 0; index < followups.length; index++) {
    let matched = false;
    for (let end = followups.length; end > index; end--) {
      const messageIndex = messages.indexOf(followups.slice(index, end).join(marker).trim());
      if (messageIndex === -1) continue;
      messages.splice(messageIndex, 1);
      index = end - 1;
      matched = true;
      break;
    }
    if (!matched) result.push(followups[index]);
  }
  return result;
}

type FollowEvent =
  | { kind: 'open' | 'send' | 'update' }
  | { kind: 'scroll'; scrollTop: number; scrollHeight: number; clientHeight: number };

export function followConversation(following: boolean, event: FollowEvent): boolean {
  if (event.kind === 'open' || event.kind === 'send') return true;
  if (event.kind === 'scroll') {
    return event.scrollHeight - event.clientHeight - event.scrollTop <= 48;
  }
  return following;
}

export function conversationEvents(events: readonly Event[]): Event[] {
  let chunks = '';
  return events.filter(event => {
    if (event.kind === 'agent_chunk') {
      chunks = typeof event.payload === 'string' ? chunks + event.payload : '';
    } else if (event.kind === 'agent_summary') {
      const text =
        typeof event.payload === 'string' ? event.payload.replace(/^\[truncated\]\n/, '') : null;
      const repeated = text !== null && chunks.length > 0 && chunks.includes(text);
      chunks = '';
      return !repeated;
    } else if (event.kind === 'state' || event.kind === 'user_message') {
      chunks = '';
    }
    return true;
  });
}
