/** First-run setup: language, channels, optional Twitch login, overlay placement, and a summary with the hotkeys. */
import { invoke, on, saveSettings, send } from './api.js';
import type { ChatState } from './bindings/ChatState';
import type { Hotkeys } from './bindings/Hotkeys';
import type { Lang } from './bindings/Lang';
import type { Platform } from './bindings/Platform';
import { all, byId, expandTemplates, keyName, openLinksOutside, PLATFORM_NAME, PLATFORMS } from './dom.js';
import { escape, translatePage, translator, type Vars } from './i18n.js';

const init = await invoke('app:init');
let settings = init.settings;
let state = init.state;
let editMode = init.editMode;
/** Texts as HTML (the table holds a little markup); values filled in are escaped. */
const tr = (key: string, vars?: Vars): string => translator(init.strings, settings.general.language, true)(`setup.${key}`, vars);
const lang = (): Lang => settings.general.language;

const STEPS = ['welcome', 'channel', 'login', 'overlay', 'done'] as const;
type Step = (typeof STEPS)[number];
let step = 0;
const current = (): Step => STEPS[step] ?? 'welcome';

async function save(patch: Parameters<typeof saveSettings>[0]): Promise<void> {
  settings = (await saveSettings(patch)).settings;
}

openLinksOutside((url) => {
  send('open-external', url);
});
expandTemplates();
// What each platform can do: Twitch and YouTube are read and answered, Discord with a bot of
// one's own (set up in the settings), the others are read only.
const REPLY_TAG: Partial<Record<Platform, string>> = { twitch: 'tagReply', youtube: 'tagReply', discord: 'tagReplyBot' };
for (const [pf, key] of Object.entries(REPLY_TAG)) {
  const tag = byId(`${pf}-channel`).closest('.card')?.querySelector('.tag');
  tag?.classList.add('reply');
  tag?.setAttribute('data-t', `setup.channel.${key}`);
}
// With a client ID built into the app, logging in to Twitch is one click; one's own client ID
// is folded away. Without one, its steps come first and stay open.
const ownId = byId('own-id', HTMLDetailsElement);
if (!init.builtInClientId) {
  ownId.open = true;
  ownId.classList.add('required');
  byId('login-row').before(ownId);
} else if (settings.clientId) ownId.open = true; // (an own ID saved earlier still wins; keep it in sight)

// ------------------------------------------------------------------ texts
function translate(): void {
  translatePage(init.strings, lang());
  for (const b of all('#lang [data-lang]')) b.classList.toggle('active', b.dataset['lang'] === lang());
  renderHotkeys();
  renderLive();
  renderAuth();
  renderEdit();
  renderNav();
  if (current() === 'done') renderSummary();
}

/** "Control+Shift+Enter" → <kbd>Strg</kbd>+<kbd>Umschalt</kbd>+<kbd>Enter</kbd> */
function keysHtml(accel: string): string {
  if (!accel) return `<span class="none">${tr('hotkeys.none')}</span>`;
  return accel
    .split('+')
    .map((k) => `<kbd>${escape(keyName(k, lang() === 'de'))}</kbd>`)
    .join('+');
}
function renderHotkeys(): void {
  for (const node of all('[data-hk]')) node.innerHTML = keysHtml(settings.hotkeys[node.dataset['hk'] as keyof Hotkeys]);
}

// ------------------------------------------------------------------ steps
function renderNav(): void {
  const id = current();
  byId('dots').replaceChildren(
    ...STEPS.map((_, i) => {
      const li = document.createElement('li');
      li.className = i < step ? 'done' : i === step ? 'current' : '';
      return li;
    }),
  );
  byId('step-label').textContent = tr('nav.step', { n: step + 1, total: STEPS.length });
  byId('btn-back').hidden = step === 0;
  byId('btn-skip').hidden = id === 'done';
  byId('btn-settings').hidden = id !== 'done';
  const next = id === 'welcome' ? 'start' : id === 'done' ? 'finish' : id === 'login' && !state.user ? 'skipLogin' : 'next';
  byId('btn-next').innerHTML = tr(`nav.${next}`);
}

function show(i: number): void {
  step = Math.max(0, Math.min(STEPS.length - 1, i));
  const id = current();
  for (const s of all('main > section')) s.hidden = s.dataset['step'] !== id;
  byId('main').scrollTop = 0;
  if (id === 'channel') fillChannel();
  if (id === 'login') fillLogin();
  if (id === 'overlay') byId('hide-capture', HTMLInputElement).checked = settings.general.hideFromCapture;
  if (id === 'done') renderSummary();
  renderNav();
  if (id === 'channel') byId('twitch-channel').focus();
}

/** Leaving a step saves what was typed. False keeps the step open. */
async function leave(id: Step): Promise<boolean> {
  if (id === 'channel') return saveChannel(true);
  if (id === 'login') {
    const clientId = byId('client-id', HTMLInputElement).value.trim();
    if (clientId !== settings.clientId) await save({ clientId });
  }
  if (id === 'overlay' && editMode) send('overlay:toggle-edit');
  return true;
}
const finish = (openSettings: boolean): void => {
  send('setup:finish', { openSettings });
};

byId('btn-next').addEventListener('click', async () => {
  if (current() === 'done') finish(false);
  else if (await leave(current())) show(step + 1);
});
byId('btn-back').addEventListener('click', async () => {
  await leave(current());
  show(step - 1);
});
byId('btn-skip').addEventListener('click', async () => {
  await leave(current());
  finish(false);
});
byId('btn-settings').addEventListener('click', () => {
  finish(true);
});

for (const b of all('#lang [data-lang]'))
  b.addEventListener('click', async () => {
    await save({ general: { language: b.dataset['lang'] as Lang } });
    translate();
  });

// ------------------------------------------------------------------ channels
/** The read-only platforms folded under "more platforms". */
const MORE: readonly Platform[] = ['chzzk', 'soop', 'bilibili', 'discord'];
const field = (pf: Platform): HTMLInputElement => byId(`${pf}-channel`, HTMLInputElement);
/** The saved channel as typed into the field: Discord's as the link Discord copies. */
function saved(pf: Platform): string {
  if (pf !== 'discord') return settings[pf].channel;
  const d = settings.discord;
  return d.channel && d.guild ? `https://discord.com/channels/${d.guild}/${d.channel}` : '';
}
const channelError = byId('channel-error');
function fail(html: string): false {
  channelError.innerHTML = html;
  channelError.hidden = false;
  return false;
}

function fillChannel(): void {
  for (const pf of PLATFORMS) field(pf).value = saved(pf);
  // Open the other platforms when one of them is in use.
  if (MORE.some((pf) => saved(pf))) byId('more-sources', HTMLDetailsElement).open = true;
  channelError.hidden = true;
}

async function saveChannel(warnEmpty: boolean): Promise<boolean> {
  const typed = Object.fromEntries(PLATFORMS.map((pf) => [pf, field(pf).value.trim()])) as Record<Platform, string>;
  const changed = PLATFORMS.filter((pf) => typed[pf] !== saved(pf));
  if (changed.length)
    await save(Object.fromEntries(changed.map((pf) => [pf, pf === 'discord' ? { channel: typed[pf], guild: '', guildName: '', channelName: '' } : { channel: typed[pf] }])));
  // The app strips links, # and @; what it cannot use comes back empty. (Any YouTube text is kept.)
  const bad = PLATFORMS.find((pf) => pf !== 'youtube' && typed[pf] !== '' && !saved(pf));
  if (bad === 'twitch' || bad === 'kick') return fail(tr('channel.invalid', { value: typed[bad] }));
  if (bad) return fail(tr('channel.invalidOther', { value: typed[bad], platform: PLATFORM_NAME[bad] }));
  fillChannel();
  // Warn once about no channel at all; a second click on Next goes on anyway.
  if (warnEmpty && !state.user && !PLATFORMS.some((pf) => saved(pf)) && channelError.hidden) return fail(tr('channel.empty'));
  return true;
}

for (const pf of PLATFORMS) {
  const f = field(pf);
  f.addEventListener('input', () => {
    channelError.hidden = true;
  });
  f.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') byId('btn-next').click();
  });
  // Connect as soon as a channel is typed, so the chat already shows in the overlay.
  f.addEventListener('change', () => void saveChannel(false));
}

/** One status line under each platform field, from the live connection state. */
function renderLive(): void {
  const english = init.strings['en'] ?? {};
  for (const pf of PLATFORMS) {
    const box = byId(`${pf}-live`);
    const { state: s, detail } = state.platforms[pf];
    const d = settings.discord;
    const channel = pf === 'twitch' ? state.twitchChannel || settings.twitch.channel : pf === 'discord' ? (d.channelName ? `#${d.channelName}` : 'Discord') : settings[pf].channel;
    box.className = 'live';
    box.textContent = '';
    if (!channel || s === 'off') continue;
    const key = `setup.channel.${pf}.${s}` in english ? `channel.${pf}.${s}` : `channel.${pf}.connecting`;
    box.innerHTML = tr(key, { channel, detail });
    box.classList.toggle('ok', s === 'connected');
    // "No live stream right now" is normal before going live, so it stays grey there.
    box.classList.toggle('bad', s === 'error' && !['youtube', 'chzzk', 'soop'].includes(pf));
  }
}

// ------------------------------------------------------------------ Twitch login
function fillLogin(): void {
  byId('client-id', HTMLInputElement).value = settings.clientId;
  renderAuth();
}
function renderAuth(): void {
  const user = state.user;
  byId('login-done').hidden = !user;
  byId('login-form').hidden = Boolean(user);
  if (!user) return;
  const own = settings.twitch.channel ? '' : `<br><span class="hint">${tr('login.ownChannel', { login: user.login })}</span>`;
  byId('login-name').innerHTML = tr('login.ok', { login: user.login }) + own;
}
function authStatus(html: string, cls = 'err'): void {
  const node = byId('auth-status');
  node.className = cls;
  node.innerHTML = html;
}
byId('btn-login').addEventListener('click', async () => {
  const clientId = byId('client-id', HTMLInputElement).value.trim();
  if (clientId !== settings.clientId) await save({ clientId });
  if (!settings.clientId && !init.builtInClientId) {
    authStatus(tr('login.needClientId'));
    return;
  }
  authStatus('', '');
  try {
    const { userCode } = await invoke('auth:start');
    byId('device-box').hidden = false;
    byId('device-code').textContent = userCode;
  } catch (e) {
    authStatus(escape(String(e)));
  }
});
byId('btn-cancel-login').addEventListener('click', () => {
  send('auth:cancel');
  byId('device-box').hidden = true;
});
on('auth:status', (s) => {
  byId('device-box').hidden = true;
  if (s.status === 'error') authStatus(escape(s.message));
});
document.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && !byId('device-box').hidden) byId('btn-cancel-login').click();
});

// ------------------------------------------------------------------ overlay
function renderEdit(): void {
  const b = byId('btn-edit');
  b.innerHTML = tr(editMode ? 'overlay.stop' : 'overlay.move');
  b.classList.toggle('primary', !editMode);
}
byId('btn-edit').addEventListener('click', () => {
  send('overlay:toggle-edit');
});
byId('btn-center').addEventListener('click', () => {
  send('overlay:center');
});
on('overlay:edit-mode', (active) => {
  editMode = active;
  renderEdit();
});
const hideCapture = byId('hide-capture', HTMLInputElement);
hideCapture.addEventListener('change', () => void save({ general: { hideFromCapture: hideCapture.checked } }));

// ------------------------------------------------------------------ summary
function renderSummary(): void {
  const items: string[] = [];
  const add = (ok: boolean, html: string): void => {
    items.push(`<li><span class="mark ${ok ? 'ok' : 'todo'}">${ok ? '✓' : '!'}</span><span>${html}</span></li>`);
  };
  const { user } = state;
  const s = settings;
  if (s.twitch.channel) add(true, tr('done.channel', { channel: s.twitch.channel }));
  else if (user) add(true, tr('done.ownChannel', { channel: user.login }));
  if (s.youtube.channel) add(true, tr('done.youtube', { source: s.youtube.channel }));
  if (s.kick.channel) add(true, tr('done.kick', { channel: s.kick.channel }));
  const more = (['chzzk', 'soop', 'bilibili'] as const).filter((pf) => s[pf].channel);
  for (const pf of more) add(true, tr('done.more', { platform: PLATFORM_NAME[pf], channel: s[pf].channel }));
  if (s.discord.channel) add(true, tr('done.more', { platform: 'Discord', channel: s.discord.channelName ? `#${s.discord.channelName}` : tr('done.discordChannel') }));
  // Everything above is a channel line, so an empty list means nothing to read yet.
  if (!items.length) add(false, tr('done.noChannel'));
  if (user) add(true, tr('done.loggedIn', { login: user.login }).replace('{keys}', keysHtml(s.hotkeys.reply)));
  else add(false, tr('done.readOnly'));
  add(s.general.hideFromCapture, tr(s.general.hideFromCapture ? 'done.capture' : 'done.captureOff'));
  byId('summary').innerHTML = items.join('');
}

// ------------------------------------------------------------------ live updates
on('chat:state', (next: ChatState) => {
  state = next;
  renderLive();
  renderAuth();
  renderNav();
  if (current() === 'done') renderSummary();
});
on('settings:changed', (v) => {
  const relabel = v.settings.general.language !== lang();
  settings = v.settings;
  if (relabel) translate();
  else renderHotkeys();
});

translate();
show(0);
