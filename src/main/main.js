'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { app, BrowserWindow, globalShortcut, ipcMain, screen, shell, Tray, Menu, nativeImage, safeStorage, dialog, clipboard } = require('electron');
const { Store } = require('./store');
const { AuthManager, startDeviceFlow, pollDeviceToken } = require('./twitch-auth');
const { ChatHub } = require('./chat-hub');
const { checkForUpdate } = require('./updates');
const { prepareSession, webFetch, browserJson } = require('./web-fetch');
const logbuf = require('./logbuf');
const focus = require('./focus');
const { EMOJI, GROUPS } = require('../shared/emoji');
const { BUILT_IN, FIELDS, findTheme, sanitizeTheme, themeToCss } = require('../shared/themes');
const { STRINGS, translate } = require('../shared/i18n');
const { MAX_MESSAGE_LENGTH } = require('./twitch-chat');

const ROOT = path.join(__dirname, '..', '..');
const RENDERER = path.join(__dirname, '..', 'renderer');
const PRELOAD = path.join(__dirname, '..', 'preload', 'preload.js');
const ICON = path.join(ROOT, 'assets', 'icon.png');
const REPO = 'snaketech-tu/immersive-chat';
const REPLY_WIDTH_MIN = 400;

logbuf.install();

if (!app.requestSingleInstanceLock()) {
  app.quit();
  process.exit(0);
}
app.setAppUserModelId('de.snaketech.immersivechat');

let store, auth, hub;
let overlayWin = null, replyWin = null, settingsWin = null, tray = null;
let editMode = false;
let replyOpen = false;
let gameHwnd = 0;
let deviceAbort = null;
let topmostTimer = null;
let update = null;

const t = (key, vars) => translate(store.get().general.language, key, vars);

// ---------------------------------------------------------------------------- helpers

function send(win, channel, payload) {
  if (win && !win.isDestroyed()) win.webContents.send(channel, payload);
}

function broadcast(channel, payload) {
  for (const w of [overlayWin, replyWin, settingsWin]) send(w, channel, payload);
}

function webPreferences(extra = {}) {
  return { preload: PRELOAD, contextIsolation: true, nodeIntegration: false, sandbox: true, spellcheck: false, backgroundThrottling: false, ...extra };
}

function view() {
  const s = store.get();
  const theme = findTheme(s.theme, s.themes);
  return { settings: s, theme, themeCss: themeToCss(theme) };
}

function applyCaptureProtection() {
  const hide = store.get().general.hideFromCapture;
  for (const w of [overlayWin, replyWin]) if (w && !w.isDestroyed()) w.setContentProtection(hide);
}

function defaultOverlayBounds() {
  const wa = screen.getPrimaryDisplay().workArea;
  const width = 380, height = Math.min(520, Math.round(wa.height * 0.55));
  return { x: wa.x + wa.width - width - 24, y: wa.y + Math.round((wa.height - height) / 2), width, height };
}

function centeredBounds() {
  const b = overlayWin ? overlayWin.getBounds() : defaultOverlayBounds();
  const wa = screen.getDisplayMatching(b).workArea;
  return { ...b, x: Math.round(wa.x + (wa.width - b.width) / 2), y: Math.round(wa.y + (wa.height - b.height) / 2) };
}

/** Keep saved bounds usable when monitors changed since the last run. */
function visibleBounds(b) {
  if (!b) return defaultOverlayBounds();
  const onScreen = screen.getAllDisplays().some((d) => {
    const a = d.workArea;
    return b.x + 60 > a.x && b.x < a.x + a.width - 60 && b.y + 40 > a.y && b.y < a.y + a.height - 40;
  });
  return onScreen ? b : defaultOverlayBounds();
}

// ---------------------------------------------------------------------------- overlay

function createOverlay() {
  const s = store.get();
  overlayWin = new BrowserWindow({
    ...visibleBounds(s.overlay.bounds),
    show: false,
    frame: false,
    transparent: true,
    backgroundColor: '#00000000',
    hasShadow: false,
    resizable: false,
    maximizable: false,
    minimizable: false,
    fullscreenable: false,
    skipTaskbar: true,
    focusable: false,
    alwaysOnTop: true,
    title: 'Immersive Chat Overlay',
    webPreferences: webPreferences(),
  });
  overlayWin.setAlwaysOnTop(true, 'screen-saver');
  overlayWin.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  overlayWin.setIgnoreMouseEvents(true);
  overlayWin.setContentProtection(s.general.hideFromCapture);
  overlayWin.loadFile(path.join(RENDERER, 'overlay.html'));
  overlayWin.once('ready-to-show', () => {
    if (store.get().overlay.visible) overlayWin.showInactive();
  });
  overlayWin.on('moved', saveOverlayBounds);
  overlayWin.on('resized', saveOverlayBounds);
  overlayWin.on('closed', () => { overlayWin = null; });

  // Some games push themselves above other topmost windows; re-assert our z-order now and then.
  clearInterval(topmostTimer);
  topmostTimer = setInterval(() => {
    if (overlayWin && overlayWin.isVisible() && !editMode) overlayWin.moveTop();
    if (replyWin && replyOpen) replyWin.moveTop();
  }, 4000);
}

function saveOverlayBounds() {
  if (!overlayWin || overlayWin.isDestroyed()) return;
  store.update({ overlay: { bounds: overlayWin.getBounds() } });
}

/** Edit mode = the opposite of Ghost Chat's "vanish": visible frame, draggable, clickable. */
function setEditMode(on) {
  if (!overlayWin) return;
  editMode = Boolean(on);
  if (editMode && !overlayWin.isVisible()) setOverlayVisible(true);
  overlayWin.setIgnoreMouseEvents(!editMode);
  overlayWin.setFocusable(editMode);
  if (editMode) overlayWin.focus();
  else saveOverlayBounds();
  broadcast('overlay:edit-mode', editMode);
  updateTrayMenu();
}

function setOverlayVisible(visible) {
  if (!overlayWin) return;
  if (visible) overlayWin.showInactive();
  else {
    if (editMode) setEditMode(false);
    overlayWin.hide();
  }
  store.update({ overlay: { visible } });
  updateTrayMenu();
}

function centerOverlay() {
  if (!overlayWin) return;
  overlayWin.setBounds(centeredBounds());
  saveOverlayBounds();
  if (!overlayWin.isVisible()) setOverlayVisible(true);
}

// ---------------------------------------------------------------------------- reply window

function createReply() {
  replyWin = new BrowserWindow({
    width: REPLY_WIDTH_MIN,
    height: 120,
    show: false,
    frame: false,
    transparent: true,
    backgroundColor: '#00000000',
    hasShadow: false,
    resizable: false,
    maximizable: false,
    minimizable: false,
    fullscreenable: false,
    skipTaskbar: true,
    alwaysOnTop: true,
    title: 'Immersive Chat Antwort',
    webPreferences: webPreferences(),
  });
  replyWin.setAlwaysOnTop(true, 'screen-saver');
  replyWin.setVisibleOnAllWorkspaces(true, { visibleOnFullScreen: true });
  replyWin.setContentProtection(store.get().general.hideFromCapture);
  replyWin.loadFile(path.join(RENDERER, 'reply.html'));
  // Clicking back into the game closes the box without stealing focus again.
  replyWin.on('blur', () => { if (replyOpen) closeReply({ restoreFocus: false }); });
  replyWin.on('closed', () => { replyWin = null; });
}

function placeReply(height) {
  if (!replyWin) return;
  const ob = overlayWin ? overlayWin.getBounds() : defaultOverlayBounds();
  const display = screen.getDisplayMatching(ob).workArea;
  const width = Math.max(REPLY_WIDTH_MIN, Math.min(ob.width, 640));
  const x = Math.min(Math.max(ob.x, display.x), display.x + display.width - width);
  const spaceBelow = display.y + display.height - (ob.y + ob.height);
  let y = spaceBelow >= height + 8 ? ob.y + ob.height + 6 : ob.y - height - 6;
  y = Math.min(Math.max(y, display.y), display.y + display.height - height);
  replyWin.setBounds({ x: Math.round(x), y: Math.round(y), width: Math.round(width), height: Math.round(height) });
}

function openReply() {
  if (!replyWin) createReply();
  if (replyOpen) return closeReply({ restoreFocus: true });
  const own = focus.hwndOf(replyWin);
  const fg = focus.getForeground();
  gameHwnd = fg && fg !== own ? fg : 0;
  replyOpen = true;
  placeReply(replyWin.getBounds().height);
  send(replyWin, 'reply:open', { targets: hub.getReplyTargets(), state: hub.getState(), maxLength: MAX_MESSAGE_LENGTH });
  focus.bringToFront(replyWin);
  send(overlayWin, 'overlay:reply-mode', { active: true });
}

function closeReply({ restoreFocus = true } = {}) {
  if (!replyOpen) return;
  replyOpen = false;
  send(overlayWin, 'overlay:reply-mode', { active: false });
  send(replyWin, 'reply:closed');
  if (replyWin && !replyWin.isDestroyed()) replyWin.hide();
  if (restoreFocus && store.get().general.restoreFocus && gameHwnd) focus.restore(gameHwnd);
  gameHwnd = 0;
}

// ---------------------------------------------------------------------------- settings window

function openSettings(tab) {
  if (settingsWin) {
    if (settingsWin.isMinimized()) settingsWin.restore();
    settingsWin.show();
    settingsWin.focus();
    if (tab) send(settingsWin, 'settings:tab', tab);
    return;
  }
  settingsWin = new BrowserWindow({
    width: 860,
    height: 820,
    minWidth: 680,
    minHeight: 520,
    title: 'Immersive Chat',
    icon: ICON,
    backgroundColor: '#18181b',
    autoHideMenuBar: true,
    webPreferences: webPreferences(),
  });
  settingsWin.setMenu(null);
  settingsWin.loadFile(path.join(RENDERER, 'settings.html'), tab ? { hash: tab } : undefined);
  settingsWin.on('closed', () => {
    settingsWin = null;
    registerHotkeys(); // in case recording a hotkey was interrupted
  });
}

// ---------------------------------------------------------------------------- hotkeys & tray

function registerHotkeys() {
  globalShortcut.unregisterAll();
  const hk = store.get().hotkeys;
  const failed = [];
  const bind = (name, accel, fn) => {
    if (!accel) return;
    try {
      if (!globalShortcut.register(accel, fn)) failed.push({ name, accel });
    } catch {
      failed.push({ name, accel });
    }
  };
  bind('reply', hk.reply, openReply);
  bind('toggleOverlay', hk.toggleOverlay, () => setOverlayVisible(!overlayWin?.isVisible()));
  bind('editMode', hk.editMode, () => setEditMode(!editMode));
  return failed;
}

function statusLine() {
  const st = hub.getState();
  const on = Object.entries(st.platforms).filter(([, p]) => p.state !== 'off');
  if (!on.length) return t('tray.noSource');
  const names = { twitch: 'Twitch', youtube: 'YouTube', kick: 'Kick' };
  return on.map(([k, p]) => `${names[k]}: ${t(`state.${p.state}`)}`).join(' · ');
}

function updateTrayMenu() {
  if (!tray || !hub) return;
  const st = hub.getState();
  const hk = store.get().hotkeys;
  const line = statusLine();
  tray.setToolTip(`Immersive Chat – ${line}`);
  const items = [
    { label: line, enabled: false },
    { label: st.user ? t('tray.loggedIn', { login: st.user.login }) : t('tray.loggedOut'), enabled: false },
  ];
  if (update) items.push({ label: t('tray.update', { version: update.version }), click: () => shell.openExternal(update.url) });
  items.push(
    { type: 'separator' },
    { label: `${t('tray.reply')}  (${hk.reply})`, click: openReply },
    { label: t('tray.show'), type: 'checkbox', checked: Boolean(overlayWin?.isVisible()), accelerator: hk.toggleOverlay, registerAccelerator: false, click: (i) => setOverlayVisible(i.checked) },
    { label: t('tray.vanish'), type: 'checkbox', checked: !editMode, accelerator: hk.editMode, registerAccelerator: false, click: (i) => setEditMode(!i.checked) },
    { label: t('tray.center'), click: centerOverlay },
    { type: 'separator' },
    { label: t('tray.settings'), click: () => openSettings() },
    { label: t('tray.config'), click: () => shell.openPath(app.getPath('userData')) },
    { label: t('tray.quit'), click: () => app.quit() },
  );
  tray.setContextMenu(Menu.buildFromTemplate(items));
}

function createTray() {
  let img = nativeImage.createFromPath(ICON);
  if (!img.isEmpty()) img = img.resize({ width: 16, height: 16 });
  tray = new Tray(img);
  tray.on('click', () => openSettings());
  updateTrayMenu();
}

// ---------------------------------------------------------------------------- IPC

function sendView() {
  const v = view();
  broadcast('settings:changed', v);
}

function wireIpc() {
  const fromWin = (e, win) => win && !win.isDestroyed() && e.sender === win.webContents;

  ipcMain.handle('app:init', () => ({
    ...view(),
    state: hub.getState(),
    recent: hub.recent.slice(-store.get().general.maxMessages),
    editMode,
    platform: process.platform,
    focusHelper: focus.available(),
    version: app.getVersion(),
    strings: STRINGS,
    themes: { builtIn: BUILT_IN, fields: FIELDS },
    update,
    configPath: app.getPath('userData'),
  }));

  // overlay
  ipcMain.on('overlay:set-size', (e, { width, height }) => {
    if (!fromWin(e, overlayWin) || !editMode) return;
    const b = overlayWin.getBounds();
    overlayWin.setBounds({ ...b, width: Math.max(220, Math.round(width)), height: Math.max(120, Math.round(height)) });
  });
  ipcMain.on('overlay:edit-done', () => setEditMode(false));
  ipcMain.on('overlay:toggle-edit', () => setEditMode(!editMode));
  ipcMain.on('overlay:center', centerOverlay);
  ipcMain.on('overlay:reset-position', () => {
    if (!overlayWin) return;
    overlayWin.setBounds(defaultOverlayBounds());
    saveOverlayBounds();
  });

  // reply
  ipcMain.handle('reply:get-emotes', () => ({ emotes: hub.twitch.getEmoteList(), emoji: EMOJI, groups: GROUPS }));
  ipcMain.handle('reply:send', (e, { text, replyTo }) => {
    try {
      hub.send(String(text || ''), replyTo || undefined);
      return { ok: true };
    } catch (err) {
      return { ok: false, error: err.message };
    }
  });
  ipcMain.on('reply:close', (e, opts) => closeReply({ restoreFocus: opts?.restoreFocus !== false }));
  ipcMain.on('reply:resize', (e, height) => {
    if (!fromWin(e, replyWin)) return;
    placeReply(Math.max(60, Math.min(700, Math.round(height))));
  });
  ipcMain.on('reply:target', (e, id) => send(overlayWin, 'overlay:reply-target', id || null));
  ipcMain.on('reply:open-settings', () => { closeReply({ restoreFocus: false }); openSettings('twitch'); });

  // settings
  ipcMain.handle('settings:update', async (e, patch) => {
    const before = store.get();
    const s = store.update(patch || {});
    let hotkeyErrors = [];
    if (JSON.stringify(before.hotkeys) !== JSON.stringify(s.hotkeys)) hotkeyErrors = registerHotkeys();
    if (before.general.hideFromCapture !== s.general.hideFromCapture) applyCaptureProtection();
    if (before.general.launchAtStartup !== s.general.launchAtStartup && app.isPackaged) app.setLoginItemSettings({ openAtLogin: s.general.launchAtStartup });
    hub.applySettings(before, s);
    sendView();
    updateTrayMenu();
    return { settings: s, hotkeyErrors };
  });
  ipcMain.on('hotkeys:suspend', (e, suspend) => {
    if (suspend) globalShortcut.unregisterAll();
    else registerHotkeys();
  });
  ipcMain.handle('hotkeys:check', () => registerHotkeys());

  // themes
  ipcMain.handle('theme:export', async (e, id) => {
    const s = store.get();
    const theme = findTheme(id, s.themes);
    const r = await dialog.showSaveDialog(settingsWin, {
      title: 'Theme exportieren',
      defaultPath: `${theme.name.replace(/[^\w-]+/g, '_')}.theme.json`,
      filters: [{ name: 'Immersive Chat Theme', extensions: ['json'] }],
    });
    if (r.canceled || !r.filePath) return { ok: false };
    const data = { immersiveChatTheme: 1, ...theme };
    delete data.builtIn;
    fs.writeFileSync(r.filePath, JSON.stringify(data, null, 2));
    return { ok: true };
  });
  ipcMain.handle('theme:import', async () => {
    const r = await dialog.showOpenDialog(settingsWin, {
      title: 'Theme importieren',
      properties: ['openFile'],
      filters: [{ name: 'Theme', extensions: ['json'] }],
    });
    if (r.canceled || !r.filePaths[0]) return { ok: false };
    try {
      const raw = JSON.parse(fs.readFileSync(r.filePaths[0], 'utf8'));
      const theme = sanitizeTheme({ ...raw, id: `custom-${Date.now().toString(36)}` });
      const s = store.update({ themes: [...store.get().themes, theme], theme: theme.id });
      sendView();
      return { ok: true, settings: s, id: theme.id };
    } catch (err) {
      return { ok: false, error: `Datei ist kein gültiges Theme: ${err.message}` };
    }
  });

  // YouTube "detect" button
  ipcMain.handle('youtube:detect', async (e, input) => {
    try {
      const id = await hub.sources.youtube.detect(input);
      return { ok: true, videoId: id };
    } catch (err) {
      return { ok: false, error: err.message };
    }
  });

  // Twitch login
  ipcMain.handle('auth:start', async () => {
    const clientId = store.get().clientId;
    deviceAbort?.abort();
    deviceAbort = new AbortController();
    const signal = deviceAbort.signal;
    const device = await startDeviceFlow(clientId).catch((err) => ({ error: err.message }));
    if (device.error) return { ok: false, error: device.error };
    shell.openExternal(device.verificationUri);
    pollDeviceToken(clientId, device, { signal })
      .then((tokens) => auth.loginWithTokens(tokens))
      .then((token) => {
        if (!token) throw new Error('Token wurde von Twitch nicht bestätigt.');
        send(settingsWin, 'auth:status', { status: 'success', login: auth.user.login });
      })
      .catch((err) => {
        if (err.code !== 'aborted') send(settingsWin, 'auth:status', { status: 'error', message: err.message });
      });
    return { ok: true, userCode: device.userCode, verificationUri: device.verificationUri };
  });
  ipcMain.on('auth:cancel', () => deviceAbort?.abort());
  ipcMain.on('auth:logout', () => auth.logout());

  // help
  ipcMain.handle('diagnostics:get', () => diagnostics());
  ipcMain.handle('diagnostics:copy', () => {
    clipboard.writeText(diagnostics());
    return true;
  });
  ipcMain.handle('bug:report', (e, { title, body }) => {
    const text = `${body || ''}\n\n<details><summary>Diagnose</summary>\n\n\`\`\`\n${diagnostics()}\n\`\`\`\n</details>`;
    const url = `https://github.com/${REPO}/issues/new?title=${encodeURIComponent(title || 'Fehler')}&body=${encodeURIComponent(text.slice(0, 6000))}`;
    shell.openExternal(url);
    return true;
  });
  ipcMain.on('open-config-folder', () => shell.openPath(app.getPath('userData')));
  ipcMain.on('open-external', (e, url) => {
    try {
      const u = new URL(url);
      if (u.protocol === 'https:' && /(^|\.)(twitch\.tv|github\.com|youtube\.com|kick\.com)$/.test(u.hostname)) shell.openExternal(u.toString());
    } catch { /* ignore */ }
  });
}

function diagnostics() {
  const st = hub.getState();
  const s = store.get();
  return [
    `Immersive Chat ${app.getVersion()} · Electron ${process.versions.electron} · ${process.platform} ${process.getSystemVersion?.() || ''} ${process.arch}`,
    `Twitch: ${st.platforms.twitch.state} ${s.twitch.channel || '-'} (${st.user ? 'angemeldet' : 'anonym'})`,
    `YouTube: ${st.platforms.youtube.state} ${st.platforms.youtube.detail || ''}`,
    `Kick: ${st.platforms.kick.state} ${st.platforms.kick.detail || ''}`,
    `Capture-Schutz: ${s.general.hideFromCapture} · Fokus-Helfer: ${focus.available()}`,
    '--- Log ---',
    ...logbuf.lines().slice(-40),
  ].join('\n');
}

// ---------------------------------------------------------------------------- lifecycle

app.on('second-instance', () => openSettings());

app.whenReady().then(async () => {
  store = new Store(app.getPath('userData'), safeStorage);
  auth = new AuthManager({
    getClientId: () => store.get().clientId,
    load: () => store.loadTokens(),
    save: (tk) => store.saveTokens(tk),
    onChange: () => {
      if (!hub) return;
      hub.restart('twitch');
      broadcast('chat:state', hub.getState());
      updateTrayMenu();
    },
  });
  await prepareSession();
  hub = new ChatHub({ store, auth, webFetch, browserJson });
  hub.on('state', (st) => { broadcast('chat:state', st); updateTrayMenu(); });
  hub.on('message', (m) => { send(overlayWin, 'chat:message', m); send(replyWin, 'chat:message', m); });
  hub.on('remove', (r) => { send(overlayWin, 'chat:remove', r); send(replyWin, 'chat:remove', r); });
  hub.on('avatar', (a) => send(overlayWin, 'chat:avatar', a));
  hub.on('emotes', (list) => send(replyWin, 'chat:emotes', list));

  wireIpc();
  createOverlay();
  createReply();
  createTray();
  const failed = registerHotkeys();
  if (failed.length) console.warn('Hotkeys belegt:', failed.map((f) => f.accel).join(', '));

  await auth.init(); // starts Twitch through onChange
  hub.sources.youtube.start();
  hub.sources.kick.start();
  if (process.env.IMMERSIVE_CHAT_DEMO) require('./demo').startDemo(hub);

  const s = store.get();
  if (!s.twitch.channel && !s.youtube.source && !s.kick.channel && !auth.user) openSettings();

  screen.on('display-removed', () => overlayWin?.setBounds(visibleBounds(overlayWin.getBounds())));

  checkForUpdate(REPO, app.getVersion()).then((u) => {
    update = u;
    if (u) {
      updateTrayMenu();
      broadcast('app:update', u);
    }
  });
});

app.on('window-all-closed', () => {
  // Keep running in the tray.
});

app.on('will-quit', () => {
  globalShortcut.unregisterAll();
  clearInterval(topmostTimer);
  store?.flush();
  hub?.stopAll();
  auth?.dispose();
});

