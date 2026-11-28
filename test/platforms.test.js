'use strict';
const test = require('node:test');
const assert = require('node:assert/strict');
const { FakeSocket, fakeFetch, tick } = require('./helpers');
const yt = require('../src/shared/youtube-parse');
const { YouTubeSource } = require('../src/main/platforms/youtube');
const { KickSource } = require('../src/main/platforms/kick');
const { ChatHub } = require('../src/main/chat-hub');
const { sanitize } = require('../src/shared/settings-schema');

test('youtube resolveSource', () => {
  assert.deepEqual(yt.resolveSource('@SnakeTech'), { liveUrl: 'https://www.youtube.com/@SnakeTech/live' });
  assert.deepEqual(yt.resolveSource('https://www.youtube.com/@snake.tech/streams'), { liveUrl: 'https://www.youtube.com/@snake.tech/live' });
  assert.deepEqual(yt.resolveSource('UCabcdefghijklmnopqrstuv'), { liveUrl: 'https://www.youtube.com/channel/UCabcdefghijklmnopqrstuv/live' });
  assert.deepEqual(yt.resolveSource('https://www.youtube.com/watch?v=dQw4w9WgXcQ&t=1'), { videoId: 'dQw4w9WgXcQ' });
  assert.deepEqual(yt.resolveSource('https://youtu.be/dQw4w9WgXcQ'), { videoId: 'dQw4w9WgXcQ' });
  assert.deepEqual(yt.resolveSource('https://www.youtube.com/live/dQw4w9WgXcQ?si=x'), { videoId: 'dQw4w9WgXcQ' });
  assert.equal(yt.resolveSource(''), null);
});

test('youtube live detection from channel page', () => {
  const live = '<link rel="canonical" href="https://www.youtube.com/watch?v=abcdefghijk"> "isLiveNow":true';
  const upcoming = '<link rel="canonical" href="https://www.youtube.com/watch?v=abcdefghijk"> "isLiveNow":false';
  const offline = '<link rel="canonical" href="https://www.youtube.com/@x">';
  assert.equal(yt.liveVideoIdFromHtml(live), 'abcdefghijk');
  assert.equal(yt.liveVideoIdFromHtml(upcoming), null);
  assert.equal(yt.liveVideoIdFromHtml(offline), null);
});

const TEXT_ACTION = {
  addChatItemAction: { item: { liveChatTextMessageRenderer: {
    id: 'y1', timestampUsec: '1700000000000000', authorExternalChannelId: 'UCa',
    authorName: { simpleText: '@Mia' }, authorPhoto: { thumbnails: [{ url: 'p32', width: 32 }, { url: 'p64', width: 64 }] },
    authorBadges: [{ liveChatAuthorBadgeRenderer: { icon: { iconType: 'MODERATOR' }, tooltip: 'Moderator' } }],
    message: { runs: [{ text: 'hi ' }, { emoji: { emojiId: '🔥', shortcuts: [':fire:'] } }, { emoji: { isCustomEmoji: true, shortcuts: [':yt:'], image: { thumbnails: [{ url: 'e24', width: 24 }] } } }] },
  } } },
};

test('youtube parseActions: text, superchat, deletions', () => {
  const sc = { addChatItemAction: { item: { liveChatPaidMessageRenderer: { id: 'y2', authorName: { simpleText: 'Rich' }, purchaseAmountText: { simpleText: '5,00 €' }, bodyBackgroundColor: 4280150454, message: { runs: [{ text: 'gg' }] } } } } };
  const out = yt.parseActions([TEXT_ACTION, sc, { markChatItemAsDeletedAction: { targetItemId: 'y1' } }, { markChatItemsByAuthorAsDeletedAction: { externalChannelId: 'UCa' } }, { addChatItemAction: { item: { liveChatViewerEngagementMessageRenderer: {} } } }]);
  assert.equal(out.length, 4);
  const m = out[0].message;
  assert.equal(m.displayName, 'Mia');
  assert.equal(m.avatar, 'p32');
  assert.equal(m.badges[0].set, 'moderator');
  assert.deepEqual(m.parts.map((p) => p.type), ['text', 'emote']);
  assert.equal(m.parts[0].text, 'hi 🔥');
  assert.equal(out[1].message.kind, 'superchat');
  assert.equal(out[1].message.amount, '5,00 €');
  assert.match(out[1].message.highlightColor, /^rgba\(/);
  assert.deepEqual(out[2], { type: 'remove', id: 'y1' });
  assert.deepEqual(out[3], { type: 'removeAuthor', channelId: 'UCa' });
});

test('youtube initial data extraction handles braces inside strings', () => {
  const html = '<script>var ytInitialData = {"contents":{"liveChatRenderer":{"continuations":[{"invalidationContinuationData":{"continuation":"C1","timeoutMs":5000}}],"actions":[{"x":"a } b"}]}}};</script>';
  const init = yt.initialFromLiveChatHtml(html);
  assert.equal(init.continuation, 'C1');
  assert.equal(init.actions.length, 1);
  assert.deepEqual(yt.extractConfig('"INNERTUBE_API_KEY":"k1","INNERTUBE_CONTEXT_CLIENT_VERSION":"2.1"'), { key: 'k1', version: '2.1' });
});

test('YouTubeSource connects and polls', async () => {
  let settings = sanitize({ youtube: { source: '@mia' } });
  const pageHtml = '<link rel="canonical" href="https://www.youtube.com/watch?v=abcdefghijk"> "isLiveNow":true';
  const chatHtml = '"INNERTUBE_API_KEY":"K","INNERTUBE_CONTEXT_CLIENT_VERSION":"2.2" var ytInitialData = {"contents":{"liveChatRenderer":{"continuations":[{"invalidationContinuationData":{"continuation":"C1","timeoutMs":1}}],"actions":[]}}};';
  const calls = [];
  const f = fakeFetch([
    ['/@mia/live', { text: pageHtml }],
    ['/live_chat?is_popout=1&v=abcdefghijk', { text: chatHtml }],
    ['get_live_chat', { json: { continuationContents: { liveChatContinuation: { continuations: [{ timedContinuationData: { continuation: 'C2', timeoutMs: 60000 } }], actions: [TEXT_ACTION] } } } }],
  ], calls);
  const src = new YouTubeSource({ getSettings: () => settings, fetchImpl: f });
  const got = [];
  src.on('message', (m) => got.push(m));
  await src.start();
  assert.equal(src.state, 'connected');
  await new Promise((r) => setTimeout(r, 1100));
  src.stop();
  const chat = got.find((m) => m.kind === 'chat');
  assert.ok(chat, 'chat message received');
  assert.equal(chat.platform, 'youtube');
  assert.equal(chat.color, '#5E84F1');
  const body = JSON.parse(calls.find((c) => c.url.includes('get_live_chat')).opts.body);
  assert.equal(body.continuation, 'C1');
  assert.equal(body.context.client.clientVersion, '2.2');
});

test('KickSource: lookup, subscribe, messages, deletions', async () => {
  FakeSocket.reset();
  const settings = sanitize({ kick: { channel: 'lena' } });
  const f = fakeFetch([['kick.com/api/v2/channels/lena', { json: { id: 7, chatroom: { id: 99 }, subscriber_badges: [{ months: 1, badge_image: { src: 'b1' } }, { months: 6, badge_image: { src: 'b6' } }] } }]]);
  const src = new KickSource({ getSettings: () => settings, fetchImpl: f, WebSocketImpl: FakeSocket });
  const got = [], removed = [];
  src.on('message', (m) => got.push(m));
  src.on('remove', (r) => removed.push(r));
  await src.start();
  await tick();
  const ws = FakeSocket.last();
  ws.receive(JSON.stringify({ event: 'pusher:connection_established', data: '{"socket_id":"1"}' }));
  assert.ok(ws.sent.some((s) => s.includes('chatrooms.99.v2')));
  ws.receive(JSON.stringify({ event: 'pusher_internal:subscription_succeeded', channel: 'chatrooms.99.v2', data: '{}' }));
  assert.equal(src.state, 'connected');
  ws.receive(JSON.stringify({ event: 'pusher:ping', data: {} }));
  assert.ok(ws.sent.some((s) => s.includes('pusher:pong')));
  ws.receive(JSON.stringify({ event: 'App\\Events\\ChatMessageEvent', channel: 'chatrooms.99.v2', data: JSON.stringify({ id: 'k1', content: 'yo [emote:1:EZ]', type: 'message', created_at: '2026-01-01T00:00:00Z', sender: { username: 'Lena', slug: 'lena', identity: { color: '#00FF00', badges: [{ type: 'subscriber', text: 'Sub', count: 8 }, { type: 'moderator', text: 'Mod' }] } } }) }));
  ws.receive(JSON.stringify({ event: 'App\\Events\\MessageDeletedEvent', data: JSON.stringify({ message: { id: 'k1' } }) }));
  ws.receive(JSON.stringify({ event: 'App\\Events\\UserBannedEvent', data: JSON.stringify({ user: { username: 'Troll' } }) }));
  src.stop();
  const chat = got.find((m) => m.kind === 'chat');
  assert.equal(chat.displayName, 'Lena');
  assert.deepEqual(chat.parts.map((p) => p.type), ['text', 'emote']);
  assert.equal(chat.badges[0].url, 'b6');
  assert.equal(chat.badges[1].set, 'moderator');
  assert.deepEqual(removed, [{ platform: 'kick', ids: ['k1'] }, { platform: 'kick', login: 'troll' }]);
});

test('ChatHub filters, attaches fade time and only offers Twitch messages as reply targets', () => {
  let settings = sanitize({ twitch: { hideCommands: true, fadeTimeout: 9 }, kick: { fade: false } });
  const store = { get: () => settings };
  const auth = { user: null, ensureValid: async () => null, accessToken: null, logout() {} };
  const hub = new ChatHub({ store, auth, fetchImpl: fakeFetch([]), WebSocketImpl: FakeSocket });
  const shown = [];
  hub.on('message', (m) => shown.push(m));
  hub.sources.twitch.emit('message', { platform: 'twitch', kind: 'chat', id: 't1', login: 'a', text: 'hello', canReply: true });
  hub.sources.twitch.emit('message', { platform: 'twitch', kind: 'chat', id: 't2', login: 'a', text: '!cmd', canReply: true });
  hub.sources.kick.emit('message', { platform: 'kick', kind: 'chat', id: 'k1', login: 'b', text: 'hey', canReply: false });
  assert.deepEqual(shown.map((m) => m.id), ['t1', 'k1']);
  assert.equal(shown[0].fadeAfter, 9);
  assert.equal(shown[1].fadeAfter, 0);
  assert.deepEqual(hub.getReplyTargets().map((m) => m.id), ['t1']);
  hub.sources.kick.emit('remove', { platform: 'kick', login: 'b' });
  assert.equal(hub.recent.length, 1);
  assert.equal(hub.getState().activeCount, 0);
});
