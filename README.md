# Immersive Chat

Twitch-, YouTube- und Kick-Chat als durchsichtiges Overlay direkt über deinem Spiel. **Nur du siehst es**: Im Stream, in Aufnahmen und auf Screenshots taucht es nicht auf. Dazu kommt eine **Schnellantwort per Hotkey**: Taste drücken, tippen (mit Emotes und Emojis), Enter, und du bist wieder im Spiel. Kein Alt-Tab.

Inspiriert von [Ghost Chat](https://getghostchat.com/) und mit allen seinen Funktionen, plus Antworten im Spiel.

## Funktionen

**Overlay**
- Transparent, immer im Vordergrund, alle Klicks gehen durchs Overlay ins Spiel („Unsichtbar-Modus“)
- **Unsichtbar für OBS, Discord und Aufnahmen** (Windows-Capture-Schutz). Abschaltbar, falls du den Chat doch per Fensteraufnahme zeigen willst
- Position und Größe werden gespeichert. Bearbeiten-Modus zum Verschieben/Größe ändern, „Auf Bildschirm zentrieren“
- Nachrichten blenden nach einer einstellbaren Zeit aus (pro Plattform, 1–300 s). Beim Antworten erscheinen sie wieder
- „Warte auf Nachrichten …“, Zeitstempel, Deckkraft, maximale Anzahl, Plattform-Symbole

**Plattformen (gleichzeitig)**
- **Twitch**: Chat, Twitch-Emotes plus **7TV, BetterTTV, FrankerFaceZ** (global und Kanal, inkl. Zero-Width), Abzeichen, Profilbilder, Abos/Raids/Ankündigungen/andere Events, **Kanalpunkte-Einlösungen**, gelöschte Nachrichten und Bans werden entfernt, Erwähnungen hervorgehoben
- **YouTube**: per @Handle, Kanal-ID oder Video-Link, mit „Livestream erkennen“. Super Chats, Super Sticker, Mitgliedschaften, Kanal-Emojis, Abzeichen (Inhaber, Moderator, Mitglied)
- **Kick**: per Kanalname, Kick-Emotes, Abzeichen, Abos, Geschenk-Abos, Hosts
- **Eigene Quelle**: beliebige Webseite (z. B. ein StreamElements-Chat-Widget) statt des eingebauten Chats

**Filter (pro Plattform)**: ausgeblendete Nutzer, Bots ein/aus, `!Befehle` ausblenden, Abzeichen ausblenden, Events einzeln ein/aus

**Themes**: Default, Compact, Bubble. Duplizieren und alles anpassen (Schrift, Größe, Zeilenhöhe, Hintergrund, Abstände, Ecken, Textfarbe/-stärke/-schatten, neueste oben, Namen-Stärke, Doppelpunkt, Abzeichen-/Emote-/Profilbild-Größe). Export und Import als Datei, Live-Vorschau

**Schnellantwort (das Extra gegenüber Ghost Chat)**
- Hotkey (Standard `Strg+Umschalt+Enter`) öffnet ein Eingabefeld direkt am Overlay
- `Tab` ergänzt Emotes wie im Twitch-Chat, `:fire` + `Tab` wird zu 🔥, `@na` + `Tab` ergänzt Chatter
- `Strg+E` öffnet die Emote-/Emoji-Auswahl (Kanal, Twitch, 7TV, BTTV, FFZ, Emoji), bedienbar mit Pfeiltasten
- `Strg+↑/↓` wählt eine Nachricht im Chat aus und antwortet als Twitch-Antwort-Thread darauf
- `Enter` sendet und gibt den Fokus **sofort ans Spiel zurück**, `Esc` bricht ab (der Entwurf bleibt), `↑` holt gesendete Nachrichten zurück
- Antworten gehen in den Twitch-Chat. YouTube und Kick werden nur gelesen

**Sonst**: Tray-Menü (Antworten, Overlay ein/aus, Unsichtbar-Modus, Zentrieren, Einstellungen, Konfigurationsordner), Deutsch/Englisch, „Fehler melden“ mit Diagnose, Update-Hinweis bei neuen Releases, Autostart

## Installieren

Unter [Releases](https://github.com/snaketech-tu/immersive-chat/releases) bzw. unter **Actions → Build → Artifacts** liegen ein Installer und eine portable `.exe`. Windows SmartScreen warnt, weil die App nicht signiert ist: „Weitere Informationen“ → „Trotzdem ausführen“.

Selbst bauen:

```bash
npm install
npm start          # starten
npm run dist       # Windows-Installer + portable .exe in dist/
```

Zum Ausprobieren ohne Livestream: `IMMERSIVE_CHAT_DEMO=1 npm start` schickt Beispielnachrichten ins Overlay.

## Einrichten

1. App starten, die Einstellungen öffnen sich. Später: Rechtsklick aufs Tray-Symbol.
2. **Twitch**: Kanal eintragen. Zum **Antworten** einmalig eine kostenlose Client-ID anlegen:
   [Twitch Developer Console](https://dev.twitch.tv/console/apps/create) → Name beliebig, OAuth-Redirect-URL `http://localhost`, Kategorie „Chat Bot“, Client-Typ **Öffentlich** → Client-ID kopieren, einfügen, „Mit Twitch anmelden“, Code im Browser bestätigen. Fertig, das Login bleibt gespeichert (verschlüsselt über Windows).
3. **YouTube / Kick**: Handle bzw. Kanalname eintragen. Kein Login nötig.
4. **Spiel auf „Randloses Fenster“ stellen.** Kein Overlay (auch nicht Ghost Chat oder Discord) kann über *exklusivem* Vollbild liegen. Randlos sieht genauso aus.

## Grenzen, ehrlich gesagt

- **Exklusiver Vollbildmodus** geht nicht (siehe oben). Mit randlosem Fenster klappt alles.
- Während das Antwortfeld offen ist, hat das Spiel kurz keinen Fokus. Manche Spiele pausieren dann oder zeigen den Mauszeiger. Nach Enter/Esc geht der Fokus zurück.
- Spiele mit Anti-Cheat, die *alle* fremden Fenster überdecken, können das Overlay verdecken. Dann hilft der Hotkey „Overlay ein/aus“ einmal aus und an.
- Der Capture-Schutz braucht Windows 10 (Version 2004) oder neuer. Älteres Windows zeigt im Stream ein schwarzes Rechteck statt nichts.
- Kanalpunkte gibt es nur für den eigenen Kanal (Twitch erlaubt das Auslesen nur dem Streamer).
- YouTube und Kick werden ohne offizielle API über die gleichen Schnittstellen gelesen wie deren Web-Chat. Ändern die Seiten etwas, kann ein Update nötig sein.
- Twitch-Chat-Befehle wie `/ban` funktionieren über diesen Weg nicht (Twitch hat sie für Drittanbieter abgeschaltet). `/me` geht.

## Wie es funktioniert

- **Electron** (Windows). Das Overlay ist ein rahmenloses, transparentes Fenster mit `setIgnoreMouseEvents` (Klicks gehen durch) und `setContentProtection` (Windows `WDA_EXCLUDEFROMCAPTURE`, deshalb unsichtbar für OBS & Co.).
- **Fokus zurück ins Spiel**: Beim Hotkey merkt sich die App das Vordergrundfenster (das Spiel) und setzt es nach dem Senden per `SetForegroundWindow` wieder nach vorne ([koffi](https://koffi.dev), kein Compiler nötig).
- **Twitch**: IRC über WebSocket, Login per OAuth *Device Code Flow* (kein Client-Secret, kein lokaler Server), Kanalpunkte per EventSub-WebSocket.
- **YouTube**: die Live-Chat-Schnittstelle der YouTube-Webseite (Polling). **Kick**: Kicks öffentlicher Pusher-WebSocket.
- Einstellungen: `%APPDATA%/Immersive Chat/settings.json` (Löschen setzt alles zurück).

```
src/main/        Hauptprozess: Fenster, Hotkeys, Tray, Twitch/YouTube/Kick, Login
src/main/platforms/  eine Datei pro Plattform
src/shared/      reine Logik (Parser, Filter, Themes, Einstellungen), komplett getestet
src/renderer/    Overlay, Antwortfeld, Einstellungen (HTML/CSS/JS ohne Framework)
test/            node --test
```

`npm test` führt die Tests aus, `npm run lint` prüft die Syntax aller Dateien.

## Lizenz

MIT
