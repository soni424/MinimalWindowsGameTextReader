# Feature parity checklist

Every feature of the C# app. "Test" names the automated check; "Manual" means it was exercised in the running app.
`[ ]` not done, `[~]` built but not verified, `[x]` verified.

## Capture
- [ ] Profiles: new, rename (unique names), delete (never the last), switch
- [ ] Capture area editor: draw, move, 8 handles, arrow keys (Shift = 10 px), Enter saves, Esc cancels, live size
- [ ] Areas follow their monitor by identity and proportion; missing monitor gives a clear error
- [ ] Old absolute-only areas still work when on screen
- [ ] Read fixed box; the app never reads its own window
- [ ] Snippet selection on every monitor
- [ ] New manual capture replaces an unfinished one and outranks Auto-Read
- [ ] Standard / Enhanced text extraction, saved

## Auto-Read
- [ ] Start/stop from button, tray and shortcut; off at every launch
- [ ] Normal / Fast / Instant, saved, switchable while running
- [ ] Only while the game that covers the box is in front; pauses on Alt-Tab; result after Alt-Tab is discarded
- [ ] Stops with a reason: game closed, moved off the box, no game within 30 s, repeated errors (with back-off)
- [ ] No repeats of the same line; a line shown again after a blank is read again
- [ ] Instant recovers when text grows
- [ ] Manual capture is not repeated by Auto-Read

## Reader
- [ ] Editable text, undo/redo, clipboard, select all, IME
- [ ] Edit / Preview tabs; Markdown paste opens Preview
- [ ] Preview: headings, lists, tasks, tables, footnotes, quotes, code, math, details, rules, links
- [ ] Remote images only after consent; links open in the browser; HTML is never executed
- [ ] Spoken word and row highlight in Edit and Preview, following the voice
- [ ] Play/Pause, Previous/Next sentence, Read Again, double-click a word to read from there
- [ ] Speed 0.5x - 2.0x live, reset, saved
- [ ] Text size: Ctrl+wheel, Ctrl +/-/0, saved
- [ ] Drop a .txt/.md file (5 MB limit)
- [ ] Copy, Clear (keeps focus), character and line count
- [ ] Right-click: Copy, Cut, Paste, Select all, Replace word, Add to rules
- [ ] Keys: Ctrl+Enter, F5, Alt+Left/Right, Esc

## Corrections
- [ ] Automatic correction on/off, Conservative / Balanced / Strong
- [ ] Custom replacements: add, edit, delete with confirmation, enable, whole word, exact case, listen
- [ ] Protected terms
- [ ] Raw / corrected / history view, review suggestions: apply or dismiss
- [ ] Same results as the C# app on its 51 recorded cases

## Voice
- [ ] Windows and SAPI voices, including natural ones; saved voice found by either id form
- [ ] Base speed -10..10, volume, test voice (at most 60 % volume)
- [ ] New capture: replace, queue, overlap (2-4)
- [ ] Unavailable voice explained
- [ ] Pauses for headings and lists; numbered steps as words; "live" pronounced by meaning; emoji skipped

## Windows
- [ ] Global shortcuts: record, clear, apply, conflicts explained, previous kept on failure
- [ ] Tray icon and menu; close minimises; Quit really quits; no tray means closing quits
- [ ] Start with Windows (hidden), repaired if the app moves
- [ ] Window position, size and maximised state restored on the right monitor
- [ ] Dark and Light, title bar included
- [ ] Settings: same file, backup before first change, broken file never overwritten, import from an old folder
- [ ] Optional debug log, size-limited, without dialogue text
- [ ] About: version, build, paths
