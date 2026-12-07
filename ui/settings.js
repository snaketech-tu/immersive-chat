'use strict';

(async function () {
  const $ = (sel) => document.querySelector(sel);
  const $$ = (sel) => [...document.querySelectorAll(sel)];
  const S = window.SETTINGS_STRINGS;

  const init = await api.invoke('app:init');
  let settings = init.settings;
  let state = init.state;
  const builtIn = init.themes.builtIn;
  const FIELDS = init.themes.fields;
  let lang = settings.general.language;

  /** Static texts: German is written in settings.html, every other language comes from the tables. */
  const pageText = (key, de) => (lang === 'de' ? de : (S[lang] && S[lang][key]) || S.en[key] || de);
  const js = (key, vars = {}) => ((S[lang] && S[lang][key]) || S.en[key] || key).replace(/\{(\w+)\}/g, (m, k) => (vars[k] !== undefined ? String(vars[k]) : m));

  // ------------------------------------------------------------------ i18n for static HTML
  function translatePage() {
    for (const node of $$('[data-t]')) {
      if (node.dataset.de === undefined) node.dataset.de = node.innerHTML;
      node.innerHTML = pageText(node.dataset.t, node.dataset.de);
    }
    for (const node of $$('[data-tp]')) {
      if (node.dataset.dePh === undefined) node.dataset.dePh = node.placeholder;
      node.placeholder = pageText(node.dataset.tp, node.dataset.dePh);
    }
    for (const node of $$('kbd[data-key]')) node.textContent = pretty(node.dataset.key);
    document.documentElement.lang = lang;
  }

  document.addEventListener('click', (e) => {
    const a = e.target.closest('[data-link]');
    if (a) {
      e.preventDefault();
      api.send('open-external', a.dataset.link);
    }
  });

  // ------------------------------------------------------------------ tabs
  // The top bar holds the pages; the platforms page has its own row of sources.
  const SOURCES = ['twitch', 'youtube', 'kick', 'chzzk', 'soop', 'bilibili', 'discord', 'custom'];
  let lastSource = 'twitch';
  function showTab(id) {
    if (!document.getElementById(`tab-${id}`)) id = 'general';
    const isSource = SOURCES.includes(id);
    if (isSource) lastSource = id;
    for (const b of $$('#nav [data-tab]')) b.classList.toggle('active', b.dataset.tab === id || (isSource && !!b.dataset.for));
    for (const b of $$('#source-bar [data-tab]')) b.classList.toggle('active', b.dataset.tab === id);
    $('#sources').hidden = !isSource;
    for (const s of $$('main > section')) s.hidden = s.id !== `tab-${id}`;
    $('main').scrollTop = 0;
    if (id === 'help') refreshDiagnostics();
    if (id === 'themes') renderPreview();
    if (id === 'discord' && !discordLoaded && state.discord?.bot) loadDiscordChannels();
  }
  for (const b of $$('#nav [data-tab]')) b.addEventListener('click', () => showTab(b.dataset.for ? lastSource : b.dataset.tab));
  for (const b of $$('#source-bar [data-tab]')) b.addEventListener('click', () => showTab(b.dataset.tab));
  api.on('settings:tab', showTab);

  // ------------------------------------------------------------------ generic bindings
  const get = (obj, path) => path.split('.').reduce((o, k) => (o == null ? o : o[k]), obj);
  const patchFor = (path, value) => path.split('.').reduceRight((acc, k) => ({ [k]: acc }), value);

  async function save(patch) {
    const r = await api.invoke('settings:update', patch);
    settings = r.settings;
    if (r.hotkeyErrors?.length) {
      const el = $('#hotkey-error');
      el.hidden = false;
      el.textContent = js('js.hotkeyBusy', { keys: r.hotkeyErrors.map((h) => h.accel).join(', ') });
    } else if (patch.hotkeys) $('#hotkey-error').hidden = true;
    return r;
  }

  function fill() {
    for (const input of $$('[data-s]')) {
      const v = get(settings, input.dataset.s);
      if (input.type === 'checkbox') input.checked = Boolean(v);
      else if (input.hasAttribute('data-list')) {
        if (document.activeElement !== input) input.value = (v || []).join(', ');
      } else if (document.activeElement !== input) input.value = v ?? '';
      const out = input.parentElement.querySelector('output');
      if (out) out.textContent = `${Math.round(Number(v) * 100)} %`;
    }
    for (const input of $$('[data-hotkey]')) input.value = pretty(settings.hotkeys[input.dataset.hotkey]) || '—';
  }

  for (const input of $$('[data-s]')) {
    const path = input.dataset.s;
    const commit = () => {
      let value;
      if (input.type === 'checkbox') value = input.checked;
      else if (input.type === 'number' || input.type === 'range') value = Number(input.value);
      else value = input.value;
      save(patchFor(path, value)).then(() => {
        if (path === 'general.language') {
          lang = settings.general.language;
          translatePage();
          renderAll();
        }
        fill();
      });
    };
    if (input.type === 'range') {
      let timer = null;
      input.addEventListener('input', () => {
        const out = input.parentElement.querySelector('output');
        if (out) out.textContent = `${Math.round(Number(input.value) * 100)} %`;
        clearTimeout(timer);
        timer = setTimeout(commit, 120);
      });
    } else if (input.tagName === 'INPUT' && (input.type === 'text' || input.type === 'url' || input.type === 'number')) {
      input.addEventListener('change', commit);
      input.addEventListener('keydown', (e) => { if (e.key === 'Enter') input.blur(); });
    } else input.addEventListener('change', commit);
  }

  // ------------------------------------------------------------------ overlay buttons
  $('#btn-edit').addEventListener('click', () => api.send('overlay:toggle-edit'));
  $('#btn-center').addEventListener('click', () => api.send('overlay:center'));
  $('#btn-reset').addEventListener('click', () => api.send('overlay:reset-position'));
  api.on('overlay:edit-mode', (on) => $('#btn-edit').classList.toggle('active', on));

  // ------------------------------------------------------------------ hotkeys recorder
  const KEY_NAMES = { ' ': 'Space', ArrowUp: 'Up', ArrowDown: 'Down', ArrowLeft: 'Left', ArrowRight: 'Right', Enter: 'Enter', Escape: 'Escape', Tab: 'Tab', Backspace: 'Backspace', Insert: 'Insert', Home: 'Home', End: 'End', PageUp: 'PageUp', PageDown: 'PageDown', '+': 'Plus' };
  function pretty(accel) {
    if (!accel) return '';
    const de = lang === 'de';
    return accel.split('+').map((k) => UI.keyName(k, de)).join(' + ');
  }
  function accelFrom(e) {
    const mods = [];
    if (e.ctrlKey) mods.push('Control');
    if (e.altKey) mods.push('Alt');
    if (e.shiftKey) mods.push('Shift');
    if (e.metaKey) mods.push('Super');
    let key = null;
    if (/^Key[A-Z]$/.test(e.code)) key = e.code.slice(3);
    else if (/^Digit\d$/.test(e.code)) key = e.code.slice(5);
    else if (/^F\d{1,2}$/.test(e.key)) key = e.key;
    else if (/^Numpad\d$/.test(e.code)) key = `num${e.code.slice(6)}`;
    else if (KEY_NAMES[e.key]) key = KEY_NAMES[e.key];
    if (!key) return null;
    // Without a modifier only F-keys are allowed (Ghost Chat rule: Ctrl, Alt or Shift + key).
    if (!mods.length && !/^F\d+$/.test(key)) return null;
    return [...mods, key].join('+');
  }
  for (const input of $$('[data-hotkey]')) {
    input.addEventListener('focus', () => {
      api.send('hotkeys:suspend', true);
      input.classList.add('recording');
      input.value = js('js.recording');
    });
    input.addEventListener('blur', () => {
      input.classList.remove('recording');
      api.send('hotkeys:suspend', false);
      fill();
    });
    input.addEventListener('keydown', (e) => {
      e.preventDefault();
      if (e.key === 'Escape') return input.blur();
      if (e.key === 'Delete' || e.key === 'Backspace') {
        save({ hotkeys: { [input.dataset.hotkey]: '' } }).then(() => input.blur());
        return;
      }
      const accel = accelFrom(e);
      if (!accel) return;
      save({ hotkeys: { [input.dataset.hotkey]: accel } }).then(() => input.blur());
    });
  }

  // ------------------------------------------------------------------ Twitch login
  function renderAuth() {
    const user = state.user;
    $('#btn-logout').hidden = !user;
    $('#btn-login').hidden = Boolean(user);
    const st = $('#auth-status');
    st.className = user ? 'ok' : '';
    st.textContent = user ? js('js.loggedIn', { login: user.login }) : js('js.loggedOut');
  }
  $('#btn-login').addEventListener('click', async () => {
    const input = $('[data-s="clientId"]');
    if (input.value.trim() !== settings.clientId) await save({ clientId: input.value.trim() });
    const st = $('#auth-status');
    if (!settings.clientId) {
      st.className = 'err';
      st.textContent = js('js.needClientId');
      return;
    }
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
  $('#btn-logout').addEventListener('click', () => api.send('auth:logout'));
  api.on('auth:status', (s) => {
    $('#device-box').hidden = true;
    const st = $('#auth-status');
    if (s.status === 'success') {
      st.className = 'ok';
      st.textContent = js('js.loginOk', { login: s.login });
    } else {
      st.className = 'err';
      st.textContent = s.message;
    }
  });

  // ------------------------------------------------------------------ YouTube login (to reply)
  let ytWaiting = false;
  function renderYoutubeAuth() {
    const yt = state.youtube || {};
    if (yt.loggedIn) ytWaiting = false;
    $('#btn-yt-logout').hidden = !yt.loggedIn;
    $('#btn-yt-login').hidden = Boolean(yt.loggedIn);
    const st = $('#yt-auth-status');
    const account = (yt.account || '').replace(/^@/, '');
    st.className = yt.loggedIn ? 'ok' : '';
    if (yt.loggedIn) st.textContent = account ? js('js.ytLoggedIn', { account }) : js('js.ytLoggedInAnon');
    else st.textContent = ytWaiting ? js('js.ytWaiting') : js('js.loggedOut');
  }
  $('#btn-yt-login').addEventListener('click', async () => {
    const r = await api.invoke('youtube:login');
    const st = $('#yt-auth-status');
    if (!r.ok) {
      st.className = 'err';
      st.textContent = r.error;
      return;
    }
    ytWaiting = true;
    renderYoutubeAuth();
  });
  $('#btn-yt-logout').addEventListener('click', () => api.invoke('youtube:logout'));
  api.on('youtube:login', () => {
    ytWaiting = false;
    renderYoutubeAuth();
  });

  // ------------------------------------------------------------------ Discord bot and channel
  let discordLoaded = false;
  let linkSaving = false;
  let discordChannels = [];
  function renderDiscord() {
    const d = state.discord || {};
    const has = Boolean(d.bot);
    for (const el of $$('.discord-setup')) el.hidden = has;
    $('#btn-discord-connect').hidden = has;
    $('#btn-discord-invite').hidden = !has;
    $('#btn-discord-remove').hidden = !has;
    const st = $('#discord-status');
    if (has || !st.classList.contains('err')) {
      st.className = has ? 'ok' : '';
      st.textContent = has ? js('js.discordBot', { bot: d.bot }) : '';
    }
    const warn = $('#discord-intent');
    warn.hidden = !has || d.intent !== false;
    if (!warn.hidden) {
      warn.className = 'hint error';
      warn.innerHTML = '';
      warn.append(js('js.discordIntent'), ' ');
      const a = document.createElement('a');
      a.href = '#';
      a.dataset.link = `https://discord.com/developers/applications/${encodeURIComponent(d.appId || '')}/bot`;
      a.textContent = js('js.discordOpenPortal');
      warn.append(a);
    }
    for (const el of $$('.discord-bot-only')) el.hidden = !has;
    const link = $('#discord-link');
    const d2 = settings.discord;
    // Keep a link the app could not read in the field, next to its error, so it can be fixed.
    if (document.activeElement !== link && !linkSaving && $('#discord-link-status').hidden) link.value = d2.channel && d2.guild ? `https://discord.com/channels/${d2.guild}/${d2.channel}` : '';
    renderDiscordChannels();
  }
  $('#discord-link').addEventListener('keydown', (e) => { if (e.key === 'Enter') e.target.blur(); });
  $('#discord-link').addEventListener('change', async (e) => {
    const raw = e.target.value.trim();
    // With a bot, the channel list already knows the names of the linked channel.
    const ids = raw.match(/\/(\d+)\/(\d+)(?:[/?#]|$)/);
    const known = ids && discordChannels.find((c) => c.guild === ids[1] && c.id === ids[2]);
    linkSaving = true;
    await save({ discord: { channel: raw, guild: '', guildName: known ? known.guildName : '', channelName: known ? known.name : '' } }).finally(() => { linkSaving = false; });
    const st = $('#discord-link-status');
    // Only a full channel link (server and channel) works without a bot.
    st.hidden = !(raw && !(settings.discord.channel && settings.discord.guild));
    st.className = 'hint indent error';
    st.textContent = js('js.discordBadLink');
    if (st.hidden) renderDiscord();
  });
  function renderDiscordChannels() {
    const sel = $('#discord-channel');
    const cur = settings.discord.channel;
    sel.replaceChildren();
    const none = new Option(state.discord?.bot ? js('js.discordPick') : js('js.discordNoBot'), '');
    sel.append(none);
    const list = [...discordChannels];
    // Keep the saved channel in the list before the list has loaded (or when the bot left).
    if (cur && !list.some((c) => c.id === cur)) list.unshift({ id: cur, name: settings.discord.channelName || cur, guild: settings.discord.guild, guildName: settings.discord.guildName || '?' });
    const groups = new Map();
    for (const c of list) {
      if (!groups.has(c.guild)) {
        const g = document.createElement('optgroup');
        g.label = c.guildName;
        groups.set(c.guild, g);
        sel.append(g);
      }
      groups.get(c.guild).append(new Option(`#${c.name}`, c.id));
    }
    sel.value = cur || '';
    sel.disabled = !state.discord?.bot;
  }
  async function loadDiscordChannels() {
    discordLoaded = true;
    const st = $('#discord-list-status');
    st.className = '';
    st.textContent = js('js.detecting');
    const r = await api.invoke('discord:channels').catch((e) => ({ ok: false, error: String(e) }));
    if (r.discord) state.discord = r.discord;
    if (r.ok) {
      discordChannels = r.channels;
      st.textContent = r.channels.length ? '' : js('js.discordNoServer');
      st.className = r.channels.length ? '' : 'error';
    } else {
      st.className = 'error';
      st.textContent = r.error;
    }
    renderDiscord();
  }
  $('#btn-discord-connect').addEventListener('click', async () => {
    const input = $('#discord-token');
    const st = $('#discord-status');
    st.className = '';
    st.textContent = js('js.detecting');
    const r = await api.invoke('discord:set-token', input.value).catch((e) => ({ ok: false, error: String(e) }));
    if (!r.ok) {
      st.className = 'err';
      st.textContent = r.error;
      return;
    }
    input.value = '';
    state.discord = r.discord;
    renderDiscord();
    loadDiscordChannels();
  });
  $('#discord-token').addEventListener('keydown', (e) => { if (e.key === 'Enter') $('#btn-discord-connect').click(); });
  $('#btn-discord-invite').addEventListener('click', () => {
    if (state.discord?.inviteUrl) api.send('open-external', state.discord.inviteUrl);
  });
  $('#btn-discord-remove').addEventListener('click', async () => {
    const r = await api.invoke('discord:remove');
    if (r.discord) state.discord = r.discord;
    discordChannels = [];
    discordLoaded = false;
    renderDiscord();
  });
  $('#btn-discord-refresh').addEventListener('click', loadDiscordChannels);
  $('#discord-channel').addEventListener('change', async (e) => {
    const c = discordChannels.find((x) => x.id === e.target.value);
    await save({ discord: c ? { channel: c.id, guild: c.guild, guildName: c.guildName, channelName: c.name } : { channel: '', guild: '', guildName: '', channelName: '' } });
    renderDiscord();
  });

  // ------------------------------------------------------------------ YouTube detect
  $('#btn-detect').addEventListener('click', async () => {
    const input = $('[data-s="youtube.channel"]');
    const out = $('#detect-status');
    out.className = '';
    out.textContent = js('js.detecting');
    const r = await api.invoke('youtube:detect', input.value.trim());
    out.textContent = r.ok ? js('js.detected', { id: r.videoId }) : r.error;
    out.className = r.ok ? 'ok' : 'error';
    if (r.ok && input.value.trim() !== settings.youtube.channel) await save({ youtube: { channel: input.value.trim() } });
  });

  // ------------------------------------------------------------------ connection status (status bar and source row)
  function renderStatus() {
    const names = { twitch: 'Twitch', youtube: 'YouTube', kick: 'Kick', chzzk: 'CHZZK', soop: 'SOOP', bilibili: 'Bilibili', discord: 'Discord' };
    const box = $('#nav-status');
    box.replaceChildren();
    for (const [k, p] of Object.entries(state.platforms)) {
      const cls = p.state === 'connected' ? 'ok' : p.state === 'off' ? 'off' : 'bad';
      const label = js(`js.state.${p.state}`);
      const tip = p.state === 'error' && p.detail ? `${names[k]}: ${label} (${p.detail})` : `${names[k]}: ${label}`;
      const dot = $(`#source-bar .sdot[data-pf="${k}"]`);
      if (dot) {
        dot.className = `sdot ${cls}`;
        dot.closest('button').title = tip;
      }
      if (p.state === 'off') continue;
      const item = document.createElement('span');
      item.className = `st ${cls}`;
      item.title = tip;
      const icon = document.createElement('span');
      icon.className = `dot pf-icon-${k}`;
      const name = document.createElement('span');
      name.textContent = names[k];
      item.append(icon, name);
      box.appendChild(item);
    }
  }

  // ------------------------------------------------------------------ themes
  const allThemes = () => [...builtIn, ...settings.themes];
  const activeTheme = () => allThemes().find((t) => t.id === settings.theme) || builtIn[0];

  function renderThemeSelect() {
    const sel = $('#theme-select');
    sel.replaceChildren();
    for (const t of allThemes()) {
      const o = document.createElement('option');
      o.value = t.id;
      o.textContent = t.builtIn ? `${t.name} ★` : t.name;
      sel.appendChild(o);
    }
    sel.value = activeTheme().id;
    const ro = activeTheme().builtIn;
    $('#btn-theme-delete').disabled = ro;
    $('#theme-ro').hidden = !ro;
    disarmDelete();
  }

  function themeStatus(text) {
    const el = $('#theme-status');
    el.textContent = text || '';
    el.hidden = !text;
  }
  const rustText = (key, vars = {}) => ((init.strings[lang] || init.strings.en)[key] || key).replace(/\{(\w+)\}/g, (m, k) => (vars[k] !== undefined ? String(vars[k]) : m));
  $('#theme-select').addEventListener('change', async (e) => {
    await save({ theme: e.target.value });
    renderThemes();
  });

  async function saveTheme(changes) {
    const t = activeTheme();
    if (t.builtIn) return;
    const themes = settings.themes.map((x) => (x.id === t.id ? { ...x, ...changes } : x));
    await save({ themes });
    renderPreview();
    renderGallery();
  }

  $('#btn-duplicate').addEventListener('click', async () => {
    const src = activeTheme();
    if (settings.themes.length >= init.themes.max) {
      themeStatus(rustText('theme.tooMany', { max: init.themes.max }));
      return;
    }
    themeStatus('');
    const copy = { ...src, id: `custom-${Date.now().toString(36)}`, name: `${src.name} (${js('js.copy')})`, builtIn: false };
    await save({ themes: [...settings.themes, copy], theme: copy.id });
    renderThemes();
  });
  // Deleting asks on the button itself: the first click turns it into "Delete theme …?",
  // the second one within a few seconds deletes. (Browser dialogs look foreign in the app.)
  let armedFor = null;
  let armedTimer = null;
  function disarmDelete() {
    clearTimeout(armedTimer);
    armedFor = null;
    const b = $('#btn-theme-delete');
    b.classList.remove('danger');
    b.innerHTML = pageText(b.dataset.t, b.dataset.de || b.innerHTML);
  }
  $('#btn-theme-delete').addEventListener('click', async () => {
    const t = activeTheme();
    if (t.builtIn) return;
    if (armedFor !== t.id) {
      disarmDelete();
      armedFor = t.id;
      const b = $('#btn-theme-delete');
      b.textContent = js('js.deleteConfirm', { name: t.name });
      b.classList.add('danger');
      armedTimer = setTimeout(disarmDelete, 4000);
      return;
    }
    themeStatus('');
    await save({ themes: settings.themes.filter((x) => x.id !== t.id), theme: 'default' });
    renderThemes();
  });
  $('#btn-export').addEventListener('click', async () => {
    try {
      await api.invoke('theme:export', activeTheme().id);
      themeStatus('');
    } catch (e) {
      themeStatus(String(e));
    }
  });
  $('#btn-import').addEventListener('click', async () => {
    const r = await api.invoke('theme:import');
    if (r.ok) {
      settings = r.settings;
      themeStatus('');
      renderThemes();
    } else if (r.error) themeStatus(r.error);
  });

  // colour helpers: the editor shows a colour picker + alpha slider for rgba() values
  function parseColor(c) {
    let m = /^#([0-9a-f]{6})([0-9a-f]{2})?$/i.exec(c);
    if (m) return { hex: `#${m[1]}`, a: m[2] ? parseInt(m[2], 16) / 255 : 1 };
    m = /^#([0-9a-f])([0-9a-f])([0-9a-f])$/i.exec(c);
    if (m) return { hex: `#${m[1]}${m[1]}${m[2]}${m[2]}${m[3]}${m[3]}`, a: 1 };
    m = /^rgba?\(\s*(\d+)\s*,\s*(\d+)\s*,\s*(\d+)\s*(?:,\s*([\d.]+)\s*)?\)$/i.exec(c);
    if (m) {
      const h = (n) => Number(n).toString(16).padStart(2, '0');
      return { hex: `#${h(m[1])}${h(m[2])}${h(m[3])}`, a: m[4] !== undefined ? Number(m[4]) : 1 };
    }
    return { hex: '#000000', a: 1 };
  }
  function toRgba(hex, a) {
    const n = parseInt(hex.slice(1), 16);
    return `rgba(${(n >> 16) & 255}, ${(n >> 8) & 255}, ${n & 255}, ${Math.round(a * 100) / 100})`;
  }

  const GROUPS = [
    ['js.typography', ['fontFamily', 'fontSize', 'lineHeight']],
    ['js.message', ['messageBackground', 'messagePadding', 'messageRadius', 'messageSpacing', 'textColor', 'textWeight', 'textShadow', 'topToBottom']],
    ['js.username', ['nameWeight', 'nameColon']],
    ['js.elements', ['badgeSize', 'emoteSize', 'avatars', 'avatarSize']],
    ['js.layout', ['borderColor', 'borderWidth', 'accentBar', 'glow', 'textOutline', 'nameOnOwnLine', 'namePill']],
  ];
  const STEP = { lineHeight: 0.05, textWeight: 100, nameWeight: 100 };

  function renderEditor() {
    const t = activeTheme();
    const box = $('#theme-editor');
    box.replaceChildren();
    box.classList.toggle('readonly', t.builtIn);
    const labels = window.THEME_LABELS[lang] || window.THEME_LABELS.en;

    const nameRow = document.createElement('label');
    nameRow.className = 'field';
    nameRow.innerHTML = '<span></span><input type="text" maxlength="40" />';
    nameRow.querySelector('span').textContent = js('js.themeName');
    const nameInput = nameRow.querySelector('input');
    nameInput.value = t.name;
    nameInput.disabled = t.builtIn;
    nameInput.addEventListener('change', async () => {
      await saveTheme({ name: nameInput.value.trim() || t.name });
      renderThemeSelect();
    });
    box.appendChild(nameRow);

    for (const [title, keys] of GROUPS) {
      const h = document.createElement('h3');
      h.textContent = js(title);
      box.appendChild(h);
      for (const key of keys) {
        const f = FIELDS[key];
        const row = document.createElement('label');
        const span = document.createElement('span');
        span.textContent = labels[key] || key;
        if (f.type === 'boolean') {
          row.className = 'toggle';
          const cb = document.createElement('input');
          cb.type = 'checkbox';
          cb.checked = t[key];
          cb.disabled = t.builtIn;
          cb.addEventListener('change', () => saveTheme({ [key]: cb.checked }));
          row.append(cb, span);
        } else if (f.type === 'number') {
          row.className = 'field';
          const range = document.createElement('input');
          range.type = 'range';
          range.min = f.min;
          range.max = f.max;
          range.step = STEP[key] || 1;
          range.value = t[key];
          range.disabled = t.builtIn;
          const out = document.createElement('output');
          out.textContent = t[key];
          let timer;
          range.addEventListener('input', () => {
            out.textContent = range.value;
            clearTimeout(timer);
            timer = setTimeout(() => saveTheme({ [key]: Number(range.value) }), 120);
          });
          row.append(span, range, out);
        } else if (f.type === 'color') {
          row.className = 'field';
          const c = parseColor(t[key]);
          const picker = document.createElement('input');
          picker.type = 'color';
          picker.value = c.hex;
          picker.disabled = t.builtIn;
          const alpha = document.createElement('input');
          alpha.type = 'range';
          alpha.min = 0;
          alpha.max = 1;
          alpha.step = 0.05;
          alpha.value = c.a;
          alpha.disabled = t.builtIn;
          alpha.title = 'Deckkraft / opacity';
          const out = document.createElement('output');
          out.textContent = `${Math.round(c.a * 100)} %`;
          let timer;
          const commit = () => {
            out.textContent = `${Math.round(Number(alpha.value) * 100)} %`;
            clearTimeout(timer);
            timer = setTimeout(() => saveTheme({ [key]: toRgba(picker.value, Number(alpha.value)) }), 120);
          };
          picker.addEventListener('input', commit);
          alpha.addEventListener('input', commit);
          row.append(span, picker, alpha, out);
        } else {
          row.className = 'field';
          const input = document.createElement('input');
          input.type = 'text';
          input.value = t[key];
          input.disabled = t.builtIn;
          input.setAttribute('list', 'fonts');
          input.addEventListener('change', () => saveTheme({ [key]: input.value }));
          row.append(span, input);
        }
        box.appendChild(row);
      }
    }
    if (!$('#fonts')) {
      const dl = document.createElement('datalist');
      dl.id = 'fonts';
      for (const f of ['Segoe UI', 'Arial', 'Verdana', 'Tahoma', 'Trebuchet MS', 'Consolas', 'Calibri', 'Bahnschrift', 'Georgia', 'Comic Sans MS', 'Impact', 'Inter', 'Roboto']) {
        const o = document.createElement('option');
        o.value = f;
        dl.appendChild(o);
      }
      document.body.appendChild(dl);
    }
  }

  function themeCss(t) {
    return {
      vars: {
        '--font': `'${t.fontFamily}', 'Segoe UI', system-ui, sans-serif`, '--font-size': `${t.fontSize}px`, '--line-height': String(t.lineHeight),
        '--msg-bg': t.messageBackground, '--msg-pad': `${t.messagePadding}px`, '--msg-radius': `${t.messageRadius}px`, '--msg-gap': `${t.messageSpacing}px`,
        '--text': t.textColor, '--text-weight': String(t.textWeight), '--name-weight': String(t.nameWeight),
        '--badge-h': `${t.badgeSize}px`, '--emote-h': `${t.emoteSize}px`, '--avatar': `${t.avatarSize}px`,
        '--msg-border': t.borderColor, '--msg-border-w': `${t.borderWidth}px`,
      },
      classes: {
        'text-shadow': t.textShadow, 'top-to-bottom': t.topToBottom, 'name-colon': t.nameColon, avatars: t.avatars,
        'accent-bar': t.accentBar, glow: t.glow, 'text-outline': t.textOutline, 'name-own-line': t.nameOnOwnLine, 'name-pill': t.namePill,
      },
    };
  }

  const KAPPA = 'https://static-cdn.jtvnw.net/emoticons/v2/25/default/dark/2.0';
  const B = init.sampleBadges || {};
  // Sample messages for the previews, in the current UI language (other languages look up the English text).
  const L = (de, en) => (lang === 'de' ? de : ((S[lang] && S[lang]['js.samples']) || {})[en] || en);
  const SAMPLE = () => [
    { platform: 'twitch', kind: 'chat', id: 's1', login: 'snaketech', displayName: 'SnakeTech', color: '#A970FF', badges: [B.broadcaster || { set: 'broadcaster' }, B.subscriber || { set: 'subscriber' }], parts: [{ type: 'text', text: L('Willkommen im Stream! ', 'Welcome to the stream! ') }, { type: 'emote', name: 'Kappa', url: KAPPA }], timestamp: Date.now() },
    { platform: 'youtube', kind: 'chat', id: 's2', login: 'mia', displayName: 'Mia', color: '#2BA640', badges: [{ set: 'member' }], parts: [{ type: 'text', text: L('Was für ein Clutch 🔥🔥', 'What a clutch 🔥🔥') }], timestamp: Date.now() },
    { platform: 'twitch', kind: 'event', id: 's3', login: 'gamer42', displayName: 'Gamer42', badges: [], system: L('Gamer42 hat für 12 Monate abonniert!', 'Gamer42 subscribed for 12 months!'), parts: [{ type: 'text', text: L('Bester Stream 💜', 'Best stream 💜') }], color: '#FF7F50', timestamp: Date.now() },
    { platform: 'twitch', kind: 'chat', id: 's5', login: 'nightowl', displayName: 'NightOwl', color: '#1E90FF', badges: [B.vip || { set: 'vip' }], parts: [{ type: 'text', text: L('GG, nächste Runde! ', 'GG, next round! ') }, { type: 'emote', name: 'Kappa', url: KAPPA }], timestamp: Date.now() },
    { platform: 'kick', kind: 'chat', id: 's4', login: 'lena', displayName: 'Lena', color: '#53FC18', badges: [{ set: 'moderator' }], parts: [{ type: 'mention', text: '@SnakeTech', login: 'snaketech' }, { type: 'text', text: L(' wann kommt das nächste Video?', ' when is the next video?') }], timestamp: Date.now() },
  ];
  // The gallery cards show two short lines.
  const CARD_SAMPLE = () => [
    { platform: 'twitch', kind: 'chat', id: 'c1', login: 'nightowl', displayName: 'NightOwl', color: '#1E90FF', badges: [B.moderator || { set: 'moderator' }], parts: [{ type: 'text', text: 'GG! ' }, { type: 'emote', name: 'Kappa', url: KAPPA }], timestamp: Date.now() },
    { platform: 'twitch', kind: 'chat', id: 'c2', login: 'snaketech', displayName: 'SnakeTech', color: '#A970FF', badges: [B.broadcaster || { set: 'broadcaster' }], parts: [{ type: 'text', text: L('Danke fürs Zuschauen 💜', 'Thanks for watching 💜') }], timestamp: Date.now() },
  ];

  function sampleAvatar(t, m) {
    return t.avatars ? 'data:image/svg+xml;utf8,' + encodeURIComponent(`<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><rect width="10" height="10" fill="${m.color}"/></svg>`) : '';
  }

  function renderGallery() {
    const box = $('#theme-gallery');
    box.replaceChildren();
    const active = activeTheme().id;
    for (const t of allThemes()) {
      const card = document.createElement('button');
      card.type = 'button';
      card.className = 'theme-card' + (t.id === active ? ' active' : '');
      const stage = document.createElement('div');
      stage.className = 'stage';
      UI.applyTheme(themeCss(t), stage);
      if (t.topToBottom) stage.style.justifyContent = 'flex-start';
      const msgs = t.topToBottom ? [...CARD_SAMPLE()].reverse() : CARD_SAMPLE();
      for (const m of msgs) stage.appendChild(UI.renderMessage({ ...m, avatar: sampleAvatar(t, m) }, {}));
      const label = document.createElement('div');
      label.className = 'label';
      const name = document.createElement('span');
      name.textContent = t.name;
      const kind = document.createElement('small');
      kind.textContent = js(t.builtIn ? 'js.builtIn' : 'js.custom');
      label.append(name, kind);
      card.append(stage, label);
      card.addEventListener('click', async () => {
        if (t.id === activeTheme().id) return;
        await save({ theme: t.id });
        renderThemes();
      });
      box.appendChild(card);
    }
  }

  function renderPreview() {
    const t = activeTheme();
    const css = themeCss(t);
    UI.applyTheme(css, $('#preview'));
    const list = $('#preview-list');
    list.replaceChildren();
    const msgs = t.topToBottom ? [...SAMPLE()].reverse() : SAMPLE();
    for (const m of msgs) {
      const node = UI.renderMessage({ ...m, avatar: sampleAvatar(t, m) }, { timestamps: settings.general.showTimestamps, platformIcon: settings.general.showPlatformIcons });
      list.appendChild(node);
    }
  }

  function renderThemes() {
    renderThemeSelect();
    renderGallery();
    renderEditor();
    renderPreview();
  }

  // ------------------------------------------------------------------ help
  async function refreshDiagnostics() {
    $('#diag').textContent = await api.invoke('diagnostics:get');
    $('#config-path').textContent = init.configPath;
  }
  $('#btn-copy-diag').addEventListener('click', async () => {
    await api.invoke('diagnostics:copy');
    const b = $('#btn-copy-diag');
    const old = b.textContent;
    b.textContent = js('js.copied');
    setTimeout(() => { b.textContent = old; }, 1500);
  });
  $('#btn-config').addEventListener('click', () => api.send('open-config-folder'));
  $('#btn-setup').addEventListener('click', () => api.send('setup:open'));
  $('#btn-bug').addEventListener('click', () => {
    const title = $('#bug-title').value.trim();
    let body = `**What happened?**\n${$('#bug-what').value.trim()}\n`;
    const steps = $('#bug-steps').value.trim();
    if (steps) body += `\n**Steps to reproduce**\n${steps}\n`;
    const diagnostics = $('#bug-diag').checked;
    // The link can only carry a short excerpt (Windows limits its length), so the full
    // diagnostics also go to the clipboard, ready to paste into the report.
    if (diagnostics) api.invoke('diagnostics:copy').catch(() => {});
    api.invoke('bug:report', { title, body, diagnostics });
  });

  function renderUpdate(u) {
    const b = $('#update-banner');
    b.hidden = !u;
    if (u) {
      const key = u.installing ? 'js.updating' : u.installable ? 'js.updateInstall' : 'js.update';
      b.textContent = js(key, { version: u.version });
      b.onclick = u.installing ? null : () => api.invoke('update:install').catch(() => {});
    }
  }
  api.on('app:update', renderUpdate);

  // ------------------------------------------------------------------ wiring
  function renderAll() {
    fill();
    renderAuth();
    renderYoutubeAuth();
    renderDiscord();
    renderStatus();
    renderThemes();
    $('#focus-hint').textContent = init.platform === 'win32' ? (init.focusHelper ? js('js.focusOk') : js('js.focusMissing')) : '';
  }

  $('#version').textContent = `v${init.version}`;
  translatePage();
  renderAll();
  renderUpdate(init.update);
  showTab(location.hash.slice(1) || 'general');

  api.on('chat:state', (st) => {
    state = st;
    renderAuth();
    renderYoutubeAuth();
    renderDiscord();
    renderStatus();
  });
  api.on('settings:changed', (v) => {
    settings = v.settings;
    fill();
    renderDiscord();
  });
})();
