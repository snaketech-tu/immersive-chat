'use strict';

(async function () {
  const scroller = document.getElementById('messages');
  const list = document.getElementById('list');
  const status = document.getElementById('status');
  const waiting = document.getElementById('waiting');
  const historyBar = document.getElementById('history-bar');
  const newer = document.getElementById('newer');
  const custom = document.getElementById('custom');
  const viewers = document.getElementById('viewers');
  let settings = null;
  let theme = null;
  let state = null;
  let strings = null;
  let t = (k) => k;
  const fadeTimers = new Map();

  const topToBottom = () => Boolean(theme && theme.topToBottom);
  const messageNodes = () => [...list.children];

  function applyView({ settings: s, theme: th, themeCss }) {
    const flipped = theme && th.topToBottom !== theme.topToBottom;
    settings = s;
    theme = th;
    t = UI.translator(strings, s.general.language);
    document.documentElement.lang = s.general.language;
    UI.setRejectedText(t('delivery.rejected'));
    UI.setHeldTranslator(t);
    UI.applyTheme(themeCss);
    document.documentElement.style.setProperty('--opacity', String(s.general.opacity));
    document.getElementById('edit-title').textContent = t('overlay.edit');
    document.getElementById('edit-done').textContent = t('overlay.done');
    document.body.classList.toggle('no-ts', !s.general.showTimestamps);
    updateNewer();
    if (flipped) {
      setBack(false);
      // Reverse the existing order so the newest message moves to the new end.
      for (const n of messageNodes().reverse()) list.appendChild(n);
    }
    applyCustomSource();
    trim();
    settle();
    if (state) setState(state);
  }

  function applyCustomSource() {
    const cs = settings.customSource;
    const on = cs.enabled && Boolean(cs.url);
    document.body.classList.toggle('custom-mode', on);
    custom.hidden = !on;
    if (on && custom.dataset.url !== cs.url) {
      custom.dataset.url = cs.url;
      custom.src = cs.url;
    } else if (!on && custom.dataset.url) {
      custom.dataset.url = '';
      custom.src = 'about:blank';
    }
  }

  function setState(st) {
    state = st;
    const edit = document.body.classList.contains('edit');
    const names = { twitch: 'Twitch', youtube: 'YouTube', kick: 'Kick', chzzk: 'CHZZK', soop: 'SOOP', bilibili: 'Bilibili', discord: 'Discord' };
    const active = Object.entries(st.platforms).filter(([, p]) => p.state !== 'off');
    const problems = active.filter(([, p]) => p.state !== 'connected');
    let text = '';
    if (!active.length) text = t('overlay.noSource');
    else if (edit || problems.length) {
      text = (edit ? active : problems).map(([k, p]) => `${names[k]}${p.channel ? ` (${p.channel})` : ''}: ${t(`state.${p.state}`)}${p.detail && p.state === 'error' ? ` – ${p.detail}` : ''}`).join(' · ');
    }
    status.textContent = text;
    status.hidden = !text || settings.customSource.enabled;
    document.body.classList.toggle('has-status', !status.hidden);
    updateWaiting();
    updateViewers();
  }

  // The viewer counter (off by default): people watching each connected live channel, with
  // the platform's icon when more than one has a count.
  function updateViewers() {
    const counts = settings.general.showViewerCount
      ? Object.entries(state?.viewers || {}).filter(([k]) => state.platforms[k]?.state === 'connected')
      : [];
    viewers.hidden = !counts.length;
    if (!counts.length) return viewers.replaceChildren();
    const lang = settings.general.language;
    const fmt = (n) => new Intl.NumberFormat(lang, n >= 10000 ? { notation: 'compact', maximumFractionDigits: 1 } : {}).format(n);
    viewers.replaceChildren(UI.el('span', 'eye'), ...counts.map(([k, n]) => {
      const part = UI.el('span', 'count');
      if (counts.length > 1) part.append(UI.el('span', `pf pf-icon-${k}`));
      part.append(fmt(n));
      return part;
    }));
    viewers.setAttribute('aria-label', counts.map(([k, n]) => `${k} ${n}`).join(', '));
  }

  // The "waiting for messages" note only confirms a fresh connection: it shows for a short
  // while after a channel connects and goes away with the first message or after that time.
  // It does not come back when messages fade out, so a quiet chat leaves nothing over the game.
  // While placing the overlay it shows whenever no message is visible, to mark where chat goes.
  const WAITING_SECS = 15;
  let waitingKey = '';
  let waitingUntil = 0;
  let waitingTimer = null;

  function updateWaiting() {
    const key = state?.anyActive
      ? Object.entries(state.platforms).filter(([, p]) => p.state === 'connected').map(([k, p]) => `${k}:${p.channel || ''}`).sort().join('|')
      : '';
    if (key !== waitingKey) {
      // A channel (re)connected or changed: start the short window again.
      waitingKey = key;
      clearTimeout(waitingTimer);
      waitingUntil = key ? Date.now() + WAITING_SECS * 1000 : 0;
      if (key) waitingTimer = setTimeout(updateWaiting, WAITING_SECS * 1000 + 50);
    }
    const chat = messageNodes().filter((n) => !n.classList.contains('kind-system'));
    const edit = document.body.classList.contains('edit');
    const show = edit
      ? !chat.some((n) => !n.classList.contains('faded'))
      : !chat.length && Date.now() < waitingUntil;
    waiting.textContent = t('overlay.waiting');
    waiting.hidden = !settings.general.showWaitingMessage || !state?.anyActive || !show;
  }

  function scheduleFade(node, from) {
    clearTimeout(fadeTimers.get(node));
    node.classList.remove('faded');
    const secs = Number(node.dataset.fade) || 0;
    // A held message waits for the moderators' decision, it does not fade before that.
    if (!secs || node.classList.contains('is-held')) return;
    const remaining = from + secs * 1000 - Date.now();
    const fade = () => {
      node.classList.add('faded');
      updateWaiting();
    };
    if (remaining <= 0) fade();
    else fadeTimers.set(node, setTimeout(fade, remaining));
  }

  function drop(n) {
    clearTimeout(fadeTimers.get(n));
    fadeTimers.delete(n);
    n.remove();
  }

  function trim() {
    // While reading back, the oldest messages are kept: the one being read must not vanish.
    const max = back ? BACK_LIMIT : settings ? settings.general.maxMessages : 60;
    const extra = [];
    for (let i = list.children.length - max; i > 0; i--) {
      extra.push(topToBottom() ? list.children[list.children.length - extra.length - 1] : list.children[extra.length]);
    }
    if (extra.length) dropKeeping(extra);
  }

  /** Show the newest message, or the one being replied to while it is picked in the reply box.
   *  While reading back through the history the view stays where it is. */
  function settle() {
    const target = list.querySelector('.reply-target');
    if (target) {
      target.scrollIntoView({ block: 'nearest' });
      captureAnchor(); // (while reading back, stay with the picked message from here on)
    } else if (!back) scroller.scrollTop = 0;
  }

  // ---- reading back through the history
  // The list starts at the newest message (bottom edge, or top edge with "newest on top"), so
  // the distance from that edge says how far back the view is, whichever way the list runs.
  let back = false; // the view is away from the newest message
  let unseen = 0; // messages that came in meanwhile
  let olderDone = false; // everything the app still remembers is already in the list
  let loadingOlder = null;

  // While reading back, the message at the top of the view stays put whatever else changes
  // size: new messages, removed ones, emotes and avatars that finish loading.
  let anchor = null;
  let peek = false; // the chat history hotkey is on
  const BACK_LIMIT = 500; // even while reading back, the list stops growing here

  const distance = () => Math.abs(scroller.scrollTop);
  const maxDistance = () => Math.max(0, scroller.scrollHeight - scroller.clientHeight);
  const scrollTo = (d) => { scroller.scrollTop = topToBottom() ? d : -d; };

  /** Remember the first message in view (the DOM runs top to bottom on screen either way). */
  function captureAnchor(skip = null) {
    anchor = null;
    if (!back) return;
    const top = scroller.getBoundingClientRect().top;
    for (const n of list.children) {
      if (skip && skip.has(n)) continue;
      const r = n.getBoundingClientRect();
      if (r.bottom > top + 1) {
        anchor = { node: n, offset: r.top - top };
        return;
      }
    }
  }

  /** Scroll so that message is where it was. */
  function keepAnchor() {
    if (!back || !anchor) return;
    if (!anchor.node.isConnected) return captureAnchor();
    const delta = anchor.node.getBoundingClientRect().top - scroller.getBoundingClientRect().top - anchor.offset;
    if (Math.abs(delta) >= 0.5) scroller.scrollTop += delta;
  }
  new ResizeObserver(() => keepAnchor()).observe(list);

  /** Take messages out of the list without moving the one being read. */
  function dropKeeping(nodes) {
    if (back && anchor && nodes.includes(anchor.node)) captureAnchor(new Set(nodes));
    for (const n of nodes) drop(n);
    keepAnchor();
  }

  function updateNewer() {
    newer.textContent = unseen === 1 ? t('overlay.newerOne') : t('overlay.newer', { count: unseen });
    newer.hidden = !back || !unseen;
    // The bar names the keys of whatever is scrolling: the history hotkey or the reply box.
    historyBar.textContent = t(peek ? 'overlay.historyKeys' : 'overlay.history');
  }

  function setBack(on) {
    if (on === back) return;
    back = on;
    document.body.classList.toggle('history', on);
    // An entrance animation still running would shift where a message seems to be.
    if (on) for (const n of list.querySelectorAll('.msg.enter')) n.classList.remove('enter');
    if (!on) {
      anchor = null;
      unseen = 0;
      olderDone = false;
      trim();
      // Faded messages showed again while reading; give them their time again from now.
      if (!document.body.classList.contains('reply-mode') && !peek) restartFades();
    }
    updateNewer();
    updateWaiting();
  }

  function restartFades() {
    for (const n of messageNodes()) if (!n.classList.contains('faded')) scheduleFade(n, Date.now());
  }

  /** The chat history hotkey: every message shows again, its keys scroll. When the reply box
   *  takes over (keepView) the view stays where it is. */
  function setPeek({ active, keepView }) {
    peek = Boolean(active);
    document.body.classList.toggle('peek', peek);
    if (!peek && !keepView) {
      toNewest();
      if (!document.body.classList.contains('reply-mode')) restartFades();
    }
    updateNewer();
    updateWaiting();
  }

  function toNewest() {
    setBack(false);
    settle();
  }

  /** Put messages the overlay has already dropped (the app keeps the last 300) back in at the old end. */
  function loadOlder() {
    if (olderDone || loadingOlder) return loadingOlder;
    loadingOlder = (async () => {
      const all = await api.invoke('chat:history').catch(() => null);
      loadingOlder = null;
      // Back at the newest message meanwhile: nothing to add.
      if (!all || !back) return;
      const ids = new Set(messageNodes().map((n) => `${n.dataset.platform}|${n.dataset.id}`));
      // Everything before the oldest message the list still has.
      const nodes = messageNodes(); // oldest first
      if (topToBottom()) nodes.reverse();
      // (Notices have no id; the oldest message with one marks the spot.)
      const oldest = nodes.find((n) => n.dataset.id);
      let end = all.length;
      if (oldest) {
        const i = all.findIndex((m) => m.id === oldest.dataset.id && m.platform === oldest.dataset.platform);
        end = i === -1 ? 0 : i;
      }
      for (const m of all.slice(0, end).reverse()) {
        if (m.id && ids.has(`${m.platform}|${m.id}`)) continue;
        const node = render(m);
        if (topToBottom()) list.appendChild(node);
        else list.prepend(node);
        scheduleFade(node, m.timestamp || Date.now());
      }
      keepAnchor();
      olderDone = true;
    })();
    return loadingOlder;
  }

  /** dy: pixels to scroll down on screen (wheel); or a page up or down; or to either end. */
  async function scrollHistory({ dy = 0, page = 0, to } = {}) {
    if (settings?.customSource.enabled) return;
    if (to === 'newest') return toNewest();
    if (to === 'oldest') {
      if (maxDistance() <= 1 && olderDone) return;
      setBack(true);
      captureAnchor();
      await loadOlder();
      if (!back) return;
      scrollTo(maxDistance());
      if (distance() <= 1) return toNewest(); // everything fits, there is nothing to read back
      captureAnchor();
      return;
    }
    if (page) dy = page * Math.max(40, scroller.clientHeight - 48);
    // On screen "down" is newer with the newest at the bottom and older with it on top.
    const d = Math.min(maxDistance(), Math.max(0, distance() + (topToBottom() ? dy : -dy)));
    if (d <= 1) return toNewest();
    setBack(true);
    scrollTo(d);
    captureAnchor();
    // Close to the old end: fetch what the overlay has already dropped.
    if (!olderDone && maxDistance() - d < scroller.clientHeight) await loadOlder();
  }

  function render(m) {
    const node = UI.renderMessage(m, {
      timestamps: true,
      platformIcon: settings.general.showPlatformIcons && (state?.activeCount || 0) > 1,
    });
    node.dataset.fade = String(m.fadeAfter ?? 0);
    return node;
  }

  function add(m, animate = true) {
    // Writing yourself means being back in the conversation.
    if (back && (m.isSelf || m.self)) setBack(false);
    const node = render(m);
    if (animate && !back) node.classList.add('enter');
    if (topToBottom()) list.prepend(node);
    else list.appendChild(node);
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

  function remove(r) {
    const scope = r.platform ? `[data-platform="${CSS.escape(r.platform)}"]` : '';
    let nodes;
    if (r.what === 'all') nodes = list.querySelectorAll(`.msg${scope}:not(.kind-system)`);
    else if (r.login) nodes = list.querySelectorAll(`.msg${scope}[data-login="${CSS.escape(r.login)}"]`);
    else nodes = (r.ids || []).map((id) => list.querySelector(`[data-id="${CSS.escape(String(id))}"]`)).filter(Boolean);
    dropKeeping([...nodes]);
    settle();
    updateWaiting();
  }

  function setEdit(on) {
    document.body.classList.toggle('edit', on);
    if (state) setState(state);
  }

  // ---- resize grip (transparent windows can't use the native resize border)
  const grip = document.getElementById('resize');
  grip.addEventListener('pointerdown', (e) => {
    e.preventDefault();
    grip.setPointerCapture(e.pointerId);
    const start = { x: e.screenX, y: e.screenY, w: window.innerWidth, h: window.innerHeight };
    const move = (ev) => api.send('overlay:set-size', { width: start.w + ev.screenX - start.x, height: start.h + ev.screenY - start.y });
    grip.addEventListener('pointermove', move);
    grip.addEventListener('pointerup', () => grip.removeEventListener('pointermove', move), { once: true });
  });
  document.getElementById('edit-done').addEventListener('click', () => api.send('overlay:edit-done'));
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && document.body.classList.contains('edit')) api.send('overlay:edit-done');
  });

  // ---- wiring
  // Listen first, then ask for the current state: what happens while the page is still
  // starting is held back and applied afterwards, so no message or notice gets lost.
  let ready = false;
  const held = [];
  const on = (channel, fn) => api.on(channel, (p) => (ready ? fn(p) : held.push(() => fn(p))));
  const known = (m) => Boolean(m.id) && messageNodes().some((n) => n.dataset.id === m.id && n.dataset.platform === m.platform);

  on('settings:changed', applyView);
  on('chat:state', setState);
  // (A message that came in while starting can also be among the recent ones: show it once.)
  on('chat:message', (m) => { if (ready || !known(m)) add(m); });
  on('chat:remove', remove);
  on('chat:delivery', ({ id, newId, state: st, reason }) => {
    const n = list.querySelector(`[data-id="${CSS.escape(id)}"]`);
    if (!n) return;
    if (newId) n.dataset.id = newId;
    UI.setDelivery(n, st === 'rejected' ? 'rejected' : '', reason);
    if (st === 'rejected' && Number(n.dataset.fade) > 0) {
      // Keep a refused message readable a while longer when fading is on.
      n.dataset.fade = String(Math.max(Number(n.dataset.fade), 15));
      scheduleFade(n, Date.now());
    }
  });
  on('chat:held', ({ id, state: st, by }) => {
    const n = list.querySelector(`[data-id="${CSS.escape(id)}"]`);
    if (!n) return;
    // Allowed: Twitch now sends it to chat like any other message, which shows it normally.
    if (st === 'approved') {
      dropKeeping([n]);
      settle();
      updateWaiting();
      return;
    }
    const reason = n.querySelector('.held-note')?.dataset.reason || '';
    UI.setHeld(n, { reason, state: st, by });
    // Keep the decision readable a while when fading is on.
    if (Number(n.dataset.fade) > 0) n.dataset.fade = String(Math.max(Number(n.dataset.fade), 15));
    scheduleFade(n, Date.now());
  });
  on('chat:avatar', ({ platform, login, url }) => {
    for (const img of list.querySelectorAll(`.msg[data-platform="${CSS.escape(platform)}"][data-login="${CSS.escape(login)}"] img.avatar`)) {
      img.src = url;
      img.classList.remove('empty');
    }
  });
  on('overlay:edit-mode', setEdit);
  on('overlay:scroll', (p) => scrollHistory(p || {}));
  on('overlay:history', setPeek);
  on('overlay:reply-mode', ({ active }) => {
    document.body.classList.toggle('reply-mode', active);
    if (!active) {
      for (const n of list.querySelectorAll('.reply-target')) n.classList.remove('reply-target');
      setBack(false);
      // Restart the fade clock so messages don't vanish the instant the box closes.
      for (const n of messageNodes()) if (!n.classList.contains('faded')) scheduleFade(n, Date.now());
      settle();
    }
  });
  on('overlay:reply-target', (id) => {
    for (const n of list.querySelectorAll('.reply-target')) n.classList.remove('reply-target');
    const n = id ? list.querySelector(`[data-id="${CSS.escape(id)}"]`) : null;
    if (n) {
      n.classList.add('reply-target');
      n.classList.remove('faded');
    }
    settle();
  });

  await api.listening();
  const init = await api.invoke('app:init');
  strings = init.strings;
  state = init.state;
  applyView(init);
  setEdit(init.editMode);
  for (const m of init.recent) add(m, false);
  setState(init.state);
  for (const apply of held.splice(0)) apply();
  ready = true;
})();
