
Fast Rust rewrite of the WaveTerm MP3 player.

This repo keeps the same goal as the Python version, but the implementation is a native Rust TUI with real audio playback and much faster startup.

## Current status

Working features:
- MP3 folder scan with incremental loading
- search/filter across band, album, song, and path
- queue support
- now-playing persistence
- real audio playback with pause/resume/stop
- terminal visual line
- cross-platform support tested on Linux and Windows

Notes:
- `rodio` is used for audio playback
- `ratatui` + `crossterm` power the TUI
- cache/state are stored in the user profile / home directory
- Windows testing path used so far: `mediavault/music` relative to the launch root

## Usage

```bash
cargo run -- --root /path/to/music
```

Examples:

```bash
cargo run -- --root mediavault/music
cargo run -- --root /path/to/music --full-scan
cargo run -- --root /path/to/music --visuals --visual-mode bars
```

## Controls

- `/` search/filter
- `Enter` play selected
- `Space` pause/resume
- `a` add selected track to queue
- `c` clear queue
- `n` / `Down` next
- `p` / `Up` previous
- `s` stop
- `r` rescan
- `q` quit

## Planned follow-up work

1. Add deeper tag parsing beyond ID3v1
2. Add volume control
3. Improve queue UX and queue visibility
4. Add progress / elapsed time display
5. Add a WaveTerm widget snippet

## Development notes

- This repo is intentionally dependency-light where possible.
- The current build has been pinned to versions compatible with the Linux Mint 22.3 toolchain here.
- If you test on Windows, a normal Rust install via rustup is enough.
