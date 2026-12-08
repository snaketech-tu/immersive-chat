/** The reply box: write to Twitch, YouTube or Discord without leaving the game. */
import { invoke, on, send } from './api.js';
import type { ChatState } from './bindings/ChatState';
import type { Emoji } from './bindings/Emoji';
import type { Emote } from './bindings/Emote';
import type { Message } from './bindings/Message';
import type { Platform } from './bindings/Platform';
import type { Removal } from './bindings/Removal';
import type { Scroll } from './bindings/Scroll';
import { all, button, byId, el, img, PLATFORM_NAME, renderParts } from './dom.js';
import { translator, type Strings, type Translate } from './i18n.js';

const panel = byId('panel');
const input = byId('input', HTMLInputElement);
const count = byId('count');
const suggestBox = byId('suggest');
const foot = byId('foot');
const picker = byId('picker');
const pickerBtn = byId('picker-btn');
const sendBtn = byId('send-btn');
const pickerSearch = byId('picker-search', HTMLInputElement);
const tabsBox = byId('tabs');
const grid = byId('grid');
const replyBar = byId('reply-to');
const notice = byId('notice');
const noticeAction = byId('notice-action');
const heldList = byId('held-list');
const pickedName = byId('picked-name');

/** The platforms the box can write to, in the order of the buttons in the target switch. */
type Sendable = Extract<Platform, 'twitch' | 'youtube' | 'discord'>;
const SENDABLE: readonly Sendable[] = ['twitch', 'youtube', 'discord'];
const isSendable = (p: Platform): p is Sendable => (SENDABLE as readonly Platform[]).includes(p);

interface Candidate {
  label: string;
  insert: string;
  url?: string;
  url2x?: string;
  char?: string;
}

let strings: Strings = {};
let t: Translate = (k) => k;
let state: ChatState | null = null;
// The platform the next message goes to. It stays as chosen until the box is used for another one.
let platform: Sendable = 'twitch';
let noticeTab: Platform = 'twitch'; // the settings tab the notice button opens
let emotes: Emote[] = [];
let emoji: Emoji[] = [];
let emotesLoaded = false;
let targets: Message[] = [];
let replyIndex = -1; // index into targets, -1 = no reply
const sent: string[] = [];
let sentIndex = -1;
let completion: { start: number; end: number; items: Candidate[]; index: number } | null = null;
let held: Message[] = []; // messages AutoMod holds back, oldest first
let sending = false;
const HELD_SHOWN = 3;

// ------------------------------------------------------------------ sizing
const reportSize = (): void => {
  send('reply:resize', Math.ceil(panel.getBoundingClientRect().height) + 8);
};
new ResizeObserver(reportSize).observe(panel);

// ------------------------------------------------------------------ platforms
/** The platforms to offer: the ones that are switched on, else Twitch (whose notices explain what is missing). */
function sendable(): Sendable[] {
  if (!state) return ['twitch'];
  const { platforms, discord } = state;
  // Discord can only be written to through a bot; without one it is read-only (Streamkit).
  const onList = SENDABLE.filter((id) => platforms[id].state !== 'off' && (id !== 'discord' || discord.bot !== null));
  return onList.length ? onList : ['twitch'];
}

const limitFor = (pf: Sendable): number => state?.maxLength[pf] ?? 500;
const canSend = (pf: Sendable): boolean => (pf === 'twitch' ? state?.canSend : state?.[pf].canSend) ?? false;
const currentTarget = (): Message | undefined => targets[replyIndex];

function setPlatform(pf: Sendable): void {
  const next = sendable().includes(pf) ? pf : (sendable()[0] ?? 'twitch');
  const changed = next !== platform;
  platform = next;
  if (currentTarget()?.platform !== undefined && currentTarget()?.platform !== next) setReplyIndex(-1);
  if (!changed) return;
  completion = null;
  applyState();
  warmUp();
  if (!picker.hidden) {
    pickTab();
    renderTabs();
    renderGrid();
  }
  renderSuggestions();
}

/** YouTube sends through its chat page: have it loaded by the time the message is written. */
function warmUp(): void {
  if (platform === 'youtube' && canSend('youtube')) send('reply:prewarm');
}

function cyclePlatform(dir: number): void {
  const list = sendable();
  if (list.length < 2) return;
  const next = list[(list.indexOf(platform) + dir + list.length) % list.length];
  if (next) setPlatform(next);
}

/** The target switch in the line: the active platform shows its channel, the others only their icon. */
function renderPlatforms(list: Sendable[], st: ChatState): void {
  const box = byId('target');
  box.hidden = list.length === 1 && list[0] === 'twitch' && !st.twitchChannel;
  box.classList.toggle('several', list.length > 1);
  box.replaceChildren(
    ...list.map((id) => {
      const s = st.platforms[id].state;
      const label = id === 'twitch' && st.twitchChannel ? `#${st.twitchChannel}` : id === 'discord' && st.discord.channel ? `#${st.discord.channel}` : PLATFORM_NAME[id];
      const active = id === platform;
      const content = el('span', 'tg-in');
      content.append(el('span', `pf pf-icon-${id}`));
      if (active) content.append(el('span', `dot ${s === 'connected' ? 'ok' : s === 'error' ? 'bad' : 'wait'}`), el('span', 'label', label));
      const b = button(`tg${active ? ' active' : ''}`, content, () => {
        setPlatform(id);
        input.focus();
      });
      b.title = list.length > 1 ? `${PLATFORM_NAME[id]}: ${label} (${t('key.ctrl')}+Tab)` : `${PLATFORM_NAME[id]}: ${label}`;
      return b;
    }),
  );
}

// ------------------------------------------------------------------ search
function matchByName<T>(list: readonly T[], query: string, name: (item: T) => string, limit: number): T[] {
  const q = query.toLowerCase();
  const pre: T[] = [];
  const sub: T[] = [];
  for (const item of list) {
    const n = name(item).toLowerCase();
    if (n.startsWith(q)) pre.push(item);
    else if (q && n.includes(q)) sub.push(item);
  }
  const byLen = (a: T, b: T): number => name(a).length - name(b).length;
  return [...pre.toSorted(byLen), ...sub.toSorted(byLen)].slice(0, limit);
}

const emojiCandidate = (e: Emoji): Candidate => ({ label: `:${e.name}:`, insert: e.char, char: e.char });

/** Candidates for the word being typed: emotes, :emoji: shortcodes or @chatters. */
function candidatesFor(word: string): Candidate[] {
  if (word.length < 2) return [];
  if (word.startsWith(':')) return matchByName(emoji, word.slice(1), (e) => e.name, 30).map(emojiCandidate);
  if (word.startsWith('@')) {
    const names = [...new Map(targets.filter((m) => m.platform === platform).map((m) => [m.login, m])).values()];
    return matchByName(names, word.slice(1), (m) => m.login, 10).map((m) => ({ label: `@${m.displayName}`, insert: `@${m.displayName}` }));
  }
  // Twitch, 7TV, BTTV and FFZ emotes only work in Twitch chat.
  if (platform !== 'twitch') return [];
  return matchByName(emotes, word, (e) => e.name, 30).map((e) => ({ label: e.name, insert: e.name, url: e.url, url2x: e.url2x }));
}

function currentWord(): { start: number; end: number; word: string } {
  const pos = input.selectionStart ?? input.value.length;
  const before = input.value.slice(0, pos);
  const word = before.split(/\s/).at(-1) ?? '';
  return { start: pos - word.length, end: pos, word };
}

// ------------------------------------------------------------------ input helpers
function replaceRange(start: number, end: number, text: string): void {
  const v = input.value;
  const after = v.slice(end);
  input.value = v.slice(0, start) + text + (after.startsWith(' ') ? '' : ' ') + after;
  const caret = start + text.length + 1;
  input.setSelectionRange(caret, caret);
  updateCount();
}

function insertAtCaret(text: string): void {
  const s = input.selectionStart ?? input.value.length;
  const e = input.selectionEnd ?? s;
  const before = input.value.slice(0, s);
  replaceRange(s, e, (before && !/\s$/.test(before) ? ' ' : '') + text);
  input.focus();
  renderSuggestions();
}

function updateCount(): void {
  const maxLength = limitFor(platform);
  let n = Array.from(input.value).length;
  // YouTube has no reply threads: a reply goes out as "@Name text", and that counts too.
  const target = currentTarget();
  if (platform === 'youtube' && target && !input.value.trim().toLowerCase().startsWith(`@${target.displayName}`.toLowerCase())) {
    n += Array.from(target.displayName).length + 2;
  }
  input.maxLength = maxLength + 50;
  sendBtn.classList.toggle('ready', input.value.trim() !== '');
  count.hidden = n < maxLength - 100;
  count.textContent = String(maxLength - n);
  count.classList.toggle('over', n > maxLength);
}

// ------------------------------------------------------------------ suggestions (chips)
let chipsKey = ''; // the chips on screen, so unchanged ones are not rebuilt (no image flicker while typing)
function renderSuggestions(): void {
  // The picker has its own search: no chips under it, the hints stay.
  const items = !picker.hidden ? [] : (completion?.items ?? candidatesFor(currentWord().word));
  // Keep the old chips while they fade out, so the slot does not flash empty.
  foot.classList.toggle('suggesting', items.length > 0);
  if (!items.length) return;
  const key = items.map((c) => `${c.label} ${c.url ?? c.char ?? ''}`).join('\n');
  if (key !== chipsKey) {
    chipsKey = key;
    suggestBox.replaceChildren(
      ...items.map((c) => {
        const content = el('span');
        if (c.url !== undefined) {
          const im = img(c.url, c.url2x ?? '', c.label);
          im.addEventListener('load', scrollChips); // its width is known only now
          content.append(im);
        } else if (c.char !== undefined) content.append(el('span', 'emo', c.char));
        content.append(el('span', '', c.label));
        return button('chip', content, () => {
          const w = completion ?? currentWord();
          completion = null;
          replaceRange(w.start, w.end, c.insert);
          renderSuggestions();
        });
      }),
    );
  }
  [...suggestBox.children].forEach((b, i) => b.classList.toggle('sel', completion?.index === i));
  scrollChips();
}

/** The chips are one row: bring the chosen one into view and fade the edges that hide more. */
function scrollChips(): void {
  const sel = suggestBox.querySelector<HTMLElement>('.chip.sel');
  if (!sel) suggestBox.scrollLeft = 0;
  else if (sel.offsetLeft < suggestBox.scrollLeft + 36) suggestBox.scrollLeft = Math.max(0, sel.offsetLeft - 36);
  else if (sel.offsetLeft + sel.offsetWidth > suggestBox.scrollLeft + suggestBox.clientWidth) suggestBox.scrollLeft = sel.offsetLeft + sel.offsetWidth - suggestBox.clientWidth + 36;
  const { scrollLeft, scrollWidth, clientWidth } = suggestBox;
  suggestBox.classList.toggle('more-left', scrollLeft > 1);
  suggestBox.classList.toggle('more-right', scrollLeft + clientWidth < scrollWidth - 1);
}

function tabComplete(backwards: boolean): void {
  if (!completion) {
    const w = currentWord();
    const items = candidatesFor(w.word);
    if (!items.length) return;
    completion = { start: w.start, end: w.end, items, index: backwards ? items.length - 1 : 0 };
  } else {
    const n = completion.items.length;
    completion.index = (completion.index + (backwards ? -1 : 1) + n) % n;
  }
  const item = completion.items[completion.index];
  if (!item) return;
  const v = input.value;
  input.value = v.slice(0, completion.start) + item.insert + v.slice(completion.end);
  completion.end = completion.start + item.insert.length;
  input.setSelectionRange(completion.end, completion.end);
  updateCount();
  renderSuggestions();
}

// ------------------------------------------------------------------ reply target
function setReplyIndex(i: number): void {
  replyIndex = i;
  const target = targets[i];
  replyBar.hidden = !target;
  if (target) {
    const pf = replyBar.querySelector<HTMLElement>('.pf');
    if (pf) {
      pf.className = `pf pf-icon-${target.platform}`;
      pf.hidden = sendable().length < 2;
    }
    replyBar.querySelector('.who')?.replaceChildren(`@${target.displayName}`);
    const what = replyBar.querySelector<HTMLElement>('.what');
    what?.replaceChildren();
    if (what) renderParts(what, target.parts);
  }
  send('reply:target', target ? target.id : null);
  // Answering a message means writing on its platform.
  if (target && target.platform !== platform && isSendable(target.platform)) setPlatform(target.platform);
  updateCount();
}

/** Step through the messages of all platforms the box can write to. */
function moveReply(dir: number): void {
  const ok = targets.flatMap((m, i) => (sendable().some((p) => p === m.platform) ? [i] : []));
  if (!ok.length) return;
  const pos = ok.indexOf(replyIndex);
  if (dir < 0) setReplyIndex(pos === -1 ? (ok.at(-1) ?? -1) : (ok[Math.max(0, pos - 1)] ?? -1));
  else setReplyIndex(pos === -1 || pos >= ok.length - 1 ? -1 : (ok[pos + 1] ?? -1));
}

// ------------------------------------------------------------------ held by AutoMod
function renderHeld(): void {
  byId('held').hidden = held.length === 0;
  byId('held-title').textContent = `${t('held.title')} (${String(held.length)})`;
  heldList.replaceChildren(
    ...held.slice(0, HELD_SHOWN).map((m) => {
      const row = el('div', 'held-row');
      const what = el('span', 'what');
      const who = el('span', 'who', `${m.displayName}: `);
      who.style.color = m.color;
      what.append(who);
      renderParts(what, m.parts);
      what.append(el('span', 'why', m.held?.reason ?? ''));
      row.append(what);
      for (const allow of [true, false]) {
        const icon = byId(allow ? 'icon-allow' : 'icon-deny', HTMLTemplateElement).content.cloneNode(true);
        const b = button(allow ? 'allow' : 'deny', icon, () => void decide(m, allow, row));
        b.title = `${t(allow ? 'held.allow' : 'held.deny')} (Alt+${allow ? 'A' : 'D'})`;
        b.setAttribute('aria-label', t(allow ? 'held.allow' : 'held.deny'));
        row.append(b);
      }
      return row;
    }),
  );
  const more = held.length - HELD_SHOWN;
  byId('held-more').hidden = more <= 0;
  byId('held-more').textContent = more > 0 ? t('held.more', { n: more }) : '';
}

async function decide(m: Message, allow: boolean, row: Element | null): Promise<void> {
  const buttons = row ? all<HTMLButtonElement>('button', row) : [];
  for (const b of buttons) b.disabled = true;
  try {
    await invoke('reply:held-decide', { id: m.id, allow });
    dropHeld(m.id);
  } catch (e) {
    showNotice({ text: String(e) });
    for (const b of buttons) b.disabled = false;
  }
}

function dropHeld(id: string): void {
  const before = held.length;
  held = held.filter((h) => h.id !== id);
  if (held.length !== before) renderHeld();
}

// ------------------------------------------------------------------ notice / state
/** A note above the field; `action` is the settings tab a button next to it opens. */
interface Notice {
  text: string;
  info?: boolean;
  action?: Platform;
}
const NONE: Notice = { text: '' };
function showNotice({ text, info = false, action }: Notice): void {
  notice.hidden = !text;
  byId('notice-text').textContent = text;
  notice.classList.toggle('info', info);
  noticeAction.hidden = action === undefined;
  if (action !== undefined) noticeTab = action;
}

function youtubeNotice({ youtube }: ChatState): Notice {
  if (!youtube.loggedIn) return { text: t('reply.youtubeLogin'), action: 'youtube' };
  return youtube.canSend ? NONE : { text: t('reply.youtubeNoStream'), info: true };
}
function discordNotice({ discord, platforms }: ChatState): Notice {
  if (!discord.bot) return { text: t('reply.discordSetup'), action: 'discord' };
  if (discord.canSend) return NONE;
  return platforms.discord.state === 'error' ? { text: t('reply.discordOffline'), info: true, action: 'discord' } : { text: t('reply.discordOffline'), info: true };
}
function twitchNotice(st: ChatState, list: Sendable[]): Notice {
  const channel = st.twitchChannel;
  if (!st.user) return { text: t('reply.login'), action: 'twitch' };
  if (!channel) return { text: t('reply.noChannel'), action: 'twitch' };
  if (st.platforms.twitch.state !== 'connected') return { text: t('reply.connecting', { channel }), info: true };
  if (!st.canSend) return { text: t('reply.readOnly'), action: 'twitch' };
  // Other platforms are on, but none of them can be written to from here.
  return list.length === 1 && st.activeCount > 1 ? { text: t('reply.twitchOnly'), info: true } : NONE;
}

/** The placeholder and the notice for the chosen platform. */
function describe(st: ChatState, list: Sendable[]): [placeholder: string, notice: Notice] {
  switch (platform) {
    case 'youtube': {
      const account = st.youtube.account.replace(/^@/, '');
      return [account ? t('reply.placeholderYoutube', { account }) : t('reply.placeholderYoutubeAnon'), youtubeNotice(st)];
    }
    case 'discord': {
      const { channel, bot } = st.discord;
      return [channel ? t('reply.placeholderDiscord', { channel, bot: bot?.name ?? '' }) : t('reply.placeholderDiscordAnon'), discordNotice(st)];
    }
    case 'twitch': {
      const channel = st.twitchChannel;
      return [channel ? t('reply.placeholder', { channel }) : t('reply.noChannel'), twitchNotice(st, list)];
    }
  }
}

function applyState(): void {
  if (!state) return;
  const list = sendable();
  if (!list.includes(platform)) platform = list[0] ?? 'twitch';
  if (currentTarget() && currentTarget()?.platform !== platform) setReplyIndex(-1);
  renderPlatforms(list, state);
  byId('hint-platform').hidden = list.length < 2;
  if (sending) return; // keep the "sending" note until the answer is there
  const [placeholder, note] = describe(state, list);
  input.placeholder = placeholder;
  showNotice(note);
  updateCount();
}

function applyLanguage(lang: Parameters<typeof translator>[1]): void {
  t = translator(strings, lang);
  noticeAction.textContent = t('reply.openSettings');
  pickerSearch.placeholder = t('reply.search');
  for (const n of all('#foot .h')) n.textContent = ` ${t(`reply.hint.${n.dataset['k'] ?? ''}`)}`;
  for (const n of all('#foot kbd.ctrl')) n.textContent = t('key.ctrl');
  byId('reply-clear').title = t('reply.clearTitle');
  pickerBtn.title = t('reply.pickerTitle');
  sendBtn.title = t('reply.sendTitle');
  document.documentElement.lang = lang;
  renderHeld();
  applyState();
}
noticeAction.addEventListener('click', () => {
  send('reply:open-settings', { tab: noticeTab });
});

// ------------------------------------------------------------------ picker
interface Tab {
  id: string;
  label: string;
  test?: (e: Emote) => boolean;
}
const provider = (id: string, label: string): Tab => ({ id, label, test: (e) => e.provider === id });
const TABS: Tab[] = [
  { id: 'all', label: 'reply.all', test: () => true },
  { id: 'channel', label: 'reply.channel', test: (e) => e.scope === 'channel' },
  provider('twitch', 'Twitch'),
  provider('7tv', '7TV'),
  provider('bttv', 'BTTV'),
  provider('ffz', 'FFZ'),
  { id: 'emoji', label: 'Emoji' },
];
let activeTab = 'all';
let cells: { label: string; insert: string; node: HTMLElement }[] = [];
let cellSel = 0;

/** The tabs with something in them. YouTube and Discord only take emoji (emotes would arrive as words). */
const visibleTabs = (): Tab[] => (platform === 'twitch' ? TABS : []).filter((x) => x.id === 'all' || (x.test !== undefined && emotes.some(x.test))).concat(TABS.filter((x) => x.id === 'emoji'));

function pickTab(): void {
  if (platform !== 'twitch' || !emotes.length) activeTab = 'emoji';
  else if (activeTab === 'emoji' && !pickerSearch.value) activeTab = 'all';
}

function renderTabs(): void {
  tabsBox.replaceChildren(
    ...visibleTabs().map((tab) => {
      const label = tab.label.startsWith('reply.') ? t(tab.label) : tab.label;
      return button(`tab${tab.id === activeTab ? ' active' : ''}`, label, () => {
        activeTab = tab.id;
        renderTabs();
        renderGrid();
      });
    }),
  );
  tabsBox.querySelector('.active')?.scrollIntoView({ block: 'nearest', inline: 'nearest' });
}

/** All emoji under their group headings, or the ones matching the search. */
function emojiGrid(q: string, add: (e: Emoji) => void): void {
  if (q) {
    matchByName(emoji, q, (x) => x.name, 500).forEach(add);
    return;
  }
  let group = '';
  for (const e of emoji) {
    if (e.group !== group) {
      group = e.group;
      grid.append(el('div', 'group', group));
    }
    add(e);
  }
}

function renderGrid(): void {
  const q = pickerSearch.value.trim().replace(/^:/, '');
  grid.replaceChildren();
  cells = [];
  const addCell = (label: string, insert: string, node: Node): void => {
    const index = cells.length;
    const b = button('cell', node, () => {
      choose(index);
    });
    b.title = label;
    cells.push({ label, insert, node: b });
    grid.append(b);
  };
  const addEmoji = (e: Emoji): void => {
    addCell(`:${e.name}:`, e.char, el('span', 'emo', e.char));
  };
  if (activeTab === 'emoji') emojiGrid(q, addEmoji);
  else {
    const test = TABS.find((x) => x.id === activeTab)?.test ?? (() => true);
    const matching = emotes.filter(test);
    for (const e of q ? matchByName(matching, q, (x) => x.name, 400) : matching.slice(0, 400)) addCell(e.name, e.name, img(e.url, e.url2x, e.name));
    if (activeTab === 'all' && q) matchByName(emoji, q, (x) => x.name, 40).forEach(addEmoji);
  }
  pickedName.textContent = '';
  if (!cells.length) grid.append(el('div', 'empty', t(emotesLoaded ? 'reply.nothing' : 'reply.loading')));
  selectCell(0);
}

function selectCell(i: number): void {
  if (!cells.length) return;
  cellSel = Math.max(0, Math.min(cells.length - 1, i));
  cells.forEach((c, k) => c.node.classList.toggle('sel', k === cellSel));
  cells[cellSel]?.node.scrollIntoView({ block: 'nearest' });
  // The footer line names the chosen emote, since the grid shows only pictures.
  pickedName.textContent = cells[cellSel]?.label ?? '';
}

const gridColumns = (): number => Math.max(1, getComputedStyle(grid).gridTemplateColumns.split(' ').length);

function choose(i: number): void {
  const cell = cells[i];
  if (cell) insertAtCaret(cell.insert);
}

function togglePicker(open = picker.hidden): void {
  picker.hidden = !open;
  pickerBtn.classList.toggle('active', open);
  foot.classList.toggle('picking', open);
  if (open) {
    pickTab();
    renderTabs();
    renderGrid();
    pickerSearch.focus();
    pickerSearch.select();
  } else input.focus();
  renderSuggestions();
}

for (const [b, act] of [
  [pickerBtn, () => { togglePicker(); }],
  [sendBtn, () => void submit(false)],
] as const) {
  b.addEventListener('mousedown', (e) => { e.preventDefault(); });
  b.addEventListener('click', act);
}
pickerSearch.addEventListener('input', renderGrid);

const PICKER_MOVES: Partial<Record<string, () => number>> = {
  ArrowRight: () => cellSel + 1,
  ArrowLeft: () => cellSel - 1,
  ArrowDown: () => cellSel + gridColumns(),
  ArrowUp: () => cellSel - gridColumns(),
};
pickerSearch.addEventListener('keydown', (e) => {
  const move = PICKER_MOVES[e.key];
  if (move) {
    e.preventDefault();
    selectCell(move());
  } else if (e.key === 'Enter') {
    e.preventDefault();
    choose(cellSel);
    if (e.shiftKey) pickerSearch.focus(); // Shift+Enter: insert and keep picking
    else togglePicker(false);
  } else if (e.key === 'Escape' || (e.ctrlKey && e.key.toLowerCase() === 'e')) {
    e.preventDefault();
    e.stopPropagation();
    togglePicker(false);
  } else if (e.key === 'Tab' && e.ctrlKey) {
    e.preventDefault();
    cyclePlatform(e.shiftKey ? -1 : 1);
  } else if (e.key === 'Tab') {
    e.preventDefault();
    const tabs = visibleTabs();
    const cur = tabs.findIndex((x) => x.id === activeTab);
    activeTab = tabs[(cur + (e.shiftKey ? -1 : 1) + tabs.length) % tabs.length]?.id ?? 'all';
    renderTabs();
    renderGrid();
  }
});

async function loadEmotes(force = false): Promise<void> {
  if (emotesLoaded && !force) return;
  const r = await invoke('reply:get-emotes');
  emotes = r.emotes;
  emoji = r.emoji;
  emotesLoaded = emotes.length > 0;
  if (!picker.hidden) {
    renderTabs();
    renderGrid();
  }
}

// ------------------------------------------------------------------ send / close
const close = (): void => {
  send('reply:close', { restoreFocus: true });
};

async function submit(keepOpen: boolean): Promise<void> {
  const text = input.value.trim();
  if (!text || sending) return;
  if (!canSend(platform)) {
    applyState();
    return;
  }
  sending = true;
  input.disabled = true;
  const target = currentTarget();
  // YouTube may need a few seconds (its chat page loads in the background the first time).
  const sendingTimer = setTimeout(() => {
    showNotice({ text: t('reply.sending'), info: true });
  }, 700);
  const error = await invoke('reply:send', { platform, text, replyTo: target?.platform === platform ? target.id : null }).then(
    () => null,
    (e: unknown) => String(e),
  );
  clearTimeout(sendingTimer);
  sending = false;
  input.disabled = false;
  input.focus();
  if (error !== null) {
    showNotice({ text: error });
    return;
  }
  applyState();
  sent.push(text);
  if (sent.length > 50) sent.shift();
  sentIndex = -1;
  input.value = '';
  completion = null;
  updateCount();
  renderSuggestions();
  setReplyIndex(-1);
  if (!keepOpen) close();
}

/** Up and Down step through the messages sent before. */
function recall(dir: number): void {
  sentIndex = dir < 0 ? (sentIndex === -1 ? sent.length - 1 : Math.max(0, sentIndex - 1)) : sentIndex + 1;
  if (sentIndex >= sent.length) sentIndex = -1;
  input.value = sent[sentIndex] ?? '';
  updateCount();
}

/** The keys of the text field: the first rule that matches runs. */
const recallKey = (e: KeyboardEvent): boolean =>
  (e.key === 'ArrowUp' && sent.length > 0 && (input.value === '' || sentIndex !== -1)) || (e.key === 'ArrowDown' && sentIndex !== -1);
const FIELD_KEYS: [matches: (e: KeyboardEvent) => boolean, run: (e: KeyboardEvent) => void][] = [
  [(e) => e.key === 'Tab' && e.ctrlKey, (e) => { cyclePlatform(e.shiftKey ? -1 : 1); }],
  [(e) => e.key === 'Tab', (e) => { tabComplete(e.shiftKey); }],
  // Decide about the oldest held message (the one Twitch lets expire first).
  [
    (e) => e.altKey && !e.ctrlKey && held.length > 0 && (e.code === 'KeyA' || e.code === 'KeyD'),
    (e) => { const first = held[0]; if (first) void decide(first, e.code === 'KeyA', heldList.firstElementChild); },
  ],
  [(e) => e.key === 'Enter', (e) => void submit(e.shiftKey)],
  [(e) => e.key === 'Escape', () => { if (picker.hidden) close(); else togglePicker(false); }],
  [(e) => e.ctrlKey && e.key.toLowerCase() === 'e', () => { togglePicker(); }],
  [(e) => e.ctrlKey && (e.key === 'ArrowUp' || e.key === 'ArrowDown'), (e) => { moveReply(e.key === 'ArrowUp' ? -1 : 1); }],
  [recallKey, (e) => { recall(e.key === 'ArrowUp' ? -1 : 1); }],
];
input.addEventListener('keydown', (e) => {
  if (e.key !== 'Tab' && e.key !== 'Shift') completion = null;
  const rule = FIELD_KEYS.find(([matches]) => matches(e));
  if (!rule) return;
  e.preventDefault();
  rule[1](e);
});
input.addEventListener('input', () => {
  completion = null;
  updateCount();
  renderSuggestions();
});
input.addEventListener('click', () => {
  completion = null;
  renderSuggestions();
});
byId('reply-clear').addEventListener('click', () => {
  setReplyIndex(-1);
  input.focus();
});
window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && document.activeElement !== input && document.activeElement !== pickerSearch) close();
});

// ------------------------------------------------------------------ reading back
// The overlay never takes the mouse or the keyboard, so the box scrolls it: Page Up/Down
// a page at a time, Ctrl+Home/End to the oldest or newest message, the wheel over the box.
// (Not while the emote picker is open: it scrolls itself.)
const SCROLL_KEYS: Partial<Record<string, [ctrl: boolean, scroll: Scroll]>> = {
  PageUp: [false, { page: -1 }],
  PageDown: [false, { page: 1 }],
  Home: [true, { to: 'oldest' }],
  End: [true, { to: 'newest' }],
};
window.addEventListener(
  'keydown',
  (e) => {
    const [ctrl, scroll] = SCROLL_KEYS[e.key] ?? [];
    if (!picker.hidden || e.altKey || e.shiftKey || scroll === undefined || ctrl !== e.ctrlKey) return;
    e.preventDefault();
    send('reply:scroll', scroll);
  },
  true,
);
// Wheel steps are added up and sent once per frame, so fast wheels don't flood the app.
let wheelDy = 0;
window.addEventListener(
  'wheel',
  (e) => {
    const target = e.target instanceof Element ? e.target : null;
    if ((!picker.hidden && picker.contains(target)) || target?.closest('#suggest')) return;
    e.preventDefault();
    // Lines or pages (some mice and settings) become pixels.
    const dy = e.deltaY * ([1, 20, 300][e.deltaMode] ?? 1);
    if (!dy) return;
    const queued = wheelDy !== 0;
    wheelDy += dy;
    if (queued) return;
    requestAnimationFrame(() => {
      if (wheelDy) send('reply:scroll', { dy: wheelDy });
      wheelDy = 0;
    });
  },
  { passive: false },
);

// ------------------------------------------------------------------ wiring
on('reply:open', (p) => {
  // Replay the short entrance animation every time the box opens.
  panel.classList.remove('enter');
  panel.getBoundingClientRect(); // (restarts the animation)
  panel.classList.add('enter');
  targets = p.targets;
  held = p.held;
  renderHeld();
  state = p.state;
  setReplyIndex(-1);
  applyState();
  warmUp();
  if (!picker.hidden) togglePicker(false);
  input.disabled = false;
  input.focus();
  input.select();
  updateCount();
  renderSuggestions();
  void loadEmotes();
  reportSize();
});
on('reply:closed', () => {
  completion = null;
  send('reply:target', null);
});
on('chat:state', (st) => {
  state = st;
  applyState();
});
on('chat:emotes', () => void loadEmotes(true));
on('chat:held', ({ id }) => {
  dropHeld(id);
});
on('chat:message', (m) => {
  if (m.held) {
    if (m.held.state === 'pending' && !held.some((h) => h.id === m.id)) {
      held.push(m);
      if (held.length > 20) held.shift();
      renderHeld();
    }
    return;
  }
  if (m.kind !== 'chat' || m.isSelf || !m.canReply || !isSendable(m.platform)) return;
  targets.push(m);
  if (targets.length > 30) {
    targets.shift();
    if (replyIndex > 0) replyIndex--;
    else if (replyIndex === 0) setReplyIndex(-1);
  }
});
on('chat:remove', (r: Removal) => {
  // Only this platform's messages: clearing YouTube or Kick must not empty the Twitch targets.
  const hit = (m: Message): boolean => m.platform === r.platform && (r.what === 'all' || (r.what === 'user' ? m.login === r.login : r.ids.includes(m.id)));
  const current = currentTarget();
  targets = targets.filter((m) => !hit(m));
  const heldBefore = held.length;
  held = held.filter((m) => !hit(m));
  if (held.length !== heldBefore) renderHeld();
  setReplyIndex(current ? targets.indexOf(current) : -1);
});
on('settings:changed', (v) => {
  applyLanguage(v.settings.general.language);
});

const init = await invoke('app:init');
strings = init.strings;
state = init.state;
applyLanguage(init.settings.general.language);
