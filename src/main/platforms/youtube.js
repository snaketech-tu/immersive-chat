'use strict';

const { EventEmitter } = require('node:events');
const yt = require('../../shared/youtube-parse');
const { readableColor } = require('../../shared/color');

const HEADERS = {
  'Accept-Language': 'de-DE,de;q=0.9,en;q=0.8',
  // Skip the EU cookie consent interstitial.
  Cookie: 'SOCS=CAI; CONSENT=YES+1',
};
const OFFLINE_RETRY_MS = 60 * 1000;

/**
 * YouTube live chat (read-only, no login) via the same endpoints as the chat popout.
 * Events: 'status', 'message', 'remove'
 */
class YouTubeSource extends EventEmitter {
  constructor({ getSettings, fetchImpl = fetch }) {
    super();
    this.platform = 'youtube';
    this.getSettings = getSettings;
    this.fetch = fetchImpl;
    this.state = 'off';
    this.timer = null;
    this.run = 0;
    this.authorsById = new Map(); // channelId → display name, for "remove all by author"
    this.videoId = null;
  }

  get source() {
    return this.getSettings().youtube.source;
  }

  _status(state, detail = '') {
    this.state = state;
    this.emit('status', { state, detail, channel: this.videoId ? `${this.source}` : this.source });
  }

  async _text(url) {
    const res = await this.fetch(url, { headers: HEADERS });
    if (!res.ok) throw new Error(`YouTube antwortet mit ${res.status}`);
    return res.text();
  }

  /** Find the running live stream for the configured handle/channel/URL. */
  async detect(input = this.source) {
    const r = yt.resolveSource(input);
    if (!r) throw new Error('Bitte @Handle, Kanal-ID oder Video-Link eintragen.');
    if (r.videoId) return r.videoId;
    const html = await this._text(r.liveUrl);
    const id = yt.liveVideoIdFromHtml(html);
    if (!id) throw new Error('Gerade kein Livestream auf diesem Kanal.');
    return id;
  }

  async start() {
    this.stop();
    if (!this.source) return this._status('off');
    const run = ++this.run;
    this._status('connecting');
    try {
      this.videoId = await this.detect();
      const html = await this._text(`https://www.youtube.com/live_chat?is_popout=1&v=${this.videoId}`);
      const cfg = yt.extractConfig(html);
      const init = yt.initialFromLiveChatHtml(html);
      if (!init?.continuation) throw new Error('Für diesen Stream ist der Chat deaktiviert.');
      if (run !== this.run) return;
      this.cfg = cfg;
      this._status('connected');
      this._system(`YouTube: verbunden mit ${this.source}`);
      // Show the last few messages that were already in the chat.
      this._apply(yt.parseActions(init.actions).slice(-10));
      this._poll(run, init.continuation, 1000);
    } catch (err) {
      if (run !== this.run) return;
      this._status('error', err.message);
      this._system(`YouTube: ${err.message} Neuer Versuch in einer Minute.`);
      this.timer = setTimeout(() => this.start(), OFFLINE_RETRY_MS);
    }
  }

  stop() {
    this.run++;
    clearTimeout(this.timer);
    this.state = 'off';
  }

  _poll(run, continuation, delay) {
    clearTimeout(this.timer);
    this.timer = setTimeout(async () => {
      if (run !== this.run) return;
      try {
        const url = `https://www.youtube.com/youtubei/v1/live_chat/get_live_chat?prettyPrint=false${this.cfg.key ? `&key=${this.cfg.key}` : ''}`;
        const res = await this.fetch(url, {
          method: 'POST',
          headers: { ...HEADERS, 'Content-Type': 'application/json' },
          body: JSON.stringify({ context: { client: { clientName: 'WEB', clientVersion: this.cfg.version, hl: 'de' } }, continuation }),
        });
        if (!res.ok) throw new Error(`Chat-Abruf fehlgeschlagen (${res.status})`);
        const j = await res.json();
        if (run !== this.run) return;
        const live = j.continuationContents?.liveChatContinuation;
        const next = yt.continuationOf(live);
        if (!next) {
          this._system('YouTube: Der Stream ist beendet.');
          this._status('error', 'Stream beendet');
          this.timer = setTimeout(() => this.start(), OFFLINE_RETRY_MS);
          return;
        }
        this._apply(yt.parseActions(live.actions));
        this._poll(run, next.continuation, Math.min(Math.max(next.timeoutMs, 1000), 8000));
      } catch (err) {
        if (run !== this.run) return;
        console.warn('YouTube:', err.message);
        this._poll(run, continuation, 5000);
      }
    }, delay);
  }

  _apply(items) {
    const s = this.getSettings().youtube;
    for (const it of items) {
      if (it.type === 'remove') this.emit('remove', { platform: 'youtube', ids: [it.id] });
      else if (it.type === 'removeAuthor') {
        const login = this.authorsById.get(it.channelId);
        if (login) this.emit('remove', { platform: 'youtube', login });
      } else if (it.type === 'message') {
        const m = it.message;
        const login = m.displayName.toLowerCase();
        if (m.authorChannelId) this.authorsById.set(m.authorChannelId, login);
        const owner = m.badges.some((b) => b.set === 'broadcaster');
        const mod = m.badges.some((b) => b.set === 'moderator');
        const member = m.badges.some((b) => b.set === 'member');
        this.emit('message', {
          platform: 'youtube',
          kind: m.kind,
          id: m.id,
          login,
          displayName: m.displayName,
          // YouTube has no user colours; use the role colours of its own chat.
          color: owner ? '#FFD600' : mod ? '#5E84F1' : member ? '#2BA640' : readableColor('', login, 0.7),
          badges: s.hideBadges ? [] : m.badges,
          parts: m.parts,
          text: m.text,
          action: false,
          timestamp: m.timestamp,
          system: m.system || '',
          amount: m.amount,
          highlightColor: m.highlightColor,
          avatar: m.avatar,
          canReply: false,
        });
      }
    }
  }

  _system(text) {
    this.emit('message', { platform: 'youtube', kind: 'system', id: `sys-${Date.now()}-${Math.random()}`, text, parts: [{ type: 'text', text }], timestamp: Date.now(), badges: [] });
  }
}

module.exports = { YouTubeSource };
