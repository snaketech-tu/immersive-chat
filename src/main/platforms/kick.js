'use strict';

const { EventEmitter } = require('node:events');
const { readableColor } = require('../../shared/color');
const { tokenizeKick } = require('../../shared/kick-parse');

const PUSHER_URL = 'wss://ws-us2.pusher.com/app/32cbd69e4b950bf97679?protocol=7&client=js&version=8.4.0&flash=false';
const BADGE_SETS = { broadcaster: 'broadcaster', moderator: 'moderator', vip: 'vip', subscriber: 'subscriber', founder: 'subscriber', og: 'vip', staff: 'staff', verified: 'partner' };

/**
 * Kick chat (read-only, anonymous) through Kick's public Pusher websocket.
 * Events: 'status', 'message', 'remove'
 */
class KickSource extends EventEmitter {
  constructor({ getSettings, fetchImpl = fetch, WebSocketImpl, browserJson }) {
    super();
    this.browserJson = browserJson; // optional fallback when Cloudflare blocks the API call
    this.platform = 'kick';
    this.getSettings = getSettings;
    this.fetch = fetchImpl;
    this.WebSocket = WebSocketImpl || require('ws');
    this.ws = null;
    this.state = 'off';
    this.retries = 0;
    this.retryTimer = null;
    this.stopped = true;
    this.info = null; // { chatroomId, channelId, subBadges }
  }

  get channel() {
    return this.getSettings().kick.channel;
  }

  _status(state, detail = '') {
    this.state = state;
    this.emit('status', { state, detail, channel: this.channel });
  }

  async start() {
    this.stop();
    if (!this.channel) return this._status('off');
    this.stopped = false;
    this._status('connecting');
    try {
      this.info = await this._lookup(this.channel);
    } catch (err) {
      this._status('error', err.message);
      this._system(`Kick: ${err.message}`);
      this._scheduleRetry(true);
      return;
    }
    this._connect();
  }

  stop() {
    this.stopped = true;
    clearTimeout(this.retryTimer);
    if (this.ws) {
      const ws = this.ws;
      this.ws = null;
      try { ws.close(); } catch { /* ignore */ }
    }
    this.state = 'off';
  }

  async _lookup(slug) {
    const url = `https://kick.com/api/v2/channels/${encodeURIComponent(slug)}`;
    const res = await this.fetch(url, { headers: { Accept: 'application/json' } });
    if (res.status === 404) throw new Error(`Kanal „${slug}“ gibt es auf Kick nicht.`);
    let j;
    if (res.ok) j = await res.json();
    else if ((res.status === 403 || res.status === 429) && this.browserJson) j = await this.browserJson(url);
    else throw new Error(`Kanal konnte nicht geladen werden (${res.status}).`);
    if (!j?.chatroom?.id) throw new Error('Kick hat keine Chat-ID geliefert.');
    const subBadges = (j.subscriber_badges || [])
      .map((b) => ({ months: b.months, url: b.badge_image?.src }))
      .filter((b) => b.url)
      .sort((a, b) => b.months - a.months);
    return { chatroomId: j.chatroom.id, channelId: j.id, subBadges };
  }

  _connect() {
    const ws = new this.WebSocket(PUSHER_URL);
    this.ws = ws;
    ws.onmessage = (ev) => {
      if (ws !== this.ws) return;
      let msg;
      try { msg = JSON.parse(typeof ev.data === 'string' ? ev.data : ev.data.toString()); } catch { return; }
      this._handle(ws, msg);
    };
    ws.onclose = () => {
      if (ws !== this.ws || this.stopped) return;
      this._status('disconnected');
      this._scheduleRetry(false);
    };
    ws.onerror = () => {};
  }

  _scheduleRetry(lookupAgain) {
    if (this.stopped) return;
    clearTimeout(this.retryTimer);
    const delay = Math.min(60000, 2000 * 2 ** this.retries++);
    this.retryTimer = setTimeout(() => (lookupAgain || !this.info ? this.start() : this._connect()), delay);
  }

  _send(ws, event, data) {
    if (ws.readyState === 1) ws.send(JSON.stringify({ event, data }));
  }

  _handle(ws, msg) {
    const event = msg.event;
    let data = msg.data;
    if (typeof data === 'string') {
      try { data = JSON.parse(data); } catch { /* keep string */ }
    }
    if (event === 'pusher:connection_established') {
      this._send(ws, 'pusher:subscribe', { auth: '', channel: `chatrooms.${this.info.chatroomId}.v2` });
      this._send(ws, 'pusher:subscribe', { auth: '', channel: `channel.${this.info.channelId}` });
      return;
    }
    if (event === 'pusher_internal:subscription_succeeded') {
      if (this.state !== 'connected') {
        this.retries = 0;
        this._status('connected');
        this._system(`Kick: verbunden mit ${this.channel}`);
      }
      return;
    }
    if (event === 'pusher:ping') return this._send(ws, 'pusher:pong', {});
    if (event === 'pusher:error') return console.warn('Kick:', data?.message);

    switch (event) {
      case 'App\\Events\\ChatMessageEvent':
        this.emit('message', this._render(data));
        break;
      case 'App\\Events\\MessageDeletedEvent':
        if (data?.message?.id) this.emit('remove', { platform: 'kick', ids: [data.message.id] });
        break;
      case 'App\\Events\\UserBannedEvent':
        if (data?.user?.username) this.emit('remove', { platform: 'kick', login: data.user.username.toLowerCase() });
        break;
      case 'App\\Events\\ChatroomClearEvent':
        this.emit('remove', { platform: 'kick', all: true });
        break;
      case 'App\\Events\\SubscriptionEvent':
        this._event(data?.username, `${data?.username} hat abonniert${data?.months > 1 ? ` (${data.months} Monate)` : ''}`);
        break;
      case 'App\\Events\\GiftedSubscriptionsEvent': {
        const n = data?.gifted_usernames?.length || 1;
        this._event(data?.gifter_username, `${data?.gifter_username || 'Jemand'} hat ${n} Abo${n > 1 ? 's' : ''} verschenkt`);
        break;
      }
      case 'App\\Events\\StreamHostEvent':
        this._event(data?.host_username, `${data?.host_username} hostet mit ${data?.number_viewers || 0} Zuschauern`);
        break;
      default:
        break;
    }
  }

  _badges(identity) {
    if (this.getSettings().kick.hideBadges) return [];
    const out = [];
    for (const b of identity?.badges || []) {
      if (b.type === 'subscriber' && this.info?.subBadges?.length) {
        const months = b.count || 1;
        const img = this.info.subBadges.find((x) => months >= x.months) || this.info.subBadges[this.info.subBadges.length - 1];
        out.push({ set: 'subscriber', url: img.url, title: b.text || 'Subscriber' });
      } else if (BADGE_SETS[b.type]) out.push({ set: BADGE_SETS[b.type], title: b.text || b.type });
    }
    return out;
  }

  _render(d) {
    const sender = d.sender || {};
    const login = (sender.slug || sender.username || '').toLowerCase();
    const original = d.metadata?.original_sender;
    return {
      platform: 'kick',
      kind: 'chat',
      id: d.id,
      login,
      displayName: sender.username || login,
      color: readableColor(sender.identity?.color, login),
      badges: this._badges(sender.identity),
      parts: tokenizeKick(d.content || ''),
      text: d.content || '',
      action: false,
      timestamp: Date.parse(d.created_at) || Date.now(),
      reply: d.type === 'reply' && original
        ? { parentId: d.metadata.original_message?.id, parentLogin: (original.username || '').toLowerCase(), parentDisplayName: original.username || '', parentBody: (d.metadata.original_message?.content || '').replace(/\[emote:\d+:([^\]]+)\]/g, '$1') }
        : null,
      avatar: '',
      canReply: false,
    };
  }

  _event(login, text) {
    this.emit('message', { platform: 'kick', kind: 'event', id: `kick-ev-${Date.now()}-${Math.random()}`, login: (login || '').toLowerCase(), displayName: login || '', system: text, parts: [], badges: [], timestamp: Date.now() });
  }

  _system(text) {
    this.emit('message', { platform: 'kick', kind: 'system', id: `sys-${Date.now()}-${Math.random()}`, text, parts: [{ type: 'text', text }], timestamp: Date.now(), badges: [] });
  }
}

module.exports = { KickSource };
