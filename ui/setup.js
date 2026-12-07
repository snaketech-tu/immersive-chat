'use strict';

/* First-run setup: language, channel, optional Twitch login, hotkeys, overlay placement. */
(async function () {
  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => [...document.querySelectorAll(sel)];
  const S = window.SETUP_STRINGS;

  const init = await api.invoke('app:init');
  let settings = init.settings;
  let state = init.state;
  let editMode = Boolean(init.editMode);
  let lang = settings.general.language;

  const esc = (v) => String(v).replace(/[&<>"']/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '"': '&quot;', "'": '&#39;' })[c]);
  /** Text as HTML (the tables hold a little markup); values filled in are escaped. */
  const tr = (key, vars = {}) => ((S[lang] && S[lang][key]) || S.en[key] || key).replace(/\{(\w+)\}/g, (m, k) => (vars[k] !== undefined ? esc(vars[k]) : m));

  const STEPS = ['welcome', 'channel', 'login', 'hotkeys', 'overlay', 'done'];
  let step = 0;

  async function save(patch) {
    const r = await api.invoke('settings:update', patch);
    settings = r.settings;
    return r;
  }

  document.addEventListener('click', (e) => {
    const a = e.target.closest('[data-link]');
    if (a) {
      e.preventDefault();
      api.send('open-external', a.dataset.link);
    }
  });

  // ------------------------------------------------------------------ texts
  function translate() {
    for (const node of $$('[data-t]')) node.innerHTML = tr(node.dataset.t);
    for (const node of $$('[data-tp]')) node.placeholder = tr(node.dataset.tp).replace(/<[^>]+>/g, '');
    document.documentElement.lang = lang;
    for (const b of $$('#lang [data-lang]')) b.classList.toggle('active', b.dataset.lang === lang);
    renderHotkeys();
    renderLive();
    renderAuth();
    renderEdit();
    renderNav();
    if (STEPS[step] === 'done') renderSummary();
  }

  /** "Control+Shift+Enter" → <kbd>Strg</kbd>+<kbd>Umschalt</kbd>+<kbd>Enter</kbd> */
  function keysHtml(accel) {
    if (!accel) return `<span class="none">${tr('hotkeys.none')}</span>`;
    const de = lang === 'de';
    return accel.split('+').map((k) => `<kbd>${esc(UI.keyName(k, de))}</kbd>`).join('+');
  }

  function renderHotkeys() {
    for (const node of $$('[data-hk]')) node.innerHTML = keysHtml(settings.hotkeys[node.dataset.hk]);
  }

  // ------------------------------------------------------------------ steps
  function renderNav() {
    const id = STEPS[step];
    $('#dots').replaceChildren(...STEPS.map((_, i) => {
      const li = document.createElement('li');
      li.className = i < step ? 'done' : i === step ? 'current' : '';
      return li;
    }));
    $('#btn-back').hidden = step === 0;
    $('#btn-skip').hidden = id === 'done';
    $('#btn-settings').hidden = id !== 'done';
    const next = id === 'welcome' ? 'nav.start' : id === 'done' ? 'nav.finish' : id === 'login' && !state.user ? 'nav.skipLogin' : 'nav.next';
    $('#btn-next').innerHTML = tr(next);
  }

  function show(i) {
    step = Math.max(0, Math.min(STEPS.length - 1, i));
    for (const s of $$('main > section')) s.hidden = s.dataset.step !== STEPS[step];
    $('main').scrollTop = 0;
    if (STEPS[step] === 'channel') fillChannel();
    if (STEPS[step] === 'login') fillLogin();
    if (STEPS[step] === 'overlay') $('#hide-capture').checked = settings.general.hideFromCapture;
    if (STEPS[step] === 'done') renderSummary();
    renderNav();
    const first = $(`section[data-step="${STEPS[step]}"] input`);
    if (first && STEPS[step] === 'channel') first.focus();
  }

  /** Leaving a step: save what was typed. Returns false to stay on the step. */
  async function leave(id) {
    if (id === 'channel') return saveChannel();
    if (id === 'login') {
      const v = $('#client-id').value.trim();
      if (v !== settings.clientId) await save({ clientId: v });
    }
    if (id === 'overlay' && editMode) api.send('overlay:toggle-edit');
    return true;
  }

  $('#btn-next').addEventListener('click', async () => {
    const id = STEPS[step];
    if (id === 'done') return finish(false);
    if (!(await leave(id))) return;
    show(step + 1);
  });
  $('#btn-back').addEventListener('click', async () => {
    await leave(STEPS[step]);
    show(step - 1);
  });
  $('#btn-skip').addEventListener('click', async () => {
    await leave(STEPS[step]);
    finish(false);
  });
  $('#btn-settings').addEventListener('click', () => finish(true));

  function finish(openSettings) {
    api.invoke('setup:finish', { openSettings });
  }

  // ------------------------------------------------------------------ language
  for (const b of $$('#lang [data-lang]')) {
    b.addEventListener('click', async () => {
      await save({ general: { language: b.dataset.lang } });
      lang = settings.general.language;
      translate();
    });
  }

  // ------------------------------------------------------------------ channel
  /** The read-only platforms in the "more platforms" group. */
  const MORE = ['chzzk', 'soop', 'bilibili'];
  const NAMES = { chzzk: 'CHZZK', soop: 'SOOP', bilibili: 'Bilibili' };

  /** The saved Discord channel as the link Discord copies. */
  const discordLink = () => (settings.discord.channel && settings.discord.guild ? `https://discord.com/channels/${settings.discord.guild}/${settings.discord.channel}` : '');

  function fillChannel() {
    $('#twitch-channel').value = settings.twitch.channel;
    $('#youtube-source').value = settings.youtube.channel;
    $('#kick-channel').value = settings.kick.channel;
    for (const pf of MORE) $(`#${pf}-channel`).value = settings[pf].channel;
    $('#discord-link').value = discordLink();
    // Open the other platforms when one of them is in use.
    if (MORE.some((pf) => settings[pf].channel) || settings.discord.channel) $('#more-sources').open = true;
    $('#channel-error').hidden = true;
  }

  async function saveChannel(warnEmpty = true) {
    const err = $('#channel-error');
    const tw = $('#twitch-channel').value.trim();
    const yt = $('#youtube-source').value.trim();
    const kick = $('#kick-channel').value.trim();
    const patch = {};
    if (tw !== settings.twitch.channel) patch.twitch = { channel: tw };
    if (yt !== settings.youtube.channel) patch.youtube = { channel: yt };
    if (kick !== settings.kick.channel) patch.kick = { channel: kick };
    const more = Object.fromEntries(MORE.map((pf) => [pf, $(`#${pf}-channel`).value.trim()]));
    for (const pf of MORE) if (more[pf] !== settings[pf].channel) patch[pf] = { channel: more[pf] };
    const discord = $('#discord-link').value.trim();
    if (discord !== discordLink()) patch.discord = { channel: discord, guild: '', guildName: '', channelName: '' };
    if (Object.keys(patch).length) await save(patch);
    // The app strips links, # and @; anything else it cannot use comes back empty.
    const bad = (tw && !settings.twitch.channel && tw) || (kick && !settings.kick.channel && kick);
    if (bad) {
      err.innerHTML = tr('channel.invalid', { value: bad });
      err.hidden = false;
      return false;
    }
    // CHZZK wants an ID, Bilibili a room number: what the app cannot read comes back empty.
    const badMore = MORE.find((pf) => more[pf] && !settings[pf].channel);
    if (discord && !(settings.discord.channel && settings.discord.guild)) {
      err.innerHTML = tr('channel.invalidOther', { value: discord, platform: 'Discord' });
      err.hidden = false;
      return false;
    }
    if (badMore) {
      err.innerHTML = tr('channel.invalidOther', { value: more[badMore], platform: NAMES[badMore] });
      err.hidden = false;
      return false;
    }
    $('#twitch-channel').value = settings.twitch.channel;
    $('#kick-channel').value = settings.kick.channel;
    for (const pf of MORE) $(`#${pf}-channel`).value = settings[pf].channel;
    $('#discord-link').value = discordLink();
    const none = !settings.twitch.channel && !settings.youtube.channel && !settings.kick.channel && !MORE.some((pf) => settings[pf].channel) && !settings.discord.channel && !state.user;
    // Warn once about an empty channel; a second click on Next goes on anyway.
    if (none && warnEmpty && err.hidden) {
      err.innerHTML = tr('channel.empty');
      err.hidden = false;
      return false;
    }
    err.hidden = true;
    return true;
  }

  const CHANNEL_FIELDS = ['#twitch-channel', '#youtube-source', '#kick-channel', ...MORE.map((pf) => `#${pf}-channel`), '#discord-link'];
  for (const id of CHANNEL_FIELDS) {
    $(id).addEventListener('input', () => { $('#channel-error').hidden = true; });
    $(id).addEventListener('keydown', (e) => { if (e.key === 'Enter') $('#btn-next').click(); });
  }
  // Connect as soon as a channel is typed, so the chat already shows in the overlay.
  for (const id of CHANNEL_FIELDS) $(id).addEventListener('change', () => saveChannel(false));

  /** One status line under each platform field, from the live connection state. */
  function renderLive() {
    const lines = [
      ['twitch', '#twitch-live', 'channel.live', state.twitchChannel || settings.twitch.channel],
      ['youtube', '#youtube-live', 'channel.yt', settings.youtube.channel],
      ['kick', '#kick-live', 'channel.kick', settings.kick.channel],
      ...MORE.map((pf) => [pf, `#${pf}-live`, `channel.${pf}`, settings[pf].channel]),
      ['discord', '#discord-live', 'channel.discord', settings.discord.channelName ? `#${settings.discord.channelName}` : 'Discord'],
    ];
    for (const [pf, sel, prefix, channel] of lines) {
      const box = $(sel);
      const p = (state.platforms && state.platforms[pf]) || { state: 'off' };
      box.className = 'live';
      if (!channel || p.state === 'off') {
        box.textContent = '';
        continue;
      }
      const key = `${prefix}.${p.state}`;
      box.innerHTML = tr(S.en[key] ? key : `${prefix}.connecting`, { channel, detail: p.detail || '' });
      if (p.state === 'connected') box.classList.add('ok');
      // "No live stream right now" is normal before going live, so it stays grey there.
      if (p.state === 'error' && !['youtube', 'chzzk', 'soop'].includes(pf)) box.classList.add('bad');
    }
  }

  // ------------------------------------------------------------------ Twitch login
  function fillLogin() {
    $('#client-id').value = settings.clientId;
    renderAuth();
  }

  function renderAuth() {
    const user = state.user;
    $('#login-done').hidden = !user;
    $('#login-form').hidden = Boolean(user);
    if (user) {
      let text = tr('login.ok', { login: user.login });
      if (!settings.twitch.channel) text += `<br><span class="hint">${tr('login.ownChannel', { login: user.login })}</span>`;
      $('#login-name').innerHTML = text;
    }
  }

  $('#btn-login').addEventListener('click', async () => {
    const st = $('#auth-status');
    const v = $('#client-id').value.trim();
    if (v !== settings.clientId) await save({ clientId: v });
    if (!settings.clientId) {
      st.className = 'err';
      st.innerHTML = tr('login.needClientId');
      return;
    }
    st.className = '';
    st.textContent = '';
    const r = await api.invoke('auth:start');
    if (!r.ok) {
      st.className = 'err';
      st.textContent = r.error;
      return;
    }
    $('#device-box').hidden = false;
    $('#device-code').textContent = r.userCode;
  });
  $('#btn-cancel-login').addEventListener('click', () => {
    api.send('auth:cancel');
    $('#device-box').hidden = true;
  });
  api.on('auth:status', (s) => {
    $('#device-box').hidden = true;
    const st = $('#auth-status');
    if (s.status !== 'success') {
      st.className = 'err';
      st.textContent = s.message;
    }
  });

  // ------------------------------------------------------------------ overlay
  function renderEdit() {
    const b = $('#btn-edit');
    b.innerHTML = tr(editMode ? 'overlay.stop' : 'overlay.move');
    b.classList.toggle('primary', !editMode);
  }
  $('#btn-edit').addEventListener('click', () => api.send('overlay:toggle-edit'));
  $('#btn-center').addEventListener('click', () => api.send('overlay:center'));
  api.on('overlay:edit-mode', (on) => {
    editMode = on;
    renderEdit();
  });
  $('#hide-capture').addEventListener('change', (e) => save({ general: { hideFromCapture: e.target.checked } }));

  // ------------------------------------------------------------------ summary
  function renderSummary() {
    const items = [];
    const add = (ok, html) => items.push(`<li><span class="mark ${ok ? 'ok' : 'todo'}">${ok ? '✓' : '!'}</span><span>${html}</span></li>`);
    const own = !settings.twitch.channel && state.user;
    if (settings.twitch.channel) add(true, tr('done.channel', { channel: settings.twitch.channel }));
    else if (own) add(true, tr('done.ownChannel', { channel: state.user.login }));
    if (settings.youtube.channel) add(true, tr('done.youtube', { source: settings.youtube.channel }));
    if (settings.kick.channel) add(true, tr('done.kick', { channel: settings.kick.channel }));
    for (const pf of MORE) if (settings[pf].channel) add(true, tr('done.more', { platform: NAMES[pf], channel: settings[pf].channel }));
    if (!settings.twitch.channel && !own && !settings.youtube.channel && !settings.kick.channel && !MORE.some((pf) => settings[pf].channel)) add(false, tr('done.noChannel'));
    if (state.user) add(true, tr('done.loggedIn', { login: state.user.login }).replace('{keys}', keysHtml(settings.hotkeys.reply)));
    else add(false, tr('done.readOnly'));
    add(true, tr('done.edit').replace('{keys}', keysHtml(settings.hotkeys.editMode)));
    add(settings.general.hideFromCapture, tr(settings.general.hideFromCapture ? 'done.capture' : 'done.captureOff'));
    $('#summary').innerHTML = items.join('');
  }

  // ------------------------------------------------------------------ live updates
  api.on('chat:state', (st) => {
    state = st;
    renderLive();
    renderAuth();
    renderNav();
    if (STEPS[step] === 'done') renderSummary();
  });
  api.on('settings:changed', (v) => {
    settings = v.settings;
    if (settings.general.language !== lang) {
      lang = settings.general.language;
      translate();
    } else renderHotkeys();
  });

  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape' && !$('#device-box').hidden) $('#btn-cancel-login').click();
  });

  translate();
  show(0);
})();
