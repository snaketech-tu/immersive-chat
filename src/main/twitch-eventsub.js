'use strict';

const { EventEmitter } = require('node:events');

const EVENTSUB_URL = 'wss://eventsub.wss.twitch.tv/ws';

/**
 * EventSub over WebSocket, used for channel point redemptions (they are not part of IRC
 * when the reward has no text input). Needs a user token of the broadcaster with
 * the `channel:read:redemptions` scope.
 *
 * Events: 'redemption' ({ id, login, displayName, title, cost, input, timestamp }), 'error' (message)
 */
class TwitchEventSub extends EventEmitter {
  constructor({ WebSocketImpl, fetchImpl = fetch, url = EVENTSUB_URL } = {}) {
    super();
    this.WebSocket = WebSocketImpl || require('ws');
    this.fetch = fetchImpl;
    this.url = url;
    this.ws = null;
    this.params = null;
    this.keepaliveTimer = null;
    this.retryTimer = null;
    this.retries = 0;
    this.stopped = true;
  }

  start({ clientId, token, broadcasterId }) {
    this.stop();
    this.params = { clientId, token, broadcasterId };
    this.stopped = false;
    this.retries = 0;
    this._open(this.url, true);
  }

  stop() {
    this.stopped = true;
    clearTimeout(this.keepaliveTimer);
    clearTimeout(this.retryTimer);
    if (this.ws) {
      const ws = this.ws;
      this.ws = null;
      try { ws.close(); } catch { /* ignore */ }
    }
  }

  _open(url, subscribe) {
    const ws = new this.WebSocket(url);
    const previous = this.ws;
    this.ws = ws;
    this.keepaliveMs = 15000;
    ws.onmessage = (ev) => {
      if (ws !== this.ws) return;
      let msg;
      try { msg = JSON.parse(typeof ev.data === 'string' ? ev.data : ev.data.toString()); } catch { return; }
      this._armKeepalive();
      const type = msg.metadata?.message_type;
      if (type === 'session_welcome') {
        this.retries = 0;
        this.keepaliveMs = ((msg.payload.session.keepalive_timeout_seconds || 10) + 5) * 1000;
        if (previous && previous !== ws) try { previous.close(); } catch { /* ignore */ }
        if (subscribe) this._subscribe(msg.payload.session.id).catch((e) => this.emit('error', e.message));
      } else if (type === 'session_reconnect') {
        // Twitch moves us to a new server; subscriptions carry over.
        this._open(msg.payload.session.reconnect_url, false);
      } else if (type === 'notification') {
        const e = msg.payload.event;
        if (msg.metadata.subscription_type === 'channel.channel_points_custom_reward_redemption.add') {
          this.emit('redemption', {
            id: e.id,
            login: e.user_login,
            displayName: e.user_name,
            title: e.reward?.title || '',
            cost: e.reward?.cost || 0,
            input: e.user_input || '',
            timestamp: Date.parse(e.redeemed_at) || Date.now(),
          });
        }
      } else if (type === 'revocation') {
        this.emit('error', `EventSub beendet: ${msg.payload.subscription?.status}`);
      }
    };
    ws.onclose = () => {
      if (ws !== this.ws || this.stopped) return;
      this._retry();
    };
    ws.onerror = () => {};
  }

  _armKeepalive() {
    clearTimeout(this.keepaliveTimer);
    this.keepaliveTimer = setTimeout(() => this._retry(), this.keepaliveMs);
  }

  _retry() {
    if (this.stopped) return;
    clearTimeout(this.retryTimer);
    const delay = Math.min(60000, 2000 * 2 ** this.retries++);
    this.retryTimer = setTimeout(() => this._open(this.url, true), delay);
  }

  async _subscribe(sessionId) {
    const { clientId, token, broadcasterId } = this.params;
    const res = await this.fetch('https://api.twitch.tv/helix/eventsub/subscriptions', {
      method: 'POST',
      headers: { 'Client-Id': clientId, Authorization: `Bearer ${token}`, 'Content-Type': 'application/json' },
      body: JSON.stringify({
        type: 'channel.channel_points_custom_reward_redemption.add',
        version: '1',
        condition: { broadcaster_user_id: broadcasterId },
        transport: { method: 'websocket', session_id: sessionId },
      }),
    });
    if (!res.ok) {
      let detail = '';
      try { detail = (await res.json()).message || ''; } catch { /* ignore */ }
      this.stop();
      throw new Error(`Kanalpunkte nicht verfügbar (${res.status}${detail ? `: ${detail}` : ''})`);
    }
  }
}

module.exports = { TwitchEventSub };
