'use strict';

/**
 * Turns chat text into renderable parts:
 *   { type: 'text', text }
 *   { type: 'emote', name, url, url2x, provider, zeroWidth }
 *   { type: 'mention', text, login }
 */

function twitchEmoteUrl(id, scale = '1.0') {
  return `https://static-cdn.jtvnw.net/emoticons/v2/${encodeURIComponent(id)}/default/dark/${scale}`;
}

function twitchEmote(id, name) {
  return { name, id, url: twitchEmoteUrl(id, '1.0'), url2x: twitchEmoteUrl(id, '2.0'), provider: 'twitch', zeroWidth: false };
}

/**
 * @param {string} text            message text
 * @param {{id:string,start:number,end:number}[]} twitchRanges  from the IRC `emotes` tag (code point indices)
 * @param {Map<string, object>} named   emotes resolved by exact name (7TV/BTTV/FFZ, and Twitch emotes for own messages)
 */
function tokenize(text, twitchRanges = [], named = new Map()) {
  const chars = Array.from(text || '');
  const parts = [];
  let cursor = 0;

  for (const r of twitchRanges) {
    if (r.start < cursor || r.end >= chars.length) continue; // overlapping or out of range: ignore
    if (r.start > cursor) pushWords(parts, chars.slice(cursor, r.start).join(''), named);
    parts.push({ type: 'emote', ...twitchEmote(r.id, chars.slice(r.start, r.end + 1).join('')) });
    cursor = r.end + 1;
  }
  if (cursor < chars.length) pushWords(parts, chars.slice(cursor).join(''), named);
  return mergeText(parts);
}

const MENTION_RE = /^@([A-Za-z0-9_]{2,25})([,.:!?]*)$/;

function pushWords(parts, segment, named) {
  // Split while keeping whitespace so the original spacing survives.
  for (const piece of segment.split(/(\s+)/)) {
    if (!piece) continue;
    if (/^\s+$/.test(piece)) {
      parts.push({ type: 'text', text: piece });
      continue;
    }
    const emote = named.get(piece);
    if (emote) {
      parts.push({ type: 'emote', ...emote });
      continue;
    }
    const m = MENTION_RE.exec(piece);
    if (m) {
      parts.push({ type: 'mention', text: '@' + m[1], login: m[1].toLowerCase() });
      if (m[2]) parts.push({ type: 'text', text: m[2] });
      continue;
    }
    parts.push({ type: 'text', text: piece });
  }
}

function mergeText(parts) {
  const out = [];
  for (const p of parts) {
    const last = out[out.length - 1];
    if (p.type === 'text' && last && last.type === 'text') last.text += p.text;
    else out.push(p);
  }
  return out;
}

/** True when the text mentions `login` as a whole word (with or without @). */
function mentions(text, login) {
  if (!login) return false;
  const esc = login.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  return new RegExp(`(^|[^A-Za-z0-9_])@?${esc}([^A-Za-z0-9_]|$)`, 'i').test(text || '');
}

/**
 * Autocomplete: emote names matching `query`, prefix matches first, then substring matches.
 * @param {{name:string}[]} emotes
 */
function searchEmotes(emotes, query, limit = 50) {
  const q = (query || '').toLowerCase();
  if (!q) return emotes.slice(0, limit);
  const prefix = [];
  const contains = [];
  for (const e of emotes) {
    const n = e.name.toLowerCase();
    if (n.startsWith(q)) prefix.push(e);
    else if (n.includes(q)) contains.push(e);
  }
  const byLen = (a, b) => a.name.length - b.name.length || a.name.localeCompare(b.name);
  prefix.sort(byLen);
  contains.sort(byLen);
  return prefix.concat(contains).slice(0, limit);
}

module.exports = { tokenize, twitchEmote, twitchEmoteUrl, mentions, searchEmotes };
