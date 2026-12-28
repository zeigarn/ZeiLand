<p align="center"><img src="assets/zeiland.png" width="96" alt=""></p>
<h1 align="center">ZeiLand</h1>
<p align="center">A quiet, glassy desktop for Windows 11: dock, menu bar, island, search, control centre — one small program written in Rust.<br>
<a href="README.tr.md">Türkçe</a></p>

<p align="center"><img src="docs/images/en/desk.jpg" alt="The desktop with ZeiLand: menu bar with the island on top, the dock at the bottom"></p>

ZeiLand stands in for Windows' taskbar, Start, Alt+Tab, Win+V, Win+A and Win+N, and brings its own: panels of glass that bend and blur what is really behind them, lit by one light, drawn on the graphics card, at the full rate of your screen. When nothing moves, nothing is drawn.

It never leaves you without a taskbar. Turning it off, closing it, updating it, even killing it in the task manager brings Windows' own straight back. Taking the taskbar's place is a switch in the settings; without it ZeiLand is just the island at the top of the screen.

## What it does

**Dock** — your apps, magnified under the pointer, with live previews of their windows. Drop a program from the desktop to add it, drag to arrange, drag away to remove, drop files onto it, middle-click for another window; the menu of an app has its recent files. Counts of new notifications, windows pulled straight out of their preview. Can hide by itself, always or under windows. The recycle bin and your downloads sit at the end. Every icon, whatever program it comes from, gets a ground of its own colour, so that they look like one family; or a white one, one colour for all, or none.

**Menu bar** — the app in front and its window, the icons other programs keep beside the clock, weather, keyboard language, sound, network, battery, your next appointment, what the PC is doing, clock. Drag the signs into the order you like.

<img align="right" width="380" src="docs/images/en/island.png" alt="The open island with the player">

**Island** — a drop of dark glass that changes shape with what is happening: the song playing, with bars that follow the sound, a timer, a call and its length, the volume, headphones connecting with their battery, finished downloads, USB drives, screenshots, notifications (with a button to copy a login code), microphone and camera lights. Point at it for the player, your shortcuts and how busy the PC is; the wheel turns the volume. It also shows what [ZEI](https://github.com/zeigarn), our voice assistant, hears and says.

**Search** (Win) — apps, open windows, files, Windows' settings, things to do, the web. It also works things out: `15% of 80`, `12 km in miles`, `50 usd to eur`, `10 min` starts a timer, `dentist tomorrow at 3 pm` goes into the calendar.

<p align="center"><img width="640" src="docs/images/en/search.png" alt="Search understanding a sentence as a calendar entry"></p>

**Control centre** (Win+A) — Wi-Fi with its networks, Bluetooth with batteries, focus, dark mode, night light, brightness of every screen (external ones too), volume per app, microphone, timer, power.

**Notifications and calendar** (Win+N) — notifications stacked by app, the month, your day, tasks, and the weather for the next hours and days. Calendars from Google, Outlook or iCloud are read through their iCal address.

<p align="center"><img width="600" src="docs/images/en/centre.png" alt="Notifications, weather, month and day"> <img width="260" src="docs/images/en/control.png" alt="The control centre"></p>

**Clipboard** (Win+V) — what you copied, as cards: text, colours, links, pictures, files. Type to search, Enter pastes, Shift+Enter pastes as plain text. What password managers mark as secret is never kept.

<p align="center"><img src="docs/images/en/clipboard.png" alt="The clipboard shelf"></p>

**Windows** — press Win twice and every window of every desktop lies before you, live. Hold Win and drag a window from anywhere in it; at the edges, or with Shift, it falls into its place. Keep what is open as a set and bring it all back by its name. One program can live in a drawer that slides down over everything.

**Files** — Space in Explorer looks into the chosen file: pictures, films, sound, PDF, archives, code. Drop files on the bar and they wait on a shelf until you need them somewhere else.

**Screenshots** (PrintScreen) — a window or a part of the screen, with arrows, boxes, pens, words, numbers and a brush that hides; the text in a picture can be copied, and a picture can be pinned above everything.

**Cards on the desktop** — clock, weather, calendar, tasks, notes, photos, what the PC is doing. Your use of Claude Code, screen time, GitHub and more also stand beside the calendar and the notifications, sorted by dragging. **Scenes** — work, game, evening: several settings change together and go back together.

**What is used up** — how much is left of your Codex and Claude plans, how long each program was in front today (off until you want it), your days on GitHub, a word when it is time for a break. Other programs can say something on the island: `ZeiLand.exe --say "Done" --text "All tests pass"`.

<p align="center"><img width="640" src="docs/images/en/usage.png" alt="The page with screen time and limits"></p>

**And** — Alt+Tab with live windows, an always-on display with a large clock, emoji by typing `:` in the search, two wallpapers of its own that follow the sun if you like, or a folder with a new picture every day, batteries of wireless mice, keyboards and headsets, the processor's temperature, light and dark, Turkish and English. Every panel can be used from the keyboard and read by a screen reader. Hold Win to see all keys.

<p align="center"><img width="640" src="docs/images/en/settings.png" alt="The settings in the light look"></p>

## Installing

Download `ZEIGARN-Setup-….exe` from the [releases](https://github.com/zeigarn/ZeiLand/releases). The setup is not code-signed: if Windows says "Windows protected your PC", choose **More info → Run anyway**. Updates install themselves at a quiet moment; this can be turned off. A new version that does not run on your PC is taken back by itself.

Windows 11 is what it is made for and tested on. Older versions start, but parts of it stay dark.

## Good to know

- **Nothing about you leaves the PC.** ZeiLand looks at GitHub for new versions. Only if you want them: the weather of a city you choose ([Open-Meteo](https://open-meteo.com)), calendars whose address you enter, the day's exchange rates when you type an amount of money into the search, and your public GitHub page if you enter your name there.
- **Everything is in** `%LOCALAPPDATA%\ZeiLand`: settings, tasks and entries, the clipboard history.
- **Over a page or a film in full screen** the bar and the dock step aside, and come back while the pointer is at their edge.
- **In a full-screen game** ZeiLand is gone: no window, no keyboard hook, every key belongs to the game (unless you want our keys there too).
- **Anti-cheat:** ZeiLand leaves games alone: it does not go into them, read their memory or change their files. While a game with a guard against cheats is in front it does not listen to the keys at all, even in a window and whatever the setting says. It never types into such a game and uses no AutoHotkey. No anti-cheat has approved ZeiLand, and none publishes its rules. Playing where a mistake would cost you dearly, quit ZeiLand before (a right click on the island); Windows' own taskbar comes back. If you see a problem, [tell us](https://github.com/zeigarn/ZeiLand/issues).
- **Processor temperature** needs administrator rights and the [PawnIO](https://pawnio.eu) driver, which is installed if you tick it in the setup. Some guards against cheats object to such drivers, so ZeiLand closes it while a game runs. If a game still complains about it, remove PawnIO in Windows' list of apps. Everything else works without it.
- **Wireless devices** other than Logitech, Corsair and SONiX receivers are read by [BatteryHub](https://github.com/krisgfx9/Wireless-Device-Battery-Monitor), a separate program that comes along.

## Building

Needs [Rust](https://rustup.rs) and a linker: either Visual Studio's C++ tools, or [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw) with the target `x86_64-pc-windows-gnullvm`.

```
cargo build --release -p zeiland
cargo test --workspace
```

`ZeiLand.exe --try` runs beside your normal desktop and changes nothing: no taskbar, no keys, its own copy of the settings. `--do="w 900; o centre; w 800; s 1700 0 860 900 out.png"` plays a script on a stage nobody sees and takes pictures; all pictures on this page were made that way.

`installer\build.ps1` makes the setup (needs [Inno Setup 6](https://jrsoftware.org/isinfo.php)), `installer\release.ps1` publishes it.

| Crate | What is in it |
|---|---|
| `app` | the program: windows, views, what they say to each other |
| `gfx` | drawing: Direct3D 11, Direct2D, DirectWrite, DirectComposition, the glass |
| `shell` | taskbar, tray, keys, windows, apps, previews |
| `audio`, `devices`, `machine`, `content` | sound and players · Wi-Fi, Bluetooth, brightness, receivers · power, load, updates · clipboard, files, notifications |
| `brain` | understanding what is typed: sums, dates, calendars, weather |
| `core` | geometry, springs, settings |

## License

The code is free to use, change and share for anything that is not business, and not to be sold: [PolyForm Noncommercial 1.0.0](LICENSE). **It is never passed on without the name ZEIGARN**: a copy says "ZeiLand by ZEIGARN", a changed version "Based on ZeiLand by ZEIGARN", each with a link here, and a changed version gets a name and an icon of its own.

| What | Licence |
|---|---|
| The code | [PolyForm Noncommercial 1.0.0, with the naming of ZEIGARN as a condition](LICENSE) |
| Pictures and texts (`docs`, the READMEs) | [CC BY-NC-ND 4.0](docs/LICENSE.txt): as they are, with the name, not for business |
| The Zeigarn typefaces | [their own licence](assets/fonts/Zeigarn-FONT-LICENSE.txt): only in ZeiLand itself |
| The names, the door, the glasses, the icon | [not licensed](TRADEMARKS.md) |
| Parts made by others | [their own licences](installer/THIRD-PARTY-NOTICES.txt) |

A changed ZeiLand has to leave the four Zeigarn font files out; it then builds with Inter. Versions up to 1.1.0 were published under MIT.

What ZeiLand is built with is listed in [THIRD-PARTY-NOTICES](installer/THIRD-PARTY-NOTICES.txt).
