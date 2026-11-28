'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { FakeSocket, fakeFetch, tick } = require('./helpers');
const { TwitchChat } = require('../src/main/twitch-chat');
const { startDeviceFlow, pollDeviceToken, validateToken, AuthManager } = require('../src/main/twitch-auth');
const { loadThirdPartyEmotes } = require('../src/main/emote-sources');

test('TwitchChat: anonymous connect, join, messages, ping', async () => {
  FakeSocket.reset();
  const chat = new TwitchChat({ WebSocketImpl: FakeSocket });
  const states = [], msgs = [];
  chat.on('state', (s) => states.push(s.state));
  chat.on('message', (m) => msgs.push(m));
  chat.connect({ channel: '#SnakeTech' });
  await tick();
  const ws = FakeSocket.last();
  assert.ok(ws.sent.some((l) => l.startsWith('NICK justinfan')));
  assert.ok(ws.sent.includes('JOIN #snaketech\r\n'));
  ws.receive(':justinfan123!justinfan123@justinfan123.tmi.twitch.tv JOIN #snaketech\r\n');
  assert.equal(chat.state, 'connected');
  ws.receive('PING :tmi.twitch.tv\r\n');
  assert.ok(ws.sent.includes('PONG :tmi.twitch.tv\r\n'));
  ws.receive('@display-name=Foo;color=#123456;emotes=25:0-4;id=m1;tmi-sent-ts=1000;badges=subscriber/6 :foo!foo@foo.tmi.twitch.tv PRIVMSG #snaketech :Kappa hi\r\n');
  assert.equal(msgs.length, 1);
  assert.equal(msgs[0].displayName, 'Foo');
  assert.equal(msgs[0].emotes[0].id, '25');
  assert.equal(msgs[0].badges[0].set, 'subscriber');
  assert.throws(() => chat.send('hello'), /Nicht angemeldet/);
  chat.disconnect();
  assert.deepEqual(states.slice(0, 2), ['connecting', 'connected']);
});

test('TwitchChat: authenticated send, /me, reply tag, slash commands rejected', async () => {
  FakeSocket.reset();
  const chat = new TwitchChat({ WebSocketImpl: FakeSocket });
  chat.connect({ channel: 'snaketech', login: 'snaketech', token: 'tok' });
  await tick();
  const ws = FakeSocket.last();
  assert.ok(ws.sent.includes('PASS oauth:tok\r\n'));
  ws.receive(':snaketech!snaketech@snaketech.tmi.twitch.tv JOIN #snaketech\r\n');
  chat.send('hello world');
  chat.send('/me waves');
  chat.send('thanks', 'abc-123');
  assert.ok(ws.sent.includes('PRIVMSG #snaketech :hello world\r\n'));
  assert.ok(ws.sent.includes('PRIVMSG #snaketech :\u0001ACTION waves\u0001\r\n'));
  assert.ok(ws.sent.includes('@reply-parent-msg-id=abc-123 PRIVMSG #snaketech :thanks\r\n'));
  assert.throws(() => chat.send('/ban x'), /Befehle/);
  assert.throws(() => chat.send('x'.repeat(501)), /500/);
  chat.disconnect();
});

test('TwitchChat: clearchat, clearmsg, usernotice, auth failure', async () => {
  FakeSocket.reset();
  const chat = new TwitchChat({ WebSocketImpl: FakeSocket });
  const ev = [];
  for (const e of ['clearchat', 'clearmsg', 'usernotice', 'auth-failed']) chat.on(e, (x) => ev.push([e, x]));
  chat.connect({ channel: 'c', login: 'me', token: 'bad' });
  await tick();
  const ws = FakeSocket.last();
  ws.receive('@ban-duration=600 :tmi.twitch.tv CLEARCHAT #c :troll\r\n');
  ws.receive('@target-msg-id=xyz :tmi.twitch.tv CLEARMSG #c :bad words\r\n');
  ws.receive('@msg-id=raid;system-msg=10\\sraiders\\sfrom\\sFoo;login=foo;display-name=Foo :tmi.twitch.tv USERNOTICE #c\r\n');
  ws.receive(':tmi.twitch.tv NOTICE * :Login authentication failed\r\n');
  assert.deepEqual(ev[0], ['clearchat', { login: 'troll', duration: 600 }]);
  assert.deepEqual(ev[1], ['clearmsg', { id: 'xyz' }]);
  assert.equal(ev[2][1].system, '10 raiders from Foo');
  assert.equal(ev[2][1].noticeType, 'raid');
  assert.equal(ev[3][0], 'auth-failed');
  assert.equal(chat.state, 'disconnected');
});

test('device code flow: start, pending, success', async () => {
  let polls = 0;
  const f = fakeFetch([
    ['/oauth2/device', { json: { device_code: 'dc', user_code: 'ABCD', verification_uri: 'https://www.twitch.tv/activate?x', expires_in: 1800, interval: 0 } }],
    ['/oauth2/token', () => (++polls < 2 ? { status: 400, json: { message: 'authorization_pending' } } : { json: { access_token: 'at', refresh_token: 'rt', expires_in: 100, scope: ['chat:read'] } })],
  ]);
  const d = await startDeviceFlow('cid', { fetchImpl: f });
  assert.equal(d.userCode, 'ABCD');
  const t = await pollDeviceToken('cid', { ...d, interval: 0.001 }, { fetchImpl: f });
  assert.equal(t.accessToken, 'at');
  assert.equal(polls, 2);
});

test('AuthManager refreshes an expired token and logs out when refresh fails', async () => {
  let saved = { accessToken: 'old', refreshToken: 'r1' };
  const f = fakeFetch([
    ['/oauth2/validate', (u, o) => (o.headers.Authorization === 'OAuth new' ? { json: { login: 'me', user_id: '1', scopes: [] } } : { status: 401 })],
    ['/oauth2/token', { json: { access_token: 'new', refresh_token: 'r2', expires_in: 100 } }],
  ]);
  const changes = [];
  const am = new AuthManager({ getClientId: () => 'cid', load: () => saved, save: (t) => { saved = t; }, onChange: (u) => changes.push(u), fetchImpl: f });
  await am.init();
  am.dispose();
  assert.equal(am.user.login, 'me');
  assert.equal(saved.accessToken, 'new');
  assert.equal(changes.length, 1);
  assert.equal(await validateToken('nope', { fetchImpl: f }), null);
});

test('third-party emotes: precedence and failures are isolated', async () => {
  const f = fakeFetch([
    ['7tv.io/v3/emote-sets/global', { json: { emotes: [{ id: 'a', name: 'Shared', flags: 0, data: { host: { url: '//cdn.7tv.app/emote/a' } } }] } }],
    ['7tv.io/v3/users/twitch/42', { json: { emote_set: { emotes: [{ id: 'z', name: 'Hat', flags: 1, data: {} }] } } }],
    ['betterttv.net/3/cached/emotes/global', { json: [{ id: 'b', code: 'Shared' }, { id: 'c', code: 'BttvOnly' }] }],
    ['betterttv.net/3/cached/users/twitch/42', { status: 500 }],
    ['frankerfacez.com/v1/set/global', { json: { default_sets: [3], sets: { 3: { emoticons: [{ id: 9, name: 'FfzOnly', urls: { 1: '//cdn.ffz/9/1' } }] }, 4: { emoticons: [{ id: 10, name: 'NotDefault', urls: { 1: 'x' } }] } } } }],
  ]);
  const { emotes, errors } = await loadThirdPartyEmotes('42', { seventv: true, bttv: true, ffz: true }, f);
  assert.equal(emotes.get('Shared').provider, '7tv');
  assert.equal(emotes.get('BttvOnly').provider, 'bttv');
  assert.equal(emotes.get('FfzOnly').url, 'https://cdn.ffz/9/1');
  assert.ok(!emotes.has('NotDefault'));
  assert.equal(emotes.get('Hat').zeroWidth, true);
  assert.equal(emotes.get('Shared').url, 'https://cdn.7tv.app/emote/a/1x.webp');
  assert.ok(errors.some((e) => e.startsWith('bttv channel')));
});
