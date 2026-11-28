'use strict';

const { EventEmitter } = require('node:events');
const { TwitchChat } = require('../twitch-chat');
const { TwitchApi } = require('../twitch-api');
const { TwitchEventSub } = require('../twitch-eventsub');
const { loadThirdPartyEmotes } = require('../emote-sources');
const { tokenize, mentions } = require('../../shared/emotes');
const { parseBadgesTag } = require('../../shared/irc');
const { replaceShortcodes } = require('../../shared/emoji');
const { readableColor } = require('../../shared/color');
const { twitchEventCategory } = require('../../shared/filters');

const uid = (p) => `${p}-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`;

/**
 * Twitch source: IRC chat, emotes (Twitch/7TV/BTTV/FFZ), badges, avatars,
 * channel point redemptions, and sending messages.
 *
 * Events: 'status' ({ state, detail }), 'message', 'remove', 'avatar' ({ login, url }), 'emotes'
 */
class TwitchSource extends EventEmitter {
  constructor({ auth, getSettings, fetchImpl = fetch, WebSocketImpl }) {
    super();
    this.platform = 'twitch';
    this.auth = auth;
    this.getSettings = getSettings;
    this.fetch = fetchImpl;
    this.chat = new TwitchChat({ WebSocketImpl });
    this.eventsub = new TwitchEventSub({ WebSocketImpl, fetchImpl });
    this.state = 'off';
    this.thirdParty = new Map();
    this.twitchEmotes = [];
    this.twitchByName = new Map();
    this.badges = new Map();
    this.avatars = new Map();
    this.avatarQueue = new Set();
    this.avatarTimer = null;
    this.loadedRoom = null;
    this.api = null;
    this._wire();
  }

  get channel() {
    return this.getSettings().twitch.channel || this.auth.user?.login || '';
  }

  get canSend() {
    return this.state === 'connected' && this.chat.authenticated;
  }

  _status(state, detail = '') {
    this.state = state;
    this.emit('status', { state, detail, channel: this.channel });
  }

  async start() {
    this.stop();
    const channel = this.channel;
    if (!channel) return this._status('off');
    const token = await this.auth.ensureValid().catch(() => null);
    const s = this.getSettings();
    this.api = token && s.clientId ? new TwitchApi({ clientId: s.clientId, token, fetchImpl: this.fetch }) : null;
    this.chat.connect({ channel, login: token ? this.auth.user.login : '', token: token || '' });
  }

  stop() {
    this.chat.disconnect();
    this.eventsub.stop();
    this.loadedRoom = null;
    this.state = 'off';
  }

  _wire() {
    const c = this.chat;
    c.on('state', ({ state }) => {
      const was = this.state;
      this._status(state === 'disconnected' && !c.channel ? 'off' : state);
      if (state === 'connected' && was !== 'connected') {
        this._system(`Twitch: verbunden mit #${c.channel}${c.authenticated ? '' : ' (nur lesen – zum Antworten anmelden)'}`);
      }
    });
    c.on('roomstate', ({ roomId }) => {
      if (roomId && roomId !== this.loadedRoom) {
        this.loadedRoom = roomId;
        this._loadRoomData(roomId);
        this._startRedemptions(roomId);
      }
    });
    c.on('message', (m) => this.emit('message', this._render(m)));
    c.on('usernotice', (m) => {
      const r = this._render(m, 'event');
      r.eventCategory = twitchEventCategory(m.noticeType);
      this.emit('message', r);
    });
    c.on('clearchat', ({ login }) => this.emit('remove', login ? { platform: 'twitch', login } : { platform: 'twitch', all: true }));
    c.on('clearmsg', ({ id }) => this.emit('remove', { platform: 'twitch', ids: [id] }));
    c.on('notice', ({ text }) => { if (text) this._system(`Twitch: ${text}`); });
    c.on('auth-failed', () => {
      this._system('Twitch hat den Login abgelehnt. Bitte in den Einstellungen neu anmelden.');
      this.auth.logout();
    });
    this.eventsub.on('redemption', (r) => {
      this.emit('message', {
        platform: 'twitch',
        kind: 'redemption',
        id: r.id,
        login: r.login,
        displayName: r.displayName,
        color: readableColor('', r.login),
        badges: [],
        text: r.input,
        parts: r.input ? tokenize(r.input, [], this.thirdParty) : [],
        system: `${r.displayName} hat „${r.title}“ eingelöst (${r.cost.toLocaleString('de-DE')})`,
        timestamp: r.timestamp,
        avatar: this.avatars.get(r.login) || '',
      });
    });
    this.eventsub.on('error', (msg) => console.warn(msg));
  }

  _startRedemptions(roomId) {
    const s = this.getSettings();
    const user = this.auth.user;
    // Only the broadcaster may read their own redemptions.
    if (!s.twitch.redemptions || !this.api || !user || user.userId !== roomId) return;
    if (!(user.scopes || []).includes('channel:read:redemptions')) {
      this._system('Twitch: Für Kanalpunkte bitte einmal ab- und wieder anmelden (neue Berechtigung).');
      return;
    }
    this.eventsub.start({ clientId: s.clientId, token: this.auth.accessToken, broadcasterId: roomId });
  }

  async _loadRoomData(roomId) {
    const s = this.getSettings();
    const tasks = [
      loadThirdPartyEmotes(roomId, s.providers, this.fetch).then(({ emotes, errors }) => {
        this.thirdParty = emotes;
        if (errors.length) console.warn('Emote-Quellen:', errors.join('; '));
      }),
    ];
    const user = this.auth.user;
    if (this.api && user) {
      tasks.push(this.api.getBadges(roomId).then((b) => { this.badges = b; }).catch((e) => console.warn(e.message)));
      tasks.push(
        this.api.getUserEmotes(user.userId, roomId)
          .then((list) => {
            this.twitchEmotes = list;
            this.twitchByName = new Map(list.map((e) => [e.name, e]));
          })
          .catch((e) => console.warn(e.message)),
      );
    }
    await Promise.all(tasks);
    if (roomId !== this.loadedRoom) return;
    this.emit('emotes', this.getEmoteList());
  }

  /** Emotes for the picker / autocomplete: channel first, then the user's Twitch emotes, then globals. */
  getEmoteList() {
    const rank = { channel: 0, other: 1, global: 2 };
    const seen = new Set();
    const list = [];
    for (const e of [...this.twitchEmotes, ...this.thirdParty.values()]) {
      if (seen.has(e.name)) continue;
      seen.add(e.name);
      list.push({ name: e.name, url: e.url, url2x: e.url2x, provider: e.provider, scope: e.scope || 'global' });
    }
    return list.sort((a, b) => (rank[a.scope] ?? 3) - (rank[b.scope] ?? 3));
  }

  _badgeList(badges) {
    if (this.getSettings().twitch.hideBadges) return [];
    const out = [];
    for (const b of badges) {
      const img = this.badges.get(`${b.set}/${b.version}`);
      if (img) out.push({ set: b.set, url: img.url, url2x: img.url2x, title: img.title });
      else if (['broadcaster', 'moderator', 'vip', 'subscriber', 'staff', 'partner'].includes(b.set)) out.push({ set: b.set });
    }
    return out;
  }

  _avatar(login) {
    if (!login) return '';
    const known = this.avatars.get(login);
    if (known !== undefined) return known;
    if (this.api) {
      this.avatarQueue.add(login);
      if (!this.avatarTimer) this.avatarTimer = setTimeout(() => this._flushAvatars(), 400);
    }
    return '';
  }

  async _flushAvatars() {
    this.avatarTimer = null;
    const logins = [...this.avatarQueue].slice(0, 100);
    for (const l of logins) this.avatarQueue.delete(l);
    if (!logins.length || !this.api) return;
    for (const l of logins) this.avatars.set(l, ''); // don't ask twice
    try {
      const found = await this.api.getAvatars(logins);
      for (const [login, url] of found) {
        this.avatars.set(login, url);
        this.emit('avatar', { platform: 'twitch', login, url });
      }
    } catch (e) {
      console.warn(e.message);
    }
    if (this.avatarQueue.size) this.avatarTimer = setTimeout(() => this._flushAvatars(), 400);
  }

  _render(m, kind = 'chat', namedOverride) {
    const s = this.getSettings();
    const own = this.auth.user?.login || '';
    return {
      platform: 'twitch',
      kind,
      id: m.id,
      login: m.login,
      displayName: m.displayName,
      color: readableColor(m.color, m.login),
      badges: this._badgeList(m.badges || []),
      parts: m.text ? tokenize(m.text, m.emotes || [], namedOverride || this.thirdParty) : [],
      text: m.text,
      action: m.action,
      timestamp: m.timestamp,
      self: m.self,
      mention: Boolean(s.general.highlightMentions && !m.self && own && mentions(m.text, own)),
      firstMessage: m.firstMessage,
      highlighted: m.highlighted,
      reply: m.reply,
      system: m.system || '',
      avatar: this._avatar(m.login),
      canReply: true,
    };
  }

  _system(text) {
    this.emit('message', { platform: 'twitch', kind: 'system', id: uid('sys'), text, parts: [{ type: 'text', text }], timestamp: Date.now(), badges: [] });
  }

  /** Send a message; shows it locally right away because Twitch does not echo own messages. */
  send(text, replyParent) {
    const body = replaceShortcodes(text);
    const sent = this.chat.send(body, replyParent?.id);
    const us = this.chat.userstate || {};
    const login = this.auth.user?.login || '';
    const named = new Map([...this.thirdParty, ...this.twitchByName]);
    const msg = this._render(
      {
        id: uid('self'),
        login,
        displayName: us['display-name'] || login,
        color: us.color || '',
        badges: parseBadgesTag(us.badges),
        emotes: [],
        text: sent.text,
        action: sent.action,
        timestamp: Date.now(),
        self: true,
        reply: replyParent ? { parentId: replyParent.id, parentLogin: replyParent.login, parentDisplayName: replyParent.displayName, parentBody: replyParent.text } : null,
      },
      'chat',
      named,
    );
    this.emit('message', msg);
    return msg;
  }
}

module.exports = { TwitchSource };
