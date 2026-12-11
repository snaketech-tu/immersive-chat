# Security

Immersive Chat keeps logins on your computer: your Twitch login (which can moderate your channel) and, if you use one, your Discord bot token. Problems that could expose them, or let a web page or chat message do more than show text, are security issues.

## Reporting a vulnerability

Please **don't open a public issue**. Report it privately instead: on GitHub, open the **Security** tab of this repository and choose **[Report a vulnerability](https://github.com/snaketech-tu/immersive-chat/security/advisories/new)**.

Say what is affected and how to reproduce it. You'll get an answer within a week; a fix goes into a new release, and the report is published once users had time to update. Credit is given if you like.

## Supported versions

Only the newest release gets fixes. The app updates itself (after asking), so staying current is one click.

## What is in scope

- The app's handling of the Twitch login, the Discord bot token and the YouTube login (see [PRIVACY.md](PRIVACY.md) for where they are kept).
- Chat messages, names, emotes or links that run code, load something they shouldn't, or open other than the allowed links.
- The app's pages reaching more of the app than they need.
- The update process (signed with a key; only signed updates are installed).

Not in scope: bugs in the chat platforms themselves, and the fact that macOS 15+ and Linux can't hide the overlay from screen capture (see the README).
