
Rust TUI rewrite of the WaveTerm MP3 player.

This project copies the requirements of the Python `waveterm-mp3-player` project, but the implementation will be done in Rust with a terminal UI.

## Goals carried over

- browse a folder tree of `.mp3` files
- show short metadata like `band · album · song`
- keep the now-playing status pinned at the top
- support keyboard control
  - `/` = search/filter
  - `Enter` = play selected
  - `Space` = play selected or pause/resume
  - `a` = add selected track to the queue
  - `c` = clear queue
  - `n / p` = next / previous
  - `s` = stop
  - `r` = rescan
  - `q` = quit
- automatically advance to the next song when a track ends
- search/filter by artist, album, song, filename, or path
- queue / playlist mode
- visual modes: pulse, bars, wave, minimal, auto
- smarter startup caching
- incremental loading so the UI fills immediately
- now-playing persistence across launches
- Windows, macOS, and Linux support
- WaveTerm widget snippets for easy drop-in use

## Planned Rust stack

- ratatui for layout/rendering
- crossterm for terminal control
- clap for CLI parsing
- walkdir for filesystem traversal
- serde / serde_json for cache + persistence

## Status

Scaffold only. No player UI or audio backend is wired up yet.
