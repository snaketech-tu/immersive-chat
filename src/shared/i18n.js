'use strict';

/**
 * UI strings. German is the source language (the settings page HTML is written in German);
 * `en` translates the same keys.
 */
const STRINGS = {
  de: {
    'tray.connected': 'Verbunden',
    'tray.noSource': 'Keine Quelle eingestellt',
    'tray.loggedIn': 'Twitch: angemeldet als {login}',
    'tray.loggedOut': 'Twitch: nicht angemeldet (nur lesen)',
    'tray.reply': 'Antworten',
    'tray.show': 'Overlay anzeigen',
    'tray.vanish': 'Unsichtbar-Modus (Klicks gehen durch)',
    'tray.center': 'Auf Bildschirm zentrieren',
    'tray.settings': 'Einstellungen …',
    'tray.config': 'Konfigurationsordner öffnen',
    'tray.update': 'Update verfügbar: {version}',
    'tray.quit': 'Beenden',
    'overlay.waiting': 'Warte auf Chat-Nachrichten …',
    'overlay.noSource': 'Keine Quelle eingestellt – Rechtsklick aufs Tray-Symbol → Einstellungen.',
    'overlay.edit': 'Overlay verschieben · Ecke unten rechts ändert die Größe',
    'overlay.done': 'Fertig',
    'state.connecting': 'verbinde …',
    'state.connected': 'verbunden',
    'state.disconnected': 'getrennt, neuer Versuch …',
    'state.error': 'Fehler',
    'reply.placeholder': 'Nachricht an #{channel} …',
    'reply.noChannel': 'Kein Twitch-Kanal eingestellt',
    'reply.login': 'Zum Schreiben musst du dich in den Einstellungen mit Twitch anmelden.',
    'reply.connecting': 'Verbinde mit #{channel} …',
    'reply.openSettings': 'Einstellungen öffnen',
    'reply.hint.send': 'senden',
    'reply.hint.back': 'zurück ins Spiel',
    'reply.hint.complete': 'ergänzen',
    'reply.hint.emotes': 'Emotes',
    'reply.hint.replyTo': 'antworten auf …',
    'reply.search': 'Emote oder Emoji suchen …',
    'reply.nothing': 'Nichts gefunden.',
    'reply.loading': 'Emotes werden geladen …',
    'reply.all': 'Alle',
    'reply.channel': 'Kanal',
    'reply.twitchOnly': 'Antworten gehen in den Twitch-Chat.',
  },
  en: {
    'tray.connected': 'Connected',
    'tray.noSource': 'No source configured',
    'tray.loggedIn': 'Twitch: logged in as {login}',
    'tray.loggedOut': 'Twitch: not logged in (read only)',
    'tray.reply': 'Reply',
    'tray.show': 'Show overlay',
    'tray.vanish': 'Vanish mode (click-through)',
    'tray.center': 'Center on screen',
    'tray.settings': 'Settings …',
    'tray.config': 'Open config folder',
    'tray.update': 'Update available: {version}',
    'tray.quit': 'Quit',
    'overlay.waiting': 'Waiting for chat messages …',
    'overlay.noSource': 'No source configured – right-click the tray icon → Settings.',
    'overlay.edit': 'Drag to move · bottom-right corner resizes',
    'overlay.done': 'Done',
    'state.connecting': 'connecting …',
    'state.connected': 'connected',
    'state.disconnected': 'disconnected, retrying …',
    'state.error': 'error',
    'reply.placeholder': 'Message #{channel} …',
    'reply.noChannel': 'No Twitch channel configured',
    'reply.login': 'Log in with Twitch in the settings to send messages.',
    'reply.connecting': 'Connecting to #{channel} …',
    'reply.openSettings': 'Open settings',
    'reply.hint.send': 'send',
    'reply.hint.back': 'back to game',
    'reply.hint.complete': 'complete',
    'reply.hint.emotes': 'emotes',
    'reply.hint.replyTo': 'reply to …',
    'reply.search': 'Search emote or emoji …',
    'reply.nothing': 'Nothing found.',
    'reply.loading': 'Loading emotes …',
    'reply.all': 'All',
    'reply.channel': 'Channel',
    'reply.twitchOnly': 'Replies go to Twitch chat.',
  },
};

function translate(lang, key, vars = {}) {
  const table = STRINGS[lang] || STRINGS.de;
  const s = table[key] ?? STRINGS.de[key] ?? key;
  return s.replace(/\{(\w+)\}/g, (m, k) => (vars[k] !== undefined ? String(vars[k]) : m));
}

module.exports = { STRINGS, translate };
