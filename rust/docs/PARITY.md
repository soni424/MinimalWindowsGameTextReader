# Feature parity checklist

Every feature of version 2 (C#), and where its replacement is tested. `[x]` verified, `[~]` built but not fully verified
with the reason beside it.

Tests: `core` = `core/src` and `core/tests`; `interface`, `app`, `speech`, `pictures` = `app/tests`;
`smoke` = `bench/ui-smoke.ps1`, `desktop` = `bench/desktop_windows.py`, `game` = `bench/desktop_test.py`; the last three
work the finished program on a real desktop.

## Capture
- [x] Profiles: new, rename (unique names), delete (never the last), switch - `interface`, `smoke`
- [x] Capture area editor: draw, move, 8 handles, arrow keys (Shift = 10 px), Enter saves, Esc cancels, live size -
      `core` selection, `desktop`, `pictures`
- [x] Areas follow their monitor by identity and proportion; missing monitor gives a clear error - `core` geometry
- [x] Old absolute-only areas still work when on screen - `core` geometry, `desktop`
- [x] Read fixed box; the app never reads its own window - `desktop` (window placed over the box)
- [~] Snippet selection on every monitor - `desktop` on one screen; only one was connected during the final tests.
      The arithmetic for several screens is tested in `core`
- [x] New manual capture replaces an unfinished one and outranks Auto-Read - `app`
- [x] Standard / Enhanced text extraction, saved per profile - `app`, measured in `BENCHMARKS.md`

## Auto-Read
- [x] Start/stop from button, tray and shortcut; off at every launch - `app`, `game`
- [x] Normal / Fast / Instant, saved, switchable while running - `app`, `game`
- [x] Only while the game that covers the box is in front; pauses on Alt-Tab - `game`; a result after Alt-Tab is dropped
- [x] Stops with a reason: game closed, moved off the box, no game found, repeated errors (with back-off) - `app`, `game`
- [x] No repeats of the same line; a line shown again after a blank is read again - `core` auto_read
- [x] Instant recovers when text grows - `core` auto_read, `game`
- [x] Manual capture is not repeated by Auto-Read - `core` auto_read

## Reader
- [x] Editable text, undo/redo, clipboard, select all - `core`, `interface`
- [~] Input methods (IME): the window follows the caret; not tried with a real East Asian input method
- [x] Edit / Preview tabs; Markdown paste opens Preview - `interface`
- [x] Preview: headings, lists, tasks, tables, footnotes, quotes, code, math, details, rules, links - `core` markdown,
      `pictures`
- [x] Remote images only after consent; links open in the browser; HTML is never executed - `interface`, `core`
- [x] Spoken word and row highlight in Edit and Preview, following the voice - `pictures`, `speech`
- [x] Play/Pause, Previous/Next sentence, Read Again, double-click a word to read from there - `app`, `smoke`
- [x] Speed 0.5x - 2.0x live, reset, saved - `speech`, `interface`
- [x] Text size: Ctrl+wheel, Ctrl +/-/0, saved - `interface`
- [x] Drop a .txt/.md file (5 MB limit) - `app` (opening); the drop itself uses the standard Windows message
- [x] Copy, Clear (keeps focus), character and line count - `interface`, `smoke`
- [x] Right-click: Copy, Cut, Paste, Select all, Replace word, Add to rules - `interface`
- [x] Keys: Ctrl+Enter, F5, Alt+Left/Right, Esc - `interface`
- [x] Selecting and copying in the Preview - `interface`

## Corrections
- [x] Automatic correction on/off, Conservative / Balanced / Strong - `core`
- [x] Custom replacements: add, edit, delete, enable, whole word, exact case, listen - `interface`, `smoke`.
      Deleting no longer asks; it can be undone
- [x] Protected terms - `core`, `interface`
- [x] Raw / corrected / history view, review suggestions: apply or dismiss - `core`, `pictures`
- [x] Same results as version 2 on its 51 recorded cases - `core/tests/parity.rs`

## Voice
- [x] Windows and SAPI voices, including natural ones; saved voice found by either id form - `speech`
- [x] Base speed -10..10, volume, test voice (at most 60 % volume) - `speech`, `interface`
- [x] New capture: replace, queue, overlap (2-4) - `speech`
- [x] Unavailable voice explained - `speech`, `app`
- [x] Pauses for headings and lists; numbered steps as words; "live" pronounced by meaning; emoji skipped - 16 recorded
      cases in `core/tests/parity.rs`

## Windows
- [x] Global shortcuts: record, clear, apply, conflicts explained, previous kept on failure - `interface`, `game`
- [x] Tray icon and menu; Quit really quits; no tray means closing quits - `desktop`. Closing now hides the window
      instead of minimising it (can be changed)
- [x] Start with Windows (hidden), repaired if the app moves - `system.rs` with a separate test entry. The owner's own
      entry was not touched
- [x] Window position, size and maximised state restored on the right monitor - `shell.rs`, `desktop`
- [x] Dark and Light, title bar included - `pictures`, `smoke`
- [x] Settings: same file, backup before first change, broken file never overwritten, import from an old folder - `core`,
      `app`
- [x] Optional debug log, size-limited, without dialogue text - `log.rs`
- [x] About: version, build, paths - `pictures`
