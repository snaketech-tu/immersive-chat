<div align="center">

<img src="src-tauri/icons/icon.png" width="112" alt="Immersive Chat logo">

# Immersive Chat

**Your stream chat, right on top of your game. Only you can see it.**<br>
Read Twitch, YouTube, Kick, CHZZK, SOOP, Bilibili and a Discord channel in one overlay, and reply without ever leaving the game.

**English** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

[![Latest release](https://img.shields.io/github/v/release/snaketech-tu/immersive-chat?style=flat-square&color=7c3aed&label=release)](https://github.com/snaketech-tu/immersive-chat/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/immersive-chat/total?style=flat-square&color=7c3aed)](https://github.com/snaketech-tu/immersive-chat/releases)
[![Windows | macOS | Linux](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-7c3aed?style=flat-square)](#download)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-7c3aed?style=flat-square)](LICENSE)

<br>

<img src="docs/showcase.gif" width="100%" alt="Chat messages from six platforms arrive in the overlay; a hotkey opens the reply box, a reply is typed and sent, and the box closes again">

<sub>Real app, real speed: messages arrive, <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> opens the reply box, <kbd>Ctrl</kbd>+<kbd>↑</kbd> picks a message, <kbd>Enter</kbd> sends it and you're back in the game. <a href="docs/showcase.mp4">Watch as MP4</a></sub>

<br>

<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/Windows-7c3aed?style=for-the-badge&logo=windows11&logoColor=white" height="40" alt="Download for Windows"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white" height="40" alt="Download for macOS"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/Linux-7c3aed?style=for-the-badge&logo=linux&logoColor=white" height="40" alt="Download for Linux"></a>

<sub>Free and open source · under 3 MB on Windows · updates itself</sub>

</div>

<br>

<table>
  <tr>
    <td width="33%" valign="top">
      <h3>Invisible to your stream</h3>
      Hidden from OBS, Discord, recordings and screenshots on Windows and macOS. Your viewers see the game, you see the chat.
    </td>
    <td width="33%" valign="top">
      <h3>Reply without Alt-Tab</h3>
      One hotkey opens a reply box over the game. Type, press <kbd>Enter</kbd>, and the game has the focus again. Replies go to Twitch, YouTube and Discord.
    </td>
    <td width="33%" valign="top">
      <h3>Seven platforms, one chat</h3>
      Every chat in one list, plus a Discord channel of your choice, with 7TV, BetterTTV and FrankerFaceZ emotes, badges, subs, raids and channel points.
    </td>
  </tr>
</table>

<div align="center">
<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/platforms-dark.svg">
  <img src="docs/platforms-light.svg" alt="Twitch, YouTube, Kick, CHZZK, SOOP, Bilibili and Discord">
</picture>
</div>

## Features

<table>
  <tr>
    <td width="33%" valign="top">
      <b>Click-through</b><br>
      The overlay never catches your mouse or keyboard. The game gets every click.
    </td>
    <td width="33%" valign="top">
      <b>Stays where you put it</b><br>
      Remembers position and size, also across several monitors, and snaps to screen edges.
    </td>
    <td width="33%" valign="top">
      <b>11 chat designs</b><br>
      From minimal to bubbles and neon, plus a theme editor. Import and export themes as files.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Fades out when quiet</b><br>
      Messages disappear after a while and come back while you reply.
    </td>
    <td valign="top">
      <b>Filters</b><br>
      Hide bots, <code>!commands</code> and users you don't want to see.
    </td>
    <td valign="top">
      <b>Moderation</b><br>
      Messages AutoMod holds back show up for you, and you allow or deny them right from the reply box.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Safe replies</b><br>
      Stays under Twitch's rate limits and tells you why Twitch refused a message.
    </td>
    <td valign="top">
      <b>Your language</b><br>
      English, German, Simplified Chinese, Japanese and Korean, with proper fonts for CJK chat.
    </td>
    <td valign="top">
      <b>Very lightweight</b><br>
      Rust and Tauri on the WebView already built into your system, instead of a bundled browser. Reconnects by itself after sleep or a Wi-Fi switch.
    </td>
  </tr>
</table>

## Download

Get the file for your system from [**Releases**](https://github.com/snaketech-tu/immersive-chat/releases/latest). The app updates itself when a new version is out.

| System | File | First start |
| --- | --- | --- |
| **Windows** 10 (2004) or newer | `…_x64-setup.exe` | No admin rights needed. SmartScreen may warn because the app isn't signed yet: click **More info → Run anyway**. |
| **macOS** 10.15 or newer | `…_universal.dmg` | Drag the app to Applications. It isn't notarized yet, so macOS blocks the first start: open **System Settings → Privacy & Security** and click **Open Anyway**. |
| **Linux** (x64) | `.AppImage`, `.deb` or `.rpm` | Make the AppImage executable (`chmod +x`) and run it, or install the `.deb` / `.rpm` package. |

## Quick start

On the first start, a short setup walks you through everything in about a minute: your channels, an optional Twitch login for replying, the hotkeys and where to put the overlay.

<table>
  <tr>
    <td width="25%" align="center"><img src="docs/screenshots/setup-welcome.png" alt="Setup: welcome"><br><sub><b>1</b> · Welcome</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-channel.png" alt="Setup: pick your channels"><br><sub><b>2</b> · Pick your channels</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-hotkeys.png" alt="Setup: hotkeys"><br><sub><b>3</b> · Choose hotkeys</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-done.png" alt="Setup: all set"><br><sub><b>4</b> · All set</sub></td>
  </tr>
</table>

> [!TIP]
> Set your game to **borderless window**. No overlay can draw over *exclusive* fullscreen, and borderless looks the same.

You can run the setup again any time from the tray icon. Left-click the tray icon for all settings.

## Hotkeys

<table>
  <tr>
    <td width="50%" valign="top">

**In the game**

| Key | What it does |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | Reply from the game |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> | Show or hide the overlay |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | Move and resize the overlay |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd> | Show the chat history over the game: <kbd>Page Up</kbd> / <kbd>Page Down</kbd> scroll, <kbd>Esc</kbd> closes |

The overlay snaps to screen edges. Keep dragging to pull it off again, or hold <kbd>Shift</kbd> to skip snapping.

</td>
    <td width="50%" valign="top">

**In the reply box**

| Key | What it does |
| --- | --- |
| <kbd>Enter</kbd> | Send and jump back into the game |
| <kbd>Esc</kbd> | Cancel (your draft is kept) |
| <kbd>Tab</kbd> | Complete emotes, `:emoji` and `@names` |
| <kbd>Ctrl</kbd>+<kbd>E</kbd> | Emote and emoji picker |
| <kbd>Ctrl</kbd>+<kbd>↑</kbd> / <kbd>Ctrl</kbd>+<kbd>↓</kbd> | Pick a message to reply to |
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> or mouse wheel | Scroll back through the chat (<kbd>Ctrl</kbd>+<kbd>End</kbd> returns to live chat) |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | Switch between Twitch, YouTube and Discord |
| <kbd>↑</kbd> | Bring back what you sent before |

</td>
  </tr>
</table>

All hotkeys can be changed in the settings.

## A closer look

<table>
  <tr>
    <td width="33%" align="center"><img src="docs/screenshots/reply.png" alt="The reply box above the overlay"><br><sub>Reply right from the game</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/settings.png" alt="The settings window"><br><sub>All settings in one place</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/themes.png" alt="Theme gallery in the settings"><br><sub>Pick a design or make your own</sub></td>
  </tr>
</table>

## Good to know

<details>
<summary><b>Replying on Twitch, YouTube and Discord</b></summary>
<br>

Replying works for Twitch, YouTube and Discord. Kick, CHZZK, SOOP and Bilibili are read-only. To reply on Twitch you need a free Twitch Client ID once; the setup shows you how, step by step. To reply on YouTube, log in to YouTube once in the settings (YouTube page). YouTube allows 200 characters per message and has no reply threads, so a reply starts with @name.

While the reply box is open the game briefly loses focus. Some games pause or show the cursor then.
</details>

<details>
<summary><b>Showing a Discord channel</b></summary>
<br>

Open the channel in Discord, right-click it, choose **Copy Link**, and paste the link under **Settings → Platforms → Discord** (or in the setup). Immersive Chat then shows the channel through Discord's own StreamKit overlay, the same one streamers use in OBS. It needs no bot, but the Discord desktop app has to be open and signed in, and the first time Discord may ask you to authorize StreamKit. New messages appear as they come in; older ones are not shown.

Replying is optional and needs a bot of your own, because Discord does not allow apps to post with your own account. Create it once in the Discord Developer Portal, switch on "Message Content Intent", paste its token in the "Reply with a bot" section and invite it to your server; the settings walk you through it. With a bot, the channel is read through the bot instead (works without the Discord app), and replies are posted under the bot's name (up to 2000 characters). Spoilers stay hidden in the overlay. Discord asks bots that can see more than 10,000 people in total to apply for message access.

</details>

<details>
<summary><b>The overlay doesn't show up in a game</b></summary>
<br>

No overlay can draw over *exclusive* fullscreen, so switch the game to borderless window. Games with anti-cheat that cover all other windows can hide the overlay too. Pressing <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> twice usually brings it back.
</details>

<details>
<summary><b>AutoMod and channel points</b></summary>
<br>

Messages AutoMod holds back show up in the overlay for the broadcaster and moderators. Allow or deny them in the reply box (<kbd>Alt</kbd>+<kbd>A</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd>). After updating from an older version, log out of Twitch and in again once so the app gets the new permission.

Channel point redemptions only show for your own channel (a Twitch rule).
</details>

<details>
<summary><b>macOS and Linux</b></summary>
<br>

After sending a reply, click back into your game (on Windows it gets the focus back by itself). Edge snapping is Windows-only. On Linux, hiding the overlay from screen capture isn't possible, so it will show up in OBS.
</details>

<details>
<summary><b>Bilibili sender names</b></summary>
<br>

Bilibili hides the sender names from viewers who are not logged in, so they show up hidden.
</details>

Found a bug? Use **Settings → Help → Report a bug**, which collects diagnostics for you.

## For developers

Build instructions, demo mode and how it all works: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## License

Immersive Chat is licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for the copyright notice.

<div align="center">
<br>
<img src="src-tauri/icons/icon.png" width="40" alt=""><br>
<sub>Made by <a href="https://github.com/snaketech-tu">SnakeTech</a> · <a href="LICENSE">Apache License 2.0</a></sub>
</div>
