/** The chat overlay: messages over the game, the status line, and reading back through the history. */
import { invoke, listening, on, send } from './api.js';
import type { ChatState } from './bindings/ChatState';
import type { Message } from './bindings/Message';
import type { Removal } from './bindings/Removal';
import type { Scroll } from './bindings/Scroll';
import type { ScrollEnd } from './bindings/ScrollEnd';
import type { Settings } from './bindings/Settings';
import type { View } from './bindings/View';
import type { Badge } from './bindings/Badge';
import { all, applyTheme, byId, el, PLATFORM_NAME, renderMessage, sampleChat, setDelivery, setHeld } from './dom.js';
import { translator, type Strings, type Translate } from './i18n.js';

const scroller = byId('messages');
const list = byId('list');
const status = byId('status');
const waiting = byId('waiting');
const historyBar = byId('history-bar');
const newer = byId('newer');
const custom = byId('custom', HTMLIFrameElement);
const viewers = byId('viewers');
const body = document.body.classList;

// (Set from app:init at the end, once the events are being listened to.)
let strings: Strings = {};
let settings: Settings;
let topToBottom = false;
let state: ChatState;
let t: Translate = (k) => k;
let sampleBadges: Partial<Record<string, Badge>> = {};
const fadeTimers = new Map<Element, number>();

const nodes = (): HTMLElement[] => [...list.children] as HTMLElement[];
const findNode = (id: string): HTMLElement | null => list.querySelector(`[data-id="${CSS.escape(id)}"]`);
const fadeSecs = (n: HTMLElement): number => Number(n.dataset['fade'] ?? 0);

function applyView({ settings: s, theme }: View): void {
  const flipped = theme.topToBottom !== topToBottom;
  settings = s;
  topToBottom = theme.topToBottom;
  t = translator(strings, s.general.language);
  document.documentElement.lang = s.general.language;
  applyTheme(theme);
  document.documentElement.style.setProperty('--opacity', String(s.general.opacity));
  byId('edit-title').textContent = t('overlay.edit');
  byId('edit-done').textContent = t('overlay.done');
  body.toggle('no-ts', !s.general.showTimestamps);
  body.toggle('no-mention-highlight', !s.general.highlightMentions);
  updateNewer();
  if (flipped) {
    setBack(false);
    // Reverse the existing order so the newest message moves to the new end.
    for (const n of nodes().reverse()) list.append(n);
  }
  applyCustomSource();
  // Sample lines in edit mode follow the new language and theme too.
  if (all('.sample', list).length > 0) {
    dropSamples();
    showSamples();
  }
  trim();
  settle();
  setState(state);
}

function applyCustomSource(): void {
  const { enabled, url } = settings.customSource;
  const on = enabled && url !== '';
  body.toggle('custom-mode', on);
  custom.hidden = !on;
  const want = on ? url : '';
  if ((custom.dataset['url'] ?? '') === want) return;
  custom.dataset['url'] = want;
  custom.src = on ? url : 'about:blank';
}

const active = (): [keyof ChatState['platforms'], ChatState['platforms']['twitch']][] =>
  (Object.entries(state.platforms) as [keyof ChatState['platforms'], ChatState['platforms']['twitch']][]).filter(([, p]) => p.state !== 'off');

function setState(st: ChatState): void {
  state = st;
  const edit = body.contains('edit');
  const on = active();
  const shown = edit ? on : on.filter(([, p]) => p.state !== 'connected');
  const describe = ([k, p]: (typeof on)[number]): string =>
    `${PLATFORM_NAME[k]}${p.channel ? ` (${p.channel})` : ''}: ${t(`state.${p.state}`)}${p.detail && p.state === 'error' ? ` – ${p.detail}` : ''}`;
  const text = on.length ? shown.map(describe).join(' · ') : t('overlay.noSource');
  status.textContent = text;
  status.hidden = !text || settings.customSource.enabled;
  body.toggle('has-status', !status.hidden);
  updateWaiting();
  updateViewers();
}

// The viewer counter (off by default): people watching each connected live channel, with
// the platform's icon when more than one has a count.
function updateViewers(): void {
  const counts = settings.general.showViewerCount
    ? active().flatMap(([k, p]) => {
        const n = state.viewers[k];
        return p.state === 'connected' && n !== null ? [[k, n] as const] : [];
      })
    : [];
  viewers.hidden = !counts.length;
  const fmt = (n: number): string => new Intl.NumberFormat(settings.general.language, n >= 10000 ? { notation: 'compact', maximumFractionDigits: 1 } : {}).format(n);
  viewers.replaceChildren(
    ...(counts.length ? [el('span', 'eye')] : []),
    ...counts.map(([k, n]) => {
      const part = el('span', 'count');
      if (counts.length > 1) part.append(el('span', `pf pf-icon-${k}`));
      part.append(fmt(n));
      return part;
    }),
  );
  viewers.setAttribute('aria-label', counts.map(([k, n]) => `${k} ${String(n)}`).join(', '));
}

// The "waiting for messages" note only confirms a fresh connection: it shows for a short
// while after a channel connects and goes away with the first message or after that time.
// It does not come back when messages fade out, so a quiet chat leaves nothing over the game.
// While placing the overlay it shows whenever no message is visible, to mark where chat goes.
const WAITING_MS = 15_000;
let waitingKey = '';
let waitingUntil = 0;
let waitingTimer = 0;

function updateWaiting(): void {
  const connected = active().filter(([, p]) => p.state === 'connected');
  const key = connected.map(([k, p]) => `${k}:${p.channel}`).sort((a, b) => a.localeCompare(b)).join('|');
  if (key !== waitingKey) {
    // A channel (re)connected or changed: start the short window again.
    waitingKey = key;
    clearTimeout(waitingTimer);
    waitingUntil = key ? Date.now() + WAITING_MS : 0;
    if (key) waitingTimer = setTimeout(updateWaiting, WAITING_MS + 50);
  }
  const chat = nodes().filter((n) => !n.classList.contains('kind-system'));
  const show = body.contains('edit') ? !chat.some((n) => !n.classList.contains('faded')) : !chat.length && Date.now() < waitingUntil;
  waiting.textContent = t('overlay.waiting');
  waiting.hidden = !settings.general.showWaitingMessage || !active().length || !show;
  updateQuiet();
}

// The viewer counter goes with the chat: once every message has faded out it fades too, so
// a quiet chat leaves nothing over the game. The next message brings both back.
function updateQuiet(): void {
  const visible = nodes().some((n) => !n.classList.contains('faded'));
  body.toggle('chat-faded', settings.general.fade && !visible);
}

function scheduleFade(node: HTMLElement, from: number): void {
  clearTimeout(fadeTimers.get(node));
  node.classList.remove('faded');
  const secs = fadeSecs(node);
  // A held message waits for the moderators' decision, it does not fade before that.
  if (!secs || node.classList.contains('is-held')) return;
  const fade = (): void => {
    node.classList.add('faded');
    updateWaiting();
  };
  const remaining = from + secs * 1000 - Date.now();
  if (remaining <= 0) fade();
  else fadeTimers.set(node, setTimeout(fade, remaining));
}

const restartFades = (): void => {
  for (const n of nodes()) if (!n.classList.contains('faded')) scheduleFade(n, Date.now());
  updateQuiet();
};

function drop(n: HTMLElement): void {
  clearTimeout(fadeTimers.get(n));
  fadeTimers.delete(n);
  n.remove();
}

// ---- reading back through the history
// The list starts at the newest message (bottom edge, or top edge with "newest on top"), so
// the distance from that edge says how far back the view is, whichever way the list runs.
const BACK_LIMIT = 500; // even while reading back, the list stops growing here
let back = false; // the view is away from the newest message
let unseen = 0; // messages that came in meanwhile
let olderDone = false; // everything the app still remembers is already in the list
let loadingOlder: Promise<void> | null = null;
let peek = false; // the chat history hotkey is on
// While reading back, the message at the top of the view stays put whatever else changes
// size: new messages, removed ones, emotes and avatars that finish loading.
let anchor: { node: HTMLElement; offset: number } | null = null;

function trim(): void {
  // While reading back, the oldest messages are kept: the one being read must not vanish.
  const extra = nodes().length - (back ? BACK_LIMIT : settings.general.maxMessages);
  if (extra <= 0) return;
  const oldestFirst = topToBottom ? nodes().reverse() : nodes();
  dropKeeping(oldestFirst.slice(0, extra));
}

/** Show the newest message, or the one being replied to while it is picked in the reply box.
 *  While reading back through the history the view stays where it is. */
function settle(): void {
  const target = list.querySelector('.reply-target');
  if (target) {
    target.scrollIntoView({ block: 'nearest' });
    captureAnchor(); // (while reading back, stay with the picked message from here on)
  } else if (!back) scroller.scrollTop = 0;
}

const distance = (): number => Math.abs(scroller.scrollTop);
const maxDistance = (): number => Math.max(0, scroller.scrollHeight - scroller.clientHeight);
const scrollToDistance = (d: number): void => {
  scroller.scrollTop = topToBottom ? d : -d;
};

/** Remember the first message in view (the DOM runs top to bottom on screen either way). */
function captureAnchor(skip?: ReadonlySet<Element>): void {
  anchor = null;
  if (!back) return;
  const top = scroller.getBoundingClientRect().top;
  const node = nodes().find((n) => skip?.has(n) !== true && n.getBoundingClientRect().bottom > top + 1);
  if (node) anchor = { node, offset: node.getBoundingClientRect().top - top };
}

/** Scroll so that message is where it was. */
function keepAnchor(): void {
  if (!back || !anchor) return;
  if (!anchor.node.isConnected) {
    captureAnchor();
    return;
  }
  const delta = anchor.node.getBoundingClientRect().top - scroller.getBoundingClientRect().top - anchor.offset;
  if (Math.abs(delta) >= 0.5) scroller.scrollTop += delta;
}
new ResizeObserver(keepAnchor).observe(list);

/** Take messages out of the list without moving the one being read. */
function dropKeeping(gone: HTMLElement[]): void {
  if (back && anchor && gone.includes(anchor.node)) captureAnchor(new Set(gone));
  for (const n of gone) drop(n);
  keepAnchor();
}

function updateNewer(): void {
  newer.textContent = unseen === 1 ? t('overlay.newerOne') : t('overlay.newer', { count: unseen });
  newer.hidden = !back || !unseen;
  // The bar names the keys of whatever is scrolling: the history hotkey or the reply box.
  historyBar.textContent = t(peek ? 'overlay.historyKeys' : 'overlay.history');
}

function setBack(on: boolean): void {
  if (on === back) return;
  back = on;
  body.toggle('history', on);
  // An entrance animation still running would shift where a message seems to be.
  if (on) for (const n of all('.msg.enter', list)) n.classList.remove('enter');
  else {
    anchor = null;
    unseen = 0;
    olderDone = false;
    trim();
    // Faded messages showed again while reading; give them their time again from now.
    if (!body.contains('reply-mode') && !peek) restartFades();
  }
  updateNewer();
  updateWaiting();
}

function toNewest(): void {
  setBack(false);
  settle();
}

/** Put messages the overlay has already dropped (the app keeps the last 300) back in at the old end. */
async function loadOlder(): Promise<void> {
  if (olderDone) return;
  loadingOlder ??= (async () => {
    const remembered = await invoke('chat:history').catch(() => null);
    loadingOlder = null;
    // Back at the newest message meanwhile: nothing to add.
    if (!remembered || !back) return;
    const key = (platform: string | undefined, id: string | undefined): string => `${platform ?? ''}|${id ?? ''}`;
    const shown = new Set(nodes().map((n) => key(n.dataset['platform'], n.dataset['id'])));
    // (Notices have no id; the oldest message with one marks the spot.)
    const oldest = (topToBottom ? nodes().reverse() : nodes()).find((n) => n.dataset['id'] !== undefined);
    const at = oldest ? remembered.findIndex((m) => key(m.platform, m.id) === key(oldest.dataset['platform'], oldest.dataset['id'])) : remembered.length;
    for (const m of remembered.slice(0, Math.max(0, at)).reverse()) {
      if (shown.has(key(m.platform, m.id))) continue;
      const node = render(m);
      if (topToBottom) list.append(node);
      else list.prepend(node);
      scheduleFade(node, m.timestamp);
    }
    keepAnchor();
    olderDone = true;
  })();
  await loadingOlder;
}

async function scrollToEnd(to: ScrollEnd): Promise<void> {
  if (to === 'newest') {
    toNewest();
    return;
  }
  if (maxDistance() <= 1 && olderDone) return;
  setBack(true);
  captureAnchor();
  await loadOlder();
  if (!back) return;
  scrollToDistance(maxDistance());
  if (distance() <= 1) toNewest(); // everything fits, there is nothing to read back
  else captureAnchor();
}

/** Wheel pixels, a page up or down, or to either end. */
async function scrollHistory(s: Scroll): Promise<void> {
  if (settings.customSource.enabled) return;
  if ('to' in s) {
    await scrollToEnd(s.to);
    return;
  }
  const dy = 'page' in s ? s.page * Math.max(40, scroller.clientHeight - 48) : s.dy;
  // On screen "down" is newer with the newest at the bottom and older with it on top.
  const d = Math.min(maxDistance(), Math.max(0, distance() + (topToBottom ? dy : -dy)));
  if (d <= 1) {
    toNewest();
    return;
  }
  setBack(true);
  scrollToDistance(d);
  captureAnchor();
  // Close to the old end: fetch what the overlay has already dropped.
  if (maxDistance() - d < scroller.clientHeight) await loadOlder();
}

function render(m: Message): HTMLElement {
  const node = renderMessage(m, { timestamps: true, platformIcon: settings.general.showPlatformIcons && state.activeCount > 1, t });
  node.dataset['fade'] = String(m.fadeAfter);
  return node;
}

function add(m: Message, animate = true): void {
  dropSamples();
  // Writing yourself means being back in the conversation.
  if (back && m.isSelf) setBack(false);
  const node = render(m);
  if (animate && !back) node.classList.add('enter');
  if (topToBottom) list.prepend(node);
  else list.append(node);
  if (back) {
    // Keep what is being read in place, and count what came in meanwhile.
    keepAnchor();
    if (m.kind !== 'system') unseen++;
    updateNewer();
  }
  scheduleFade(node, Date.now());
  trim();
  settle();
  updateWaiting();
}

function remove(r: Removal): void {
  const scope = `.msg[data-platform="${r.platform}"]`;
  const gone =
    r.what === 'all'
      ? all(`${scope}:not(.kind-system):not(.sample)`, list)
      : r.what === 'user'
        ? all(`${scope}[data-login="${CSS.escape(r.login)}"]`, list)
        : r.ids.flatMap((id) => findNode(id) ?? []);
  dropKeeping(gone);
  settle();
  updateWaiting();
}

/** Keep a decided or refused message readable a while longer when fading is on. */
function linger(n: HTMLElement): void {
  if (fadeSecs(n) > 0) n.dataset['fade'] = String(Math.max(fadeSecs(n), 15));
  scheduleFade(n, Date.now());
}

// ---- sample chat while placing the overlay: with no message in view an empty box says
// nothing about font size, width or wrapping, so show what chat will look like there.
function showSamples(): void {
  const visible = nodes().some((n) => !n.classList.contains('kind-system') && !n.classList.contains('faded'));
  if (visible || settings.customSource.enabled) return;
  for (const m of sampleChat(t, sampleBadges)) {
    const node = renderMessage(m, { timestamps: true, platformIcon: settings.general.showPlatformIcons, t });
    node.classList.add('sample');
    if (topToBottom) list.prepend(node);
    else list.append(node);
  }
  settle();
}
function dropSamples(): void {
  for (const n of all('.sample', list)) n.remove();
}

function setEdit(on: boolean): void {
  body.toggle('edit', on);
  if (on) showSamples();
  else dropSamples();
  setState(state);
}

// ---- resize grips on every edge and corner (transparent windows have no native resize
// border). A grip on the left or top moves that edge; the opposite one stays put.
let dragCount = 0;
for (const grip of all('[data-grip]')) {
  grip.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    grip.setPointerCapture(e.pointerId);
    const dir = grip.dataset['grip'] ?? '';
    const edges = { left: dir.includes('w'), right: dir.includes('e'), top: dir.includes('n'), bottom: dir.includes('s') };
    const start = { x: e.screenX, y: e.screenY, w: window.innerWidth, h: window.innerHeight };
    // The app measures every step of this drag from where the overlay was when it began.
    const drag = ++dragCount;
    const move = (ev: PointerEvent): void => {
      const dx = ev.screenX - start.x;
      const dy = ev.screenY - start.y;
      const width = start.w + (edges.left ? -dx : edges.right ? dx : 0);
      const height = start.h + (edges.top ? -dy : edges.bottom ? dy : 0);
      send('overlay:set-size', { width, height, ...edges, drag });
    };
    grip.addEventListener('pointermove', move);
    // (Also when the drag ends some other way than letting go: Esc, Alt+Tab, a lost capture.)
    grip.addEventListener('lostpointercapture', () => { grip.removeEventListener('pointermove', move); }, { once: true });
  });
}
byId('edit-done').addEventListener('click', () => {
  send('overlay:edit-done');
});
window.addEventListener('keydown', (e) => {
  if (e.key === 'Escape' && body.contains('edit')) send('overlay:edit-done');
});

// ---- wiring
// Listen first, then show the state from the start: what happens meanwhile is held back and
// applied afterwards, so no message or notice gets lost.
let ready = false;
const early: (() => void)[] = [];
const when = <P>(fn: (p: P) => void) => (p: P): void => {
  if (ready) fn(p);
  else early.push(() => { fn(p); });
};
const known = (m: Message): boolean => nodes().some((n) => n.dataset['id'] === m.id && n.dataset['platform'] === m.platform);

on('settings:changed', when(applyView));
on('chat:state', when(setState));
// (A message that came in while starting can also be among the recent ones: show it once.)
on('chat:message', when((m: Message) => {
  if (ready || !known(m)) add(m);
}));
on('chat:remove', when(remove));
on('chat:delivery', when((d) => {
  const n = findNode(d.id);
  if (!n) return;
  if (d.state === 'sent') {
    if (d.newId !== null) n.dataset['id'] = d.newId;
    setDelivery(n, 'delivered', '');
    return;
  }
  setDelivery(n, 'rejected', d.reason ?? t('delivery.rejected'));
  linger(n);
}));
on('chat:held', when(({ id, state: decided, by }) => {
  const n = findNode(id);
  if (!n) return;
  // Allowed: Twitch now sends it to chat like any other message, which shows it normally.
  if (decided === 'approved') {
    dropKeeping([n]);
    settle();
    updateWaiting();
    return;
  }
  const reason = n.querySelector<HTMLElement>('.held-note')?.dataset['reason'] ?? '';
  setHeld(n, by === undefined ? { msgId: '', reason, state: decided } : { msgId: '', reason, state: decided, by }, t);
  linger(n);
}));
on('chat:avatar', when(({ platform, login, url }) => {
  for (const img of all<HTMLImageElement>(`.msg[data-platform="${platform}"][data-login="${CSS.escape(login)}"] img.avatar`, list)) {
    img.src = url;
    img.classList.remove('empty');
  }
}));
on('overlay:edit-mode', when(setEdit));
on('overlay:scroll', when((s: Scroll) => void scrollHistory(s)));
// The chat history hotkey: every message shows again, its keys scroll. When the reply box
// takes over (keepView) the view stays where it is.
on('overlay:history', when(({ active: isOn, keepView }) => {
  peek = isOn;
  body.toggle('peek', peek);
  if (!peek && !keepView) {
    toNewest();
    if (!body.contains('reply-mode')) restartFades();
  }
  updateNewer();
  updateWaiting();
}));
on('overlay:reply-mode', when((isOn: boolean) => {
  body.toggle('reply-mode', isOn);
  if (isOn) return;
  for (const n of all('.reply-target', list)) n.classList.remove('reply-target');
  setBack(false);
  // Restart the fade clock so messages don't vanish the instant the box closes.
  restartFades();
  settle();
}));
on('overlay:reply-target', when((id: string | null) => {
  for (const n of all('.reply-target', list)) n.classList.remove('reply-target');
  const n = id === null ? null : findNode(id);
  n?.classList.add('reply-target');
  n?.classList.remove('faded');
  settle();
}));

await listening();
const init = await invoke('app:init');
strings = init.strings;
sampleBadges = init.sampleBadges;
settings = init.settings;
state = init.state;
topToBottom = init.theme.topToBottom;
applyView(init);
for (const m of init.recent) add(m, false);
setEdit(init.editMode);
for (const apply of early.splice(0)) apply();
ready = true;
