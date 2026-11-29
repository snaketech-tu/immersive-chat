<img src="src-tauri/icons/icon.png" width="96" alt="Immersive Chat logo">

# Immersive Chat

**Your Twitch, YouTube and Kick chat, right on top of your game. Only you can see it.**

The overlay doesn't show up in your stream, recordings or screenshots. Press a hotkey to reply without leaving the game: type, hit Enter, and you're back in. No Alt-Tab.

![The chat overlay on top of a game](docs/screenshots/overlay.png)

## Download

1. Get the latest installer (`.exe`) from [**Releases**](https://github.com/snaketech-tu/immersive-chat/releases). No admin rights needed.
2. Windows SmartScreen may warn because the app isn't signed yet: click **More info → Run anyway**.

Needs Windows 10 (2004) or newer.

## Quick start

On the first start, a short setup walks you through everything in about a minute: your channel, an optional Twitch login for replying, the hotkeys and where to put the overlay.

<p>
  <img src="docs/screenshots/setup-welcome.png" width="49%" alt="Setup: welcome">
  <img src="docs/screenshots/setup-channel.png" width="49%" alt="Setup: pick your channel">
  <img src="docs/screenshots/setup-hotkeys.png" width="49%" alt="Setup: hotkeys">
  <img src="docs/screenshots/setup-done.png" width="49%" alt="Setup: all set">
</p>

**One important tip:** set your game to **borderless window**. No overlay can draw over *exclusive* fullscreen, and borderless looks the same.

You can run the setup again any time from the tray icon. Left-click the tray icon for all settings.

## Hotkeys

| Key | What it does |
| --- | --- |
| `Ctrl+Shift+Enter` | Reply from the game |
| `Ctrl+Shift+O` | Show or hide the overlay |
| `Ctrl+Shift+L` | Move and resize the overlay (it snaps to screen edges, keep dragging to pull it off; hold `Shift` to skip snapping) |

In the reply box:

| Key | What it does |
| --- | --- |
| `Enter` / `Esc` | Send and jump back into the game / cancel (your draft is kept) |
| `Tab` | Complete emotes, `:emoji` and `@names` |
| `Ctrl+E` | Emote and emoji picker |
| `Ctrl+↑` / `Ctrl+↓` | Pick a message to reply to |
| `↑` | Bring back what you sent before |

All hotkeys can be changed in the settings.

![The reply box next to the overlay](docs/screenshots/reply.png)

## Features

- **Invisible to OBS, Discord and recordings.** Turn that off if you do want to capture it.
- **Twitch, YouTube and Kick at once**, with 7TV, BetterTTV and FrankerFaceZ emotes, badges, subs, raids and channel point redemptions.
- **Click-through**: the overlay never gets in the way of your mouse or keyboard.
- **11 chat designs** and a theme editor to make your own. Import and export themes as files.
- **Remembers its position and size**, also across several monitors, and snaps to screen edges.
- **Fades out** when chat is quiet and comes back while you reply.
- **Filters** for bots, `!commands` and users you don't want to see.
- **Safe replies**: stays under Twitch's rate limits and shows you why Twitch refused a message.
- **Reconnects** by itself after sleep or a Wi-Fi switch.
- English and German.

![Theme gallery in the settings](docs/screenshots/themes.png)

## Good to know

- **Replying** works for Twitch. YouTube and Kick are read-only. To reply you need a free Twitch Client ID once; the setup shows you how, step by step.
- While the reply box is open the game briefly loses focus. Some games pause or show the cursor then.
- Games with anti-cheat that cover all other windows can hide the overlay. Pressing `Ctrl+Shift+O` twice usually brings it back.
- Channel point redemptions only show for your own channel (a Twitch rule).
- Found a bug? Use **Settings → Help → Report a bug**, which collects diagnostics for you.

## For developers

Build instructions, demo mode and how it all works: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## License

MIT
