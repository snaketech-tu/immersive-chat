# Development

## Build from source

Requirements: [Rust](https://rustup.rs) and Node.js. WebView2 already ships with Windows.

```bash
npm install
npm run dev        # run (development)
npm run build      # Windows installer in src-tauri/target/release/bundle/nsis/
npm test           # Rust tests
```

Every push to `main` builds the installer in GitHub Actions (**Actions → Build → Artifacts**). Pushing a `v*` tag creates a release.

### Demo mode

To try layouts and themes without a live stream, set `IMMERSIVE_CHAT_DEMO=1` and sample messages appear in the overlay:

```powershell
$env:IMMERSIVE_CHAT_DEMO=1; npm run dev
```

The screenshots in [`docs/screenshots`](screenshots) were taken this way.

## How it works

- **Tauri 2 + Rust** (Windows). Small installer, little memory: the UI runs in Windows' WebView2, everything else in Rust.
- The overlay is a frameless, transparent window that ignores clicks and never takes focus. Capture protection is Windows' `WDA_EXCLUDEFROMCAPTURE`, which is why OBS & co. can't see it.
- **Focus back to the game**: when the hotkey is pressed, the app remembers the foreground window (the game) and brings it back with `SetForegroundWindow` after sending.
- **Twitch**: IRC over WebSocket, login via the OAuth *Device Code Flow* (no client secret, no local server), token encrypted with Windows DPAPI, channel points and AutoMod's held messages (`automod.message.hold` / `automod.message.update` v2, scope `moderator:manage:automod`, broadcaster or moderator) via an EventSub WebSocket; allow / deny goes through Helix `POST /moderation/automod/message`. Sending stays under Twitch's limit (20 messages per 30 s, 100 as mod/VIP/broadcaster) and blocks an identical message within 30 s; messages Twitch still refuses are struck through in the overlay with the reason.
- **YouTube**: the live chat endpoint of the YouTube website (polling). **Kick**: Kick's public Pusher WebSocket; if Cloudflare blocks the channel lookup, a hidden browser window loads it like a normal browser. **CHZZK**, **SOOP** and **Bilibili**: the chat websockets their own websites use (CHZZK `kr-ssN.chat.naver.com`, SOOP's player chat socket, Bilibili's danmaku socket with a WBI-signed lookup); they share one reconnect loop (`platforms::Runner`). All of these are read without an official API, so a site change may need an update. **Discord**: without a bot, a hidden offscreen window loads Discord's StreamKit chat overlay for the pasted channel link (`platforms/discordkit.rs`) and reads new messages from its page, which needs the Discord desktop app running; with a bot the user creates (Discord forbids automating user accounts), the official Gateway and REST API (`platforms/discord.rs`), which can also send replies; the token is stored encrypted like the Twitch login (`discord-bot.bin`), never in the settings file. Debug builds can be pointed at a stand-in server with `IMMERSIVE_CHAT_DISCORD_API` and `IMMERSIVE_CHAT_DISCORD_GATEWAY`.
- Twitch chat commands like `/ban` don't work for third-party apps; `/me` does.
- **Security**: only the app's own pages can talk to the Rust side, and each one only for what it needs. Links open in the browser only if they are https links to Twitch, YouTube, Kick, CHZZK, SOOP, Bilibili, Discord or GitHub. The Twitch login and the Discord bot token never appear in logs or diagnostics.
- Settings: `%APPDATA%/de.snaketech.immersivechat/settings.json` (deleting it resets everything).

## Project layout

```
src-tauri/src/app.rs        windows, tray, hotkeys, login, link to the UI
src-tauri/src/twitch/       chat, login, Helix, badges, 7TV/BTTV/FFZ, channel points, AutoMod, send safety
src-tauri/src/platforms/    YouTube, Kick, CHZZK, SOOP, Bilibili and Discord
src-tauri/src/power.rs      detects waking from sleep
src-tauri/src/snap.rs       edge snapping while moving the overlay
src-tauri/src/demo.rs       demo messages (IMMERSIVE_CHAT_DEMO=1)
src-tauri/src/i18n*.json    texts for tray, overlay, reply box and errors: English and German in i18n.json, one file per other language
src-tauri/src/*.rs          pure logic (IRC, text, filters, themes, settings), with tests
ui/                         overlay, reply box, settings, first-run setup (HTML/CSS/JS, no framework)
ui/lang-*.js                settings and setup texts for Simplified Chinese, Japanese and Korean
```

### Adding a language

1. Add the code to `LANGUAGES` in `src-tauri/src/i18n.rs` and include a new `i18n-<code>.json` there (same keys as `en`; a test checks keys and `{placeholders}`).
2. Add `ui/lang-<code>.js` with the settings, theme editor and setup texts, and load it in `settings.html` and `setup.html`.
3. Add the language to the select in `settings.html` and the buttons in `setup.html`. For a new script, name its Windows UI font in `ui/base.css`.
