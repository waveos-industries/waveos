import { afterEach, describe, expect, test } from 'bun:test';
import { api } from '../src/api/api';

const original = globalThis.fetch;
afterEach(() => {
  globalThis.fetch = original;
});

describe('api', () => {
  test('explains in Portuguese when WaveOS cannot be reached', async () => {
    globalThis.fetch = (async () => {
      throw new TypeError('Failed to fetch');
    }) as unknown as typeof fetch;
    await expect(api('me')).rejects.toThrow(
      'Não foi possível falar com o WaveOS. Confira se o wave ui ainda está rodando e tente de novo.'
    );
  });
  test('keeps cancellations as they are', async () => {
    globalThis.fetch = (async () => {
      throw new DOMException('The operation was aborted.', 'AbortError');
    }) as unknown as typeof fetch;
    await expect(api('me')).rejects.toMatchObject({ name: 'AbortError' });
  });
});
