
## Copied requirements from the Python project

- file-tree based MP3 browser/player
- compact WaveTerm-friendly layout
- short metadata display
- sticky now-playing header
- keyboard-first control scheme
- auto-advance when a song ends
- fast default startup scan
- optional full tag scan
- optional terminal visualizer
- search/filter
- queue / playlist support
- smarter caching
- incremental loading
- now-playing persistence
- Windows-first support, with macOS/Linux support too
- widget snippets for WaveTerm

## Rust rewrite goals

1. Build the TUI with ratatui + crossterm.
2. Keep startup fast with incremental library scanning.
3. Add a cache layer for repeat launches.
4. Preserve the same compact controls and visual styles.
5. Add playback backend support after the UI skeleton is in place.

## Suggested next steps

- wire up the event loop and draw the shell layout
- implement track scanning and filtering
- add queue and persistence
- choose a Rust playback backend
- port the WaveTerm widget snippets
