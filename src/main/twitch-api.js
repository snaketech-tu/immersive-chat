'use strict';

const { twitchEmote } = require('../shared/emotes');

const HELIX = 'https://api.twitch.tv/helix';

/** Small Helix client for badges and the emotes the logged-in user may use. */
class TwitchApi {
  constructor({ clientId, token, fetchImpl = fetch }) {
    this.clientId = clientId;
    this.token = token;
    this.fetch = fetchImpl;
  }

  async get(path, params = {}) {
    const url = new URL(HELIX + path);
    for (const [k, v] of Object.entries(params)) if (v !== undefined && v !== null && v !== '') url.searchParams.set(k, v);
    const res = await this.fetch(url, { headers: { 'Client-Id': this.clientId, Authorization: `Bearer ${this.token}` } });
    if (!res.ok) throw new Error(`Helix ${path} → ${res.status}`);
    return res.json();
  }

  /** All emotes the user can send in `broadcasterId`'s chat (globals, subs, follower emotes …). */
  async getUserEmotes(userId, broadcasterId) {
    const out = [];
    let after;
    for (let page = 0; page < 30; page++) {
      const j = await this.get('/chat/emotes/user', { user_id: userId, broadcaster_id: broadcasterId, after });
      for (const e of j.data || []) {
        out.push({ ...twitchEmote(e.id, e.name), scope: e.emote_type === 'globals' ? 'global' : e.owner_id === broadcasterId ? 'channel' : 'other' });
      }
      after = j.pagination?.cursor;
      if (!after) break;
    }
    return out;
  }

  /** Profile pictures for up to 100 logins: Map login → url. */
  async getAvatars(logins) {
    const url = new URL(HELIX + '/users');
    for (const l of logins.slice(0, 100)) url.searchParams.append('login', l);
    const res = await this.fetch(url, { headers: { 'Client-Id': this.clientId, Authorization: `Bearer ${this.token}` } });
    if (!res.ok) throw new Error(`Helix /users → ${res.status}`);
    const j = await res.json();
    return new Map((j.data || []).map((u) => [u.login, u.profile_image_url]));
  }

  /** Map "set/version" → image url for global + channel badges. */
  async getBadges(broadcasterId) {
    const map = new Map();
    const add = (j) => {
      for (const set of j?.data || []) {
        for (const v of set.versions || []) map.set(`${set.set_id}/${v.id}`, { url: v.image_url_1x, url2x: v.image_url_2x, title: v.title });
      }
    };
    const [g, c] = await Promise.allSettled([
      this.get('/chat/badges/global'),
      broadcasterId ? this.get('/chat/badges', { broadcaster_id: broadcasterId }) : Promise.resolve(null),
    ]);
    if (g.status === 'fulfilled') add(g.value);
    if (c.status === 'fulfilled') add(c.value); // channel badges (sub months, bits) override globals
    return map;
  }
}

module.exports = { TwitchApi };
