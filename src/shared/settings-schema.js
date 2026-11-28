'use strict';

const { sanitizeTheme } = require('./themes');

const DEFAULT_FADE = { fade: true, fadeTimeout: 30 };

const DEFAULTS = Object.freeze({
  clientId: '',
  general: {
    language: 'de',
    showTimestamps: false,
    showWaitingMessage: true,
    maxMessages: 60,
    opacity: 1,
    hideFromCapture: true,
    restoreFocus: true,
    highlightMentions: true,
    launchAtStartup: false,
    showPlatformIcons: true,
  },
  twitch: {
    channel: '',
    ...DEFAULT_FADE,
    showBots: true,
    hideCommands: false,
    hideBadges: false,
    blacklist: [],
    events: { subscriptions: true, raids: true, announcements: true, other: true },
    redemptions: true,
  },
  youtube: { source: '', ...DEFAULT_FADE, blacklist: [], hideBadges: false, events: true },
  kick: { channel: '', ...DEFAULT_FADE, blacklist: [], hideBadges: false, events: true },
  customSource: { enabled: false, url: '' },
  theme: 'default',
  themes: [], // user themes (built-ins live in themes.js)
  overlay: { bounds: null, visible: true },
  hotkeys: {
    reply: 'Control+Shift+Enter',
    toggleOverlay: 'Control+Shift+O',
    editMode: 'Control+Shift+L',
  },
  providers: { seventv: true, bttv: true, ffz: true },
});

const clamp = (v, min, max, fallback) => {
  const n = Number(v);
  return Number.isFinite(n) ? Math.min(max, Math.max(min, n)) : fallback;
};
const int = (v, min, max, fallback) => Math.round(clamp(v, min, max, fallback));
const bool = (v, fallback) => (typeof v === 'boolean' ? v : fallback);
const str = (v, fallback, max = 200) => (typeof v === 'string' ? v.trim().slice(0, max) : fallback);
const obj = (v) => (v && typeof v === 'object' && !Array.isArray(v) ? v : {});

function sanitizeBounds(b) {
  if (!b || typeof b !== 'object') return null;
  const out = {};
  for (const k of ['x', 'y', 'width', 'height']) {
    const n = Number(b[k]);
    if (!Number.isFinite(n)) return null;
    out[k] = Math.round(n);
  }
  if (out.width < 150 || out.height < 80) return null;
  return out;
}

/** Normalise a Twitch/Kick channel name: strip "#", "@", URLs and whitespace. */
function normalizeChannel(v, host = 'twitch.tv') {
  let c = str(v, '', 200).toLowerCase();
  const re = new RegExp(`${host.replace('.', '\\.')}/(?:popout/)?([a-z0-9_-]+)`, 'i');
  const url = re.exec(c);
  if (url) c = url[1];
  c = c.replace(/^[#@]/, '');
  return /^[a-z0-9_-]{1,30}$/.test(c) ? c : '';
}

/** Accepts "a, b c" or an array; returns unique lower-case names. */
function parseList(v) {
  const raw = Array.isArray(v) ? v.join(',') : typeof v === 'string' ? v : '';
  return [...new Set(raw.split(/[\s,;]+/).map((x) => x.trim().replace(/^@/, '').toLowerCase()).filter(Boolean))].slice(0, 500);
}

function fadeOf(o, d) {
  return { fade: bool(o.fade, d.fade), fadeTimeout: int(o.fadeTimeout, 1, 300, d.fadeTimeout) };
}

function sanitizeUrl(v) {
  const s = str(v, '', 2000);
  if (!s) return '';
  try {
    const u = new URL(s);
    return u.protocol === 'https:' || u.protocol === 'http:' ? u.toString() : '';
  } catch {
    return '';
  }
}

/** Merge a (possibly partial, old or corrupt) settings object over the defaults. */
function sanitize(input) {
  const s = obj(input);
  const d = DEFAULTS;
  migrateV1(s);
  const g = obj(s.general), tw = obj(s.twitch), yt = obj(s.youtube), k = obj(s.kick);
  const ev = obj(tw.events), cs = obj(s.customSource), ov = obj(s.overlay), h = obj(s.hotkeys), p = obj(s.providers);
  return {
    clientId: str(s.clientId, d.clientId, 64).replace(/[^a-z0-9]/gi, ''),
    general: {
      language: ['de', 'en'].includes(g.language) ? g.language : d.general.language,
      showTimestamps: bool(g.showTimestamps, d.general.showTimestamps),
      showWaitingMessage: bool(g.showWaitingMessage, d.general.showWaitingMessage),
      maxMessages: int(g.maxMessages, 5, 300, d.general.maxMessages),
      opacity: clamp(g.opacity, 0.2, 1, d.general.opacity),
      hideFromCapture: bool(g.hideFromCapture, d.general.hideFromCapture),
      restoreFocus: bool(g.restoreFocus, d.general.restoreFocus),
      highlightMentions: bool(g.highlightMentions, d.general.highlightMentions),
      launchAtStartup: bool(g.launchAtStartup, d.general.launchAtStartup),
      showPlatformIcons: bool(g.showPlatformIcons, d.general.showPlatformIcons),
    },
    twitch: {
      channel: normalizeChannel(tw.channel, 'twitch.tv'),
      ...fadeOf(tw, d.twitch),
      showBots: bool(tw.showBots, d.twitch.showBots),
      hideCommands: bool(tw.hideCommands, d.twitch.hideCommands),
      hideBadges: bool(tw.hideBadges, d.twitch.hideBadges),
      blacklist: parseList(tw.blacklist),
      events: {
        subscriptions: bool(ev.subscriptions, true),
        raids: bool(ev.raids, true),
        announcements: bool(ev.announcements, true),
        other: bool(ev.other, true),
      },
      redemptions: bool(tw.redemptions, d.twitch.redemptions),
    },
    youtube: {
      source: str(yt.source, '', 300),
      ...fadeOf(yt, d.youtube),
      blacklist: parseList(yt.blacklist),
      hideBadges: bool(yt.hideBadges, false),
      events: bool(yt.events, true),
    },
    kick: {
      channel: normalizeChannel(k.channel, 'kick.com'),
      ...fadeOf(k, d.kick),
      blacklist: parseList(k.blacklist),
      hideBadges: bool(k.hideBadges, false),
      events: bool(k.events, true),
    },
    customSource: { enabled: bool(cs.enabled, false), url: sanitizeUrl(cs.url) },
    theme: str(s.theme, d.theme, 80) || d.theme,
    themes: (Array.isArray(s.themes) ? s.themes : []).slice(0, 50).map((t) => sanitizeTheme(t)).filter((t) => !t.builtIn),
    overlay: { bounds: sanitizeBounds(ov.bounds), visible: bool(ov.visible, d.overlay.visible) },
    hotkeys: {
      reply: str(h.reply, d.hotkeys.reply, 60),
      toggleOverlay: str(h.toggleOverlay, d.hotkeys.toggleOverlay, 60),
      editMode: str(h.editMode, d.hotkeys.editMode, 60),
    },
    providers: {
      seventv: bool(p.seventv, d.providers.seventv),
      bttv: bool(p.bttv, d.providers.bttv),
      ffz: bool(p.ffz, d.providers.ffz),
    },
  };
}

/** Settings files from the first version kept everything at the top level. */
function migrateV1(s) {
  if (typeof s.channel === 'string' && !s.twitch) s.twitch = { channel: s.channel };
  for (const k of ['hideFromCapture', 'restoreFocus', 'highlightMentions', 'launchAtStartup']) {
    if (typeof s[k] === 'boolean') {
      s.general = { ...obj(s.general) };
      if (s.general[k] === undefined) s.general[k] = s[k];
    }
  }
}

module.exports = { DEFAULTS, sanitize, normalizeChannel, parseList, sanitizeUrl };
