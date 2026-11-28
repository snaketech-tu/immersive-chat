'use strict';

/**
 * Third-party emotes (7TV, BetterTTV, FrankerFaceZ). All endpoints are public and need no login;
 * the channel is identified by its Twitch user id (the `room-id` from IRC ROOMSTATE).
 * Each provider fails independently – a broken provider never blocks chat.
 */

const httpsUrl = (u) => (u.startsWith('//') ? `https:${u}` : u);

async function getJson(fetchImpl, url, timeoutMs = 8000) {
  const ctrl = new AbortController();
  const t = setTimeout(() => ctrl.abort(), timeoutMs);
  try {
    const res = await fetchImpl(url, { signal: ctrl.signal, headers: { Accept: 'application/json' } });
    if (res.status === 404) return null; // channel simply has no emotes there
    if (!res.ok) throw new Error(`${url} → ${res.status}`);
    return await res.json();
  } finally {
    clearTimeout(t);
  }
}

function seventvEmote(e) {
  const id = e.id;
  const data = e.data || {};
  const base = data.host?.url ? httpsUrl(data.host.url) : `https://cdn.7tv.app/emote/${id}`;
  return {
    name: e.name,
    id,
    url: `${base}/1x.webp`,
    url2x: `${base}/2x.webp`,
    provider: '7tv',
    // ActiveEmote flag 1 = zero-width, or emote data flag 256 = zero-width by default
    zeroWidth: Boolean((e.flags & 1) || (data.flags & 256)),
  };
}

function bttvEmote(e) {
  return {
    name: e.code,
    id: e.id,
    url: `https://cdn.betterttv.net/emote/${e.id}/1x`,
    url2x: `https://cdn.betterttv.net/emote/${e.id}/2x`,
    provider: 'bttv',
    zeroWidth: BTTV_ZERO_WIDTH.has(e.code),
  };
}
const BTTV_ZERO_WIDTH = new Set(['SoSnowy', 'IceCold', 'SantaHat', 'TopHat', 'ReinDeer', 'CandyCane', 'cvMask', 'cvHazmat']);

function ffzEmote(e) {
  const urls = e.urls || {};
  const one = urls['1'] || Object.values(urls)[0];
  if (!one) return null;
  return {
    name: e.name,
    id: String(e.id),
    url: httpsUrl(one),
    url2x: httpsUrl(urls['2'] || one),
    provider: 'ffz',
    zeroWidth: Boolean(e.modifier),
  };
}

function ffzSets(json, onlyIds) {
  const out = [];
  if (!json?.sets) return out;
  for (const [id, set] of Object.entries(json.sets)) {
    if (onlyIds && !onlyIds.includes(Number(id))) continue;
    for (const e of set.emoticons || []) {
      const em = ffzEmote(e);
      if (em) out.push(em);
    }
  }
  return out;
}

const PROVIDERS = {
  seventv: {
    async global(f) {
      const j = await getJson(f, 'https://7tv.io/v3/emote-sets/global');
      return (j?.emotes || []).map(seventvEmote);
    },
    async channel(f, roomId) {
      const j = await getJson(f, `https://7tv.io/v3/users/twitch/${roomId}`);
      return (j?.emote_set?.emotes || []).map(seventvEmote);
    },
  },
  bttv: {
    async global(f) {
      const j = await getJson(f, 'https://api.betterttv.net/3/cached/emotes/global');
      return (Array.isArray(j) ? j : []).map(bttvEmote);
    },
    async channel(f, roomId) {
      const j = await getJson(f, `https://api.betterttv.net/3/cached/users/twitch/${roomId}`);
      return [...(j?.channelEmotes || []), ...(j?.sharedEmotes || [])].map(bttvEmote);
    },
  },
  ffz: {
    async global(f) {
      const j = await getJson(f, 'https://api.frankerfacez.com/v1/set/global');
      return ffzSets(j, j?.default_sets);
    },
    async channel(f, roomId) {
      return ffzSets(await getJson(f, `https://api.frankerfacez.com/v1/room/id/${roomId}`));
    },
  },
};

/**
 * Load all enabled providers. Channel emotes override global ones with the same name,
 * and 7TV wins over BTTV over FFZ (the usual precedence in chat clients).
 * @returns {Promise<{ emotes: Map<string, object>, errors: string[] }>}
 */
async function loadThirdPartyEmotes(roomId, enabled = { seventv: true, bttv: true, ffz: true }, fetchImpl = fetch) {
  const order = ['ffz', 'bttv', 'seventv']; // later entries overwrite earlier ones
  const errors = [];
  const results = await Promise.all(
    order.map(async (key) => {
      if (!enabled[key]) return { key, global: [], channel: [] };
      const p = PROVIDERS[key];
      const [g, c] = await Promise.allSettled([p.global(fetchImpl), roomId ? p.channel(fetchImpl, roomId) : Promise.resolve([])]);
      if (g.status === 'rejected') errors.push(`${key} global: ${g.reason?.message || g.reason}`);
      if (c.status === 'rejected') errors.push(`${key} channel: ${c.reason?.message || c.reason}`);
      return { key, global: g.value || [], channel: c.value || [] };
    }),
  );
  const emotes = new Map();
  for (const r of results) for (const e of r.global) emotes.set(e.name, { ...e, scope: 'global' });
  for (const r of results) for (const e of r.channel) emotes.set(e.name, { ...e, scope: 'channel' });
  return { emotes, errors };
}

module.exports = { loadThirdPartyEmotes, seventvEmote, bttvEmote, ffzEmote, ffzSets };
