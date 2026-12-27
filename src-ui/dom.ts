/** Shared DOM helpers and the chat message renderer for every page. */
import type { Badge } from './bindings/Badge';
import type { Held } from './bindings/Held';
import type { Message } from './bindings/Message';
import type { Part } from './bindings/Part';
import type { Platform } from './bindings/Platform';
import type { Theme } from './bindings/Theme';
import type { Translate } from './i18n.js';

/** The element with this id, which the page must have, as the expected kind of element. */
export function byId<T extends HTMLElement = HTMLElement>(id: string, kind?: new () => T): T {
  const node = document.getElementById(id);
  if (!node || (kind && !(node instanceof kind))) throw new Error(`#${id} missing`);
  return node as T;
}

/** Every element matching `selector`, as the expected kind of element. */
export function all<T extends Element = HTMLElement>(selector: string, root: ParentNode = document): T[] {
  return [...root.querySelectorAll<T & Element>(selector)];
}

export function el<K extends keyof HTMLElementTagNameMap>(tag: K, cls = '', text?: string): HTMLElementTagNameMap[K] {
  const e = document.createElement(tag);
  if (cls) e.className = cls;
  if (text !== undefined) e.textContent = text;
  return e;
}

/** Whether a key belongs to the input method (Japanese, Chinese, Korean): Enter then picks the
 *  word being written and must not send. WebKit (macOS, Linux) ends the composition before that
 *  Enter arrives, so there only the key code 229 still tells. */
export function composing(e: KeyboardEvent): boolean {
  // eslint-disable-next-line @typescript-eslint/no-deprecated, sonarjs/deprecation -- nothing newer says it in WebKit
  return e.isComposing || e.keyCode === 229;
}

/** Runs `act` on Enter in a text field. */
export function onEnter(field: HTMLElement, act: () => void): void {
  field.addEventListener('keydown', (e) => {
    if (e.key === 'Enter' && !composing(e)) act();
  });
}

/** A button that never takes the focus from the text field. */
export function button(cls: string, label: string | Node, onClick: () => void): HTMLButtonElement {
  const b = el('button', cls);
  b.type = 'button';
  b.tabIndex = -1;
  b.append(label);
  b.addEventListener('mousedown', (e) => {
    e.preventDefault();
  });
  b.addEventListener('click', onClick);
  return b;
}

export const PLATFORM_NAME: Record<Platform, string> = {
  twitch: 'Twitch',
  youtube: 'YouTube',
  kick: 'Kick',
  chzzk: 'CHZZK',
  soop: 'SOOP',
  bilibili: 'Bilibili',
  discord: 'Discord',
};
export const PLATFORMS = Object.keys(PLATFORM_NAME) as Platform[];

const BADGE_LABEL: Partial<Record<string, string>> = { broadcaster: 'B', moderator: 'M', vip: 'V', subscriber: 'S', founder: 'F', staff: 'T', partner: 'P', bot: 'APP' };

const badgeText = (set: string, label: string): HTMLSpanElement => el('span', `badge badge-text badge-${set}`, label);

export function img(src: string, src2x: string, alt: string, cls = ''): HTMLImageElement {
  const i = el('img', cls);
  i.src = src;
  if (src2x) i.srcset = `${src} 1x, ${src2x} 2x`;
  i.alt = alt;
  i.title = alt;
  i.decoding = 'async';
  i.draggable = false;
  i.referrerPolicy = 'no-referrer';
  // A missing image becomes its name (emotes), a letter (known badges) or disappears.
  i.addEventListener(
    'error',
    () => {
      const set = i.dataset['set'];
      const label = set === undefined ? undefined : BADGE_LABEL[set];
      if (i.classList.contains('emote') && alt) i.replaceWith(document.createTextNode(alt));
      else if (set !== undefined && label !== undefined) i.replaceWith(badgeText(set, label));
      else if (set !== undefined) i.remove();
      else i.style.visibility = 'hidden';
    },
    { once: true },
  );
  return i;
}

/** Render message parts into `container`. Zero-width emotes stack on the previous emote. */
export function renderParts(container: HTMLElement, parts: readonly Part[]): void {
  let lastEmote: HTMLElement | null = null;
  for (const p of parts) {
    switch (p.type) {
      case 'emote': {
        if (p.zeroWidth && lastEmote) {
          lastEmote.classList.add('stack');
          lastEmote.append(img(p.url, p.url2x, p.name, 'emote zw'));
          break;
        }
        const wrap = el('span', 'emote-wrap');
        wrap.append(img(p.url, p.url2x, p.name, 'emote'));
        container.append(wrap);
        lastEmote = wrap;
        break;
      }
      case 'mention':
        container.append(el('span', 'mention', p.text));
        lastEmote = null;
        break;
      case 'text':
        container.append(p.text);
        if (p.text.trim()) lastEmote = null;
        break;
    }
  }
}

function renderBadges(container: HTMLElement, badges: readonly Badge[]): void {
  for (const b of badges) {
    const label = BADGE_LABEL[b.set];
    if (b.url !== undefined) {
      const i = img(b.url, b.url2x ?? '', b.title ?? b.set, 'badge');
      i.dataset['set'] = b.set;
      container.append(i);
    } else if (label !== undefined) container.append(badgeText(b.set, label));
  }
}

const two = (n: number): string => String(n).padStart(2, '0');
const time = (ts: number): string => {
  const d = new Date(ts);
  return `${two(d.getHours())}:${two(d.getMinutes())}`;
};

const EVENT_ICON = { event: '★ ', superchat: '💸 ', redemption: '🎁 ' } as const;
const NO_AVATAR = 'data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7';

/** Twitch puts "@parent " in front of replies; the reply line already shows it. */
function withoutReplyMention(m: Message): Part[] {
  const [first, second, ...rest] = m.parts;
  if (!m.reply || first?.type !== 'mention' || first.login !== m.reply.parentLogin.toLowerCase()) return m.parts;
  if (second?.type !== 'text') return second ? [second, ...rest] : [];
  return [{ type: 'text', text: second.text.trimStart() }, ...rest];
}

export interface RenderOptions {
  timestamps?: boolean;
  platformIcon?: boolean;
  t: Translate;
}

/** The DOM node for one chat message. */
export function renderMessage(m: Message, opts: RenderOptions): HTMLDivElement {
  const row = el('div', `msg kind-${m.kind} pf-${m.platform}`);
  row.dataset['id'] = m.id;
  row.dataset['platform'] = m.platform;
  if (m.login) row.dataset['login'] = m.login;
  row.classList.toggle('is-mention', m.mention);
  row.classList.toggle('is-self', m.isSelf);
  row.classList.toggle('is-highlighted', m.highlighted);
  row.classList.toggle('is-first', m.firstMessage);
  if (m.highlightColor !== undefined) row.style.setProperty('--hl', m.highlightColor);
  // The user's colour, for themes that use it (accent bar, glow, name tags).
  if (m.color) row.style.setProperty('--user', m.color);

  if (m.kind === 'system') {
    row.append(el('span', 'system-text', m.text));
    return row;
  }
  if (m.kind !== 'chat' && m.system) {
    row.append(el('div', 'event-text', EVENT_ICON[m.kind] + m.system));
    // Events without a user message (raids, gift bombs …) stop here.
    if (!m.parts.length) return row;
  }
  if (m.held) setHeld(row, m.held, opts.t);
  if (m.reply) row.append(el('div', 'reply-ctx', `↪ @${m.reply.parentDisplayName}: ${m.reply.parentBody}`));
  row.append(renderLine(m, opts));
  if (m.delivery === 'rejected') setDelivery(row, 'rejected', m.deliveryNote ?? opts.t('delivery.rejected'));
  else setDelivery(row, m.delivery, '');
  return row;
}

/** Icon, time, avatar, badges, name and text of a message. */
function renderLine(m: Message, opts: RenderOptions): HTMLDivElement {
  const line = el('div', 'line');
  if (opts.platformIcon === true) {
    const pf = el('span', `pf pf-icon-${m.platform}`);
    pf.title = PLATFORM_NAME[m.platform];
    pf.setAttribute('aria-label', pf.title);
    line.append(pf);
  }
  if (opts.timestamps === true) line.append(el('span', 'ts', time(m.timestamp)));
  const av = img(m.avatar || NO_AVATAR, '', '', 'avatar');
  av.classList.toggle('empty', !m.avatar);
  line.append(av);
  if (m.badges.length) {
    const b = el('span', 'badges');
    renderBadges(b, m.badges);
    line.append(b);
  }
  const name = el('span', 'name', m.displayName);
  name.style.color = m.color;
  line.append(name);
  // Like Twitch: a display name in another script also shows the login, e.g. "ニンジャ (ninja)".
  if (m.platform === 'twitch' && m.login && m.displayName.toLowerCase() !== m.login) {
    const alt = el('span', 'login-alt', ` (${m.login})`);
    alt.style.color = m.color;
    line.append(alt);
  }
  line.append(m.action ? el('span', 'sep', ' ') : el('span', 'sep sep-colon', ':'), ' ');
  const body = el('span', 'body');
  if (m.action) body.style.color = m.color;
  renderParts(body, withoutReplyMention(m));
  line.append(body);
  return line;
}

/** Own messages: sent and waiting for the chat, refused by it (with the reason), or delivered. */
export function setDelivery(row: HTMLElement, state: Message['delivery'], note: string): void {
  row.classList.toggle('is-pending', state === 'pending');
  row.classList.toggle('is-rejected', state === 'rejected');
  row.querySelector('.delivery-note')?.remove();
  if (state === 'rejected') row.append(el('div', 'delivery-note', `⚠ ${note}`));
}

/** Messages AutoMod holds back: a note with the reason above the message, until a moderator decides. */
export function setHeld(row: HTMLElement, held: Held, t: Translate): void {
  row.classList.toggle('is-held', held.state === 'pending');
  row.classList.toggle('held-denied', held.state === 'denied');
  row.classList.toggle('held-expired', held.state === 'expired');
  let note = row.querySelector<HTMLElement>('.held-note');
  if (!note) {
    note = el('div', 'held-note');
    row.prepend(note);
  }
  note.dataset['reason'] = held.reason;
  switch (held.state) {
    case 'denied':
      note.textContent = `✕ ${held.by === undefined ? t('held.denied') : t('held.deniedBy', { name: held.by })} · ${held.reason}`;
      break;
    case 'expired':
      note.textContent = `⌛ ${t('held.expired')} · ${held.reason}`;
      break;
    case 'pending':
    case 'approved':
      note.textContent = `⏸ ${t('held.label')} · ${held.reason} · ${t('held.decide')}`;
      break;
  }
}

// ------------------------------------------------------------------ sample chat
const KAPPA: Part = { type: 'emote', name: 'Kappa', url: 'https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0', url2x: '', provider: 'twitch', zeroWidth: false };

interface Sample {
  platform: Platform;
  displayName: string;
  color: string;
  badges: string[];
  parts: Part[];
  system?: string;
}

/**
 * Sample chat in the current language: the theme previews, and the overlay while it is being
 * placed before any real chat came in. `badges` are the images the app has for each set.
 */
export function sampleChat(t: Translate, badges: Partial<Record<string, Badge>>): Message[] {
  const text = (n: number): Part => ({ type: 'text', text: t(`sample.${String(n)}`) });
  const make = ({ platform, displayName, color, badges: sets, parts, system = '' }: Sample): Message => ({
    platform, id: `sample-${displayName}`, login: displayName.toLowerCase(), displayName, color, parts, system,
    badges: sets.map((set) => badges[set] ?? { set }), text: '', action: false, timestamp: Date.now(), isSelf: false, mention: false,
    firstMessage: false, highlighted: false, avatar: '', canReply: false, fadeAfter: 0,
    ...(system ? { kind: 'event', eventCategory: 'subscriptions' } : { kind: 'chat' }),
    delivery: 'delivered',
  });
  return [
    make({ platform: 'twitch', displayName: 'SnakeTech', color: '#A970FF', badges: ['broadcaster', 'subscriber'], parts: [text(1), KAPPA] }),
    make({ platform: 'youtube', displayName: 'Mia', color: '#2BA640', badges: ['member'], parts: [text(2)] }),
    make({ platform: 'twitch', displayName: 'Gamer42', color: '#FF7F50', badges: [], parts: [text(4)], system: t('sample.3') }),
    make({ platform: 'twitch', displayName: 'NightOwl', color: '#4DA8FF', badges: ['vip'], parts: [text(5), KAPPA] }),
    make({ platform: 'kick', displayName: 'Lena', color: '#53FC18', badges: ['moderator'], parts: [{ type: 'mention', text: '@SnakeTech', login: 'snaketech' }, text(6)] }),
  ];
}

/** Two one-line messages for the small theme cards (nothing wraps or gets cut off). */
export function sampleCard(t: Translate, badges: Partial<Record<string, Badge>>): Message[] {
  const [first, , , owl] = sampleChat(t, badges);
  const short = (m: Message | undefined, parts: Part[]): Message[] => (m ? [{ ...m, parts }] : []);
  return [...short(owl, [{ type: 'text', text: 'GG! ' }, KAPPA]), ...short(first, [{ type: 'text', text: t('sample.8') }])];
}

/** Apply a theme as CSS variables and classes, to the page or to one preview element. */
export function applyTheme(t: Theme, target: HTMLElement = document.documentElement): void {
  const px = (n: number): string => `${String(n)}px`;
  const vars: Record<string, string> = {
    '--font': `'${t.fontFamily}', 'Segoe UI', system-ui, sans-serif`,
    '--font-size': px(t.fontSize),
    '--line-height': String(t.lineHeight),
    '--msg-bg': t.messageBackground,
    '--msg-pad': px(t.messagePadding),
    '--msg-radius': px(t.messageRadius),
    '--msg-gap': px(t.messageSpacing),
    '--text': t.textColor,
    '--text-weight': String(t.textWeight),
    '--name-weight': String(t.nameWeight),
    '--badge-h': px(t.badgeSize),
    '--emote-h': px(t.emoteSize),
    '--avatar': px(t.avatarSize),
    '--msg-border': t.borderColor,
    '--msg-border-w': px(t.borderWidth),
  };
  const classes: Record<string, boolean> = {
    'text-shadow': t.textShadow,
    'top-to-bottom': t.topToBottom,
    'name-colon': t.nameColon,
    avatars: t.avatars,
    'accent-bar': t.accentBar,
    glow: t.glow,
    'text-outline': t.textOutline,
    'name-own-line': t.nameOnOwnLine,
    'name-pill': t.namePill,
  };
  for (const [k, v] of Object.entries(vars)) target.style.setProperty(k, v);
  // Classes go on the element itself, so several previews can show different themes.
  const holder = target === document.documentElement ? document.body : target;
  for (const [k, on] of Object.entries(classes)) holder.classList.toggle(k, on);
}

/** A key of an accelerator as it is written on the keyboard ("PageUp" → "Bild↑" in German). */
const KEY_NAMES: Partial<Record<string, [string, string]>> = {
  Control: ['Strg', 'Ctrl'],
  Shift: ['Umschalt', 'Shift'],
  PageUp: ['Bild↑', 'Page Up'],
  PageDown: ['Bild↓', 'Page Down'],
  Home: ['Pos1', 'Home'],
  End: ['Ende', 'End'],
  Escape: ['Esc', 'Esc'],
  Space: ['Leertaste', 'Space'],
  Insert: ['Einfg', 'Insert'],
  Pause: ['Pause', 'Pause'],
  ScrollLock: ['Rollen', 'Scroll Lock'],
  NumAdd: ['Num +', 'Num +'],
  NumSubtract: ['Num −', 'Num −'],
  NumMultiply: ['Num ×', 'Num ×'],
  NumDivide: ['Num ÷', 'Num ÷'],
  NumDecimal: ['Num ,', 'Num .'],
  NumEnter: ['Num Enter', 'Num Enter'],
};
export function keyName(k: string, german: boolean): string {
  const n = KEY_NAMES[k];
  if (n) return n[german ? 0 : 1];
  // Number pad digits: "Num3" (also "num3", as older versions saved them) → "Num 3".
  const digit = /^num(\d)$/i.exec(k);
  return digit ? `Num ${digit[1] ?? ''}` : k;
}

/** Links in the pages open in the browser, never inside the app. */
export function openLinksOutside(open: (url: string) => void): void {
  document.addEventListener('click', (e) => {
    const a = e.target instanceof Element ? e.target.closest<HTMLElement>('[data-link]') : null;
    const url = a?.dataset['link'];
    if (url === undefined) return;
    e.preventDefault();
    open(url);
  });
}

/**
 * Repeated markup: every `<div data-source="kick" data-template="tpl-x">` becomes a copy of
 * `<template id="tpl-x">` with each `*` in its attributes replaced by the source's id, and
 * `[data-name]` filled with the platform's name. Templates may hold further slots.
 */
export function expandTemplates(): void {
  for (let slot = document.querySelector<HTMLElement>('[data-source]'); slot; slot = document.querySelector('[data-source]')) {
    const id = slot.dataset['source'] ?? '';
    const part = byId(slot.dataset['template'] ?? '', HTMLTemplateElement).content.cloneNode(true) as DocumentFragment;
    for (const node of all('*', part)) for (const a of node.attributes) a.value = a.value.replaceAll('*', id);
    for (const node of all('[data-name]', part)) node.textContent = PLATFORM_NAME[id as Platform];
    slot.replaceWith(part);
  }
}
