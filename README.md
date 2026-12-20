# RouteTo60 Link

A small free app that connects the [RouteTo60](https://routeto60.com) addon for World of Warcraft with the quest map on
routeto60.com.

- It finds World of Warcraft and installs the newest RouteTo60 addon, and keeps it up to date.
- It reads what the addon saves (your characters' level, zone, finished quests) and gives it to the page on routeto60.com.
- It writes the plan you make on the page for the addon, whose arrow then leads you through it in the game.

It lives in the tray (the menu bar on macOS) and starts with the computer; both can be turned off. It updates itself from
the releases of this repository.

## Privacy

The app answers only on `127.0.0.1`, only to pages of routeto60.com, and sends nothing anywhere: the page in your browser
talks to it directly. It downloads its updates and the addon from the releases of this repository on GitHub.

## Download

[Latest release](https://github.com/adileo/routeto60-link/releases/latest): `RouteTo60-Link-Windows.msi`,
`RouteTo60-Link-macOS.dmg`, `RouteTo60-Link-x86_64.AppImage`.

## Build

```
cargo build --release
```

The local server: `GET /v1/status`, `GET /v1/state[?since=<stamp>]` (waits up to 25 s for a change), `PUT /v1/plan`
with `{"char": "Name-Realm", "items": [{"q": 844}, {"z": 17, "c": 1, "x": -1766, "y": -2444, "n": "The Barrens"}]}`.

## Licence

GPL-3.0-only. The font Alegreya Sans is under the SIL Open Font License 1.1 (`assets/OFL-AlegreyaSans.txt`).
