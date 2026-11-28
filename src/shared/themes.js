'use strict';

/**
 * Overlay themes. Built-ins are read-only; users duplicate one to edit it,
 * and can export/import themes as JSON files.
 */

const FIELDS = {
  // typography
  fontFamily: { type: 'string', default: 'Segoe UI' },
  fontSize: { type: 'number', min: 9, max: 48, default: 15 },
  lineHeight: { type: 'number', min: 1, max: 2.5, default: 1.45 },
  // message
  messageBackground: { type: 'color', default: 'rgba(14, 14, 16, 0.35)' },
  messagePadding: { type: 'number', min: 0, max: 30, default: 4 },
  messageRadius: { type: 'number', min: 0, max: 30, default: 6 },
  messageSpacing: { type: 'number', min: 0, max: 30, default: 3 },
  textColor: { type: 'color', default: '#f4f4f5' },
  textWeight: { type: 'number', min: 100, max: 900, default: 400 },
  textShadow: { type: 'boolean', default: true },
  topToBottom: { type: 'boolean', default: false }, // newest message at the top
  // username
  nameWeight: { type: 'number', min: 100, max: 900, default: 700 },
  nameColon: { type: 'boolean', default: true },
  // elements
  badgeSize: { type: 'number', min: 8, max: 48, default: 18 },
  emoteSize: { type: 'number', min: 12, max: 112, default: 28 },
  avatars: { type: 'boolean', default: false },
  avatarSize: { type: 'number', min: 12, max: 64, default: 22 },
};

const base = Object.fromEntries(Object.entries(FIELDS).map(([k, f]) => [k, f.default]));

const BUILT_IN = [
  { id: 'default', name: 'Default', builtIn: true, ...base },
  {
    id: 'compact', name: 'Compact', builtIn: true, ...base,
    fontSize: 13, lineHeight: 1.3, messageBackground: 'rgba(0, 0, 0, 0)', messagePadding: 1, messageRadius: 0,
    messageSpacing: 1, badgeSize: 14, emoteSize: 22,
  },
  {
    id: 'bubble', name: 'Bubble', builtIn: true, ...base,
    fontSize: 15, messageBackground: 'rgba(24, 24, 32, 0.72)', messagePadding: 9, messageRadius: 16, messageSpacing: 6,
    textShadow: false, avatars: true, avatarSize: 26, nameColon: false, emoteSize: 30,
  },
];

// Accept #rgb, #rrggbb, #rrggbbaa, rgb()/rgba() – nothing that could smuggle CSS.
const COLOR_RE = /^(#[0-9a-f]{3,8}|rgba?\(\s*\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3}\s*(,\s*(0|1|0?\.\d+)\s*)?\))$/i;

function sanitizeTheme(t, { keepBuiltIn = false } = {}) {
  const src = t && typeof t === 'object' ? t : {};
  const out = {
    id: typeof src.id === 'string' && /^[a-z0-9_-]{1,40}$/i.test(src.id) ? src.id : `custom-${Date.now().toString(36)}`,
    name: (typeof src.name === 'string' ? src.name.trim().slice(0, 40) : '') || 'Eigenes Theme',
    builtIn: keepBuiltIn && src.builtIn === true,
  };
  for (const [k, f] of Object.entries(FIELDS)) {
    const v = src[k];
    if (f.type === 'number') {
      const n = Number(v);
      out[k] = Number.isFinite(n) ? Math.min(f.max, Math.max(f.min, n)) : f.default;
    } else if (f.type === 'boolean') out[k] = typeof v === 'boolean' ? v : f.default;
    else if (f.type === 'color') out[k] = typeof v === 'string' && COLOR_RE.test(v.trim()) ? v.trim() : f.default;
    else out[k] = typeof v === 'string' && /^[\w \-'"]{1,60}$/.test(v.trim()) ? v.trim().replace(/['"]/g, '') : f.default;
  }
  if (BUILT_IN.some((b) => b.id === out.id) && !out.builtIn) out.id = `custom-${out.id}-${Date.now().toString(36)}`;
  return out;
}

function allThemes(userThemes = []) {
  return [...BUILT_IN, ...userThemes];
}

function findTheme(id, userThemes = []) {
  return allThemes(userThemes).find((t) => t.id === id) || BUILT_IN[0];
}

/** CSS custom properties + body classes for a theme. */
function themeToCss(t) {
  return {
    vars: {
      '--font': `'${t.fontFamily}', 'Segoe UI', system-ui, sans-serif`,
      '--font-size': `${t.fontSize}px`,
      '--line-height': String(t.lineHeight),
      '--msg-bg': t.messageBackground,
      '--msg-pad': `${t.messagePadding}px`,
      '--msg-radius': `${t.messageRadius}px`,
      '--msg-gap': `${t.messageSpacing}px`,
      '--text': t.textColor,
      '--text-weight': String(t.textWeight),
      '--name-weight': String(t.nameWeight),
      '--badge-h': `${t.badgeSize}px`,
      '--emote-h': `${t.emoteSize}px`,
      '--avatar': `${t.avatarSize}px`,
    },
    classes: {
      'text-shadow': t.textShadow,
      'top-to-bottom': t.topToBottom,
      'name-colon': t.nameColon,
      avatars: t.avatars,
    },
  };
}

module.exports = { FIELDS, BUILT_IN, sanitizeTheme, allThemes, findTheme, themeToCss };
