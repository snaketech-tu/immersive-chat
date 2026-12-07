'use strict';

(function () {
  const $ = (id) => document.getElementById(id);
  const panel = $('panel');
  const input = $('input');
  const count = $('count');
  const suggestBox = $('suggest');
  const foot = $('foot');
  const picker = $('picker');
  const pickerBtn = $('picker-btn');
  const sendBtn = $('send-btn');
  const pickerSearch = $('picker-search');
  const tabsBox = $('tabs');
  const grid = $('grid');
  const replyBar = $('reply-to');
  const notice = $('notice');
  const noticeText = $('notice-text');
  const noticeAction = $('notice-action');

  let state = { canSend: false, user: null };
  let strings = { de: {} };
  let t = (k) => k;
  // The platform the next message goes to. It stays as chosen until the box is used for another one.
  let platform = 'twitch';
  let noticeTab = 'twitch'; // the settings tab the notice button opens
  let sendingTimer = null;
  let emotes = [];
  let emoji = [];
  let emotesLoaded = false;
  let targets = [];
  let replyIndex = -1; // index into targets, -1 = no reply
  const history = [];
  let historyIndex = -1;
  let completion = null; // { start, end, items, index }
  let suggestions = [];
  let activeTab = 'all';
  let gridItems = [];
  let gridSel = 0;
  let sending = false;
  let held = []; // messages AutoMod holds back, oldest first
  const HELD_SHOWN = 3;

  // ------------------------------------------------------------------ sizing
  const reportSize = () => api.send('reply:resize', Math.ceil(panel.getBoundingClientRect().height) + 8);
  new ResizeObserver(reportSize).observe(panel);

  // ------------------------------------------------------------------ platforms
  // The platforms the box can write to, in the order of the buttons in the head.
  const SENDABLE = ['twitch', 'youtube', 'discord'];
  const PLATFORM_NAME = { twitch: 'Twitch', youtube: 'YouTube', discord: 'Discord' };

  /** The platforms to offer: the ones that are switched on, else Twitch (whose notices explain what is missing). */
  function sendable() {
    const p = state.platforms || {};
    // Discord can only be written to through a bot; without one it is read-only (Streamkit).
    const on = SENDABLE.filter((id) => p[id] && p[id].state !== 'off' && (id !== 'discord' || state.discord?.bot));
    return on.length ? on : ['twitch'];
  }

  const limitFor = (pf) => state.maxLength?.[pf] || ({ youtube: 200, discord: 2000 })[pf] || 500;
  const usable = (m) => sendable().includes(m.platform);

  function setPlatform(pf) {
    if (!sendable().includes(pf)) pf = sendable()[0];
    const changed = pf !== platform;
    platform = pf;
    const target = targets[replyIndex];
    if (target && target.platform !== pf) setReplyIndex(-1);
    if (!changed) return;
    completion = null;
    applyState(state);
    warmUp();
    if (!picker.hidden) {
      pickTab();
      renderTabs();
      renderGrid();
    }
    renderSuggestions();
  }

  /** YouTube sends through its chat page: have it loaded by the time the message is written. */
  function warmUp() {
    if (platform === 'youtube' && canSend('youtube')) api.send('reply:prewarm');
  }

  function cyclePlatform(dir) {
    const list = sendable();
    if (list.length < 2) return;
    const i = list.indexOf(platform);
    setPlatform(list[(i + dir + list.length) % list.length]);
  }

  function renderPlatforms(list) {
    const box = $('head-platforms');
    const p = state.platforms || {};
    box.replaceChildren();
    box.hidden = list.length === 1 && list[0] === 'twitch' && !state.twitchChannel;
    box.classList.toggle('several', list.length > 1);
    for (const id of list) {
      const b = UI.el('button', `pfpill${id === platform ? ' active' : ''}`);
      b.type = 'button';
      b.tabIndex = -1;
      const st = p[id]?.state;
      b.appendChild(UI.el('span', `dot ${st === 'connected' ? 'ok' : st === 'error' ? 'bad' : 'wait'}`));
      if (list.length > 1) b.appendChild(UI.el('span', `pf pf-icon-${id}`));
      const label = id === 'twitch' && state.twitchChannel ? `#${state.twitchChannel}` : id === 'discord' && state.discord?.channel ? `#${state.discord.channel}` : PLATFORM_NAME[id];
      b.appendChild(UI.el('span', 'label', label));
      b.title = list.length > 1 ? `${PLATFORM_NAME[id]} (${t('key.ctrl')}+Tab)` : PLATFORM_NAME[id];
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => {
        setPlatform(id);
        input.focus();
      });
      box.appendChild(b);
    }
  }

  // ------------------------------------------------------------------ search
  function matchByName(list, q, key = 'name', limit = 60) {
    q = q.toLowerCase();
    const pre = [], sub = [];
    for (const item of list) {
      const n = item[key].toLowerCase();
      if (n.startsWith(q)) pre.push(item);
      else if (q && n.includes(q)) sub.push(item);
    }
    const byLen = (a, b) => a[key].length - b[key].length;
    return pre.sort(byLen).concat(sub.sort(byLen)).slice(0, limit);
  }

  /** Candidates for the word being typed: emotes, :emoji: shortcodes or @chatters. */
  function candidatesFor(word) {
    if (word.startsWith(':') && word.length >= 2) {
      return matchByName(emoji, word.slice(1), 'name', 30).map((e) => ({ kind: 'emoji', label: `:${e.name}:`, insert: e.char, char: e.char }));
    }
    if (word.startsWith('@') && word.length >= 2) {
      const names = [...new Map(targets.filter((m) => m.platform === platform).map((m) => [m.login, m])).values()];
      return matchByName(names, word.slice(1), 'login', 10).map((m) => ({ kind: 'user', label: `@${m.displayName}`, insert: `@${m.displayName}` }));
    }
    // Twitch, 7TV, BTTV and FFZ emotes only work in Twitch chat.
    if (word.length >= 2 && platform === 'twitch') {
      return matchByName(emotes, word, 'name', 30).map((e) => ({ kind: 'emote', label: e.name, insert: e.name, url: e.url, url2x: e.url2x }));
    }
    return [];
  }

  function currentWord() {
    const pos = input.selectionStart ?? input.value.length;
    const before = input.value.slice(0, pos);
    const start = before.search(/\S+$/);
    if (start === -1) return { start: pos, end: pos, word: '' };
    return { start, end: pos, word: before.slice(start) };
  }

  // ------------------------------------------------------------------ input helpers
  function replaceRange(start, end, text) {
    const v = input.value;
    const after = v.slice(end);
    const needsSpace = !after.startsWith(' ');
    input.value = v.slice(0, start) + text + (needsSpace ? ' ' : '') + after;
    const caret = start + text.length + 1;
    input.setSelectionRange(caret, caret);
    updateCount();
  }

  function insertAtCaret(text) {
    const s = input.selectionStart ?? input.value.length;
    const e = input.selectionEnd ?? s;
    const before = input.value.slice(0, s);
    const prefix = before && !/\s$/.test(before) ? ' ' : '';
    replaceRange(s, e, prefix + text);
    input.focus();
    renderSuggestions();
  }

  function updateCount() {
    const maxLength = limitFor(platform);
    let n = Array.from(input.value).length;
    // YouTube has no reply threads: a reply goes out as "@Name text", and that counts too.
    const target = targets[replyIndex];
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
  function renderSuggestions() {
    const { word } = currentWord();
    // The picker has its own search: no chips under it, the hints stay.
    suggestions = !picker.hidden ? [] : completion ? completion.items : candidatesFor(word);
    // Keep the old chips while they fade out, so the slot does not flash empty.
    foot.classList.toggle('suggesting', suggestions.length > 0);
    if (!suggestions.length) return;
    const key = suggestions.map((c) => `${c.label} ${c.url || c.char || ''}`).join('\n');
    if (key !== chipsKey) {
      chipsKey = key;
      suggestBox.replaceChildren();
      suggestions.forEach((c) => {
        const b = UI.el('button', 'chip');
        b.type = 'button';
        b.tabIndex = -1;
        if (c.url) {
          const im = UI.img(c.url, c.url2x, c.label);
          im.addEventListener('load', scrollChips); // its width is known only now
          b.appendChild(im);
        } else if (c.char) b.appendChild(UI.el('span', 'emo', c.char));
        b.appendChild(UI.el('span', '', c.label));
        b.addEventListener('mousedown', (e) => e.preventDefault());
        b.addEventListener('click', () => {
          const w = completion ? { start: completion.start, end: completion.end } : currentWord();
          completion = null;
          replaceRange(w.start, w.end, c.insert);
          renderSuggestions();
        });
        suggestBox.appendChild(b);
      });
    }
    [...suggestBox.children].forEach((b, i) => b.classList.toggle('sel', !!completion && completion.index === i));
    scrollChips();
  }

  /** The chips are one row: bring the chosen one into view and fade the edges that hide more. */
  function scrollChips() {
    const sel = suggestBox.querySelector('.chip.sel');
    if (!sel) suggestBox.scrollLeft = 0;
    else if (sel.offsetLeft < suggestBox.scrollLeft + 36) suggestBox.scrollLeft = Math.max(0, sel.offsetLeft - 36);
    else if (sel.offsetLeft + sel.offsetWidth > suggestBox.scrollLeft + suggestBox.clientWidth) suggestBox.scrollLeft = sel.offsetLeft + sel.offsetWidth - suggestBox.clientWidth + 36;
    const { scrollLeft, scrollWidth, clientWidth } = suggestBox;
    suggestBox.classList.toggle('more-left', scrollLeft > 1);
    suggestBox.classList.toggle('more-right', scrollLeft + clientWidth < scrollWidth - 1);
  }

  function tabComplete(backwards) {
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
    const v = input.value;
    input.value = v.slice(0, completion.start) + item.insert + v.slice(completion.end);
    completion.end = completion.start + item.insert.length;
    input.setSelectionRange(completion.end, completion.end);
    updateCount();
    renderSuggestions();
  }

  // ------------------------------------------------------------------ reply target
  function setReplyIndex(i) {
    replyIndex = i;
    const t = targets[i];
    replyBar.hidden = !t;
    if (t) {
      const pf = replyBar.querySelector('.pf');
      pf.className = `pf pf-icon-${t.platform}`;
      pf.hidden = sendable().length < 2;
      replyBar.querySelector('.who').textContent = `@${t.displayName}`;
      const what = replyBar.querySelector('.what');
      what.replaceChildren();
      UI.renderParts(what, t.parts || []);
    }
    api.send('reply:target', t ? t.id : null);
    // Answering a message means writing on its platform.
    if (t && t.platform !== platform) setPlatform(t.platform);
    updateCount();
  }

  /** Step through the messages of all platforms the box can write to. */
  function moveReply(dir) {
    const ok = targets.map((m, i) => (usable(m) ? i : -1)).filter((i) => i !== -1);
    if (!ok.length) return;
    const pos = ok.indexOf(replyIndex);
    if (dir < 0) setReplyIndex(pos === -1 ? ok[ok.length - 1] : ok[Math.max(0, pos - 1)]);
    else setReplyIndex(pos === -1 || pos >= ok.length - 1 ? -1 : ok[pos + 1]);
  }

  // ------------------------------------------------------------------ held by AutoMod
  function renderHeld() {
    const box = $('held');
    const listBox = $('held-list');
    listBox.replaceChildren();
    box.hidden = held.length === 0;
    $('held-title').textContent = `${t('held.title')} (${held.length})`;
    held.slice(0, HELD_SHOWN).forEach((m) => {
      const row = UI.el('div', 'held-row');
      const what = UI.el('span', 'what');
      const who = UI.el('span', 'who', `${m.displayName}: `);
      who.style.color = m.color;
      what.appendChild(who);
      UI.renderParts(what, m.parts || []);
      what.appendChild(UI.el('span', 'why', m.held.reason));
      row.appendChild(what);
      for (const allow of [true, false]) {
        const b = UI.el('button', allow ? 'allow' : 'deny', t(allow ? 'held.allow' : 'held.deny'));
        b.type = 'button';
        b.tabIndex = -1;
        b.addEventListener('mousedown', (e) => e.preventDefault());
        b.addEventListener('click', () => decide(m, allow, row));
        row.appendChild(b);
      }
      listBox.appendChild(row);
    });
    const more = held.length - HELD_SHOWN;
    $('held-more').hidden = more <= 0;
    $('held-more').textContent = more > 0 ? t('held.more', { n: more }) : '';
  }

  async function decide(m, allow, row) {
    if (!m) return;
    for (const b of row?.querySelectorAll('button') || []) b.disabled = true;
    const r = await api.invoke('reply:held-decide', { id: m.id, allow });
    if (!r.ok) {
      showNotice(r.error);
      for (const b of row?.querySelectorAll('button') || []) b.disabled = false;
      return;
    }
    dropHeld(m.id);
  }

  function dropHeld(id) {
    const before = held.length;
    held = held.filter((h) => h.id !== id);
    if (held.length !== before) renderHeld();
  }

  // ------------------------------------------------------------------ notice / state
  /** action: the settings tab ('twitch', 'youtube') a button next to the notice opens, or none. */
  function showNotice(text, { error = true, action = null } = {}) {
    notice.hidden = !text;
    noticeText.textContent = text || '';
    notice.classList.toggle('info', !error);
    noticeAction.hidden = !action;
    if (action) noticeTab = action;
  }

  const canSend = (pf) => (pf === 'youtube' ? !!state.youtube?.canSend : pf === 'discord' ? !!state.discord?.canSend : !!state.canSend);

  function applyState(st) {
    state = st;
    const list = sendable();
    if (!list.includes(platform)) platform = list[0];
    const target = targets[replyIndex];
    if (target && target.platform !== platform) setReplyIndex(-1);
    renderPlatforms(list);
    $('hint-platform').hidden = list.length < 2;
    if (sending) return; // keep the "sending" note until the answer is there
    if (platform === 'youtube') {
      const yt = st.youtube || {};
      const account = (yt.account || '').replace(/^@/, '');
      input.placeholder = account ? t('reply.placeholderYoutube', { account }) : t('reply.placeholderYoutubeAnon');
      if (!yt.loggedIn) showNotice(t('reply.youtubeLogin'), { action: 'youtube' });
      else if (!yt.canSend) showNotice(t('reply.youtubeNoStream'), { error: false });
      else showNotice('');
    } else if (platform === 'discord') {
      const dc = st.discord || {};
      input.placeholder = dc.channel ? t('reply.placeholderDiscord', { channel: dc.channel, bot: dc.bot || '' }) : t('reply.placeholderDiscordAnon');
      if (!dc.bot) showNotice(t('reply.discordSetup'), { action: 'discord' });
      else if (!dc.canSend) showNotice(t('reply.discordOffline'), { error: false, action: st.platforms?.discord?.state === 'error' ? 'discord' : null });
      else showNotice('');
    } else {
      const channel = st.twitchChannel;
      const tw = st.platforms?.twitch || {};
      input.placeholder = channel ? t('reply.placeholder', { channel }) : t('reply.noChannel');
      if (!st.user) showNotice(t('reply.login'), { action: 'twitch' });
      else if (!channel) showNotice(t('reply.noChannel'), { action: 'twitch' });
      else if (tw.state !== 'connected') showNotice(t('reply.connecting', { channel }), { error: false });
      else if (!st.canSend) showNotice(t('reply.readOnly'), { action: 'twitch' });
      // Other platforms are on, but none of them can be written to from here.
      else if (list.length === 1 && st.activeCount > 1) showNotice(t('reply.twitchOnly'), { error: false });
      else showNotice('');
    }
    updateCount();
  }

  function applyLanguage(lang) {
    t = UI.translator(strings, lang);
    noticeAction.textContent = t('reply.openSettings');
    pickerSearch.placeholder = t('reply.search');
    document.querySelectorAll('#hint .h').forEach((n) => { n.textContent = ` ${t(`reply.hint.${n.dataset.k}`)}`; });
    document.querySelectorAll('#hint kbd.ctrl').forEach((n) => { n.textContent = t('key.ctrl'); });
    $('reply-clear').title = t('reply.clearTitle');
    pickerBtn.title = t('reply.pickerTitle');
    sendBtn.title = t('reply.sendTitle');
    document.documentElement.lang = lang;
    UI.setRejectedText(t('delivery.rejected'));
    renderHeld();
    if (state.platforms) applyState(state);
  }
  noticeAction.addEventListener('click', () => api.send('reply:open-settings', { tab: noticeTab }));

  // ------------------------------------------------------------------ picker
  const TABS = [
    { id: 'all', label: 'reply.all', test: () => true },
    { id: 'channel', label: 'reply.channel', test: (e) => e.scope === 'channel' },
    { id: 'twitch', label: 'Twitch', test: (e) => e.provider === 'twitch' },
    { id: '7tv', label: '7TV', test: (e) => e.provider === '7tv' },
    { id: 'bttv', label: 'BTTV', test: (e) => e.provider === 'bttv' },
    { id: 'ffz', label: 'FFZ', test: (e) => e.provider === 'ffz' },
    { id: 'emoji', label: 'Emoji' },
  ];

  const tr = (k, v) => t(k, v);

  /** YouTube only takes emoji (emotes of other services would arrive as plain words). */
  const tabsFor = () => (platform === 'twitch' ? TABS : TABS.filter((x) => x.id === 'emoji'));

  function pickTab() {
    if (platform !== 'twitch' || !emotes.length) activeTab = 'emoji';
    else if (activeTab === 'emoji' && !pickerSearch.value) activeTab = 'all';
  }

  function renderTabs() {
    tabsBox.replaceChildren();
    for (const t of tabsFor()) {
      const n = t.id === 'emoji' ? emoji.length : emotes.filter(t.test).length;
      if (!n && t.id !== 'all' && t.id !== 'emoji') continue;
      const b = UI.el('button', `tab${t.id === activeTab ? ' active' : ''}`);
      b.type = 'button';
      b.tabIndex = -1;
      b.append(t.label.startsWith('reply.') ? tr(t.label) : t.label, UI.el('span', 'n', String(n)));
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => { activeTab = t.id; renderTabs(); renderGrid(); });
      tabsBox.appendChild(b);
    }
  }

  function renderGrid() {
    const q = pickerSearch.value.trim().replace(/^:/, '');
    grid.replaceChildren();
    gridItems = [];
    const addCell = (item, node) => {
      const b = UI.el('button', 'cell');
      b.type = 'button';
      b.tabIndex = -1;
      b.title = item.label;
      b.appendChild(node);
      const idx = gridItems.length;
      b.addEventListener('mousedown', (e) => e.preventDefault());
      b.addEventListener('click', () => choose(idx));
      gridItems.push({ ...item, node: b });
      grid.appendChild(b);
    };
    if (activeTab === 'emoji') {
      const list = q ? matchByName(emoji, q, 'name', 500) : emoji;
      let group = null;
      for (const e of list) {
        if (!q && e.group !== group) {
          group = e.group;
          grid.appendChild(UI.el('div', 'group', group));
        }
        addCell({ label: `:${e.name}:`, insert: e.char }, UI.el('span', 'emo', e.char));
      }
    } else {
      const tab = TABS.find((t) => t.id === activeTab) || TABS[0];
      let list = emotes.filter(tab.test);
      if (q) list = matchByName(list, q, 'name', 400);
      else list = list.slice(0, 400);
      for (const e of list) addCell({ label: e.name, insert: e.name }, UI.img(e.url, e.url2x, e.name));
      if (activeTab === 'all' && q) {
        for (const e of matchByName(emoji, q, 'name', 40)) addCell({ label: `:${e.name}:`, insert: e.char }, UI.el('span', 'emo', e.char));
      }
    }
    if (!gridItems.length) {
      grid.appendChild(UI.el('div', 'empty', emotesLoaded ? tr('reply.nothing') : tr('reply.loading')));
    }
    selectCell(0);
  }

  function selectCell(i) {
    if (!gridItems.length) return;
    gridSel = Math.max(0, Math.min(gridItems.length - 1, i));
    gridItems.forEach((g, k) => g.node.classList.toggle('sel', k === gridSel));
    gridItems[gridSel].node.scrollIntoView({ block: 'nearest' });
  }

  function gridColumns() {
    return Math.max(1, getComputedStyle(grid).gridTemplateColumns.split(' ').length);
  }

  function choose(i) {
    const item = gridItems[i];
    if (!item) return;
    insertAtCaret(item.insert);
  }

  function togglePicker(open = picker.hidden) {
    picker.hidden = !open;
    pickerBtn.classList.toggle('active', open);
    if (open) {
      pickTab();
      renderTabs();
      renderGrid();
      pickerSearch.focus();
      pickerSearch.select();
    } else {
      input.focus();
    }
    renderSuggestions();
  }
  pickerBtn.addEventListener('mousedown', (e) => e.preventDefault());
  pickerBtn.addEventListener('click', () => togglePicker());
  sendBtn.addEventListener('mousedown', (e) => e.preventDefault());
  sendBtn.addEventListener('click', () => submit(false));
  pickerSearch.addEventListener('input', renderGrid);
  pickerSearch.addEventListener('keydown', (e) => {
    const cols = gridColumns();
    if (e.key === 'ArrowRight') { selectCell(gridSel + 1); e.preventDefault(); }
    else if (e.key === 'ArrowLeft') { selectCell(gridSel - 1); e.preventDefault(); }
    else if (e.key === 'ArrowDown') { selectCell(gridSel + cols); e.preventDefault(); }
    else if (e.key === 'ArrowUp') { selectCell(gridSel - cols); e.preventDefault(); }
    else if (e.key === 'Enter') {
      e.preventDefault();
      choose(gridSel);
      if (!e.shiftKey) togglePicker(false); // Shift+Enter: insert and keep picking
      else pickerSearch.focus();
    } else if (e.key === 'Escape' || (e.ctrlKey && e.key.toLowerCase() === 'e')) {
      e.preventDefault();
      e.stopPropagation();
      togglePicker(false);
    } else if (e.key === 'Tab' && e.ctrlKey) {
      e.preventDefault();
      cyclePlatform(e.shiftKey ? -1 : 1);
    } else if (e.key === 'Tab') {
      e.preventDefault();
      const visible = tabsFor().filter((t) => t.id === 'all' || t.id === 'emoji' || emotes.some(t.test || (() => false)));
      const cur = visible.findIndex((t) => t.id === activeTab);
      activeTab = visible[(cur + (e.shiftKey ? -1 : 1) + visible.length) % visible.length].id;
      renderTabs();
      renderGrid();
    }
  });

  async function loadEmotes(force) {
    if (emotesLoaded && !force) return;
    const r = await api.invoke('reply:get-emotes');
    emotes = r.emotes;
    emoji = r.emoji;
    emotesLoaded = emotes.length > 0;
    if (!picker.hidden) { renderTabs(); renderGrid(); }
  }

  // ------------------------------------------------------------------ send / close
  function close(restoreFocus = true) {
    api.send('reply:close', { restoreFocus });
  }

  async function submit(keepOpen) {
    const text = input.value.trim();
    if (!text || sending) return;
    if (!canSend(platform)) {
      applyState(state);
      return;
    }
    sending = true;
    input.disabled = true;
    const target = targets[replyIndex];
    // YouTube may need a few seconds (its chat page loads in the background the first time).
    sendingTimer = setTimeout(() => showNotice(t('reply.sending'), { error: false }), 700);
    const r = await api.invoke('reply:send', { platform, text, replyTo: target && target.platform === platform ? target.id : null }).catch((e) => ({ ok: false, error: String(e) }));
    clearTimeout(sendingTimer);
    sending = false;
    input.disabled = false;
    input.focus();
    if (!r.ok) {
      showNotice(r.error);
      return;
    }
    applyState(state);
    history.push(text);
    if (history.length > 50) history.shift();
    historyIndex = -1;
    input.value = '';
    updateCount();
    completion = null;
    renderSuggestions();
    setReplyIndex(-1);
    if (!keepOpen) close(true);
  }

  input.addEventListener('keydown', (e) => {
    const k = e.key;
    if (k === 'Tab' && e.ctrlKey) {
      e.preventDefault();
      cyclePlatform(e.shiftKey ? -1 : 1);
      return;
    }
    if (k === 'Tab') {
      e.preventDefault();
      tabComplete(e.shiftKey);
      return;
    }
    if (k !== 'Shift') completion = null;
    if (e.altKey && !e.ctrlKey && held.length && (e.code === 'KeyA' || e.code === 'KeyD')) {
      // Decide about the oldest held message (the one Twitch lets expire first).
      e.preventDefault();
      decide(held[0], e.code === 'KeyA', $('held-list').firstElementChild);
    } else if (k === 'Enter') {
      e.preventDefault();
      submit(e.shiftKey);
    } else if (k === 'Escape') {
      e.preventDefault();
      if (!picker.hidden) togglePicker(false);
      else close(true);
    } else if (e.ctrlKey && k.toLowerCase() === 'e') {
      e.preventDefault();
      togglePicker();
    } else if (e.ctrlKey && k === 'ArrowUp') {
      e.preventDefault();
      moveReply(-1);
    } else if (e.ctrlKey && k === 'ArrowDown') {
      e.preventDefault();
      moveReply(1);
    } else if (k === 'ArrowUp' && history.length && (input.value === '' || historyIndex !== -1)) {
      e.preventDefault();
      historyIndex = historyIndex === -1 ? history.length - 1 : Math.max(0, historyIndex - 1);
      input.value = history[historyIndex];
      updateCount();
    } else if (k === 'ArrowDown' && historyIndex !== -1) {
      e.preventDefault();
      historyIndex++;
      if (historyIndex >= history.length) { historyIndex = -1; input.value = ''; }
      else input.value = history[historyIndex];
      updateCount();
    }
  });
  input.addEventListener('input', () => {
    completion = null;
    updateCount();
    renderSuggestions();
  });
  input.addEventListener('click', () => { completion = null; renderSuggestions(); });
  $('reply-clear').addEventListener('click', () => { setReplyIndex(-1); input.focus(); });
  window.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && document.activeElement !== input && document.activeElement !== pickerSearch) close(true);
  });

  // ------------------------------------------------------------------ reading back
  // The overlay never takes the mouse or the keyboard, so the box scrolls it: Page Up/Down
  // a page at a time, Ctrl+Home/End to the oldest or newest message, the wheel over the box.
  // (Not while the emote picker is open: it scrolls itself.)
  window.addEventListener('keydown', (e) => {
    if (!picker.hidden || e.altKey || e.shiftKey) return;
    let p = null;
    if (e.key === 'PageUp' && !e.ctrlKey) p = { page: -1 };
    else if (e.key === 'PageDown' && !e.ctrlKey) p = { page: 1 };
    else if (e.key === 'Home' && e.ctrlKey) p = { to: 'oldest' };
    else if (e.key === 'End' && e.ctrlKey) p = { to: 'newest' };
    if (!p) return;
    e.preventDefault();
    api.send('reply:scroll', p);
  }, true);
  // Wheel steps are added up and sent once per frame, so fast wheels don't flood the app.
  let wheelDy = 0;
  let wheelQueued = false;
  window.addEventListener('wheel', (e) => {
    if (!picker.hidden && picker.contains(e.target)) return;
    if (e.target.closest && e.target.closest('#suggest')) return;
    e.preventDefault();
    // Lines or pages (some mice and settings) become pixels.
    const dy = e.deltaMode === 1 ? e.deltaY * 20 : e.deltaMode === 2 ? e.deltaY * 300 : e.deltaY;
    if (!dy) return;
    wheelDy += dy;
    if (wheelQueued) return;
    wheelQueued = true;
    requestAnimationFrame(() => {
      const sum = wheelDy;
      wheelDy = 0;
      wheelQueued = false;
      if (sum) api.send('reply:scroll', { dy: sum });
    });
  }, { passive: false });

  // ------------------------------------------------------------------ wiring
  api.on('reply:open', (p) => {
    // Replay the short entrance animation every time the box opens.
    panel.classList.remove('enter');
    void panel.offsetWidth;
    panel.classList.add('enter');
    targets = p.targets || [];
    held = p.held || [];
    renderHeld();
    state = p.state;
    setReplyIndex(-1);
    applyState(p.state);
    warmUp();
    if (!picker.hidden) togglePicker(false);
    input.disabled = false;
    input.focus();
    input.select();
    updateCount();
    renderSuggestions();
    loadEmotes();
    reportSize();
  });
  api.on('reply:closed', () => {
    completion = null;
    api.send('reply:target', null);
  });
  api.on('chat:state', applyState);
  api.on('chat:emotes', () => loadEmotes(true));
  api.on('chat:held', ({ id }) => dropHeld(id));
  api.on('chat:message', (m) => {
    if (m.held) {
      if (m.held.state === 'pending' && !held.some((h) => h.id === m.id)) {
        held.push(m);
        if (held.length > 20) held.shift();
        renderHeld();
      }
      return;
    }
    if (m.kind !== 'chat' || m.isSelf || m.self || !m.canReply || !SENDABLE.includes(m.platform)) return;
    targets.push(m);
    if (targets.length > 30) {
      targets.shift();
      if (replyIndex > 0) replyIndex--;
      else if (replyIndex === 0) setReplyIndex(-1);
    }
  });
  api.on('chat:remove', (r) => {
    // Only this platform's messages: clearing YouTube or Kick must not empty the Twitch targets.
    const keep = (t) => (r.platform && t.platform !== r.platform) || !(r.what === 'all' || (r.login && t.login === r.login) || (r.ids && r.ids.includes(t.id)));
    const current = targets[replyIndex];
    targets = targets.filter(keep);
    const heldBefore = held.length;
    held = held.filter(keep);
    if (held.length !== heldBefore) renderHeld();
    setReplyIndex(current ? targets.indexOf(current) : -1);
  });

  api.on('settings:changed', (v) => applyLanguage(v.settings.general.language));
  api.invoke('app:init').then((init) => {
    strings = init.strings;
    state = init.state;
    applyLanguage(init.settings.general.language);
    applyState(init.state);
  });
})();
