// @vitest-environment happy-dom
import { describe, expect, test } from 'vitest';
import { escape, translator } from '../../src-ui/i18n.js';

const strings = { en: { hi: 'Hi {name}!', only: 'English only' }, de: { hi: 'Hallo {name}!' } };

describe('translator', () => {
  test('fills placeholders in the chosen language', () => {
    expect(translator(strings, 'de')('hi', { name: 'Ann' })).toBe('Hallo Ann!');
  });
  test('falls back to English, then to the key', () => {
    expect(translator(strings, 'de')('only')).toBe('English only');
    expect(translator(strings, 'de')('missing.key')).toBe('missing.key');
  });
  test('leaves unknown placeholders alone', () => {
    expect(translator(strings, 'en')('hi')).toBe('Hi {name}!');
  });
  test('escapes values for texts that carry markup', () => {
    const t = translator(strings, 'en', true);
    expect(t('hi', { name: '<img src=x onerror=alert(1)>' })).toBe('Hi &#60;img src=x onerror=alert(1)&#62;!');
  });
  test('plain texts are not escaped (they go to textContent)', () => {
    expect(translator(strings, 'en')('hi', { name: '<b>' })).toBe('Hi <b>!');
  });
});

test('escape covers the HTML special characters', () => {
  expect(escape(`&<>"'`)).toBe('&#38;&#60;&#62;&#34;&#39;');
});
