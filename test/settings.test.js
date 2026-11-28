'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { sanitize, normalizeChannel, parseList, sanitizeUrl, DEFAULTS } = require('../src/shared/settings-schema');
const { sanitizeTheme, findTheme, themeToCss, BUILT_IN } = require('../src/shared/themes');
const { shouldShow, fadeAfter, twitchEventCategory } = require('../src/shared/filters');
const { deepMerge } = require('../src/main/store');
const { newer } = require('../src/main/updates');

test('sanitize fills defaults from nothing', () => {
  const s = sanitize(null);
  assert.equal(s.general.language, 'de');
  assert.equal(s.twitch.fadeTimeout, 30);
  assert.equal(s.hotkeys.reply, DEFAULTS.hotkeys.reply);
  assert.deepEqual(s.twitch.blacklist, []);
});

test('sanitize clamps and rejects junk', () => {
  const s = sanitize({ general: { opacity: 5, maxMessages: 'x', language: 'fr' }, twitch: { fadeTimeout: 999, channel: 'https://www.twitch.tv/SnakeTech' }, overlay: { bounds: { x: 1, y: 2, width: 10, height: 10 } } });
  assert.equal(s.general.opacity, 1);
  assert.equal(s.general.maxMessages, 60);
  assert.equal(s.general.language, 'de');
  assert.equal(s.twitch.fadeTimeout, 300);
  assert.equal(s.twitch.channel, 'snaketech');
  assert.equal(s.overlay.bounds, null);
});

test('sanitize migrates the first settings format', () => {
  const s = sanitize({ channel: 'foo', hideFromCapture: false });
  assert.equal(s.twitch.channel, 'foo');
  assert.equal(s.general.hideFromCapture, false);
});

test('normalizeChannel / parseList / sanitizeUrl', () => {
  assert.equal(normalizeChannel('#Foo_Bar'), 'foo_bar');
  assert.equal(normalizeChannel('kick.com/some-one', 'kick.com'), 'some-one');
  assert.equal(normalizeChannel('bad name!'), '');
  assert.deepEqual(parseList('Nightbot, @Foo  foo;bar'), ['nightbot', 'foo', 'bar']);
  assert.equal(sanitizeUrl('javascript:alert(1)'), '');
  assert.equal(sanitizeUrl('https://example.com/x'), 'https://example.com/x');
});

test('deepMerge merges nested objects and replaces arrays', () => {
  const r = deepMerge({ a: { b: 1, c: [1, 2] }, d: 1 }, { a: { c: [3] } });
  assert.deepEqual(r, { a: { b: 1, c: [3] }, d: 1 });
});

test('themes: sanitize rejects CSS injection and clamps', () => {
  const t = sanitizeTheme({ name: 'X', fontSize: 999, messageBackground: 'red; background:url(x)', fontFamily: 'Arial', textShadow: 'yes' });
  assert.equal(t.fontSize, 48);
  assert.equal(t.messageBackground, BUILT_IN[0].messageBackground);
  assert.equal(t.fontFamily, 'Arial');
  assert.equal(t.textShadow, true);
  assert.equal(t.builtIn, false);
  // a user theme can't claim a built-in id
  assert.notEqual(sanitizeTheme({ id: 'default' }).id, 'default');
});

test('themes: find + css', () => {
  assert.equal(findTheme('bubble').name, 'Bubble');
  assert.equal(findTheme('missing').id, 'default');
  const css = themeToCss(findTheme('compact'));
  assert.equal(css.vars['--font-size'], '13px');
  assert.equal(css.classes.avatars, false);
});

test('filters: blacklist, bots, commands, events', () => {
  const s = sanitize({ twitch: { showBots: false, hideCommands: true, blacklist: 'troll', events: { raids: false } }, youtube: { events: false } });
  const base = { platform: 'twitch', kind: 'chat', login: 'viewer', displayName: 'Viewer', text: 'hi' };
  assert.ok(shouldShow(base, s));
  assert.ok(!shouldShow({ ...base, login: 'troll' }, s));
  assert.ok(!shouldShow({ ...base, login: 'nightbot' }, s));
  assert.ok(!shouldShow({ ...base, text: '!uptime' }, s));
  assert.ok(!shouldShow({ ...base, kind: 'event', eventCategory: 'raids' }, s));
  assert.ok(shouldShow({ ...base, kind: 'event', eventCategory: 'subscriptions' }, s));
  assert.ok(!shouldShow({ platform: 'youtube', kind: 'superchat', login: 'a' }, s));
  assert.ok(shouldShow({ platform: 'twitch', kind: 'system' }, s));
  assert.equal(twitchEventCategory('resub'), 'subscriptions');
  assert.equal(twitchEventCategory('raid'), 'raids');
  assert.equal(twitchEventCategory('bitsbadgetier'), 'other');
});

test('fadeAfter respects per-platform settings', () => {
  const s = sanitize({ kick: { fade: false }, youtube: { fadeTimeout: 12 } });
  assert.equal(fadeAfter({ platform: 'kick' }, s), 0);
  assert.equal(fadeAfter({ platform: 'youtube' }, s), 12);
});

test('update version compare', () => {
  assert.ok(newer('v0.2.0', '0.1.9'));
  assert.ok(!newer('0.1.0', '0.1.0'));
  assert.ok(!newer('0.0.9', '0.1.0'));
});
