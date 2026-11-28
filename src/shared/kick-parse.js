'use strict';

const EMOTE_RE = /\[emote:(\d+):([^\]]*)\]/g;

function kickEmoteUrl(id) {
  return `https://files.kick.com/emotes/${encodeURIComponent(id)}/fullsize`;
}

/** Kick sends emotes inline as "[emote:37226:KEKW]". */
function tokenizeKick(content) {
  const parts = [];
  let last = 0;
  for (const m of String(content).matchAll(EMOTE_RE)) {
    if (m.index > last) parts.push({ type: 'text', text: content.slice(last, m.index) });
    parts.push({ type: 'emote', name: m[2] || 'emote', id: m[1], url: kickEmoteUrl(m[1]), url2x: '', provider: 'kick', zeroWidth: false });
    last = m.index + m[0].length;
  }
  if (last < content.length) parts.push({ type: 'text', text: content.slice(last) });
  return parts;
}

module.exports = { tokenizeKick, kickEmoteUrl };
