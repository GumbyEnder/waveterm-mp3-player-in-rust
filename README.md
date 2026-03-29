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
- `x` remove selected queue item
- `[` / `]` move queue selection
- `u` / `d` move queue item up/down
- `+` / `-` volume up/down
- `←` / `→` seek backward/forward 5s
- `<` / `>` seek backward/forward 30s
- `z` shuffle on/off
- `t` repeat-all on/off
- `o` repeat-one on/off
- `k` cycle skin (default, neon, amber, mono, retro)
- `v` cycle visual mode (pulse, bars, wave, spectrum, bounce, rain, heartbeat, equalizer, starfield, matrix, fireworks, dna, minimal)
- `n` / `Down` next
- `p` / `Up` previous
- `s` stop
- `r` rescan
- `q` quit

## WaveTerm widget snippet

```bash
cd /mnt/nas/agents/hermes/waveterm-mp3-player-in-rust
cargo run -- --root mediavault/music --visuals --visual-mode auto
```

## Planned follow-up work

1. Deeper tag parsing beyond ID3v1
2. Volume control polish
3. Improve queue UX and queue visibility
4. Add progress / elapsed time display polish
5. Add more WaveTerm widget presets

## Development notes

- This repo is intentionally dependency-light where possible.
- The current build has been pinned to versions compatible with the Linux Mint 22.3 toolchain here.
- If you test on Windows, a normal Rust install via rustup is enough.
