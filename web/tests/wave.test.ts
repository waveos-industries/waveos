import { describe, expect, test } from 'bun:test';
import { buildWave } from '../src/components/wave';

const at = (millis: number) => new Date(millis).toISOString();

describe('buildWave', () => {
  test('is flat without events', () => {
    expect(buildWave([], 0, 100, 4)).toEqual([0, 0, 0, 0]);
  });
  test('gives one event in the middle a single full interval', () => {
    expect(buildWave([at(50)], 0, 100, 4)).toEqual([0, 0, 1, 0]);
  });
  test('ignores events outside the range', () => {
    expect(buildWave([at(50), at(400)], 0, 100, 4)).toEqual([0, 0, 1, 0]);
  });
  test('scales heights by the busiest interval', () => {
    expect(buildWave([at(10), at(60), at(61), at(100)], 0, 100, 4)).toEqual([0.5, 0, 1, 0.5]);
  });
  test('returns zeros for an empty range', () => {
    expect(buildWave([at(50)], 50, 50, 4)).toEqual([0, 0, 0, 0]);
  });
});
