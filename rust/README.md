# Game Text Reader 3

Reads the dialogue of your games aloud. Draw a box around the place where text appears, press a shortcut, and hear it,
or let Auto-Read speak every new line by itself. Everything happens on your computer.

## Start

1. Unpack the ZIP to a folder of your choice and run `GameTextReader.exe`. Nothing needs to be installed.
   Windows may warn that the program is not digitally signed.
2. If version 1 or 2 is running, quit it first: right-click its icon beside the clock and choose **Quit**.
   Both versions use the same shortcuts and settings.
3. **Set box**: drag around the dialogue in your game, then **Save box**.
4. In the game, press the shortcut for the box, or switch on **Auto-Read**.

Works on Windows 11 and Windows 10 from version 2004. Text recognition uses the languages installed under
*Settings > Time & language > Language*.

## Shortcuts

They work inside games and can be changed under **Voice & shortcuts**. Yours are kept when you come from an earlier
version. New installations start with `Alt+Z` (read the box) and `Alt+S` (select a snippet).

In the window: `Ctrl+Enter` plays or pauses, `Alt+Left` and `Alt+Right` move by sentence, `F5` reads again, `Esc` stops,
`Ctrl+1` to `Ctrl+4` change the page, `Ctrl` with `+`, `-`, `0` or the mouse wheel changes the text size.

## Good to know

- **Auto-Read** reads only while your game is in front. *Normal* waits for the complete line, *Fast* starts with the
  first sentence, *Instant* reacts at once.
- **Enhanced** recognition looks again when text is hard to see, for example over bright scenery.
- **Profiles** remember the box, the recognition mode and the Auto-Read speed of each game. Link a profile to a game and
  it is chosen by itself.
- The **small player** stays on top of the game and never takes the keyboard from it.
- Closing the window keeps the program beside the clock. **Quit** is in the menu of its icon.
- If a game shows only black pictures, switch it from exclusive fullscreen to *borderless window*.
- Games that run as administrator hide their input from normal programs; shortcuts may not work inside them.

## Your settings

They are in `%LOCALAPPDATA%\GameTextReader\config.json`, not in the program folder, and are taken over from versions 1
and 2. Before the first change the old file is copied to `config.before-rust.json`.

To go back to an earlier version, quit this one and start the old program; it reads the same file. To return to the
exact old state, rename `config.before-rust.json` to `config.json`.

To remove the program, switch off *Start when I sign in*, quit it, and delete its folder.

## Building it yourself

Install [Rust](https://rustup.rs) (MSVC) and the Visual Studio build tools, then:

```powershell
./build.ps1      # tests, builds and packs into dist\
./install.ps1    # installs the newest build; -Restore brings the earlier version back
```

`docs/ARCHITECTURE.md` explains how it is made and why, `docs/BENCHMARKS.md` compares it with version 2, and
`docs/PARITY.md` lists every feature with its test.
