'use strict';

/**
 * Pure helpers for reading YouTube live chat through the public web ("innertube") endpoints.
 * No API key or login needed – the same requests youtube.com's own chat popout makes.
 */

/**
 * Turn user input into the page to open:
 *   "@handle" / "youtube.com/@handle"   → https://www.youtube.com/@handle/live
 *   "UC…" channel id / ".../channel/UC…" → https://www.youtube.com/channel/UC…/live
 *   watch / live / youtu.be URL or 11-char video id → { videoId }
 */
function resolveSource(input) {
  const s = String(input || '').trim();
  if (!s) return null;
  let m = /(?:v=|youtu\.be\/|\/live\/|\/shorts\/|\/embed\/)([A-Za-z0-9_-]{11})/.exec(s);
  if (m) return { videoId: m[1] };
  if (/^[A-Za-z0-9_-]{11}$/.test(s) && !s.startsWith('UC')) return { videoId: s };
  m = /(?:^|\/channel\/)(UC[A-Za-z0-9_-]{22})/.exec(s);
  if (m) return { liveUrl: `https://www.youtube.com/channel/${m[1]}/live` };
  m = /(?:^|youtube\.com\/)@([A-Za-z0-9._-]{3,30})/.exec(s);
  if (m) return { liveUrl: `https://www.youtube.com/@${m[1]}/live` };
  if (/^[A-Za-z0-9._-]{3,30}$/.test(s)) return { liveUrl: `https://www.youtube.com/@${s}/live` };
  return null;
}

/** From a channel's /live page: the id of the running stream, or null when offline. */
function liveVideoIdFromHtml(html) {
  const canon = /<link rel="canonical" href="https:\/\/www\.youtube\.com\/watch\?v=([A-Za-z0-9_-]{11})"/.exec(html);
  if (!canon) return null;
  // An upcoming (scheduled) stream also has a watch canonical; only accept it when live.
  if (/"isLiveNow":\s*false/.test(html) && !/"isLiveNow":\s*true/.test(html)) return null;
  return canon[1];
}

function extractJsonAfter(html, marker) {
  const at = html.indexOf(marker);
  if (at === -1) return null;
  const start = html.indexOf('{', at);
  if (start === -1) return null;
  // Walk braces while respecting strings to find the end of the object literal.
  let depth = 0, inStr = false, esc = false;
  for (let i = start; i < html.length; i++) {
    const c = html[i];
    if (inStr) {
      if (esc) esc = false;
      else if (c === '\\') esc = true;
      else if (c === '"') inStr = false;
    } else if (c === '"') inStr = true;
    else if (c === '{') depth++;
    else if (c === '}' && --depth === 0) {
      try { return JSON.parse(html.slice(start, i + 1)); } catch { return null; }
    }
  }
  return null;
}

/** API key and client version from a YouTube page. */
function extractConfig(html) {
  const key = /"INNERTUBE_API_KEY":"([^"]+)"/.exec(html)?.[1] || '';
  const version = /"INNERTUBE_CONTEXT_CLIENT_VERSION":"([^"]+)"/.exec(html)?.[1] || /"clientVersion":"([^"]+)"/.exec(html)?.[1] || '2.20250101.00.00';
  return { key, version };
}

function continuationOf(liveChat) {
  const c = liveChat?.continuations?.[0];
  const data = c?.invalidationContinuationData || c?.timedContinuationData || c?.reloadContinuationData || c?.liveChatReplayContinuationData;
  return data ? { continuation: data.continuation, timeoutMs: data.timeoutMs || 3000 } : null;
}

/** First continuation token of the live_chat popout page. */
function initialFromLiveChatHtml(html) {
  const data = extractJsonAfter(html, 'ytInitialData');
  const liveChat = data?.contents?.liveChatRenderer;
  if (!liveChat) return null;
  return { ...continuationOf(liveChat), actions: liveChat.actions || [] };
}

function textOf(t) {
  if (!t) return '';
  if (t.simpleText) return t.simpleText;
  return (t.runs || []).map((r) => r.text || r.emoji?.shortcuts?.[0] || '').join('');
}

function bestThumb(thumbs, target = 64) {
  if (!thumbs?.length) return '';
  const sorted = [...thumbs].sort((a, b) => (a.width || 0) - (b.width || 0));
  return (sorted.find((t) => (t.width || 0) >= target) || sorted[sorted.length - 1]).url;
}

function runsToParts(runs = []) {
  const parts = [];
  for (const r of runs) {
    if (r.text !== undefined) parts.push({ type: 'text', text: r.text });
    else if (r.emoji) {
      if (r.emoji.isCustomEmoji) {
        const name = r.emoji.shortcuts?.[0] || r.emoji.searchTerms?.[0] || 'emoji';
        parts.push({ type: 'emote', name, url: bestThumb(r.emoji.image?.thumbnails, 24), url2x: bestThumb(r.emoji.image?.thumbnails, 48), provider: 'youtube', zeroWidth: false });
      } else {
        // Standard unicode emoji: the id is the character itself.
        parts.push({ type: 'text', text: r.emoji.emojiId || r.emoji.shortcuts?.[0] || '' });
      }
    }
  }
  const out = [];
  for (const p of parts) {
    const last = out[out.length - 1];
    if (p.type === 'text' && last?.type === 'text') last.text += p.text;
    else out.push(p);
  }
  return out;
}

const BADGE_MAP = { OWNER: 'broadcaster', MODERATOR: 'moderator', VERIFIED: 'partner' };

function badgesOf(list = []) {
  const out = [];
  for (const b of list) {
    const r = b.liveChatAuthorBadgeRenderer;
    if (!r) continue;
    const icon = r.icon?.iconType;
    if (icon && BADGE_MAP[icon]) out.push({ set: BADGE_MAP[icon], title: r.tooltip || icon });
    else if (r.customThumbnail) out.push({ set: 'member', url: bestThumb(r.customThumbnail.thumbnails, 16), url2x: bestThumb(r.customThumbnail.thumbnails, 32), title: r.tooltip || 'Mitglied' });
  }
  return out;
}

function argbToCss(n) {
  if (typeof n !== 'number') return '';
  const a = ((n >>> 24) & 255) / 255, r = (n >>> 16) & 255, g = (n >>> 8) & 255, b = n & 255;
  return `rgba(${r}, ${g}, ${b}, ${Math.max(0.35, a * 0.75).toFixed(2)})`;
}

/**
 * Convert innertube actions into neutral message objects
 * ({ type: 'message'|'remove'|'removeAuthor', ... }).
 */
function parseActions(actions = []) {
  const out = [];
  for (const a of actions) {
    const item = a.addChatItemAction?.item;
    if (item) {
      const msg = parseItem(item);
      if (msg) out.push({ type: 'message', message: msg });
      continue;
    }
    if (a.markChatItemAsDeletedAction) out.push({ type: 'remove', id: a.markChatItemAsDeletedAction.targetItemId });
    else if (a.markChatItemsByAuthorAsDeletedAction) out.push({ type: 'removeAuthor', channelId: a.markChatItemsByAuthorAsDeletedAction.externalChannelId });
    else if (a.removeChatItemAction) out.push({ type: 'remove', id: a.removeChatItemAction.targetItemId });
  }
  return out;
}

function parseItem(item) {
  const [type, r] = Object.entries(item)[0] || [];
  if (!r) return null;
  const common = {
    id: r.id,
    authorChannelId: r.authorExternalChannelId || '',
    displayName: textOf(r.authorName).replace(/^@/, ''),
    avatar: bestThumb(r.authorPhoto?.thumbnails, 32),
    badges: badgesOf(r.authorBadges),
    timestamp: r.timestampUsec ? Math.round(Number(r.timestampUsec) / 1000) : Date.now(),
  };
  switch (type) {
    case 'liveChatTextMessageRenderer':
      return { ...common, kind: 'chat', parts: runsToParts(r.message?.runs), text: textOf(r.message) };
    case 'liveChatPaidMessageRenderer':
      return {
        ...common, kind: 'superchat', parts: runsToParts(r.message?.runs), text: textOf(r.message),
        amount: textOf(r.purchaseAmountText), highlightColor: argbToCss(r.bodyBackgroundColor),
        system: `Super Chat ${textOf(r.purchaseAmountText)}`,
      };
    case 'liveChatPaidStickerRenderer':
      return {
        ...common, kind: 'superchat', parts: [], text: '', amount: textOf(r.purchaseAmountText),
        highlightColor: argbToCss(r.backgroundColor), system: `Super Sticker ${textOf(r.purchaseAmountText)}`,
      };
    case 'liveChatMembershipItemRenderer':
      return {
        ...common, kind: 'event', parts: runsToParts(r.message?.runs), text: textOf(r.message),
        system: textOf(r.headerPrimaryText) || textOf(r.headerSubtext) || 'Neues Mitglied',
      };
    case 'liveChatSponsorshipsGiftPurchaseAnnouncementRenderer': {
      const h = r.header?.liveChatSponsorshipsHeaderRenderer || {};
      return { ...common, displayName: textOf(h.authorName) || common.displayName, kind: 'event', parts: [], text: '', system: textOf(h.primaryText) || 'Mitgliedschaften verschenkt' };
    }
    default:
      return null;
  }
}

module.exports = { resolveSource, liveVideoIdFromHtml, extractConfig, extractJsonAfter, initialFromLiveChatHtml, continuationOf, parseActions, runsToParts, argbToCss };
