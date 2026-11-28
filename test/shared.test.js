'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { parseLine, parseEmotesTag, parseBadgesTag, parseAction, unescapeTagValue, escapeTagValue } = require('../src/shared/irc');
const { tokenize, mentions, searchEmotes } = require('../src/shared/emotes');
const { readableColor, defaultColorFor } = require('../src/shared/color');
const { replaceShortcodes, searchEmoji } = require('../src/shared/emoji');
const { tokenizeKick } = require('../src/shared/kick-parse');

test('parseLine: PRIVMSG with tags', () => {
  const m = parseLine('@badge-info=;badges=broadcaster/1;color=#FF0000;display-name=Snake;emotes=25:0-4;id=abc;user-id=1 :snake!snake@snake.tmi.twitch.tv PRIVMSG #chan :Kappa hello world');
  assert.equal(m.command, 'PRIVMSG');
  assert.equal(m.nick, 'snake');
  assert.deepEqual(m.params, ['#chan', 'Kappa hello world']);
  assert.equal(m.tags['display-name'], 'Snake');
  assert.equal(m.tags['badge-info'], '');
});

test('parseLine: PING and server prefix', () => {
  assert.deepEqual(parseLine('PING :tmi.twitch.tv').params, ['tmi.twitch.tv']);
  const m = parseLine(':tmi.twitch.tv 001 justinfan1 :Welcome, GLHF!');
  assert.equal(m.nick, null);
  assert.equal(m.command, '001');
});

test('tag escaping round trip', () => {
  const raw = 'a;b c\\d\r\n';
  assert.equal(unescapeTagValue(escapeTagValue(raw)), raw);
  assert.equal(unescapeTagValue('trailing\\'), 'trailing');
  assert.equal(unescapeTagValue('x\\y'), 'xy');
});

test('parseEmotesTag sorts and validates', () => {
  assert.deepEqual(parseEmotesTag('25:6-10/1902:0-4'), [{ id: '1902', start: 0, end: 4 }, { id: '25', start: 6, end: 10 }]);
  assert.deepEqual(parseEmotesTag(''), []);
  assert.deepEqual(parseEmotesTag('25:5-2'), []);
});

test('parseBadgesTag / parseAction', () => {
  assert.deepEqual(parseBadgesTag('broadcaster/1,subscriber/12'), [{ set: 'broadcaster', version: '1' }, { set: 'subscriber', version: '12' }]);
  assert.deepEqual(parseAction('\u0001ACTION waves\u0001'), { action: true, text: 'waves' });
  assert.deepEqual(parseAction('hi'), { action: false, text: 'hi' });
});

test('tokenize: twitch ranges use code points (emoji before emote)', () => {
  // "😀 Kappa" – the emoji is 2 UTF-16 units but 1 code point, so Kappa is at 2-6
  const parts = tokenize('😀 Kappa hi', [{ id: '25', start: 2, end: 6 }]);
  assert.equal(parts[0].text, '😀 ');
  assert.equal(parts[1].type, 'emote');
  assert.equal(parts[1].name, 'Kappa');
  assert.equal(parts[2].text, ' hi');
});

test('tokenize: third-party emotes by name, mentions, spacing kept', () => {
  const named = new Map([['KEKW', { name: 'KEKW', url: 'u', provider: '7tv' }]]);
  const parts = tokenize('@Snake_1, KEKW  lol', [], named);
  assert.deepEqual(parts.map((p) => p.type), ['mention', 'text', 'emote', 'text']);
  assert.equal(parts[0].login, 'snake_1');
  assert.equal(parts[1].text, ', ');
  assert.equal(parts[3].text, '  lol');
});

test('mentions matches whole words only', () => {
  assert.ok(mentions('hey @SnakeTech!', 'snaketech'));
  assert.ok(mentions('snaketech hi', 'snaketech'));
  assert.ok(!mentions('snaketechfan', 'snaketech'));
});

test('searchEmotes: prefix first, then substring', () => {
  const list = [{ name: 'omegaLUL' }, { name: 'LUL' }, { name: 'LULW' }];
  assert.deepEqual(searchEmotes(list, 'lul').map((e) => e.name), ['LUL', 'LULW', 'omegaLUL']);
});

test('readableColor lifts dark colours, keeps bright ones', () => {
  assert.equal(readableColor('#FFFFFF', 'x'), '#FFFFFF');
  const dark = readableColor('#000080', 'x');
  assert.notEqual(dark, '#000080');
  assert.match(readableColor('', 'someone'), /^#[0-9A-F]{6}$/);
  assert.equal(defaultColorFor('abc'), defaultColorFor('abc'));
});

test('emoji shortcodes', () => {
  assert.equal(replaceShortcodes('gg :fire: :unknown:'), 'gg 🔥 :unknown:');
  assert.equal(searchEmoji('thumbs')[0].char, '👍');
});

test('tokenizeKick', () => {
  const parts = tokenizeKick('hi [emote:37226:KEKW] there');
  assert.deepEqual(parts.map((p) => p.type), ['text', 'emote', 'text']);
  assert.equal(parts[1].name, 'KEKW');
  assert.equal(parts[1].url, 'https://files.kick.com/emotes/37226/fullsize');
});
