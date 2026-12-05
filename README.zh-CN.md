<div align="center">

<img src="src-tauri/icons/icon.png" width="120" alt="Immersive Chat 图标">

# Immersive Chat

**把你的 Twitch、YouTube、Kick、CHZZK、SOOP、哔哩哔哩聊天和一个 Discord 频道直接放在游戏画面上方。<br>只有你自己能看到。**

[English](README.md) · **简体中文** · [日本語](README.ja.md) · [한국어](README.ko.md)

[![Latest release](https://img.shields.io/github/v/release/snaketech-tu/immersive-chat?style=flat-square&color=7c3aed&label=release)](https://github.com/snaketech-tu/immersive-chat/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/immersive-chat/total?style=flat-square&color=7c3aed)](https://github.com/snaketech-tu/immersive-chat/releases)
[![Windows | macOS | Linux](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-7c3aed?style=flat-square)](#下载)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-7c3aed?style=flat-square)](LICENSE)

<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/Windows-7c3aed?style=for-the-badge&logo=windows11&logoColor=white" height="40" alt="下载 Windows 版"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white" height="40" alt="下载 macOS 版"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest"><img src="https://img.shields.io/badge/Linux-7c3aed?style=for-the-badge&logo=linux&logoColor=white" height="40" alt="下载 Linux 版"></a>

叠加层不会出现在你的直播、录像或截图中。<br>
按下快捷键即可在游戏中回复：输入、按 Enter，马上回到游戏。**无需 Alt-Tab。**<br>
非常轻量：Windows 安装包不到 **3 MB**，应用使用系统自带的 WebView，而不是自带一整个浏览器。

<img src="docs/showcase.gif" width="100%" alt="六个平台的聊天消息出现在叠加层中，按快捷键打开回复框，输入并发送回复">

</div>

## 功能

<table>
  <tr>
    <td width="50%" valign="top">
      <b>非常轻量</b><br>
      使用 Rust 和 Tauri 编写。Windows 安装包不到 3 MB，因为应用使用系统自带的 WebView，而不像 Electron 应用那样打包一整个浏览器。它安静地待在托盘里，需要时随时可用。
    </td>
    <td width="50%" valign="top">
      <b>支持你的语言</b><br>
      应用支持英语、德语、简体中文、日语和韩语，中日韩聊天消息也会以合适的字体显示。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>直播中不可见</b><br>
      在 Windows 和 macOS 上对 OBS、Discord 和录像隐藏。如果你确实想捕获它，也可以关闭此功能。
    </td>
    <td width="50%" valign="top">
      <b>无需 Alt-Tab 即可回复</b><br>
      快捷键会在游戏上方打开回复框。按 Enter 发送后直接回到游戏。回复可以发送到 Twitch、YouTube 和 Discord。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>同时支持七个平台</b><br>
      Twitch、YouTube、Kick 以及 CHZZK、SOOP、哔哩哔哩和你选的 Discord 频道合并在一个聊天中，支持 7TV、BetterTTV 和 FrankerFaceZ 表情、徽章、订阅、突袭和频道积分。
    </td>
    <td valign="top">
      <b>点击穿透</b><br>
      叠加层永远不会妨碍你的鼠标和键盘。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>11 种聊天设计</b><br>
      还有主题编辑器可以制作你自己的主题。主题可以作为文件导入和导出。
    </td>
    <td valign="top">
      <b>放在哪里就留在哪里</b><br>
      记住位置和大小，多显示器也没问题，并且会吸附到屏幕边缘。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>安静时自动淡出</b><br>
      没有新消息时聊天会消失，回复时会重新出现。
    </td>
    <td valign="top">
      <b>过滤</b><br>
      隐藏机器人、<code>!命令</code> 以及你不想看到的用户。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>安全回复</b><br>
      遵守 Twitch 的频率限制，并告诉你 Twitch 拒绝消息的原因。
    </td>
    <td valign="top">
      <b>自动重新连接</b><br>
      睡眠唤醒或切换 Wi-Fi 后自动恢复。
    </td>
  </tr>
</table>

## 下载

从 [**Releases**](https://github.com/snaketech-tu/immersive-chat/releases/latest) 下载适合你系统的文件。有新版本时应用会自动更新。

| 系统 | 文件 | 首次启动 |
| --- | --- | --- |
| **Windows** 10 (2004) 或更新版本 | `…_x64-setup.exe` | 不需要管理员权限。由于应用尚未签名，SmartScreen 可能会发出警告：点击 **更多信息 → 仍要运行**。 |
| **macOS** 10.15 或更新版本 | `…_universal.dmg` | 将应用拖到“应用程序”文件夹。应用尚未经过公证，因此 macOS 会阻止首次启动：打开 **系统设置 → 隐私与安全性**，然后点击 **仍要打开**。 |
| **Linux** (x64) | `.AppImage`、`.deb` 或 `.rpm` | 为 AppImage 添加可执行权限（`chmod +x`）后运行，或安装 `.deb` / `.rpm` 软件包。 |

## 快速上手

首次启动时，一个简短的设置向导会在大约一分钟内带你完成所有设置：你在 Twitch、YouTube、Kick、CHZZK、SOOP 和哔哩哔哩上的频道、用于回复的 Twitch 登录（可选）、快捷键以及叠加层的位置。

<table>
  <tr>
    <td width="25%" align="center"><img src="docs/screenshots/setup-welcome.png" alt="设置向导：欢迎"><br><sub>1. 欢迎</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-channel.png" alt="设置向导：选择频道"><br><sub>2. 选择频道</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-hotkeys.png" alt="设置向导：快捷键"><br><sub>3. 选择快捷键</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-done.png" alt="设置向导：完成"><br><sub>4. 全部完成</sub></td>
  </tr>
</table>

**提示：** 将游戏设置为 **无边框窗口**。任何叠加层都无法显示在*独占*全屏上方，而无边框窗口看起来完全一样。

你可以随时通过托盘图标重新运行设置向导。左键点击托盘图标可打开所有设置。

截图为英文界面。语言可以在设置向导的第一步或设置中切换。

## 快捷键

<table>
  <tr>
    <td width="50%" valign="top">

**在游戏中**

| 按键 | 作用 |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Enter</kbd> | 在游戏中回复 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> | 显示或隐藏叠加层 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | 移动叠加层并调整大小 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd> | 在游戏上显示聊天记录（<kbd>Page Up</kbd> / <kbd>Page Down</kbd> 滚动，<kbd>Esc</kbd> 关闭） |

叠加层会吸附到屏幕边缘。继续拖动即可脱离，或按住 <kbd>Shift</kbd> 跳过吸附。

</td>
    <td width="50%" valign="top">

**在回复框中**

| 按键 | 作用 |
| --- | --- |
| <kbd>Enter</kbd> | 发送并立即回到游戏 |
| <kbd>Esc</kbd> | 取消（草稿会保留） |
| <kbd>Tab</kbd> | 补全表情、`:emoji` 和 `@名字` |
| <kbd>Ctrl</kbd>+<kbd>E</kbd> | 表情和 Emoji 选择器 |
| <kbd>Ctrl</kbd>+<kbd>↑</kbd> / <kbd>Ctrl</kbd>+<kbd>↓</kbd> | 选择要回复的消息 |
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> 或鼠标滚轮 | 向上翻看聊天记录（按 <kbd>Ctrl</kbd>+<kbd>End</kbd> 返回实时聊天） |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | 在 Twitch、YouTube 和 Discord 之间切换 |
| <kbd>↑</kbd> | 找回之前发送的内容 |

</td>
  </tr>
</table>

所有快捷键都可以在设置中更改。

<table>
  <tr>
    <td width="33%" align="center"><img src="docs/screenshots/reply.png" alt="叠加层上方的回复框"><br><sub>直接在游戏中回复</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/settings.png" alt="设置窗口"><br><sub>所有设置一目了然</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/themes.png" alt="设置中的主题库"><br><sub>选择一个设计或制作你自己的</sub></td>
  </tr>
</table>

## 须知

- **回复** 支持 Twitch、YouTube 和 Discord。Kick、CHZZK、SOOP 和哔哩哔哩为只读。哔哩哔哩不会向未登录的观众显示发送者昵称，所以昵称会被隐藏。要在 Twitch 回复，你需要一次性创建一个免费的 Twitch 客户端 ID，设置向导会一步步告诉你怎么做。要在 YouTube 回复，请在设置（YouTube 页面）中登录一次 YouTube。YouTube 每条消息最多 200 个字符，且没有回复线程，所以回复会以 @名字 开头。
- **Discord：** 在 Discord 中右键点击频道，选择“复制链接”，然后粘贴到 **设置 → 平台 → Discord**（或设置向导）中。Immersive Chat 通过 Discord 官方的 StreamKit 叠加层（OBS 里用的那个）显示频道，不需要机器人，但 Discord 桌面应用必须打开并已登录，第一次可能会要求你授权 StreamKit。只显示新消息。回复是可选的，需要你自己创建的机器人（Discord 禁止用自己的账号自动发消息）。在 Discord 开发者门户中创建一次，开启“Message Content Intent”，把令牌粘贴到“用机器人回复”一栏，再邀请它加入你的服务器。有机器人时改由机器人读取（不需要 Discord 应用），回复以机器人的名字发出（最多 2000 个字符）。能看到总计超过 10,000 名用户的机器人，可能会被 Discord 要求申请消息访问权限。
- 回复框打开时，游戏会短暂失去焦点。有些游戏会因此暂停或显示鼠标指针。
- 带有反作弊并覆盖所有其他窗口的游戏可能会遮住叠加层。连按两次 <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>O</kbd> 通常可以让它重新出现。
- 频道积分兑换只会在你自己的频道中显示（Twitch 的规定）。
- 被 AutoMod 拦截的消息会显示在主播和房管的悬浮窗中，可在回复框中允许或拒绝（<kbd>Alt</kbd>+<kbd>A</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd>）。从旧版本更新后，请退出 Twitch 并重新登录一次，以授予新权限。
- **macOS 和 Linux：** 发送回复后，请点击游戏窗口回到游戏（在 Windows 上会自动恢复焦点）。边缘吸附仅在 Windows 上可用。
- **Linux：** 在 Linux 上无法对屏幕捕获隐藏叠加层，因此它会出现在 OBS 中。
- 发现了问题？使用 **设置 → 帮助 → 报告问题**，它会为你收集诊断信息。

## 开发者

构建说明、演示模式以及工作原理（英文）：[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)。

## 许可证

Immersive Chat 采用 [Apache License 2.0](LICENSE) 许可证。版权声明见 [NOTICE](NOTICE)。

<div align="center">
<br>
<sub>由 <a href="https://github.com/snaketech-tu">SnakeTech</a> 制作 · <a href="LICENSE">Apache License 2.0</a></sub>
</div>
