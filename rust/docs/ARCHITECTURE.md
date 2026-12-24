# Architecture

Version 3 is one program file of about 7 MB with no installed runtime, no browser component and no helper processes.

```
core/   gtr-core            no Windows code: settings, corrections, Auto-Read, speech text, mixer, Markdown, TeX
app/    game-text-reader    everything that talks to Windows, the interface toolkit, and the program itself
bench/  measurements and tests on the real desktop (not shipped)
```

## How a line becomes speech

```
screen --Camera--> pixels --Watch--> "letters changed" --Reader--> read now?
                                                              |
       Engine (Windows OCR, one or more passes) <-------------+
          |  raw text
       correct()  ->  text + list of changes + suggestions
          |
       App (window thread) -> prepare() -> Document: spoken text, words, sentences, pauses
          |
       Speech -> voice thread (SAPI or Windows) -> Track -> Mixer -> WASAPI
          ^                                                    |
          +------ "word 7 is being spoken" --------------------+
```

## Threads

| Thread | Work | Never does |
|---|---|---|
| main | windows, input, drawing, all app state | capture, recognition, speech, downloads |
| eyes | capture, change detection, recognition, correction | touch the app state |
| speech | order of readings, pausing, jumping | block on a voice |
| voice | runs the text-to-speech engine | decide what is read |
| sound | mixes and plays; sleeps when nothing plays | allocate while playing |

Threads only exchange messages. Every result carries the number of the request or session it belongs to, and the app
ignores numbers it no longer waits for. That is why nothing late can appear after a profile, box or text has changed.
There is no queue that can grow: a newer capture replaces a waiting one, and Queue mode keeps only the newest line.

`app.rs` holds the state and never calls a window function. What a window must do is left in a list of effects, which
`shell.rs` carries out after the state is free again. Windows likes to call back into a program in the middle of such
calls; this order makes that harmless.

Nothing runs while nothing happens: no timers, no polling. At rest the program uses 0 % of the processor.

## Decisions, and what they rest on

**Interface: an own small toolkit that draws into memory.** Prototypes of the same window were measured
(private memory / threads):

| | |
|---|---|
| egui on the graphics card | 117 MB / 13 |
| Direct2D on the graphics card | 100 MB / 4 |
| Direct2D on the processor | 78 MB / 12 |
| Slint, software drawing | 10 MB / 10, but no word highlight in its editor and no tables or formulas |
| DirectWrite letters into a bitmap | 8 MB / 4 - chosen |

The app shows text, buttons and lists; it does not need a graphics card, and beside a game it should not use one.
A full picture takes about 1 ms (3.5 ms at 2560 x 1400). The price is about 3,000 lines of toolkit code
(`app/src/ui`). Because views draw into memory, every view is also tested and photographed without a window.
Controls describe themselves to screen readers through AccessKit in the same call that draws them.

**Preview without a browser.** The Markdown view of version 2 needed six WebView2 processes and had gone blank for two
different reasons. The new one lays out the same constructs itself, formulas included. It cannot run scripts at all.

**Recognition: Windows OCR, several tailored passes.** It is offline, fast and already installed. The gain comes from
how pictures are prepared: letters are separated from bright scenery by colour, brightness and stroke width, and a pass
is only added when a dictionary-based score says the result looks weak (`ocr.rs`, `ocr_text.rs`).

**Auto-Read watches letters, not pixels.** `watch.rs` follows the letters recognised last, so a moving background does
not count as new text and the typewriter effect does. `auto_read.rs` is a state machine with a clock passed in from
outside; its tests replay recorded dialogue in virtual time.

**Speech: own mixer.** SAPI voices write into a stream, Windows voices are made sentence by sentence. One sound output
mixes everything, changes the speed without changing the pitch, and fades instead of clicking.

**Windows interfaces used.** GDI screen capture, `Windows.Media.Ocr`, SAPI 5, `Windows.Media.SpeechSynthesis`, WASAPI,
DirectWrite, UI Automation, `RegisterHotKey`. No injection, no hooks into other programs, no administrator rights.
One event subscription tells the app which window came to the front.

## Unsafe code

`core` contains none. In `app` it is limited to calls of Windows interfaces, inside small wrappers: `capture.rs`,
`clipboard.rs`, `desktop.rs`, `image.rs`, `ocr.rs`, `audio.rs`, `voice.rs`, `web.rs`, `system.rs`, `tray.rs`, `window.rs`,
`overlay.rs`, `shell.rs` and `ui/text.rs`; `eyes.rs`, `speech.rs`, `log.rs` and `ui/edit.rs` each contain one or two
small calls, such as setting a thread priority. The compiler forbids unsafe code in `core`, in the state (`app.rs`) and
in the views (`views.rs`).

## Settings

The same `%LOCALAPPDATA%\GameTextReader\config.json` as versions 1 and 2, with the same keys, so an earlier version still
works afterwards. Unknown keys are kept. One damaged value falls back to its default; a file that cannot be read at all
is never overwritten. Before the first change the file is copied to `config.before-rust.json`.
Saving goes through a temporary file, 0.4 s after the last change.

## Libraries

`windows` (Microsoft's bindings), `accesskit` + `accesskit_windows` (screen readers), `serde_json`, `regex`,
`pulldown-cmark` (Markdown). `cargo audit` reports no known problems. The word lists come from SymSpell.
