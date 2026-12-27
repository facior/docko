# Docko

A light, native dock for Windows that you can customize completely. Written in Rust, with no browser engine inside.

**[Download the latest version](https://github.com/facior/docko/releases/latest)** and run `Docko-Setup.exe`.

**[Website and style gallery](https://facior.github.io/docko/)**

> The installer is not digitally signed, so Windows may show a warning. It needs administrator permission.

## Features

**Dock**
- Four styles: Island, Docked, Glass and macOS with a top bar
- Colors, transparency, icon size, spacing, rounding and position, all with a live preview
- Gradient, blur, shadow or your own picture as the background, and colors that follow the wallpaper
- Your own order of everything, with your own icons, names, lines and gaps
- Custom buttons that open websites, apps or several things at once, and mouse actions for each icon
- Your own font, clock and date format, and speed of motion
- Up to three additional docks at other edges, each with its own look
- Pinned apps and folders, icon groups, window previews, and counters for apps that show a number in their title
- Hides the Windows taskbar and brings it back when you quit
- Tucks away when an app fills the screen
- Works on every monitor, with the same dock, a different one, or just a clock and music

**Widgets**
- On the dock or on the desktop: clock, calendar, computer status, weather, music, volume and more
- Drag a corner of a desktop widget to make it larger or smaller
- Your own widgets with charts, colors and live data, made in the settings or as small text files

**Calendars**
- Add, change and delete events in the desktop calendar: on iCloud and CalDAV accounts, or in a calendar kept only on your computer
- For Google, Docko opens the filled-in event on the Google page. `.ics` links are read only
- Polish holidays and observances, if you want them
- iCloud, Google, Outlook, Nextcloud and other CalDAV servers, `.ics` links and files
- Reminders before events

**Automation**
- Profiles that switch while you play a game or at a chosen time
- Saved window layouts: one click opens your apps and puts them in place
- Light and dark theme that follows Windows
- Timer on the dock

**Themes**
- Save your look and share it as a file
- Browse and apply styles made by others right in the settings, undo them, and publish your own
- Save all settings to one backup file and restore them on another computer

Docko speaks English and Polish. You choose the language in the installer and can change it later. You can also add another language: **Settings → Language → Other** creates a file with all texts. Most features have their own switch, so you only run what you use.

## Shortcuts

| Shortcut | What it does |
| --- | --- |
| `Ctrl+Alt+F` | Search apps, files and commands, or calculate |
| `Ctrl+Alt+V` | Clipboard history |
| `Ctrl+Alt+K` | Pick a color from the screen |
| `Ctrl+Alt+T` | Copy text from any part of the screen |
| `Ctrl+Alt+P` | Keep the active window on top |
| `Ctrl+Alt+D` | Show the hidden dock |
| `Shift` + drag a window | Snap it into a zone |

You can turn the tools off and change their shortcuts in **Settings → Tools**. `Ctrl+Alt+D` has its own switch in **Extras**.

## Memory

The dock takes about 10 MB of RAM after it starts. Each extra monitor or additional dock adds about the same. Clipboard history can add up to about 12 MB, mostly for images.

## Privacy

Docko has no account and no telemetry. It goes online only for:
- **Updates:** GitHub, when you check or turn on daily checks. It always asks before installing.
- **Weather:** the city you enter is sent to [Open-Meteo](https://open-meteo.com).
- **Calendars:** only the servers you connect.

Clipboard history stays in memory and is gone when you quit. It skips anything that password managers mark as private. Calendar passwords are kept in Windows Credential Manager.

## Where things are

Docko installs to `C:\Program Files\Docko` for all users. Windows asks for administrator permission when you install, update or uninstall it. The dock itself runs without those rights. Your settings are in `%APPDATA%\Docko\dock.toml`. Versions up to 0.3.3 used `%LOCALAPPDATA%\Programs\Docko`, and their settings move by themselves. To remove Docko, use **Installed apps** in Windows Settings.

## Build from source

You need Windows and [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
git clone https://github.com/facior/docko
cd docko
cargo build --release
```

The program is `target\release\docko.exe`. Run the tests with `cargo test`.

The update address is set in `.cargo/config.toml`. If you publish your own version, change it there.

Docko is developed and tested on Windows 11. Comments in the code are in English, and program texts are in Polish with translations in `src/lang.rs`.

## Ideas and bugs

Click **Suggest an idea** in the Docko settings or [open an issue](https://github.com/facior/docko/issues).
