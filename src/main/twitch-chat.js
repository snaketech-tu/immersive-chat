'use strict';

const { EventEmitter } = require('node:events');
const { parseLine, parseEmotesTag, parseBadgesTag, parseAction, escapeTagValue } = require('../shared/irc');

const IRC_URL = 'wss://irc-ws.chat.twitch.tv:443';
const MAX_MESSAGE_LENGTH = 500;

/**
 * Twitch IRC client over WebSocket.
 *
 * Events:
 *   'state'      ({ state: 'connecting'|'connected'|'disconnected', authenticated, channel })
 *   'message'    (normalized chat message, see normalizePrivmsg)
 *   'usernotice' (normalized message with `system` text: subs, raids, …)
 *   'clearchat'  ({ login|null, duration })   login null = whole chat cleared
 *   'clearmsg'   ({ id })
 *   'notice'     ({ id, text })
 *   'roomstate'  ({ roomId, channel, ...flags })
 *   'userstate'  (tags of our own user in the channel)
 *   'auth-failed'
 */
class TwitchChat extends EventEmitter {
  constructor({ WebSocketImpl, url = IRC_URL } = {}) {
    super();
    this.WebSocket = WebSocketImpl || require('ws');
    this.url = url;
    this.ws = null;
    this.channel = '';
    this.login = '';
    this.token = '';
    this.state = 'disconnected';
    this.userstate = null;
    this.roomId = null;
    this.retries = 0;
    this.reconnectTimer = null;
    this.pingTimer = null;
    this.lastData = 0;
    this.closedByUser = false;
  }

  get authenticated() {
    return Boolean(this.token && this.login);
  }

  /** Connect (or reconnect) with new parameters. Without token/login the connection is read-only. */
  connect({ channel, login = '', token = '' }) {
    this.channel = String(channel || '').toLowerCase().replace(/^#/, '');
    this.login = String(login || '').toLowerCase();
    this.token = token || '';
    this.closedByUser = false;
    this.retries = 0;
    this.userstate = null;
    this.roomId = null;
    this._open();
  }

  disconnect() {
    this.closedByUser = true;
    clearTimeout(this.reconnectTimer);
    clearInterval(this.pingTimer);
    if (this.ws) {
      const ws = this.ws;
      this.ws = null;
      try { ws.close(); } catch { /* ignore */ }
    }
    this._setState('disconnected');
  }

  _setState(state) {
    this.state = state;
    this.emit('state', { state, authenticated: this.authenticated, channel: this.channel });
  }

  _open() {
    clearTimeout(this.reconnectTimer);
    clearInterval(this.pingTimer);
    if (this.ws) {
      const old = this.ws;
      this.ws = null;
      try { old.close(); } catch { /* ignore */ }
    }
    if (!this.channel) {
      this._setState('disconnected');
      return;
    }
    this._setState('connecting');
    const ws = new this.WebSocket(this.url);
    this.ws = ws;

    ws.onopen = () => {
      if (ws !== this.ws) return;
      this.lastData = Date.now();
      this._raw('CAP REQ :twitch.tv/tags twitch.tv/commands');
      if (this.authenticated) {
        this._raw(`PASS oauth:${this.token}`);
        this._raw(`NICK ${this.login}`);
      } else {
        this._raw(`NICK justinfan${10000 + Math.floor(Math.random() * 80000)}`);
      }
      this._raw(`JOIN #${this.channel}`);
      // Twitch pings about every 5 minutes; if nothing arrives for 6 minutes the socket is dead.
      this.pingTimer = setInterval(() => {
        if (Date.now() - this.lastData > 6 * 60 * 1000) this._scheduleReconnect();
        else this._raw('PING :keepalive');
      }, 60 * 1000);
    };
    ws.onmessage = (ev) => {
      if (ws !== this.ws) return;
      this.lastData = Date.now();
      const data = typeof ev.data === 'string' ? ev.data : ev.data.toString();
      for (const line of data.split('\r\n')) if (line) this._handle(line);
    };
    ws.onerror = () => { /* onclose follows */ };
    ws.onclose = () => {
      if (ws !== this.ws) return;
      this.ws = null;
      clearInterval(this.pingTimer);
      if (this.closedByUser) return;
      this._setState('disconnected');
      this._scheduleReconnect();
    };
  }

  _scheduleReconnect() {
    clearTimeout(this.reconnectTimer);
    if (this.closedByUser) return;
    const delay = Math.min(30000, 1000 * 2 ** this.retries) + Math.floor(Math.random() * 500);
    this.retries++;
    this.reconnectTimer = setTimeout(() => this._open(), delay);
  }

  _raw(line) {
    if (this.ws && this.ws.readyState === 1) this.ws.send(line + '\r\n');
  }

  _handle(line) {
    const msg = parseLine(line);
    if (!msg) return;
    switch (msg.command) {
      case 'PING':
        this._raw(`PONG :${msg.params[0] || 'tmi.twitch.tv'}`);
        break;
      case 'RECONNECT':
        this.retries = 0;
        this._scheduleReconnect();
        break;
      case 'JOIN':
        if (msg.nick && (msg.nick === this.login || msg.nick.startsWith('justinfan'))) {
          this.retries = 0;
          this._setState('connected');
        }
        break;
      case 'ROOMSTATE': {
        if (msg.tags['room-id']) this.roomId = msg.tags['room-id'];
        this.emit('roomstate', { roomId: this.roomId, channel: this.channel, tags: msg.tags });
        break;
      }
      case 'USERSTATE':
      case 'GLOBALUSERSTATE':
        this.userstate = { ...this.userstate, ...msg.tags };
        this.emit('userstate', this.userstate);
        break;
      case 'PRIVMSG':
        this.emit('message', normalizePrivmsg(msg, this.login));
        break;
      case 'USERNOTICE': {
        const m = normalizePrivmsg(msg, this.login);
        m.system = msg.tags['system-msg'] || '';
        m.noticeType = msg.tags['msg-id'] || '';
        this.emit('usernotice', m);
        break;
      }
      case 'CLEARCHAT':
        this.emit('clearchat', {
          login: msg.params[1] ? msg.params[1].toLowerCase() : null,
          duration: msg.tags['ban-duration'] ? Number(msg.tags['ban-duration']) : null,
        });
        break;
      case 'CLEARMSG':
        this.emit('clearmsg', { id: msg.tags['target-msg-id'] });
        break;
      case 'NOTICE': {
        const text = msg.params[1] || '';
        if (/login authentication failed|improperly formatted auth/i.test(text)) {
          this.emit('auth-failed');
          this.closedByUser = true; // don't hammer Twitch with a bad token
          this.disconnect();
        }
        this.emit('notice', { id: msg.tags['msg-id'] || '', text });
        break;
      }
      default:
        break;
    }
  }

  /**
   * Send a chat message. `/me text` becomes an action. Returns the text that was sent.
   * @param {string} text
   * @param {string} [replyParentId] id of the message this is a reply to (Twitch reply thread)
   */
  send(text, replyParentId) {
    if (!this.authenticated) throw new Error('Nicht angemeldet – zum Schreiben bitte in den Einstellungen mit Twitch anmelden.');
    if (this.state !== 'connected' || !this.ws) throw new Error('Keine Verbindung zum Chat.');
    let body = String(text || '').replace(/[\r\n]+/g, ' ').trim();
    if (!body) throw new Error('Leere Nachricht.');
    let action = false;
    const me = /^\/me\s+(.+)$/i.exec(body);
    if (me) {
      action = true;
      body = me[1];
    } else if (body.startsWith('/') && !body.startsWith('//')) {
      throw new Error('Chat-Befehle (/…) werden von Twitch über diesen Weg nicht unterstützt. Nur /me geht.');
    }
    if (Array.from(body).length > MAX_MESSAGE_LENGTH) throw new Error(`Nachricht ist länger als ${MAX_MESSAGE_LENGTH} Zeichen.`);
    const payload = action ? `\u0001ACTION ${body}\u0001` : body;
    const tags = replyParentId ? `@reply-parent-msg-id=${escapeTagValue(replyParentId)} ` : '';
    this._raw(`${tags}PRIVMSG #${this.channel} :${payload}`);
    return { text: body, action };
  }
}

function normalizePrivmsg(msg, selfLogin) {
  const t = msg.tags;
  const { action, text } = parseAction(msg.params[1] || '');
  const login = (t.login || msg.nick || '').toLowerCase();
  return {
    id: t.id || `local-${Date.now()}-${Math.random().toString(36).slice(2)}`,
    login,
    displayName: t['display-name'] || login,
    color: t.color || '',
    badges: parseBadgesTag(t.badges),
    emotes: parseEmotesTag(t.emotes),
    text,
    action,
    timestamp: Number(t['tmi-sent-ts']) || Date.now(),
    self: Boolean(selfLogin) && login === selfLogin,
    firstMessage: t['first-msg'] === '1',
    highlighted: t['msg-id'] === 'highlighted-message',
    bits: Number(t.bits) || 0,
    reply: t['reply-parent-msg-id']
      ? {
          parentId: t['reply-parent-msg-id'],
          parentLogin: t['reply-parent-user-login'] || '',
          parentDisplayName: t['reply-parent-display-name'] || t['reply-parent-user-login'] || '',
          parentBody: t['reply-parent-msg-body'] || '',
        }
      : null,
  };
}

module.exports = { TwitchChat, normalizePrivmsg, MAX_MESSAGE_LENGTH };
