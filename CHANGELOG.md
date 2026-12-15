# Changelog

What changed in each version, for people using the app. The [release page](https://github.com/snaketech-tu/immersive-chat/releases) of each version has the full notes and the downloads. Versions follow [semantic versioning](https://semver.org).

## 0.10.1 (2026-12-15)

- **No more stray Discord window:** reading a Discord channel without a bot no longer leaves a small chat window on screen that can't be moved. The same fix applies to the hidden YouTube page used for sending, and neither takes the focus away from your game anymore.

## 0.10.0 (2026-12-12)

- **Favorite emotes:** in the emote picker, <kbd>Ctrl</kbd>+<kbd>D</kbd> or a right-click adds an emote or emoji to your favorites (or removes it). Favorites are the first tab, and the picker opens on them.
- **Updates ask first:** a new version is no longer installed on its own. The app asks before installing it, and only while the settings window is open or when you click the update in the tray or the settings. The question lists what is new.
- **Safer logins on macOS and Linux:** the Twitch login and the Discord bot token are kept in the system keychain.
- **Crash reports:** the app writes its log to a file and notes when it crashed, so bug reports can say what happened.
- **Linux on Wayland:** the app starts under XWayland, so hotkeys and always-on-top work.
- **Viewer counter** fades out together with the chat.

## 0.9.0 (2026-12-09)

- **One-click Twitch login:** no need to create your own Twitch app anymore. An own client ID still works and sits under *Advanced*.
- **Moderate from the game:** `/ban`, `/timeout`, `/unban` and `/clear` in the reply box (log in to Twitch once more after updating).
- **Resize from every edge** in move & resize mode; only the edges you move snap.
- **New setup** in five short steps, **themes** with full previews and test backdrops, **sample messages** in edit mode.
- **Sound alerts** for mentions and held AutoMod messages.
- **Simpler settings:** fade, fade timeout and badges are one setting for all platforms.
- **Readable names:** username colors are adjusted to your background.
- **Hotkeys:** new installs use <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd> (reply) and <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F8</kbd> (show/hide); single keys like F-keys work on their own.
- **Quiet autostart:** starting with your PC no longer opens the settings.

## 0.8.0 (2026-12-08)

- **Reply box as a command bar:** about half the size, with the platform switch inside the field and one hint line.
- **Flatter AutoMod and reply rows**, emote picker tabs and search in one row.
- **More reliable reconnecting** for every chat source, also after waking from sleep.

## 0.7.0 (2026-12-05)

- **Discord channel as a source** through Discord's StreamKit overlay (no bot needed).
- **Reply to Discord** with a bot of your own.

## 0.6.0 (2026-12-04)

- **Scroll back through the chat** from the reply box.
- **Optional viewer counter** for Twitch, YouTube, Kick, CHZZK and SOOP.
- **Chat history hotkey** (<kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd>).

## 0.5.1 (2026-12-02)

- **Bilibili works again** after a change on Bilibili's side.
- Clearer message for CHZZK streams that can only be watched in Korea.

## 0.5.0 (2026-12-02)

- **YouTube replies** after logging in to YouTube once in the settings.
- **Kick works again** after Kick changed its chat connection.

## 0.4.2 (2026-12-01)

- **AutoMod:** held Twitch messages show up in the overlay; allow or deny them from the reply box.
- **Redesigned settings.**

## 0.4.1 (2026-11-30)

- **Updates install themselves.**

## 0.4.0 (2026-11-30)

- **CHZZK, SOOP and Bilibili** as read-only chat sources.
- Platform logos next to each message.

## 0.3.2 (2026-11-30)

- Restyled settings, setup and reply box, new logo.
- **Chinese, Japanese and Korean** app languages.
- About 20 fixes from a full review. Licensed under Apache 2.0.

## 0.3.1 (2026-11-29)

- **Auto updater**, new app icon, fixed release builds.

## 0.3.0 (2026-11-29)

- First public release: Twitch chat as a transparent overlay with in-game replies, first-run setup, 8 chat designs, edge snapping, installers for Windows, macOS and Linux.
