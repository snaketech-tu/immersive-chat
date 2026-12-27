# Development

## Build from source

Requirements: [Rust](https://rustup.rs) and Node.js. WebView2 already ships with Windows.

```bash
npm install
npm run dev        # run (development)
npm run build      # Windows installer in src-tauri/target/release/bundle/nsis/
npm test           # page and Rust tests
```

Every push to `main` builds the installer in GitHub Actions (**Actions → Build → Artifacts**). Pushing a `v*` tag creates a release.

### Twitch client ID

The Twitch login uses the OAuth Device Code flow, which needs a client ID but no secret. Set `IMMERSIVE_CHAT_TWITCH_CLIENT_ID` at build time and it is built into the app, so users log in with one click; the setup and settings then fold "use your own client ID" away under *Advanced*. Without it (forks, local builds) users create their own client ID once, as before. Release builds take it from the repository secret `TWITCH_CLIENT_ID`.

Register the app once at [dev.twitch.tv/console/apps](https://dev.twitch.tv/console/apps): category *Application Integration*, client type **Public**, OAuth redirect URL `http://localhost` (unused by the device flow, but required by the form). Then add the client ID as the repository secret `TWITCH_CLIENT_ID`. To try one-click login locally:

```powershell
$env:IMMERSIVE_CHAT_TWITCH_CLIENT_ID="your-client-id"; npm run dev
```

## Releases

Pushing a `v*` tag runs `.github/workflows/release.yml`: it builds Windows, macOS and Linux, writes `latest.json` for the in-app updater, and also uploads the installers under fixed names (`Immersive-Chat-Windows-x64-setup.exe`, `Immersive-Chat-macOS-universal.dmg`, `Immersive-Chat-Linux-x86_64.AppImage`), so `releases/latest/download/<name>` links in the README and on the website always point at the newest version.

Repository secrets (**Settings → Secrets and variables → Actions**):

| Secret / variable | Needed for |
| --- | --- |
| `TAURI_SIGNING_PRIVATE_KEY`, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` | Required. Signs the update files the updater checks. |
| `TWITCH_CLIENT_ID` | One-click Twitch login (see above). |
| `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET`, `AZURE_TENANT_ID` secrets and `AZURE_SIGNING_ENDPOINT`, `AZURE_SIGNING_ACCOUNT`, `AZURE_SIGNING_PROFILE` variables | Windows code signing with [Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/) (formerly Trusted Signing). See [below](#windows-signing) for who can get it. |
| `APPLE_CERTIFICATE` (base64 `.p12`), `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` (app-specific), `APPLE_TEAM_ID` | macOS signing and notarization (Apple Developer Program), so Gatekeeper lets the app start. |

Signing switches on by itself once its secrets exist; without them the build stays unsigned and the job logs a warning.

#### Windows signing

A signature shows who published the installer. SmartScreen can still warn at first: it goes by how often a signed file or publisher has been seen. The ways to get one (as of December 2026):

- **[SignPath Foundation](https://signpath.org/terms)**: free for open-source projects, on application. The publisher shown is "SignPath Foundation", every release is approved by hand, all accounts need two-factor login, and the home and download pages need a "Code signing policy" section. The signing step for it is not in `release.yml` yet: it depends on the project settings SignPath hands out.
- **[Azure Artifact Signing](https://learn.microsoft.com/azure/artifact-signing/)**: about $10 a month, already wired up in `release.yml`. Open to [organizations in many countries](https://learn.microsoft.com/azure/artifact-signing/quickstart) (the EU and the UK included), but to individuals only in the USA and Canada.
- **A certificate from a certificate authority**: roughly $150 to $300 a year, open to anyone. It needs its own signing step.

> [!WARNING]
> **Back up the updater key outside GitHub.** Every installed copy only accepts updates signed with the key behind the `pubkey` in `tauri.conf.json`. GitHub secrets cannot be read back, so if the only other copy (the `.key` file from `tauri signer generate`) is lost, no installed app can update itself again: users would have to download a new version by hand. Keep the key file and its password in a password manager.

The release notes (the release's description) also go into `latest.json`: when the app asks whether to install an update, it lists the bullets of the notes' "What's new" section (each cut to its bold title, see `updates::dialog_notes`). So write the notes before the publish job runs, or re-run it after editing them.

### Website

[`docs/index.html`](index.html) is the download page (no build step). To publish it, open **Settings → Pages** and choose *Deploy from a branch*, branch `main`, folder `/docs`. It lives at `https://immersive-chat.snaketech.eu/`: [`docs/CNAME`](CNAME) holds the custom domain, and its DNS has a CNAME record pointing to `snaketech-tu.github.io`. The page picks the download for the visitor's system and links the fixed release file names above.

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
- **Twitch**: IRC over WebSocket, login via the OAuth *Device Code Flow* (no client secret, no local server), token stored encrypted (`secret.rs`: Windows DPAPI, the system keychain on macOS and Linux), channel points and AutoMod's held messages (`automod.message.hold` / `automod.message.update` v2, scope `moderator:manage:automod`, broadcaster or moderator) via an EventSub WebSocket; allow / deny goes through Helix `POST /moderation/automod/message`. Sending stays under Twitch's limit (20 messages per 30 s, 100 as mod/VIP/broadcaster) and blocks an identical message within 30 s; messages Twitch still refuses are struck through in the overlay with the reason.
- **YouTube**: the live chat endpoint of the YouTube website (polling). **Kick**: Kick's public Pusher WebSocket; if Cloudflare blocks the channel lookup, a hidden browser window loads it like a normal browser. **CHZZK**, **SOOP** and **Bilibili**: the chat websockets their own websites use (CHZZK `kr-ssN.chat.naver.com`, SOOP's player chat socket, Bilibili's danmaku socket with a WBI-signed lookup); they share one reconnect loop (`platforms::Runner`). All of these are read without an official API, so a site change may need an update. **Discord**: without a bot, a hidden offscreen window loads Discord's StreamKit chat overlay for the pasted channel link (`platforms/discordkit.rs`) and reads new messages from its page, which needs the Discord desktop app running; with a bot the user creates (Discord forbids automating user accounts), the official Gateway and REST API (`platforms/discord.rs`), which can also send replies; the token is stored like the Twitch login (`discord-bot.bin`: encrypted file on Windows, keychain entry elsewhere), never in the settings file. Debug builds can be pointed at a stand-in server with `IMMERSIVE_CHAT_DISCORD_API` and `IMMERSIVE_CHAT_DISCORD_GATEWAY`.
- Twitch chat commands don't work for third-party apps over IRC, so `/ban`, `/timeout`, `/unban` and `/clear` typed in the reply box go through Helix instead (`twitch::parse_mod_command`, scopes `moderator:manage:banned_users` and `moderator:manage:chat_messages`); `/me` is sent as IRC `ACTION`.
- **Security**: only the app's own pages can talk to the Rust side, and each one only for what it needs. Links open in the browser only if they are https links to Twitch, YouTube, Kick, CHZZK, SOOP, Bilibili, Discord or GitHub. The Twitch login and the Discord bot token never appear in logs or diagnostics.
- Settings: `%APPDATA%/de.snaketech.immersivechat/settings.json` (deleting it resets everything).

## Project layout

```
src-tauri/src/app.rs        windows, tray, hotkeys, login, link to the UI
src-tauri/src/twitch/       chat, login, Helix, badges, 7TV/BTTV/FFZ, channel points, AutoMod, send safety
src-tauri/src/platforms/    YouTube, Kick, CHZZK, SOOP, Bilibili and Discord
src-tauri/src/power.rs      detects waking from sleep
src-tauri/src/snap.rs       edge snapping while moving and resizing the overlay
src-tauri/src/sound.rs      the optional mention / AutoMod sound
src-tauri/src/demo.rs       demo messages (IMMERSIVE_CHAT_DEMO=1)
src-tauri/i18n/*.json       every text of the app, one file per language (a test checks they have the same keys)
src-tauri/src/*.rs          pure logic (IRC, text, filters, themes, settings), with tests
ui/                         overlay, reply box, settings, first-run setup (HTML/CSS/JS, no framework)
```

### Adding a language

1. Add a variant to `Lang` in `src-tauri/src/i18n.rs` and include a new `src-tauri/i18n/<code>.json` there (same keys as `en.json`; a test checks keys and `{placeholders}`).
2. Add the language to the select in `settings.html` and the buttons in `setup.html`. For a new script, name its Windows UI font in `ui/base.css`.
