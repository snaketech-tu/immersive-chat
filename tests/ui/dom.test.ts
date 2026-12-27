// @vitest-environment happy-dom
import { describe, expect, test, vi } from 'vitest';
import type { Message } from '../../src-ui/bindings/Message';
import type { Part } from '../../src-ui/bindings/Part';
import { keyName, onEnter, renderMessage, renderParts } from '../../src-ui/dom.js';

const EVIL = '<img src=x onerror="window.pwned=1"><script>window.pwned=1</script>';

const message = (over: Partial<Message> = {}): Message =>
  ({
    platform: 'twitch',
    id: 'm1',
    login: 'ann',
    displayName: 'Ann',
    color: '#ff0000',
    badges: [],
    parts: [{ type: 'text', text: 'hello' }],
    text: 'hello',
    action: false,
    timestamp: 0,
    isSelf: false,
    mention: false,
    firstMessage: false,
    highlighted: false,
    system: '',
    avatar: '',
    canReply: true,
    fadeAfter: 0,
    kind: 'chat',
    delivery: 'delivered',
    ...over,
  }) as Message;

const t = (k: string): string => k;

describe('chat text is never HTML', () => {
  test('message text', () => {
    const box = document.createElement('div');
    renderParts(box, [{ type: 'text', text: EVIL }]);
    expect(box.textContent).toBe(EVIL);
    expect(box.querySelector('img, script')).toBeNull();
  });

  test('names, mentions, reply context and system texts', () => {
    const row = renderMessage(
      message({
        displayName: EVIL,
        parts: [{ type: 'mention', text: EVIL, login: 'x' }, { type: 'text', text: EVIL }],
        reply: { parentId: 'p', parentLogin: 'bob', parentDisplayName: EVIL, parentBody: EVIL },
      }),
      { t },
    );
    // The avatar is the only image, and nothing ran.
    expect([...row.querySelectorAll('img')].map((i) => i.className)).toEqual(['avatar empty']);
    expect(row.querySelector('script')).toBeNull();
    expect(row.querySelector('.name')?.textContent).toBe(EVIL);
    expect((window as unknown as { pwned?: number }).pwned).toBeUndefined();

    const sys = renderMessage(message({ kind: 'system', text: EVIL }), { t });
    expect(sys.querySelector('img, script')).toBeNull();
    expect(sys.textContent).toBe(EVIL);
  });

  test('an emote name is only alt text', () => {
    const box = document.createElement('div');
    renderParts(box, [{ type: 'emote', name: EVIL, url: 'https://cdn.example/e.png', url2x: '', provider: 'twitch', zeroWidth: false }]);
    const imgs = box.querySelectorAll('img');
    expect(imgs).toHaveLength(1);
    expect(imgs[0]?.getAttribute('alt')).toBe(EVIL);
    expect(box.querySelector('script')).toBeNull();
  });
});

describe('message rendering', () => {
  test('zero-width emotes stack on the emote before them', () => {
    const box = document.createElement('div');
    const emote = (name: string, zeroWidth: boolean): Part => ({ type: 'emote' as const, name, url: `https://cdn.example/${name}.png`, url2x: '', provider: '7tv', zeroWidth });
    renderParts(box, [emote('Base', false), emote('Rain', true)]);
    const wraps = box.querySelectorAll('.emote-wrap');
    expect(wraps).toHaveLength(1);
    expect(wraps[0]?.classList.contains('stack')).toBe(true);
    expect(wraps[0]?.querySelectorAll('img').length).toBe(2);
  });

  test('the "@parent" Twitch puts before a reply is left out', () => {
    const row = renderMessage(
      message({
        parts: [{ type: 'mention', text: '@Bob', login: 'bob' }, { type: 'text', text: ' thanks' }],
        reply: { parentId: 'p', parentLogin: 'Bob', parentDisplayName: 'Bob', parentBody: 'hi' },
      }),
      { t },
    );
    expect(row.querySelector('.body')?.textContent).toBe('thanks');
    expect(row.querySelector('.reply-ctx')?.textContent).toBe('↪ @Bob: hi');
  });

  test('a Twitch name in another script also shows the login', () => {
    const row = renderMessage(message({ displayName: 'ニンジャ', login: 'ninja' }), { t });
    expect(row.querySelector('.login-alt')?.textContent).toBe(' (ninja)');
  });

  test('a refused message is marked with the reason', () => {
    const row = renderMessage(message({ delivery: 'rejected', deliveryNote: 'Slow mode' }), { t });
    expect(row.textContent).toContain('Slow mode');
  });
});

test('keyName', () => {
  expect(keyName('Num3', false)).toBe('Num 3');
  expect(keyName('num3', true)).toBe('Num 3');
  expect(keyName('F9', false)).toBe('F9');
});

test('Enter that ends a word of the input method is not Enter for the page', () => {
  const field = document.createElement('input');
  const act = vi.fn();
  onEnter(field, act);
  const press = (init: KeyboardEventInit, code = 0): void => {
    field.dispatchEvent(Object.defineProperty(new KeyboardEvent('keydown', init), 'keyCode', { value: code }));
  };
  press({ key: 'Enter', isComposing: true });
  press({ key: 'Enter' }, 229); // WebKit: the composition is over already
  press({ key: 'a' });
  expect(act).not.toHaveBeenCalled();
  press({ key: 'Enter' }, 13);
  expect(act).toHaveBeenCalledOnce();
});
