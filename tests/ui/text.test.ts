import { describe, expect, test } from 'vitest';
import { matchByName, recallIndex, sentLength, withReplaced, wordAt } from '../../src-ui/text.js';

describe('matchByName', () => {
  const names = ['KEKW', 'Kappa', 'LUL', 'peepoKEK', 'KEK', 'monkaS'];
  const find = (q: string, limit = 10): string[] => matchByName(names, q, (n) => n, limit);

  test('prefix matches first, shortest first, then matches inside the name', () => {
    expect(find('kek')).toEqual(['KEK', 'KEKW', 'peepoKEK']);
  });
  test('is case-insensitive and respects the limit', () => {
    expect(find('K', 2)).toEqual(['KEK', 'KEKW']);
  });
  test('an empty query lists everything by length, nothing "inside"', () => {
    expect(find('')).toEqual(['LUL', 'KEK', 'KEKW', 'Kappa', 'monkaS', 'peepoKEK']);
  });
  test('no match', () => {
    expect(find('xyz')).toEqual([]);
  });
});

describe('wordAt', () => {
  test('the word ending at the caret', () => {
    expect(wordAt('hello @nin', 10)).toEqual({ start: 6, end: 10, word: '@nin' });
    expect(wordAt('hello @nin rest', 10)).toEqual({ start: 6, end: 10, word: '@nin' });
  });
  test('after a space there is no word', () => {
    expect(wordAt('hello ', 6)).toEqual({ start: 6, end: 6, word: '' });
  });
});

describe('withReplaced', () => {
  test('replaces the word and adds one space', () => {
    expect(withReplaced('hi :jo', 3, 6, '😂')).toEqual({ value: 'hi 😂 ', caret: 6 });
  });
  test('no second space when one follows', () => {
    expect(withReplaced('hi KE there', 3, 5, 'KEKW')).toEqual({ value: 'hi KEKW there', caret: 8 });
  });
});

describe('sentLength', () => {
  test('counts characters, not UTF-16 units', () => {
    expect(sentLength('😂😂')).toBe(2);
    expect('😂😂').toHaveLength(4);
  });
  test('a YouTube reply counts the "@Name " it goes out with', () => {
    expect(sentLength('hi', 'Ann')).toBe(2 + 4 + 1);
  });
  test('unless the name was typed already (any case)', () => {
    expect(sentLength('@ann hi', 'Ann')).toBe(7);
  });
});

describe('recallIndex', () => {
  test('Up from the empty field goes to the newest, then older, stopping at the oldest', () => {
    expect(recallIndex(-1, 3, -1)).toBe(2);
    expect(recallIndex(2, 3, -1)).toBe(1);
    expect(recallIndex(0, 3, -1)).toBe(0);
  });
  test('Down goes newer and past the newest back to the empty field', () => {
    expect(recallIndex(1, 3, 1)).toBe(2);
    expect(recallIndex(2, 3, 1)).toBe(-1);
  });
});
