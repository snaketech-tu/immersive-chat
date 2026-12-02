<div align="center">

<img src="src-tauri/icons/icon.png" width="120" alt="Immersive Chat logo">

# Immersive Chat

**Your Twitch, YouTube, Kick, CHZZK, SOOP and Bilibili chat, right on top of your game.<br>Only you can see it.**

**English** · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · [한국어](README.ko.md)

[![Latest release](https://img.shields.io/github/v/release/snaketech-tu/immersive-chat?style=flat-square&color=7c3aed&label=release)](https://github.com/snaketech-tu/immersive-chat/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/immersive-chat/total?style=flat-square&color=7c3aed)](https://github.com/snaketech-tu/immersive-chat/releases)
[![Windows | macOS | Linux](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-7c3aed?style=flat-square)](#download)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-7c3aed?style=flat-square)](LICENSE)

<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/Windows-7c3aed?style=for-the-badge&logo=windows11&logoColor=white" height="40" alt="Download for Windows"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white" height="40" alt="Download for macOS"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/Linux-7c3aed?style=for-the-badge&logo=linux&logoColor=white" height="40" alt="Download for Linux"></a>

The overlay doesn't show up in your stream, recordings or screenshots.<br>
Press a hotkey to reply without leaving the game: type, hit Enter, and you're back in. **No Alt-Tab.**<br>
Very lightweight: the Windows download is under **3 MB**, and the app uses the WebView already built into your system instead of shipping its own browser.

<img src="docs/screenshots/overlay.png" width="100%" alt="The chat overlay on top of a game">

</div>

## Features

<table>
  <tr>
    <td width="50%" valign="top">
      <b>Very lightweight</b><br>
      Written in Rust with Tauri. The Windows installer is under 3 MB, because the app uses the WebView already built into your system instead of bundling a whole browser like Electron apps. It sits quietly in the tray until you need it.
    </td>
    <td width="50%" valign="top">
      <b>Your language</b><br>
      The app speaks English, German, Simplified Chinese, Japanese and Korean, and CJK chat messages show up with proper fonts.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Invisible to your stream</b><br>
      Hidden from OBS, Discord and recordings on Windows and macOS. Turn that off if you do want to capture it.
    </td>
    <td width="50%" valign="top">
      <b>Reply without Alt-Tab</b><br>
      A hotkey opens a reply box over the game. Enter sends it and puts you straight back in. Replies go to Twitch and YouTube.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Six platforms at once</b><br>
      Twitch, YouTube and Kick, plus CHZZK, SOOP and Bilibili, in one chat, with 7TV, BetterTTV and FrankerFaceZ emotes, badges, subs, raids and channel points.
    </td>
    <td valign="top">
      <b>Click-through</b><br>
      The overlay never gets in the way of your mouse or keyboard.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>11 chat designs</b><br>
      Plus a theme editor to make your own. Import and export themes as files.
    </td>
    <td valign="top">
      <b>Stays where you put it</b><br>
      Remembers position and size, also across several monitors, and snaps to screen edges.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Fades out when quiet</b><br>
      Chat disappears when nothing happens and comes back while you reply.
    </td>
    <td valign="top">
      <b>Filters</b><br>
      Hide bots, <code>!commands</code> and users you don't want to see.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>Safe replies</b><br>
      Stays under Twitch's rate limits and tells you why Twitch refused a message.
    </td>
    <td valign="top">
      <b>Reconnects by itself</b><br>
      After sleep or a Wi-Fi switch.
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

On the first start, a short setup walks you through everything in about a minute: your channels on Twitch, YouTube, Kick, CHZZK, SOOP and Bilibili, an optional Twitch login for replying, the hotkeys and where to put the overlay.

<table>
  <tr>
    <td width="25%" align="center"><img src="docs/screenshots/setup-welcome.png" alt="Setup: welcome"><br><sub>1. Welcome</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-channel.png" alt="Setup: pick your channels"><br><sub>2. Pick your channels</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-hotkeys.png" alt="Setup: hotkeys"><br><sub>3. Choose hotkeys</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-done.png" alt="Setup: all set"><br><sub>4. All set</sub></td>
  </tr>
</table>

**Tip:** set your game to **borderless window**. No overlay can draw over *exclusive* fullscreen, and borderless looks the same.

You can run the setup again any time from the tray icon. Left-click the tray icon for all settings.

## Hotkeys

<table>
  <tr>
    <td width="50%" valign="top">

**In the game**

| Key | What it does |
| --- | --- |
| `Ctrl+Shift+Enter` | Reply from the game |
| `Ctrl+Shift+O` | Show or hide the overlay |
| `Ctrl+Shift+L` | Move and resize the overlay |

The overlay snaps to screen edges. Keep dragging to pull it off again, or hold `Shift` to skip snapping.

</td>
    <td width="50%" valign="top">

**In the reply box**

| Key | What it does |
| --- | --- |
| `Enter` | Send and jump back into the game |
| `Esc` | Cancel (your draft is kept) |
| `Tab` | Complete emotes, `:emoji` and `@names` |
| `Ctrl+E` | Emote and emoji picker |
| `Ctrl+↑` / `Ctrl+↓` | Pick a message to reply to |
| `Ctrl+Tab` | Switch between Twitch and YouTube |
| `↑` | Bring back what you sent before |

</td>
  </tr>
</table>

All hotkeys can be changed in the settings.

<table>
  <tr>
    <td width="33%" align="center"><img src="docs/screenshots/reply.png" alt="The reply box above the overlay"><br><sub>Reply right from the game</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/settings.png" alt="The settings window"><br><sub>All settings in one place</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/themes.png" alt="Theme gallery in the settings"><br><sub>Pick a design or make your own</sub></td>
  </tr>
</table>

## Good to know

- **Replying** works for Twitch and YouTube. Kick, CHZZK, SOOP and Bilibili are read-only. Bilibili hides the sender names from viewers who are not logged in, so they show up hidden. To reply on Twitch you need a free Twitch Client ID once; the setup shows you how, step by step. To reply on YouTube, log in to YouTube once in the settings (YouTube page). YouTube allows 200 characters per message and has no reply threads, so a reply starts with @name.
- While the reply box is open the game briefly loses focus. Some games pause or show the cursor then.
- Games with anti-cheat that cover all other windows can hide the overlay. Pressing `Ctrl+Shift+O` twice usually brings it back.
- Channel point redemptions only show for your own channel (a Twitch rule).
- Messages AutoMod holds back show up in the overlay for the broadcaster and moderators. Allow or deny them in the reply box (`Alt+A` / `Alt+D`). After updating from an older version, log out of Twitch and in again once so the app gets the new permission.
- **macOS and Linux:** after sending a reply, click back into your game (on Windows it gets the focus back by itself). Edge snapping is Windows-only.
- **Linux:** hiding the overlay from screen capture isn't possible there, so it will show up in OBS.
- Found a bug? Use **Settings → Help → Report a bug**, which collects diagnostics for you.

## For developers

Build instructions, demo mode and how it all works: [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## License

Immersive Chat is licensed under the [Apache License 2.0](LICENSE). See [NOTICE](NOTICE) for the copyright notice.

<div align="center">
<br>
<sub>Made by <a href="https://github.com/snaketech-tu">SnakeTech</a> · <a href="LICENSE">Apache License 2.0</a></sub>
</div>
