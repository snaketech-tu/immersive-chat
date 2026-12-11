<div align="center">

<img src="src-tauri/icons/icon.png" width="120" alt="Immersive Chat 로고">

# Immersive Chat

**모니터 한 대로 방송하는 스트리머를 위한 채팅 오버레이. OBS에는 보이지 않습니다.**<br>Twitch, YouTube, Kick, 치지직, SOOP, Bilibili 채팅과 Discord 채널을 게임 화면 바로 위에. 나만 볼 수 있습니다.

[English](README.md) · [简体中文](README.zh-CN.md) · [日本語](README.ja.md) · **한국어**

[![Latest release](https://img.shields.io/github/v/release/snaketech-tu/immersive-chat?style=flat-square&color=7c3aed&label=release)](https://github.com/snaketech-tu/immersive-chat/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/snaketech-tu/immersive-chat/total?style=flat-square&color=7c3aed)](https://github.com/snaketech-tu/immersive-chat/releases)
[![Windows | macOS | Linux](https://img.shields.io/badge/platform-Windows%20%7C%20macOS%20%7C%20Linux-7c3aed?style=flat-square)](#다운로드)
[![License: Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-7c3aed?style=flat-square)](LICENSE)

<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Windows-x64-setup.exe"><img src="https://img.shields.io/badge/Windows-7c3aed?style=for-the-badge&logo=windows11&logoColor=white" height="40" alt="Windows용 다운로드"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-macOS-universal.dmg"><img src="https://img.shields.io/badge/macOS-7c3aed?style=for-the-badge&logo=apple&logoColor=white" height="40" alt="macOS용 다운로드"></a>
<a href="https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Linux-x86_64.AppImage"><img src="https://img.shields.io/badge/Linux-7c3aed?style=for-the-badge&logo=linux&logoColor=white" height="40" alt="Linux용 다운로드"></a>

Windows(그리고 macOS 14 이하)에서는 오버레이가 방송, 녹화, 스크린샷에 나타나지 않습니다.<br>
단축키를 누르면 게임을 떠나지 않고 답장할 수 있습니다. 입력하고 Enter를 누르면 바로 게임으로 돌아갑니다(Windows에서는 자동). **Alt-Tab이 필요 없습니다.**<br>
아주 가볍습니다. Windows 다운로드는 **3 MB** 미만이며, 브라우저를 통째로 넣지 않고 시스템에 이미 있는 WebView를 사용합니다.

<img src="docs/showcase.gif" width="100%" alt="6개 플랫폼의 채팅이 오버레이에 표시되고, 단축키로 답장 상자를 열어 답장을 보내는 모습">

</div>

## 다른 방법과 비교

| | Immersive Chat | 휴대폰으로 채팅 보기 | 보조 모니터 | 다른 오버레이 앱 |
| --- | --- | --- | --- | --- |
| 모니터 한 대로 충분 | ✅ 게임 바로 위에 | ⚠️ 시선이 화면을 떠남 | ❌ 화면이 하나 더 필요 | ✅ 대개 가능 |
| 방송에 안 보임 | ✅ Windows · ⚠️ macOS 14 이하 | ✅ 화면 밖 | ✅ 게임 화면만 캡처하면 | ⚠️ 앱에 따라 다름 |
| Alt-Tab 없이 답장 | ✅ 단축키 하나, 그리고 <kbd>Enter</kbd> | ⚠️ 손이 조작을 떠남 | ❌ 클릭하거나 Alt-Tab | ❌ 대개 읽기 전용 |
| 여러 플랫폼을 한 목록에 | ✅ 7개 플랫폼 | ❌ 플랫폼마다 앱 하나 | ⚠️ 도구에 따라 다름 | ❌ 대개 Twitch만 |
| 게임 중 채팅 관리 | ✅ AutoMod, <code>/ban</code>, <code>/timeout</code> | ⚠️ 각 플랫폼 앱에서 | ⚠️ 게임을 떠나야 함 | ❌ 대개 불가 |
| 비용 | 무료, 오픈 소스 | 무료 | 모니터와 책상 공간 | 다양함 |

<sub>"다른 오버레이 앱"은 일반적인 경우를 말하며 특정 앱을 가리키지 않습니다.</sub>

## 기능

<table>
  <tr>
    <td width="50%" valign="top">
      <b>아주 가벼움</b><br>
      Rust와 Tauri로 만들었습니다. Electron 앱처럼 브라우저를 통째로 넣지 않고 시스템에 이미 있는 WebView를 사용하기 때문에 Windows 설치 파일이 3 MB 미만입니다. 필요할 때까지 트레이에서 조용히 기다립니다.
    </td>
    <td width="50%" valign="top">
      <b>내 언어로</b><br>
      앱은 영어, 독일어, 중국어(간체), 일본어, 한국어를 지원하며, 한중일 채팅 메시지도 알맞은 글꼴로 표시됩니다.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>방송에는 보이지 않음</b><br>
      Windows(그리고 macOS 14 이하)에서 OBS, Discord, 녹화에 숨겨집니다. 캡처하고 싶다면 끌 수 있습니다.
    </td>
    <td width="50%" valign="top">
      <b>Alt-Tab 없이 답장</b><br>
      단축키를 누르면 게임 위에 답장 상자가 열립니다. Enter로 보내면 바로 게임으로 돌아갑니다. 답장은 Twitch, YouTube, Discord로 보낼 수 있습니다.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>일곱 플랫폼을 한 번에</b><br>
      Twitch, YouTube, Kick에 치지직, SOOP, Bilibili, 원하는 Discord 채널까지 하나의 채팅으로 보여 주며 7TV, BetterTTV, FrankerFaceZ 이모티콘, 배지, 구독, 레이드, 채널 포인트를 지원합니다.
    </td>
    <td valign="top">
      <b>클릭 통과</b><br>
      오버레이가 마우스나 키보드를 방해하지 않습니다.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>11가지 채팅 디자인</b><br>
      테마 편집기로 나만의 테마도 만들 수 있습니다. 테마는 파일로 가져오고 내보낼 수 있습니다.
    </td>
    <td valign="top">
      <b>둔 자리를 기억</b><br>
      아무 가장자리나 모서리로 크기를 조절할 수 있습니다. 여러 모니터에서도 위치와 크기를 기억하고 화면 가장자리에 달라붙습니다.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>조용할 때는 사라짐</b><br>
      아무 일도 없을 때는 채팅이 사라지고, 답장하는 동안 다시 나타납니다.
    </td>
    <td valign="top">
      <b>필터</b><br>
      봇, <code>!명령어</code>, 보고 싶지 않은 사용자를 숨깁니다.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>안전한 답장</b><br>
      Twitch의 전송 제한을 지키고, Twitch가 메시지를 거부한 이유를 알려 줍니다.
    </td>
    <td valign="top">
      <b>자동 재연결</b><br>
      절전 모드에서 깨어나거나 Wi-Fi를 바꾼 뒤에도 알아서 다시 연결됩니다.
    </td>
  </tr>
  <tr>
    <td valign="top">
      <b>게임 중 채팅 관리</b><br>
      AutoMod가 보류한 메시지를 허용하거나 거부하고, 답장 창에서 <code>/ban</code>, <code>/timeout</code>, <code>/unban</code>, <code>/clear</code>도 쓸 수 있습니다.
    </td>
    <td valign="top">
      <b>언급 알림 소리</b><br>
      선택 사항: 누가 나를 언급하거나 AutoMod가 메시지를 보류하면 작은 소리로 알려 주므로 채팅을 계속 지켜보지 않아도 됩니다.
    </td>
  </tr>
</table>

## 다운로드

[**Releases**](https://github.com/snaketech-tu/immersive-chat/releases/latest)에서 사용하는 시스템에 맞는 파일을 받으세요. 새 버전이 나오면 앱이 설치할지 물어봅니다.

| 시스템 | 파일 | 처음 실행 |
| --- | --- | --- |
| **Windows** 10 (2004) 이상 | [**설치 파일 (.exe)**](https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Windows-x64-setup.exe) | 관리자 권한이 필요 없습니다. SmartScreen이 경고하면 **추가 정보 → 실행**을 클릭하세요. |
| **macOS** 10.15 이상 | [**디스크 이미지 (.dmg)**](https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-macOS-universal.dmg) | 앱을 응용 프로그램 폴더로 드래그하세요. macOS가 처음 실행을 막으면 **시스템 설정 → 개인정보 보호 및 보안**을 열고 **그래도 열기**를 클릭하세요. |
| **Linux** (x64) | [**AppImage**](https://github.com/snaketech-tu/immersive-chat/releases/latest/download/Immersive-Chat-Linux-x86_64.AppImage) · [.deb / .rpm](https://github.com/snaketech-tu/immersive-chat/releases/latest) | AppImage에 실행 권한을 주고(`chmod +x`) 실행하거나, `.deb` / `.rpm` 패키지를 설치하세요. |

> [!IMPORTANT]
> **Windows**에서는 모든 기능을 쓸 수 있습니다. **macOS:** 답장을 보낸 뒤 게임을 클릭해서 돌아가세요(Windows에서는 자동). 가장자리 달라붙기도 없습니다. macOS 15부터는 Apple이 앱이 화면 캡처에서 숨는 것을 허용하지 않아 OBS의 ‘macOS 화면 캡처’에 오버레이가 보입니다. 게임 창만 캡처하세요. **Linux(실험적):** 화면 캡처에서 오버레이를 숨길 수 없으니 게임 창 캡처를 쓰세요. 단축키와 항상 위 표시는 X11이 필요합니다. Wayland 데스크톱에서는 앱이 자동으로 XWayland로 실행되며, X11 창(Proton을 포함한 대부분의 게임)에 포커스가 있을 때 단축키가 동작합니다.

## 빠른 시작

처음 실행하면 짧은 초기 설정이 약 1분 동안 모든 것을 안내합니다. Twitch, YouTube, Kick, 치지직, SOOP, Bilibili, Discord 채널, 클릭 한 번으로 끝나는 Twitch 로그인(답장용), 오버레이 위치를 차례로 설정합니다. 마지막에 필요한 단축키 네 개를 보여 줍니다.

<table>
  <tr>
    <td width="25%" align="center"><img src="docs/screenshots/setup-welcome.png" alt="초기 설정: 환영"><br><sub>1. 환영</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-channel.png" alt="초기 설정: 채널 선택"><br><sub>2. 채널 선택</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-overlay.png" alt="초기 설정: 오버레이 위치"><br><sub>4. 오버레이 배치</sub></td>
    <td width="25%" align="center"><img src="docs/screenshots/setup-done.png" alt="초기 설정: 완료"><br><sub>5. 준비 완료</sub></td>
  </tr>
</table>

**팁:** 게임을 **테두리 없는 창**으로 설정하세요. 어떤 오버레이도 *전용* 전체 화면 위에는 표시될 수 없고, 테두리 없는 창은 보기에 똑같습니다.

초기 설정은 트레이 아이콘에서 언제든 다시 실행할 수 있습니다. 트레이 아이콘을 왼쪽 클릭하면 모든 설정이 열립니다.

스크린샷은 영어 화면입니다. 언어는 초기 설정의 첫 단계나 설정에서 바꿀 수 있습니다.

## 단축키

<table>
  <tr>
    <td width="50%" valign="top">

**게임 중**

| 키 | 기능 |
| --- | --- |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>Space</kbd> | 게임에서 답장 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F8</kbd> | 오버레이 표시 또는 숨기기 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>L</kbd> | 오버레이 이동 및 크기 조절 |
| <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>H</kbd> | 게임 위에 채팅 기록 표시 (<kbd>Page Up</kbd> / <kbd>Page Down</kbd>로 스크롤, <kbd>Esc</kbd>로 닫기) |

오버레이는 화면 가장자리에 달라붙습니다. 계속 드래그하면 다시 떨어지고, <kbd>Shift</kbd>를 누르고 있으면 달라붙지 않습니다.

</td>
    <td width="50%" valign="top">

**답장 상자에서**

| 키 | 기능 |
| --- | --- |
| <kbd>Enter</kbd> | 보내고 바로 게임으로 돌아가기 |
| <kbd>Esc</kbd> | 취소 (초안은 유지됨) |
| <kbd>Tab</kbd> | 이모티콘, `:emoji`, `@이름` 자동 완성 |
| <kbd>Ctrl</kbd>+<kbd>E</kbd> | 이모티콘 및 이모지 선택 |
| <kbd>Ctrl</kbd>+<kbd>D</kbd> 또는 우클릭 (선택 창에서) | 이모티콘이나 이모지를 즐겨찾기에 추가/제거 (즐겨찾기는 첫 번째 탭) |
| <kbd>Ctrl</kbd>+<kbd>↑</kbd> / <kbd>Ctrl</kbd>+<kbd>↓</kbd> | 답장할 메시지 선택 |
| <kbd>Page Up</kbd> / <kbd>Page Down</kbd> 또는 마우스 휠 | 채팅 기록 스크롤 (<kbd>Ctrl</kbd>+<kbd>End</kbd>로 실시간 채팅으로 돌아가기) |
| <kbd>Ctrl</kbd>+<kbd>Tab</kbd> | Twitch, YouTube, Discord 사이 전환 |
| <kbd>↑</kbd> | 이전에 보낸 내용 불러오기 |
| `/ban`, `/timeout 이름 10m`, `/unban`, `/clear` | Twitch 채팅 관리 (스트리머와 모더레이터) |

</td>
  </tr>
</table>

모든 단축키는 설정에서 바꿀 수 있고, <kbd>F9</kbd>, <kbd>Insert</kbd>, <kbd>Pause</kbd>, 숫자 키패드 같은 키 하나만 쓸 수도 있습니다. 이전 버전에서 업데이트해도 쓰던 단축키는 그대로입니다.

<table>
  <tr>
    <td width="33%" align="center"><img src="docs/screenshots/reply.png" alt="오버레이 위의 답장 상자"><br><sub>게임에서 바로 답장</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/settings.png" alt="설정 창"><br><sub>모든 설정을 한곳에서</sub></td>
    <td width="33%" align="center"><img src="docs/screenshots/themes.png" alt="설정의 테마 갤러리"><br><sub>디자인을 고르거나 직접 만들기</sub></td>
  </tr>
</table>

## 알아 두면 좋은 점

- **답장**은 Twitch, YouTube, Discord에서 됩니다. Kick, 치지직, SOOP, Bilibili는 읽기 전용입니다. Bilibili는 로그인하지 않은 시청자에게 보낸 사람 이름을 가려서 보여 줍니다. Twitch에서 답장하려면 클릭 한 번으로 한 번만 로그인하면 됩니다. 로그인은 twitch.tv에서 진행됩니다. YouTube에서 답장하려면 설정(YouTube 페이지)에서 YouTube에 한 번 로그인하세요. YouTube는 메시지당 200자까지이고 답장 스레드가 없어서, 답장은 @이름으로 시작합니다.
- **Discord:** Discord에서 채널을 우클릭하고 "링크 복사하기"를 선택한 다음, **설정 → 플랫폼 → Discord**(또는 설정 마법사)에 붙여 넣으세요. Immersive Chat은 Discord 공식 StreamKit 오버레이(OBS에서 쓰는 것)로 채널을 보여 주므로 봇이 필요 없습니다. 단, Discord 데스크톱 앱이 켜져 있고 로그인되어 있어야 하며, 처음에는 StreamKit 권한 승인을 요청받을 수 있습니다. 새 메시지만 표시됩니다. 답장은 선택 사항이며 직접 만든 봇이 필요합니다 (Discord는 내 계정으로 자동 게시하는 것을 금지합니다). Discord 개발자 포털에서 한 번 만들고 "Message Content Intent"를 켠 다음, 토큰을 "봇으로 답장" 항목에 붙여 넣고 서버에 초대하세요. 봇이 있으면 봇으로 읽고(Discord 앱 불필요), 답장은 봇의 이름으로 올라갑니다 (최대 2000자). 합계 10,000명이 넘는 사용자가 볼 수 있는 봇은 Discord로부터 메시지 접근 신청을 요청받을 수 있습니다.
- 답장 상자가 열려 있는 동안 게임이 잠시 포커스를 잃습니다. 일부 게임은 이때 일시 정지하거나 커서를 표시합니다.
- 다른 모든 창을 덮는 안티치트가 있는 게임에서는 오버레이가 가려질 수 있습니다. 보통 <kbd>Ctrl</kbd>+<kbd>Shift</kbd>+<kbd>F8</kbd>를 두 번 누르면 다시 나타납니다.
- 채널 포인트 교환은 내 채널에서만 표시됩니다 (Twitch 규칙).
- AutoMod가 보류한 메시지는 스트리머와 모더레이터의 오버레이에 표시됩니다. 답장 창에서 허용하거나 거부할 수 있습니다 (<kbd>Alt</kbd>+<kbd>A</kbd> / <kbd>Alt</kbd>+<kbd>D</kbd>). 스트리머와 모더레이터는 답장 창에서 `/ban`, `/timeout`, `/unban`, `/clear`도 쓸 수 있습니다. 이전 버전에서 업데이트했다면 새 권한을 위해 Twitch에서 한 번 로그아웃한 후 다시 로그인하세요.
- **macOS와 Linux:** 답장을 보낸 뒤 게임을 클릭해서 돌아가세요 (Windows에서는 포커스가 자동으로 돌아옵니다). 가장자리 달라붙기는 Windows에서만 됩니다.
- **macOS 15 이상:** Apple이 앱이 화면 캡처에서 숨는 방법을 없앴기 때문에 OBS의 ‘macOS 화면 캡처’와 디스플레이 캡처에 오버레이가 보입니다. OBS에서는 게임 창만 캡처하세요. (macOS 14 이하에서는 숨겨집니다.)
- **Linux(실험적):** 화면 캡처에서 오버레이를 숨길 수 없어 OBS에 나타납니다. 전역 단축키와 항상 위 표시는 X11 창에만 있습니다. Wayland 데스크톱에서는 앱이 자동으로 XWayland로 실행되며(`GDK_BACKEND`를 설정하지 않은 경우), X11 창에 포커스가 있을 때 단축키가 전달됩니다. 대부분의 게임과 Proton·Wine으로 실행하는 프로그램이 해당됩니다.
- **비공식 방식:** YouTube, Kick, 치지직, SOOP, Bilibili는 쓸 수 있는 공식 API가 없어서 Immersive Chat은 각 사이트가 하는 방식 그대로 채팅을 읽습니다. 사이트가 바뀌면 다음 업데이트까지 해당 플랫폼이 동작하지 않을 수 있습니다(매일 자동 점검으로 빠르게 알아챕니다). YouTube 답장은 앱 안의 YouTube 로그인을 통해 youtube.com에서 입력한 것처럼 전송됩니다. 공식 API가 아니므로 내 계정으로 사용할지는 직접 판단하세요.
- 버그를 찾았나요? **설정 → 도움말 → 버그 신고**를 사용하면 진단 정보를 대신 모아 줍니다.

## 개발자용

빌드 방법, 데모 모드, 작동 원리(영어): [docs/DEVELOPMENT.md](docs/DEVELOPMENT.md).

## 개인정보와 보안

계정도, 원격 측정도, 자체 서버도 없습니다. 앱은 설정한 채팅 플랫폼과 업데이트용 GitHub에만 연결합니다. 로그인 정보는 암호화되거나 시스템 키체인에 담겨 내 PC에만 저장됩니다. 자세한 내용은 [PRIVACY.md](PRIVACY.md)(영어), 보안 문제는 [SECURITY.md](SECURITY.md)를 참고하세요. 버전별 변경 사항: [CHANGELOG.md](CHANGELOG.md).

## 라이선스

Immersive Chat은 [Apache License 2.0](LICENSE)에 따라 배포됩니다. 저작권 고지는 [NOTICE](NOTICE)를 참고하세요.

<div align="center">
<br>
<sub>만든 사람: <a href="https://github.com/snaketech-tu">SnakeTech</a> · <a href="LICENSE">Apache License 2.0</a></sub>
</div>
