# Immersive Chat

Twitch, YouTube and Kick chat as a see-through overlay right on top of your game. **Only you can see it**: it doesn't show up in your stream, recordings or screenshots. On top of that you get a **quick reply hotkey**: press a key, type (with emotes and emoji), hit Enter, and you're back in the game. No Alt-Tab.

Inspired by [Ghost Chat](https://getghostchat.com/), with all of its features, plus replying from inside the game.

## Features

**Overlay**
- Transparent, always on top, every click passes through the overlay into the game ("vanish mode")
- **Invisible to OBS, Discord and recordings** (Windows capture protection). Can be turned off if you do want to show the chat via window capture
- Position and size are saved, exact to the pixel, also with several monitors and different scaling. Edit mode to move and resize it, plus "Center on screen"
- Messages fade out after a configurable time (per platform, 1–300 s) and come back while you reply
- "Waiting for chat messages …", timestamps, opacity, maximum message count, platform icons

**Platforms (all at once)**
- **Twitch**: chat, Twitch emotes plus **7TV, BetterTTV, FrankerFaceZ** (global and channel, including zero-width), badges, profile pictures, subs/raids/announcements/other events, **channel point redemptions**, deleted messages and bans are removed, mentions are highlighted
- **YouTube**: by @handle, channel ID or video link, with "Detect live stream". Super Chats, Super Stickers, memberships, channel emoji, badges (owner, moderator, member)
- **Kick**: by channel name, Kick emotes, badges, subs, gifted subs, hosts
- **Custom source**: any web page (e.g. a StreamElements chat widget) instead of the built-in chat

**Filters (per platform)**: hidden users, bots on/off, hide `!commands`, hide badges, toggle each event type

**Themes**: Default, Compact, Bubble. Duplicate one and customize everything (font, size, line height, background, spacing, corners, text color/weight/shadow, newest on top, name weight, colon, badge/emote/avatar size). Export and import as a file, live preview

**Quick reply (the extra over Ghost Chat)**
- A hotkey (default `Ctrl+Shift+Enter`) opens an input box right next to the overlay
- `Tab` completes emotes like in Twitch chat, `:fire` + `Tab` becomes 🔥, `@na` + `Tab` completes chatters
- `Ctrl+E` opens the emote/emoji picker (channel, Twitch, 7TV, BTTV, FFZ, emoji), usable with the arrow keys
- `Ctrl+↑/↓` picks a chat message and replies to it as a Twitch reply thread
- `Enter` sends and **hands focus straight back to the game**, `Esc` cancels (the draft is kept), `↑` brings back sent messages
- Replies go to Twitch chat. YouTube and Kick are read-only
- **Twitch safety**: the app stays under Twitch's limit (20 messages per 30 s, 100 as mod/VIP/broadcaster) and blocks an identical message within 30 s before sending it. If Twitch still refuses a message (duplicate, slow mode, followers-only, AutoMod, timeout …), the overlay strikes it through and shows the reason

**Connection**: after waking from sleep or hibernation, all chats reconnect right away. Dead connections (e.g. after switching Wi-Fi) are detected within a minute

**Also**: first-run setup, tray menu (reply, overlay on/off, vanish mode, center, settings, setup, config folder), English/German UI, "Report a bug" with diagnostics (also copied to the clipboard), update notice for new releases, launch at startup

## Install

Get the installer (`.exe`, installs without admin rights) from [Releases](https://github.com/snaketech-tu/immersive-chat/releases) or from **Actions → Build → Artifacts**. Windows SmartScreen warns because the app isn't signed: "More info" → "Run anyway".

Build it yourself:

Requirements: [Rust](https://rustup.rs) and Node.js. WebView2 already ships with Windows.

```bash
npm install
npm run dev        # run (development)
npm run build      # Windows installer in src-tauri/target/release/bundle/nsis/
npm test           # Rust tests
```

To try it without a live stream, set `IMMERSIVE_CHAT_DEMO=1` and sample messages appear in the overlay (PowerShell: `$env:IMMERSIVE_CHAT_DEMO=1; npm run dev`).

## Setup

1. On the first start a short **setup** walks you through channel, optional Twitch login, the hotkeys and placing the overlay. Run it again any time from the tray menu ("Setup …") or Settings → Help. The steps below are the same by hand; the settings are a left-click on the tray icon.
2. **Twitch**: enter your channel. To **reply**, create a free Client ID once:
   [Twitch Developer Console](https://dev.twitch.tv/console/apps/create) → any name, OAuth redirect URL `http://localhost`, category "Chat Bot", client type **Public** → copy the Client ID, paste it in, click "Log in with Twitch" and confirm the code in your browser. Done; the login is saved (encrypted by Windows).
3. **YouTube / Kick**: enter the handle or channel name. No login needed.
4. **Set your game to "Borderless window".** No overlay (not Ghost Chat, not Discord either) can draw on top of *exclusive* fullscreen. Borderless looks exactly the same.

## Limits, honestly

- **Exclusive fullscreen** doesn't work (see above). With a borderless window everything works.
- While the reply box is open, the game briefly loses focus. Some games pause or show the mouse cursor then. Focus goes back after Enter/Esc.
- Games with anti-cheat that cover *all* other windows can hide the overlay. Toggling it off and on with the "Overlay on/off" hotkey helps.
- Capture protection needs Windows 10 (version 2004) or newer. Older Windows shows a black rectangle in the stream instead of nothing.
- Channel points only work for your own channel (Twitch only lets the broadcaster read them).
- YouTube and Kick are read without an official API, through the same endpoints their web chats use. If the sites change something, an update may be needed.
- Twitch chat commands like `/ban` don't work this way (Twitch turned them off for third-party apps). `/me` works.

## How it works

- **Tauri 2 + Rust** (Windows). Small installer, little memory: the UI runs in Windows' WebView2, everything else in Rust.
- The overlay is a frameless, transparent window that ignores clicks and never takes focus. Capture protection is Windows' `WDA_EXCLUDEFROMCAPTURE`, which is why OBS & co. can't see it.
- **Focus back to the game**: when the hotkey is pressed, the app remembers the foreground window (the game) and brings it back with `SetForegroundWindow` after sending.
- **Twitch**: IRC over WebSocket, login via the OAuth *Device Code Flow* (no client secret, no local server), token encrypted with Windows DPAPI, channel points via an EventSub WebSocket.
- **YouTube**: the live chat endpoint of the YouTube website (polling). **Kick**: Kick's public Pusher WebSocket; if Cloudflare blocks the channel lookup, a hidden browser window loads it like a normal browser.
- **Security**: only the app's own three pages can talk to the Rust side, and each one only for what it needs. Links open in the browser only if they are https links to Twitch, YouTube, Kick or GitHub. The Twitch token never appears in logs or diagnostics.
- Settings: `%APPDATA%/de.snaketech.immersivechat/settings.json` (deleting it resets everything).

```
src-tauri/src/app.rs        windows, tray, hotkeys, login, link to the UI
src-tauri/src/twitch/       chat, login, Helix, 7TV/BTTV/FFZ, channel points, send safety
src-tauri/src/platforms/    YouTube and Kick
src-tauri/src/power.rs      detects waking from sleep
src-tauri/src/i18n.json     all texts, German and English
src-tauri/src/*.rs          pure logic (IRC, text, filters, themes, settings), with tests
ui/                         overlay, reply box, settings, first-run setup (HTML/CSS/JS, no framework)
```

## License

MIT
