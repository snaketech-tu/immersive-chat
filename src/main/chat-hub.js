'use strict';

const { EventEmitter } = require('node:events');
const { TwitchSource } = require('./platforms/twitch');
const { YouTubeSource } = require('./platforms/youtube');
const { KickSource } = require('./platforms/kick');
const { shouldShow, fadeAfter } = require('../shared/filters');

const RECENT_LIMIT = 150;

/**
 * Combines Twitch, YouTube and Kick into one message stream for the overlay.
 * Events: 'state', 'message', 'remove', 'avatar', 'emotes'
 */
class ChatHub extends EventEmitter {
  constructor({ store, auth, fetchImpl = fetch, webFetch, browserJson, WebSocketImpl }) {
    super();
    this.store = store;
    this.auth = auth;
    const getSettings = () => store.get();
    // webFetch: Chromium's network stack (Electron net.fetch) – YouTube/Kick are pickier about clients.
    this.sources = {
      twitch: new TwitchSource({ auth, getSettings, fetchImpl, WebSocketImpl }),
      youtube: new YouTubeSource({ getSettings, fetchImpl: webFetch || fetchImpl }),
      kick: new KickSource({ getSettings, fetchImpl: webFetch || fetchImpl, WebSocketImpl, browserJson }),
    };
    this.status = {};
    this.recent = [];
    for (const [name, src] of Object.entries(this.sources)) {
      this.status[name] = { state: 'off', detail: '', channel: '' };
      src.on('status', (st) => {
        this.status[name] = st;
        this.emit('state', this.getState());
      });
      src.on('message', (m) => this._push(m));
      src.on('remove', (r) => this._remove(r));
      src.on('avatar', (a) => this.emit('avatar', a));
      src.on('emotes', (list) => this.emit('emotes', list));
    }
  }

  get twitch() {
    return this.sources.twitch;
  }

  getState() {
    const user = this.auth.user;
    return {
      platforms: this.status,
      user: user ? { login: user.login } : null,
      canSend: this.twitch.canSend,
      twitchChannel: this.twitch.channel,
      anyActive: Object.values(this.status).some((s) => s.state !== 'off'),
      activeCount: Object.values(this.status).filter((s) => s.state !== 'off').length,
    };
  }

  startAll() {
    for (const src of Object.values(this.sources)) src.start();
  }

  stopAll() {
    for (const src of Object.values(this.sources)) src.stop();
  }

  restart(name) {
    this.recent = this.recent.filter((m) => m.platform !== name);
    this.emit('remove', { platform: name, all: true });
    this.sources[name].start();
  }

  /** Restart only the sources whose settings changed. */
  applySettings(before, after) {
    const changed = (a, b) => JSON.stringify(a) !== JSON.stringify(b);
    if (before.twitch.channel !== after.twitch.channel || before.clientId !== after.clientId || changed(before.providers, after.providers) || before.twitch.redemptions !== after.twitch.redemptions) this.restart('twitch');
    if (before.youtube.source !== after.youtube.source) this.restart('youtube');
    if (before.kick.channel !== after.kick.channel) this.restart('kick');
  }

  _push(m) {
    const s = this.store.get();
    if (!shouldShow(m, s)) return;
    m.fadeAfter = fadeAfter(m, s);
    if (m.kind !== 'system') {
      this.recent.push(m);
      if (this.recent.length > RECENT_LIMIT) this.recent.shift();
    }
    this.emit('message', m);
  }

  _remove(r) {
    const hit = (m) => m.platform === r.platform && (r.all || (r.login && m.login === r.login) || (r.ids && r.ids.includes(m.id)));
    this.recent = this.recent.filter((m) => !hit(m));
    this.emit('remove', r);
  }

  /** Recent Twitch messages that can be answered (newest last). */
  getReplyTargets(limit = 30) {
    return this.recent.filter((m) => m.canReply && m.kind === 'chat' && !m.self).slice(-limit);
  }

  send(text, replyToId) {
    const parent = replyToId ? this.recent.find((m) => m.id === replyToId && m.platform === 'twitch') : null;
    return this.twitch.send(text, parent || undefined);
  }
}

module.exports = { ChatHub };
