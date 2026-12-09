/** The settings window: one generic binding for every `data-s` field, plus logins, Discord, themes and help. */
import { invoke, on, send, type DeepPartial } from './api.js';
import type { Channel } from './bindings/Channel';
import type { ChatState } from './bindings/ChatState';
import type { Hotkeys } from './bindings/Hotkeys';
import type { Message } from './bindings/Message';
import type { Settings } from './bindings/Settings';
import type { Theme } from './bindings/Theme';
import type { Update } from './bindings/Update';
import type { JsonValue } from './bindings/serde_json/JsonValue';
import { all, applyTheme, byId, el, expandTemplates, openLinksOutside, PLATFORM_NAME, PLATFORMS, renderMessage, sampleCard, sampleChat } from './dom.js';
import { prettyKeys, translatePage, translator, type Translate, type Vars } from './i18n.js';

const init = await invoke('app:init');
let settings = init.settings;
let state = init.state;
let t: Translate = translator(init.strings, settings.general.language);
const tr = (key: string, vars?: Vars): string => t(`settings.${key}`, vars);
const input = (id: string): HTMLInputElement => byId(id, HTMLInputElement);
const errorText = (e: unknown): string => String(e);

/** Show a status text; `cls` is '', 'ok', 'err' or 'error'. */
function say(id: string, text: string, cls = ''): void {
  const node = byId(id);
  node.className = cls;
  node.textContent = text;
}

openLinksOutside((url) => {
  send('open-external', url);
});

expandTemplates();

// ------------------------------------------------------------------ tabs
const SOURCES: readonly string[] = [...PLATFORMS, 'custom'];
let lastSource = 'twitch';
let discordLoaded = false;
function showTab(wanted: string): void {
  const id = document.getElementById(`tab-${wanted}`) ? wanted : 'general';
  const isSource = SOURCES.includes(id);
  if (isSource) lastSource = id;
  for (const b of all('#nav [data-tab]')) b.classList.toggle('active', b.dataset['tab'] === id || (isSource && b.dataset['for'] !== undefined));
  for (const b of all('#source-bar [data-tab]')) b.classList.toggle('active', b.dataset['tab'] === id);
  byId('sources').hidden = !isSource;
  for (const s of all('main > section')) s.hidden = s.id !== `tab-${id}`;
  byId('main').scrollTop = 0;
  if (id === 'help') void refreshDiagnostics();
  if (id === 'themes') renderPreview();
  if (id === 'discord' && !discordLoaded && state.discord.bot) void loadDiscordChannels();
}
for (const b of all('#nav [data-tab]')) b.addEventListener('click', () => {
  showTab(b.dataset['for'] === undefined ? (b.dataset['tab'] ?? '') : lastSource);
});
for (const b of all('#source-bar [data-tab]')) b.addEventListener('click', () => {
  showTab(b.dataset['tab'] ?? '');
});
on('settings:tab', showTab);

// ------------------------------------------------------------------ generic bindings
const get = (path: string): unknown =>
  path.split('.').reduce<unknown>((o, k) => (o !== null && typeof o === 'object' ? (o as Record<string, unknown>)[k] : undefined), settings);
const patchFor = (path: string, value: JsonValue): JsonValue => path.split('.').reduceRight<JsonValue>((acc, k) => ({ [k]: acc }), value);
const percent = (v: unknown): string => `${String(Math.round(Number(v) * 100))} %`;

async function save(patch: DeepPartial<Settings> | JsonValue): Promise<void> {
  const r = await invoke('settings:update', patch);
  settings = r.settings;
  const error = byId('hotkey-error');
  if (r.hotkeyErrors.length) {
    error.hidden = false;
    error.textContent = tr('hotkeyBusy', { keys: r.hotkeyErrors.map((h) => h.accel).join(', ') });
  } else if (patch !== null && typeof patch === 'object' && 'hotkeys' in patch) error.hidden = true;
}

type Field = HTMLInputElement | HTMLSelectElement;
const fields = all<Field>('[data-s]');
const hotkeyFields = all<HTMLInputElement>('[data-hotkey]');
const hotkeyName = (f: HTMLInputElement): keyof Hotkeys => f.dataset['hotkey'] as keyof Hotkeys;

function fill(): void {
  for (const f of fields) {
    const v = get(f.dataset['s'] ?? '');
    if (f instanceof HTMLInputElement && f.type === 'checkbox') f.checked = v === true;
    else if (document.activeElement !== f) f.value = Array.isArray(v) ? v.join(', ') : typeof v === 'string' || typeof v === 'number' ? String(v) : '';
    const out = f.parentElement?.querySelector('output');
    if (out) out.textContent = percent(v);
  }
  for (const f of hotkeyFields) f.value = prettyKeys(settings.hotkeys[hotkeyName(f)], settings.general.language) || '—';
}

for (const f of fields) {
  const path = f.dataset['s'] ?? '';
  const commit = async (): Promise<void> => {
    const kind = f.type;
    const value = f instanceof HTMLInputElement && kind === 'checkbox' ? f.checked : kind === 'number' || kind === 'range' ? Number(f.value) : f.value;
    await save(patchFor(path, value));
    if (path === 'general.language') {
      t = translator(init.strings, settings.general.language);
      translatePage(init.strings, settings.general.language);
      renderAll();
    }
    fill();
  };
  if (f.type === 'range') {
    let timer = 0;
    f.addEventListener('input', () => {
      const out = f.parentElement?.querySelector('output');
      if (out) out.textContent = percent(f.value);
      clearTimeout(timer);
      timer = setTimeout(() => void commit(), 120);
    });
    continue;
  }
  f.addEventListener('change', () => void commit());
  f.addEventListener('keydown', (e) => {
    if (e instanceof KeyboardEvent && e.key === 'Enter' && f instanceof HTMLInputElement) f.blur();
  });
}

// ------------------------------------------------------------------ overlay buttons
byId('btn-edit').addEventListener('click', () => { send('overlay:toggle-edit'); });
byId('btn-center').addEventListener('click', () => { send('overlay:center'); });
byId('btn-reset').addEventListener('click', () => { send('overlay:reset-position'); });
on('overlay:edit-mode', (active) => byId('btn-edit').classList.toggle('active', active));

// ------------------------------------------------------------------ hotkey recorder
const KEY_CODES: Partial<Record<string, string>> = { ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right', Enter: 'Enter', Escape: 'Escape', Tab: 'Tab', Backspace: 'Backspace', Insert: 'Insert', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown', Pause: 'Pause', ScrollLock: 'ScrollLock', '+': 'Plus' };
const NUMPAD: Partial<Record<string, string>> = { NumpadAdd: 'NumAdd', NumpadSubtract: 'NumSubtract', NumpadMultiply: 'NumMultiply', NumpadDivide: 'NumDivide', NumpadDecimal: 'NumDecimal', NumpadEnter: 'NumEnter' };
function keyOf(e: KeyboardEvent): string | undefined {
  if (/^Key[A-Z]$/.test(e.code)) return e.code.slice(3);
  if (/^Digit\d$/.test(e.code)) return e.code.slice(5);
  if (/^F\d{1,2}$/.test(e.key)) return e.key;
  if (/^Numpad\d$/.test(e.code)) return `Num${e.code.slice(6)}`;
  return NUMPAD[e.code] ?? KEY_CODES[e.key];
}
/** Keys no game or app needs while typing, so they may be a hotkey on their own:
 *  F1–F24, the number pad, Insert, Pause and Scroll Lock. Any other key needs Ctrl, Alt or Shift. */
const ALONE = /^(F\d+|Num\w+|Insert|Pause|ScrollLock)$/;
function accelFrom(e: KeyboardEvent): string | undefined {
  const mods = (['Control', 'Alt', 'Shift', 'Super'] as const).filter((_, i) => [e.ctrlKey, e.altKey, e.shiftKey, e.metaKey][i] === true);
  const key = keyOf(e);
  if (key === undefined || (!mods.length && !ALONE.test(key))) return undefined;
  return [...mods, key].join('+');
}
for (const f of hotkeyFields) {
  f.addEventListener('focus', () => {
    send('hotkeys:suspend', true);
    f.classList.add('recording');
    f.value = tr('recording');
  });
  f.addEventListener('blur', () => {
    f.classList.remove('recording');
    send('hotkeys:suspend', false);
    fill();
  });
  f.addEventListener('keydown', (e) => {
    e.preventDefault();
    const accel = e.key === 'Delete' || e.key === 'Backspace' ? '' : accelFrom(e);
    if (e.key === 'Escape') f.blur();
    else if (accel !== undefined) void save({ hotkeys: { [hotkeyName(f)]: accel } }).then(() => { f.blur(); });
  });
}

// ------------------------------------------------------------------ Twitch login
function renderAuth(): void {
  const user = state.user;
  byId('btn-logout').hidden = !user;
  byId('btn-login').hidden = Boolean(user);
  say('auth-status', user ? tr('loggedIn', { login: user.login }) : tr('loggedOut'), user ? 'ok' : '');
}
// With a client ID built into the app, logging in is one click and one's own client ID is
// folded away under "Advanced". Without one, its steps come first and stay open.
const ownId = byId('twitch-own-id', HTMLDetailsElement);
if (!init.builtInClientId) {
  ownId.open = true;
  ownId.classList.add('required');
  byId('twitch-login-row').before(ownId);
  byId('twitch-login-hint').dataset['t'] = 'settings.twitch.loginHintOwnId';
} else if (settings.clientId) ownId.open = true; // (an own ID saved earlier still wins; keep it in sight)
byId('btn-login').addEventListener('click', async () => {
  const clientId = byId('client-id', HTMLInputElement).value.trim();
  if (clientId !== settings.clientId) await save({ clientId });
  if (!settings.clientId && !init.builtInClientId) {
    say('auth-status', tr('needClientId'), 'err');
    return;
  }
  try {
    const { userCode } = await invoke('auth:start');
    byId('device-box').hidden = false;
    byId('device-code').textContent = userCode;
  } catch (e) {
    say('auth-status', errorText(e), 'err');
  }
});
byId('btn-cancel-login').addEventListener('click', () => {
  send('auth:cancel');
  byId('device-box').hidden = true;
});
byId('btn-logout').addEventListener('click', () => { send('auth:logout'); });
on('auth:status', (s) => {
  byId('device-box').hidden = true;
  if (s.status === 'success') say('auth-status', tr('loginOk', { login: s.login }), 'ok');
  else say('auth-status', s.message, 'err');
});

// ------------------------------------------------------------------ YouTube login (to reply) and live detection
let ytWaiting = false;
function renderYoutubeAuth(): void {
  const { loggedIn, account } = state.youtube;
  if (loggedIn) ytWaiting = false;
  byId('btn-yt-logout').hidden = !loggedIn;
  byId('btn-yt-login').hidden = loggedIn;
  const name = account.replace(/^@/, '');
  const text = loggedIn ? (name ? tr('ytLoggedIn', { account: name }) : tr('ytLoggedInAnon')) : tr(ytWaiting ? 'ytWaiting' : 'loggedOut');
  say('yt-auth-status', text, loggedIn ? 'ok' : '');
}
byId('btn-yt-login').addEventListener('click', async () => {
  try {
    await invoke('youtube:login');
    ytWaiting = true;
    renderYoutubeAuth();
  } catch (e) {
    say('yt-auth-status', errorText(e), 'err');
  }
});
byId('btn-yt-logout').addEventListener('click', () => { send('youtube:logout'); });
on('youtube:login', () => {
  ytWaiting = false;
  renderYoutubeAuth();
});
byId('btn-detect').addEventListener('click', async () => {
  const channel = byId('yt-channel', HTMLInputElement).value.trim();
  say('detect-status', tr('detecting'));
  try {
    say('detect-status', tr('detected', { id: await invoke('youtube:detect', channel) }), 'ok');
    if (channel !== settings.youtube.channel) await save({ youtube: { channel } });
  } catch (e) {
    say('detect-status', errorText(e), 'error');
  }
});

// ------------------------------------------------------------------ Discord bot and channel
let linkSaving = false;
let discordChannels: Channel[] = [];
const discordLink = input('discord-link');
const linkStatus = byId('discord-link-status');
const channelPick = byId('discord-channel', HTMLSelectElement);

function renderDiscord(): void {
  const bot = state.discord.bot;
  for (const node of all('.discord-setup')) node.hidden = bot !== null;
  for (const node of all('.discord-bot-only')) node.hidden = bot === null;
  byId('btn-discord-connect').hidden = bot !== null;
  byId('btn-discord-invite').hidden = bot === null;
  byId('btn-discord-remove').hidden = bot === null;
  if (bot || !byId('discord-status').classList.contains('err')) say('discord-status', bot ? tr('discordBot', { bot: bot.name }) : '', bot ? 'ok' : '');
  const warn = byId('discord-intent');
  warn.hidden = !bot || bot.intent;
  if (bot && !bot.intent) {
    const a = el('a', '', tr('discordOpenPortal'));
    a.href = '#';
    a.dataset['link'] = `https://discord.com/developers/applications/${encodeURIComponent(bot.appId)}/bot`;
    warn.className = 'hint error';
    warn.replaceChildren(tr('discordIntent'), ' ', a);
  }
  const d = settings.discord;
  // Keep a link the app could not read in the field, next to its error, so it can be fixed.
  if (document.activeElement !== discordLink && !linkSaving && linkStatus.hidden)
    discordLink.value = d.channel && d.guild ? `https://discord.com/channels/${d.guild}/${d.channel}` : '';
  renderDiscordChannels();
}
discordLink.addEventListener('keydown', (e) => { if (e.key === 'Enter') discordLink.blur(); });
discordLink.addEventListener('change', async () => {
  const raw = discordLink.value.trim();
  // With a bot, the channel list already knows the names of the linked channel.
  const ids = /\/(\d+)\/(\d+)(?:[/?#]|$)/.exec(raw);
  const known = ids ? discordChannels.find((c) => c.guild === ids[1] && c.id === ids[2]) : undefined;
  linkSaving = true;
  try {
    await save({ discord: { channel: raw, guild: '', guildName: known?.guildName ?? '', channelName: known?.name ?? '' } });
  } finally {
    linkSaving = false;
  }
  // Only a full channel link (server and channel) works without a bot.
  linkStatus.hidden = !raw || Boolean(settings.discord.channel && settings.discord.guild);
  linkStatus.className = 'hint indent error';
  linkStatus.textContent = tr('discordBadLink');
  if (linkStatus.hidden) renderDiscord();
});
function renderDiscordChannels(): void {
  const d = settings.discord;
  const list = [...discordChannels];
  // Keep the saved channel in the list before the list has loaded (or when the bot left).
  if (d.channel && !list.some((c) => c.id === d.channel)) list.unshift({ id: d.channel, name: d.channelName || d.channel, guild: d.guild, guildName: d.guildName || '?' });
  const groups = new Map<string, HTMLOptGroupElement>();
  channelPick.replaceChildren(new Option(tr(state.discord.bot ? 'discordPick' : 'discordNoBot'), ''));
  for (const c of list) {
    let group = groups.get(c.guild);
    if (!group) {
      group = el('optgroup');
      group.label = c.guildName;
      groups.set(c.guild, group);
      channelPick.append(group);
    }
    group.append(new Option(`#${c.name}`, c.id));
  }
  channelPick.value = d.channel;
  channelPick.disabled = !state.discord.bot;
}
async function loadDiscordChannels(): Promise<void> {
  discordLoaded = true;
  say('discord-list-status', tr('detecting'));
  try {
    const r = await invoke('discord:channels');
    state.discord = r.discord;
    discordChannels = r.channels;
    say('discord-list-status', r.channels.length ? '' : tr('discordNoServer'), r.channels.length ? '' : 'error');
  } catch (e) {
    say('discord-list-status', errorText(e), 'error');
  }
  renderDiscord();
}
byId('btn-discord-connect').addEventListener('click', async () => {
  const token = input('discord-token');
  say('discord-status', tr('detecting'));
  try {
    state.discord = await invoke('discord:set-token', token.value);
  } catch (e) {
    say('discord-status', errorText(e), 'err');
    return;
  }
  token.value = '';
  renderDiscord();
  await loadDiscordChannels();
});
input('discord-token').addEventListener('keydown', (e) => { if (e.key === 'Enter') byId('btn-discord-connect').click(); });
byId('btn-discord-invite').addEventListener('click', () => {
  const bot = state.discord.bot;
  if (bot) send('open-external', bot.inviteUrl);
});
byId('btn-discord-remove').addEventListener('click', async () => {
  state.discord = await invoke('discord:remove');
  discordChannels = [];
  discordLoaded = false;
  renderDiscord();
});
byId('btn-discord-refresh').addEventListener('click', () => void loadDiscordChannels());
channelPick.addEventListener('change', async () => {
  const c = discordChannels.find((x) => x.id === channelPick.value);
  await save({ discord: { channel: c?.id ?? '', guild: c?.guild ?? '', guildName: c?.guildName ?? '', channelName: c?.name ?? '' } });
  renderDiscord();
});

// ------------------------------------------------------------------ connection status (status bar and source row)
function renderStatus(): void {
  const box = byId('nav-status');
  box.replaceChildren();
  for (const p of PLATFORMS) {
    const { state: s, detail } = state.platforms[p];
    const cls = s === 'connected' ? 'ok' : s === 'off' ? 'off' : 'bad';
    const label = tr(`state.${s}`);
    const tip = s === 'error' && detail ? `${PLATFORM_NAME[p]}: ${label} (${detail})` : `${PLATFORM_NAME[p]}: ${label}`;
    const dot = document.querySelector(`#source-bar .sdot[data-pf="${p}"]`);
    if (dot) {
      dot.className = `sdot ${cls}`;
      dot.closest('button')?.setAttribute('title', tip);
    }
    if (s === 'off') continue;
    const item = el('span', `st ${cls}`);
    item.title = tip;
    item.append(el('span', `dot pf-icon-${p}`), el('span', '', PLATFORM_NAME[p]));
    box.append(item);
  }
}

// ------------------------------------------------------------------ themes
const builtIn = init.themes.builtIn;
const allThemes = (): Theme[] => [...builtIn, ...settings.themes];
const [firstTheme] = builtIn;
if (!firstTheme) throw new Error('no built-in theme');
const activeTheme = (): Theme => allThemes().find((x) => x.id === settings.theme) ?? firstTheme;
const deleteButton = byId('btn-theme-delete', HTMLButtonElement);

function themeStatus(text = ''): void {
  const node = byId('theme-status');
  node.textContent = text;
  node.hidden = !text;
}
/** The buttons and the hint under the gallery follow the active theme. */
function renderThemeActions(): void {
  const active = activeTheme();
  deleteButton.disabled = active.builtIn;
  byId('theme-ro').hidden = !active.builtIn;
  const name = document.getElementById('theme-name');
  if (name instanceof HTMLInputElement && document.activeElement !== name) name.value = active.name;
  disarmDelete();
}
// Every theme change runs one after the other, so a copy made for a built-in theme is in place
// before the next change arrives, and two quick clicks can't each save an outdated theme list.
// A failed save shows its error and doesn't block the changes after it.
let themeQueue: Promise<void> = Promise.resolve();
function themeTask(fn: () => Promise<void>): Promise<void> {
  themeQueue = themeQueue.then(fn).catch((e: unknown) => {
    themeStatus(errorText(e));
  });
  return themeQueue;
}
// Counts how often the editor was built. A slider's delayed save from an editor that is gone
// (the user picked another theme in between) is dropped instead of landing on the new theme.
let editorGen = 0;

function pickTheme(id: string): Promise<void> {
  return themeTask(async () => {
    await save({ theme: id });
    renderThemes();
  });
}

/** A copy of the active theme with `changes`, made active. False when there are too many. */
async function copyTheme(changes: Partial<Theme> = {}): Promise<boolean> {
  const { max } = init.themes;
  if (settings.themes.length >= max) {
    themeStatus(t('theme.tooMany', { max }));
    return false;
  }
  themeStatus();
  const src = activeTheme();
  // (A name in `changes` wins over the generated one.)
  const copy = { ...src, name: `${src.name} (${tr('copy')})`, ...changes, id: `custom-${Date.now().toString(36)}`, builtIn: false };
  await save({ themes: [...settings.themes, copy], theme: copy.id });
  return true;
}

/** Save an editor change. The first change to a built-in theme makes the copy that every
 * following change (a slider still being dragged) then goes to. */
function saveTheme(changes: Partial<Theme>, gen: number): Promise<void> {
  return themeTask(async () => {
    if (gen !== editorGen) return;
    const active = activeTheme();
    // Built-in themes stay as they are: editing one edits a copy of it, made right here.
    if (active.builtIn) {
      if (!(await copyTheme(changes))) return;
      renderThemeActions();
    } else await save({ themes: settings.themes.map((x) => (x.id === active.id ? { ...x, ...changes } : x)) });
    renderPreview();
    renderGallery();
  });
}

byId('btn-duplicate').addEventListener('click', () => {
  void themeTask(async () => {
    if (await copyTheme()) renderThemes();
  });
});
// Deleting asks on the button itself: the first click turns it into "Delete theme …?", the
// second one within a few seconds deletes. (Browser dialogs look foreign in the app.)
let armedFor: string | null = null;
let armedTimer = 0;
function disarmDelete(): void {
  clearTimeout(armedTimer);
  armedFor = null;
  deleteButton.classList.remove('danger');
  deleteButton.textContent = tr('themes.delete');
}
deleteButton.addEventListener('click', async () => {
  const active = activeTheme();
  if (active.builtIn) return;
  if (armedFor !== active.id) {
    disarmDelete();
    armedFor = active.id;
    deleteButton.textContent = tr('deleteConfirm', { name: active.name });
    deleteButton.classList.add('danger');
    armedTimer = setTimeout(disarmDelete, 4000);
    return;
  }
  disarmDelete();
  await themeTask(async () => {
    themeStatus();
    await save({ themes: settings.themes.filter((x) => x.id !== active.id), theme: 'default' });
    renderThemes();
  });
});
byId('btn-export').addEventListener('click', async () => {
  try {
    await invoke('theme:export', activeTheme().id);
    themeStatus();
  } catch (e) {
    themeStatus(errorText(e));
  }
});
byId('btn-import').addEventListener('click', () => {
  void themeTask(async () => {
    settings = await invoke('theme:import');
    themeStatus();
    renderThemes();
  });
});

/** The editor shows a colour picker plus an opacity slider for rgba() values. */
function parseColor(c: string): { hex: string; alpha: number } {
  const hex2 = (n: string | undefined): string => Number(n).toString(16).padStart(2, '0');
  let m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(c);
  if (m) return { hex: `#${m[1] ?? ''}`, alpha: m[2] === undefined ? 1 : parseInt(m[2], 16) / 255 };
  m = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(c);
  if (m) return { hex: `#${m.slice(1).map((x) => x.repeat(2)).join('')}`, alpha: 1 };
  m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*([\d.]+)\s*)?\)$/i.exec(c);
  if (m) return { hex: `#${hex2(m[1])}${hex2(m[2])}${hex2(m[3])}`, alpha: m[4] === undefined ? 1 : Number(m[4]) };
  return { hex: '#000000', alpha: 1 };
}
function toRgba(hex: string, alpha: number): string {
  const n = parseInt(hex.slice(1), 16);
  return `rgba(${String((n >> 16) & 255)}, ${String((n >> 8) & 255)}, ${String(n & 255)}, ${String(Math.round(alpha * 100) / 100)})`;
}

type Key = Exclude<keyof Theme, 'id' | 'name' | 'builtIn'>;
const GROUPS: [string, Key[]][] = [
  ['typography', ['fontFamily', 'fontSize', 'lineHeight']],
  ['message', ['messageBackground', 'messagePadding', 'messageRadius', 'messageSpacing', 'textColor', 'textWeight', 'textShadow', 'topToBottom']],
  ['username', ['nameWeight', 'nameColon']],
  ['elements', ['badgeSize', 'emoteSize', 'avatars', 'avatarSize']],
  ['layout', ['borderColor', 'borderWidth', 'accentBar', 'glow', 'textOutline', 'nameOnOwnLine', 'namePill']],
];
const STEP: Partial<Record<Key, number>> = { lineHeight: 0.05, textWeight: 100, nameWeight: 100 };

function control(type: string, value: string, attrs: Record<string, string | number> = {}): HTMLInputElement {
  const i = el('input');
  i.type = type;
  for (const [k, v] of Object.entries(attrs)) i.setAttribute(k, String(v));
  i.value = value;
  return i;
}
/** Run `fn` 120 ms after the last call (sliders send many inputs). */
function debounced(fn: () => void): () => void {
  let timer = 0;
  return () => {
    clearTimeout(timer);
    timer = setTimeout(fn, 120);
  };
}

/** One row of the theme editor; its kind comes from the theme fields the app describes. */
function editorRow(x: Theme, key: Key, gen: number): HTMLLabelElement {
  const row = el('label', 'field');
  const label = el('span', '', t(`themeField.${key}`));
  const value = x[key];
  const field = init.themes.fields[key];
  switch (field?.type) {
    case 'boolean': {
      const box = control('checkbox', '');
      box.checked = value === true;
      box.addEventListener('change', () => void saveTheme({ [key]: box.checked }, gen));
      row.className = 'toggle';
      row.append(box, label);
      break;
    }
    case 'number': {
      const range = control('range', String(value), { min: field.min, max: field.max, step: STEP[key] ?? 1 });
      const out = el('output', '', String(value));
      const commit = debounced(() => void saveTheme({ [key]: Number(range.value) }, gen));
      range.addEventListener('input', () => {
        out.textContent = range.value;
        commit();
      });
      row.append(label, range, out);
      break;
    }
    case 'color': {
      const c = parseColor(String(value));
      const picker = control('color', c.hex);
      const alpha = control('range', String(c.alpha), { min: 0, max: 1, step: 0.05 });
      const out = el('output', '', percent(c.alpha));
      const commit = debounced(() => void saveTheme({ [key]: toRgba(picker.value, Number(alpha.value)) }, gen));
      const changed = (): void => {
        out.textContent = percent(alpha.value);
        commit();
      };
      picker.addEventListener('input', changed);
      alpha.addEventListener('input', changed);
      row.append(label, picker, alpha, out);
      break;
    }
    case 'text':
    case undefined: {
      const text = control('text', String(value), { list: 'fonts' });
      text.addEventListener('change', () => void saveTheme({ [key]: text.value }, gen));
      row.append(label, text);
      break;
    }
  }
  return row;
}

function renderEditor(): void {
  const x = activeTheme();
  const gen = ++editorGen;
  const box = byId('theme-editor');
  const name = control('text', x.name, { maxlength: 40 });
  name.id = 'theme-name';
  name.addEventListener('change', async () => {
    const wanted = name.value.trim();
    // (A built-in theme gets a copy; a name typed for it goes to the copy.)
    await saveTheme(wanted ? { name: wanted } : {}, gen);
    renderThemeActions();
  });
  const nameRow = el('label', 'field');
  nameRow.append(el('span', '', tr('themeName')), name);
  box.replaceChildren(nameRow, ...GROUPS.flatMap(([title, keys]) => [el('h3', '', tr(title)), ...keys.map((key) => editorRow(x, key, gen))]));
}

// Sample messages for the previews, in the current language.
const previewMessages = (): Message[] => sampleChat(t, init.sampleBadges);
const cardMessages = (): Message[] => sampleCard(t, init.sampleBadges);
/** A square in the user's colour stands in for the profile picture. */
const withAvatar = (x: Theme, m: Message): Message => ({
  ...m,
  avatar: x.avatars ? `data:image/svg+xml;utf8,${encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="${m.color}"/></svg>`)}` : '',
});
function renderSamples(x: Theme, target: HTMLElement, messages: Message[], full: boolean): void {
  const g = settings.general;
  const opts = full ? { t, timestamps: g.showTimestamps, platformIcon: g.showPlatformIcons } : { t };
  target.replaceChildren(...(x.topToBottom ? messages.toReversed() : messages).map((m) => renderMessage(withAvatar(x, m), opts)));
}

function renderGallery(): void {
  const active = activeTheme().id;
  byId('theme-gallery').replaceChildren(
    ...allThemes().map((x) => {
      const card = el('button', x.id === active ? 'theme-card active' : 'theme-card');
      card.type = 'button';
      // The card is a true miniature: the theme at full size on a fixed stage, scaled down
      // as a whole, so nothing is cut off or wraps differently than in the overlay.
      const stage = el('div', 'stage');
      const inner = el('div', 'stage-in');
      applyTheme(x, inner);
      if (x.topToBottom) inner.style.justifyContent = 'flex-start';
      renderSamples(x, inner, cardMessages(), false);
      stage.append(inner);
      const label = el('div', 'label');
      label.append(el('span', '', x.name), el('small', '', tr(x.builtIn ? 'builtIn' : 'custom')));
      card.append(stage, label);
      card.addEventListener('click', () => {
        if (x.id !== activeTheme().id) void pickTheme(x.id);
      });
      return card;
    }),
  );
}

/** Scale of the gallery's miniatures: the stage's width over the fixed width they are drawn at. */
const STAGE_WIDTH = 280;
const gallery = byId('theme-gallery');
new ResizeObserver(() => {
  const stage = gallery.querySelector<HTMLElement>('.stage');
  // (Hidden tab: no width. Keep the last scale rather than flashing at zero when it shows.)
  if (stage && stage.clientWidth > 0) gallery.style.setProperty('--k', String(stage.clientWidth / STAGE_WIDTH));
}).observe(gallery);

// The preview's backdrop: a dark game, a bright one (snow, desert) or a busy one.
for (const b of all<HTMLButtonElement>('#backdrop [data-bg]'))
  b.addEventListener('click', () => {
    for (const o of all('#backdrop [data-bg]')) o.classList.toggle('active', o === b);
    byId('preview').dataset['bg'] = b.dataset['bg'] ?? 'dark';
  });
byId('btn-test-messages').addEventListener('click', () => {
  send('overlay:test-messages');
});

function renderPreview(): void {
  const x = activeTheme();
  applyTheme(x, byId('preview'));
  renderSamples(x, byId('preview-list'), previewMessages(), true);
}

function renderThemes(): void {
  renderThemeActions();
  renderGallery();
  renderEditor();
  renderPreview();
}

// ------------------------------------------------------------------ help
async function refreshDiagnostics(): Promise<void> {
  byId('diag').textContent = await invoke('diagnostics:get');
  byId('config-path').textContent = init.configPath;
}
byId('btn-copy-diag').addEventListener('click', async () => {
  await navigator.clipboard.writeText(await invoke('diagnostics:get'));
  const b = byId('btn-copy-diag');
  b.textContent = tr('copied');
  setTimeout(() => { b.textContent = tr('help.copy'); }, 1500);
});
byId('btn-config').addEventListener('click', () => { send('open-config-folder'); });
byId('btn-setup').addEventListener('click', () => { send('setup:open'); });
byId('btn-bug').addEventListener('click', async () => {
  const value = (id: string): string => byId<HTMLInputElement | HTMLTextAreaElement>(id).value.trim();
  const steps = value('bug-steps');
  const body = `**What happened?**\n${value('bug-what')}\n${steps ? `\n**Steps to reproduce**\n${steps}\n` : ''}`;
  const diagnostics = input('bug-diag').checked;
  // The link can only carry a short excerpt (Windows limits its length), so the full
  // diagnostics also go to the clipboard, ready to paste into the report.
  if (diagnostics) await navigator.clipboard.writeText(await invoke('diagnostics:get')).catch(() => undefined);
  send('bug:report', { title: value('bug-title'), body, diagnostics });
});

function renderUpdate(u: Update | null): void {
  const b = byId('update-banner');
  b.hidden = !u;
  if (!u) return;
  b.textContent = tr(u.installing ? 'updating' : u.installable ? 'updateInstall' : 'update', { version: u.version });
  b.onclick = u.installing ? null : (): void => { send('update:install'); };
}
on('app:update', renderUpdate);

// ------------------------------------------------------------------ wiring
function renderState(next: ChatState): void {
  state = next;
  renderAuth();
  renderYoutubeAuth();
  renderDiscord();
  renderStatus();
}
function renderAll(): void {
  fill();
  renderState(state);
  renderThemes();
  byId('focus-hint').textContent = init.windows ? tr(init.focusHelper ? 'focusOk' : 'focusMissing') : '';
}

byId('version').textContent = `v${init.version}`;
translatePage(init.strings, settings.general.language);
renderAll();
renderUpdate(init.update);
showTab(location.hash.slice(1) || 'general');

on('chat:state', renderState);
on('settings:changed', (v) => {
  settings = v.settings;
  fill();
  renderDiscord();
});
