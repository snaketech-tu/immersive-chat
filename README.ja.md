<div align="center">

<img src="src-tauri/icons/icon.png" width="120" alt="Immersive Chat のロゴ">

# Immersive Chat

**モニター 1 枚で配信する人のためのチャットオーバーレイ。OBS には映りません。**<br>Twitch、YouTube、Kick、CHZZK、SOOP、Bilibili のチャットと Discord チャンネルを、ゲーム画面の上にそのまま表示。見えるのはあなただけです。

[English](README.md) · [简体中文](README.zh-CN.md) · **日本語** · [한국어](README.ko.md)

[![Latest release](https://img.shields.io/github/v/release/snaketech-tu/immersive-chat?style=flat-square&color=7c3aed&label=release)](https://github.com/snaketech-tu/immersive-chat/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/immersive-chat/total?style=flat-square&color=7c3aed)](https://github.com/snaketech-tu/immersive-chat/releases)
[![Windows | macOS | Linux](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-7c3aed?style=flat-square)](#ダウンロード)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-7c3aed?style=flat-square)](LICENSE)

<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Windows-x64-setup.exe"><img src="https://img.shields.io/badge/Windows-7c3aed?style=for-the-badge&logo=windows11&logoColor=white" height="40" alt="Windows 版をダウンロード"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-macOS-universal.dmg"><img src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white" height="40" alt="macOS 版をダウンロード"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Linux-x86_64.AppImage"><img src="https://img.shields.io/badge/Linux-7c3aed?style=for-the-badge&logo=linux&logoColor=white" height="40" alt="Linux 版をダウンロード"></a>

Windows（と macOS 14 以前）では、オーバーレイは配信、録画、スクリーンショットに映りません。<br>
ホットキーを押せば、ゲームを離れずに返信できます。入力して Enter を押せば、すぐにゲームに戻ります（Windows では自動）。**Alt-Tab は不要です。**<br>
とても軽量：Windows 版のダウンロードは **3 MB** 未満。ブラウザーを丸ごと同梱せず、システムに組み込まれた WebView を使います。

<img src="docs/showcase.gif" width="100%" alt="6つのプラットフォームのチャットがオーバーレイに流れ、ホットキーで返信ボックスを開いて返信を送信する様子">

</div>

## ほかの方法との違い

| | Immersive Chat | スマホでチャットを見る | セカンドモニター | ほかのオーバーレイアプリ |
| --- | --- | --- | --- | --- |
| モニター 1 枚で使える | ✅ ゲームの上に表示 | ⚠️ 視線が画面から離れる | ❌ 2 枚目の画面が必要 | ✅ たいてい可能 |
| 配信に映らない | ✅ Windows · ⚠️ macOS 14 以前 | ✅ 画面の外 | ✅ ゲーム画面だけを取り込むなら | ⚠️ アプリによる |
| Alt-Tab なしで返信 | ✅ ホットキーと <kbd>Enter</kbd> | ⚠️ 操作から手が離れる | ❌ クリックか Alt-Tab が必要 | ❌ たいてい閲覧のみ |
| 複数プラットフォームを 1 つのリストに | ✅ 7 つ | ❌ プラットフォームごとにアプリ | ⚠️ ツールによる | ❌ たいてい Twitch のみ |
| ゲーム中にモデレーション | ✅ AutoMod、<code>/ban</code>、<code>/timeout</code> | ⚠️ 各プラットフォームのアプリで | ⚠️ ゲームを離れる | ❌ たいてい不可 |
| 費用 | 無料、オープンソース | 無料 | モニターと机のスペース | さまざま |

<sub>「ほかのオーバーレイアプリ」は一般的な傾向で、特定のアプリを指すものではありません。</sub>

## 機能

<table>
  <tr>
    <td width="50%" valign="top">
      <b>とても軽量</b><br>
      Rust と Tauri で作られています。Electron アプリのようにブラウザーを丸ごと同梱せず、システムに組み込まれた WebView を使うので、Windows のインストーラーは 3 MB 未満です。必要になるまでタスクトレイで静かに待機します。
    </td>
    <td width="50%" valign="top">
      <b>あなたの言語で</b><br>
      アプリは英語、ドイツ語、簡体字中国語、日本語、韓国語に対応。中国語・日本語・韓国語のチャットも適切なフォントで表示されます。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>配信には映らない</b><br>
      Windows（と macOS 14 以前）では OBS、Discord、録画から隠れます。キャプチャしたい場合はオフにできます。
    </td>
    <td width="50%" valign="top">
      <b>Alt-Tab なしで返信</b><br>
      ホットキーでゲームの上に返信ボックスが開きます。Enter で送信すると、そのままゲームに戻ります。返信は Twitch、YouTube、Discord に送れます。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>7 つのプラットフォームを同時に</b><br>
      Twitch、YouTube、Kick に加えて CHZZK、SOOP、Bilibili、好きな Discord チャンネルも 1 つのチャットにまとめて表示。7TV、BetterTTV、FrankerFaceZ のエモート、バッジ、サブスク、レイド、チャンネルポイントにも対応しています。
    </td>
    <td valign="top">
      <b>クリックを通す</b><br>
      オーバーレイがマウスやキーボードの邪魔をすることはありません。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>11 種類のチャットデザイン</b><br>
      テーマエディターで自分だけのデザインも作れます。テーマはファイルとしてインポート・エクスポートできます。
    </td>
    <td valign="top">
      <b>置いた場所をそのまま記憶</b><br>
      端や角のどこからでもサイズを変えられます。複数のモニターでも位置とサイズを覚えていて、画面の端に吸着します。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>静かなときはフェードアウト</b><br>
      何も起きていないときはチャットが消え、返信中は再び表示されます。
    </td>
    <td valign="top">
      <b>フィルター</b><br>
      ボット、<code>!コマンド</code>、見たくないユーザーを非表示にできます。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>安全な返信</b><br>
      Twitch のレート制限を守り、メッセージが拒否された理由を教えてくれます。
    </td>
    <td valign="top">
      <b>自動で再接続</b><br>
      スリープからの復帰や Wi-Fi の切り替え後も自動で再接続します。
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>ゲーム中にモデレーション</b><br>
      AutoMod が保留したメッセージを許可・拒否し、返信ボックスから <code>/ban</code>、<code>/timeout</code>、<code>/unban</code>、<code>/clear</code> も使えます。
    </td>
    <td valign="top">
      <b>メンションを音でお知らせ</b><br>
      オプション：メンションされたときや AutoMod がメッセージを保留したときに小さな音が鳴るので、チャットを見続けなくても大丈夫です。
    </td>
  </tr>
</table>

## ダウンロード

[**Releases**](https://github.com/snaketech-tu/immersive-chat/releases/latest) からお使いのシステム用のファイルをダウンロードしてください。新しいバージョンが出ると、インストールするかどうかアプリが確認します。

| システム | ファイル | 初回起動 |
| --- | --- | --- |
| **Windows** 10 (2004) 以降 | [**インストーラー (.exe)**](https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Windows-x64-setup.exe) | 管理者権限は不要です。SmartScreen が警告を出したら **詳細情報 → 実行** をクリックしてください。 |
| **macOS** 10.15 以降 | [**ディスクイメージ (.dmg)**](https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-macOS-universal.dmg) | アプリを「アプリケーション」にドラッグします。初回起動が macOS にブロックされたら、**システム設定 → プライバシーとセキュリティ** を開き、**このまま開く** をクリックしてください。 |
| **Linux** (x64) | [**AppImage**](https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Linux-x86_64.AppImage) · [.deb / .rpm](https://github.com/snaketech-tu/immersive-chat/releases/latest) | AppImage に実行権限を付けて（`chmod +x`）起動するか、`.deb` / `.rpm` パッケージをインストールしてください。 |

> [!IMPORTANT]
> **Windows** ではすべての機能が使えます。**macOS：** 返信を送ったらゲームをクリックして戻ってください（Windows では自動）。端への吸着もありません。macOS 15 以降は Apple がアプリによる画面キャプチャからの非表示を認めなくなったため、OBS の「macOS 画面キャプチャ」に映ります。ゲームのウィンドウだけをキャプチャしてください。**Linux（実験的）：** 画面キャプチャからオーバーレイを隠せないため、ゲームのウィンドウキャプチャを使ってください。ホットキーと最前面表示には X11 が必要です。Wayland のデスクトップでは自動的に XWayland で起動し、X11 のウィンドウ（Proton を含むほとんどのゲーム）にフォーカスがあるときにホットキーが使えます。

## はじめかた

初回起動時に短いセットアップが表示され、約 1 分ですべてを案内します。Twitch、YouTube、Kick、CHZZK、SOOP、Bilibili、Discord のチャンネル、ワンクリックの Twitch ログイン（返信用）、オーバーレイの配置です。最後に必要な 4 つのホットキーを確認できます。

<table>
  <tr>
    <td width="25%" align="center"><img src="docs/screenshots/setup-welcome.png" alt="セットアップ：ようこそ"><br><sub>1. ようこそ</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-channel.png" alt="セットアップ：チャンネルを選ぶ"><br><sub>2. チャンネルを選ぶ</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-overlay.png" alt="セットアップ：オーバーレイの配置"><br><sub>4. オーバーレイを配置</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-done.png" alt="セットアップ：準備完了"><br><sub>5. 準備完了</sub></td>
  </tr>
</table>

**ヒント：** ゲームを **ボーダーレスウィンドウ** に設定してください。どんなオーバーレイも*排他的*フルスクリーンの上には表示できません。ボーダーレスなら見た目は同じです。

セットアップはトレイアイコンからいつでも再実行できます。トレイアイコンを左クリックするとすべての設定が開きます。

スクリーンショットは英語の画面です。言語はセットアップの最初のステップか設定で切り替えられます。

## ホットキー

<table>
  <tr>
    <td width="50%" valign="top">

**ゲーム中**

| キー | 動作 |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd> | ゲームから返信 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F8</kbd> | オーバーレイの表示 / 非表示 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | オーバーレイの移動とサイズ変更 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd> | ゲーム上でチャット履歴を表示（<kbd>Page Up</kbd> / <kbd>Page Down</kbd> でスクロール、<kbd>Esc</kbd> で閉じる） |

オーバーレイは画面の端に吸着します。そのままドラッグを続けると離れ、<kbd>Shift</kbd> を押しながらだと吸着しません。

</td>
    <td width="50%" valign="top">

**返信ボックス内**

| キー | 動作 |
| --- | --- |
| <kbd>Enter</kbd> | 送信してゲームに戻る |
| <kbd>Esc</kbd> | キャンセル（下書きは残ります） |
| <kbd>Tab</kbd> | エモート、`:emoji`、`@名前` を補完 |
| <kbd>Ctrl</kbd>+<kbd>E</kbd> | エモートと絵文字の選択 |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> または右クリック（選択画面で） | エモートや絵文字をお気に入りに追加・削除（お気に入りは最初のタブ） |
| <kbd>Ctrl</kbd>+<kbd>↑</kbd> / <kbd>Ctrl</kbd>+<kbd>↓</kbd> | 返信するメッセージを選ぶ |
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> またはマウスホイール | チャット履歴をさかのぼる（<kbd>Ctrl</kbd>+<kbd>End</kbd> でライブに戻る） |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | Twitch、YouTube、Discord を切り替える |
| <kbd>↑</kbd> | 以前に送った内容を呼び出す |
| `/ban`、`/timeout 名前 10m`、`/unban`、`/clear` | Twitch チャットのモデレーション（配信者とモデレーター） |

</td>
  </tr>
</table>

ホットキーはすべて設定で変更できます。<kbd>F9</kbd>、<kbd>Insert</kbd>、<kbd>Pause</kbd>、テンキーなどのキー単体も使えます。旧バージョンから更新しても、使っていたホットキーはそのままです。

<table>
  <tr>
    <td width="33%" align="center"><img src="docs/screenshots/reply.png" alt="オーバーレイの上の返信ボックス"><br><sub>ゲームから直接返信</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/settings.png" alt="設定ウィンドウ"><br><sub>すべての設定をひとつの画面に</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/themes.png" alt="設定のテーマギャラリー"><br><sub>デザインを選ぶか、自分で作る</sub></td>
  </tr>
</table>

## 知っておきたいこと

- **返信** は Twitch、YouTube、Discord で使えます。Kick、CHZZK、SOOP、Bilibili は閲覧のみです。Bilibili はログインしていない視聴者には送信者の名前を伏せて表示します。Twitch で返信するには、一度だけワンクリックでログインします。ログインは twitch.tv 上で行われます。YouTube で返信するには、設定（YouTube のページ）で一度 YouTube にログインします。YouTube は 1 メッセージ 200 文字までで、返信スレッドがないため、返信は @名前 で始まります。
- **Discord：** Discord でチャンネルを右クリックして「リンクをコピー」を選び、**設定 → プラットフォーム → Discord**（またはセットアップ）に貼り付けます。Immersive Chat は Discord 公式の StreamKit オーバーレイ（OBS で使われているもの）を通して表示するので、ボットは不要です。ただし Discord デスクトップアプリを起動してログインしておく必要があり、初回は StreamKit の許可を求められることがあります。表示されるのは新しいメッセージだけです。返信は任意で、自分で作るボットが必要です（Discord は自分のアカウントでの自動投稿を禁止しているため）。Discord Developer Portal で一度作成して「Message Content Intent」をオンにし、トークンを「ボットで返信」欄に貼り付けてサーバーに招待します。ボットがある場合はボット経由で読み取り（Discord アプリ不要）、返信はボットの名前で投稿されます（最大 2000 文字）。合計 10,000 人を超えるユーザーが見られるボットは、Discord にメッセージアクセスの申請を求められることがあります。
- 返信ボックスを開いている間、ゲームは一時的にフォーカスを失います。ゲームによっては一時停止したり、カーソルが表示されたりします。
- 他のすべてのウィンドウを覆うアンチチート付きのゲームでは、オーバーレイが隠れることがあります。たいていは <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F8</kbd> を 2 回押すと戻ります。
- チャンネルポイントの引き換えは自分のチャンネルでのみ表示されます（Twitch のルール）。
- AutoMod が保留したメッセージは、配信者とモデレーターのオーバーレイに表示されます。返信ボックスで許可・拒否できます（<kbd>Alt</kbd>+<kbd>A</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd>）。配信者とモデレーターは返信ボックスで `/ban`、`/timeout`、`/unban`、`/clear` も使えます。旧バージョンから更新した場合は、新しい権限のために Twitch から一度ログアウトして再ログインしてください。
- **macOS と Linux：** 返信を送ったあと、ゲームをクリックして戻ってください（Windows では自動でフォーカスが戻ります）。端への吸着は Windows のみです。
- **macOS 15 以降：** Apple がアプリによる画面キャプチャからの非表示を廃止したため、OBS の「macOS 画面キャプチャ」や画面全体のキャプチャにオーバーレイが映ります。OBS ではゲームのウィンドウだけをキャプチャしてください（macOS 14 以前では隠れます）。
- **Linux（実験的）：** 画面キャプチャからオーバーレイを隠せないため、OBS に映ります。グローバルホットキーと最前面表示は X11 のウィンドウにしかありません。Wayland のデスクトップでは自動的に XWayland で動作し（`GDK_BACKEND` を設定していない場合）、X11 のウィンドウにフォーカスがあるときにホットキーが届きます。ほとんどのゲームや Proton・Wine で動くものが該当します。
- **非公式の方法：** YouTube、Kick、CHZZK、SOOP、Bilibili には使える公式 API がないため、Immersive Chat は各サイト自身と同じ方法でチャットを読み取ります。サイトが変わると、次のアップデートまでそのプラットフォームが使えなくなることがあります（毎日の自動チェックですぐに気づけます）。YouTube への返信は、アプリ内の YouTube ログインを通して youtube.com で入力したのと同じように送られます。公式 API ではないので、自分のアカウントで使うかどうかはご自身で判断してください。
- 不具合を見つけたら **設定 → ヘルプ → 不具合を報告** を使ってください。診断情報を自動で集めます。

## 開発者向け

ビルド方法、デモモード、仕組み（英語）：[docs/DEVELOPMENT.md](docs/DEVELOPMENT.md)。

## プライバシーとセキュリティ

アカウント不要、テレメトリなし、独自のサーバーもありません。アプリが通信するのは、設定したチャットプラットフォームと、アップデート用の GitHub だけです。ログイン情報は暗号化して、またはシステムのキーチェーンに、あなたの PC 内に保存されます。詳しくは [PRIVACY.md](PRIVACY.md)（英語）を、セキュリティ上の問題は [SECURITY.md](SECURITY.md) をご覧ください。各バージョンの変更点：[CHANGELOG.md](CHANGELOG.md)。

## ライセンス

Immersive Chat は [Apache License 2.0](LICENSE) で提供されています。著作権表示は [NOTICE](NOTICE) をご覧ください。

<div align="center">
<br>
<sub>制作：<a href="https://github.com/snaketech-tu">SnakeTech</a> · <a href="LICENSE">Apache License 2.0</a></sub>
</div>
