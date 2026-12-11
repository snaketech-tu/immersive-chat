# Privacy

Immersive Chat has **no account, no telemetry, no analytics and no server of its own**. It talks directly from your computer to the chat platforms you set up and to GitHub for updates. Nothing about you is sent to the people who make it.

## What stays on your computer

| What | Where |
| --- | --- |
| Settings, channels, themes | `settings.json` in the app's config folder: `%APPDATA%\de.snaketech.immersivechat` (Windows), `~/Library/Application Support/de.snaketech.immersivechat` (macOS), `~/.config/de.snaketech.immersivechat` (Linux). Settings → Help opens it. |
| Twitch login, Discord bot token | Windows: encrypted files (`twitch-token.bin`, `discord-bot.bin`) in the config folder, readable only by your Windows account. macOS and Linux: the system keychain. Never written to the settings file, the log or the diagnostics. |
| YouTube login | The cookies of a YouTube page the app keeps in its own browser profile (`youtube-profile` in the app's local data folder). The app never sees your Google password. "Log out" deletes the profile. |
| Discord without a bot | The browser profile for Discord's StreamKit page (`discord-streamkit` in the local data folder). |
| Log | `immersive-chat.log` and the previous session's `immersive-chat.prev.log` in the app's log folder, for bug reports. They contain connection events and errors, not chat messages or logins. |

Deleting these folders resets the app completely; uninstalling leaves your settings in place in case you reinstall.

## What is sent where

Only to the services you use, and only what's needed to show and send chat:

- **Twitch** (`twitch.tv`): chat, AutoMod, channel points and moderation for the channel you set; your login when you log in. Emotes from **7TV**, **BetterTTV** and **FrankerFaceZ** are looked up for that channel.
- **YouTube** (`youtube.com`): the live chat of the stream you set, and your replies through your logged-in YouTube page.
- **Kick**, **CHZZK** (Naver), **SOOP**, **Bilibili**: the chat of the channel you set.
- **Discord**: the channel you set, through Discord's StreamKit page (which talks to your Discord app), or through Discord's API with your bot.
- **GitHub**: the app checks the latest release for updates.
- **Images** (avatars, badges, emotes) load from the platforms' image servers.
- A **custom web page** you add as a source is loaded in the overlay like in a browser.

Like any internet request, these reveal your IP address to the service. Each platform's own privacy policy applies to what you do there.

## Bug reports

**Settings → Help → Report a bug** opens a prefilled GitHub issue in your browser and copies the diagnostics to the clipboard. Nothing is sent until you submit the issue yourself, and you can read and edit everything first. The diagnostics contain the app version, your system, the channel names and connection states, and recent log lines; never your logins or tokens. GitHub issues are public.
