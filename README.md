# Docko

A light, native dock for Windows that you can customize completely. Written in Rust, with no browser engine inside.

**[Download the latest version](https://github.com/facior/docko/releases/latest)** and run `Docko-Setup.exe`.

**[Website and style gallery](https://facior.github.io/docko/)**

> The installer is not digitally signed, so Windows may show a warning.

## Features

**Dock**
- Four styles: Island, Docked, Glass and macOS with a top bar
- Colors, transparency, icon size, spacing, rounding and position, all with a live preview
- Pinned apps and folders, icon groups, window previews, and counters for apps that show a number in their title
- Hides the Windows taskbar and brings it back when you quit
- Tucks away when an app fills the screen
- Works on every monitor, with the same dock, a different one, or just a clock and music

**Widgets**
- On the dock or on the desktop: clock, calendar, computer status, weather, music, volume and more
- Your own widgets, made in the settings or as small text files

**Calendars**
- iCloud, Google, Outlook, Nextcloud and other CalDAV servers, `.ics` links and files
- Reminders before events

**Automation**
- Profiles that switch while you play a game or at a chosen time
- Saved window layouts: one click opens your apps and puts them in place
- Light and dark theme that follows Windows
- Timer on the dock

**Themes**
- Save your look and share it as a file
- Download styles made by others, or [publish your own](https://facior.github.io/docko/#publish)

Docko speaks English and Polish. Most features have their own switch, so you only run what you use.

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

The dock takes about 10 MB of RAM after it starts. Each extra monitor adds about the same. Clipboard history can add up to about 12 MB, mostly for images.

## Privacy

Docko has no account and no telemetry. It goes online only for:
- **Updates:** GitHub, when you check or turn on daily checks. It always asks before installing.
- **Weather:** the city you enter is sent to [Open-Meteo](https://open-meteo.com).
- **Calendars:** only the servers you connect.

Clipboard history stays in memory and is gone when you quit. It skips anything that password managers mark as private. Calendar passwords are kept in Windows Credential Manager.

## Where things are

Docko installs to `%LOCALAPPDATA%\Programs\Docko` and does not need administrator rights. Your settings are in `dock.toml` in the same folder. To remove Docko, use **Installed apps** in Windows Settings.

## Build from source

You need Windows and [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
git clone https://github.com/facior/docko
cd docko
cargo build --release
```

The program is `target\release\docko.exe`. Run the tests with `cargo test`.

The update address is set in `.cargo/config.toml`. If you publish your own version, change it there.

Docko is developed and tested on Windows 11. Comments in the code are in Polish.

## Ideas and bugs

Click **Suggest an idea** in the Docko settings or [open an issue](https://github.com/facior/docko/issues).
