
## Loading as a WaveTerm Widget

WaveTerm supports "cmd" widget blocks that run terminal commands inline.

### Quick setup

1. Open WaveTerm
2. Click the `+` button to add a new block (or use the command palette)
3. Choose "Terminal" or "Command" block type
4. Run this command:

```bash
cd /mnt/nas/agents/hermes/waveterm-mp3-player-in-rust && cargo run --release -- --root /path/to/your/music --full-scan
```

### First time build

If you haven't built it yet:

```bash
cd /mnt/nas/agents/hermes/waveterm-mp3-player-in-rust
cargo build --release
```

The `--release` flag makes it faster and smoother for animations.

### Recommended WaveTerm layout

Split your WaveTerm workspace into panels:
- Main panel: your shell/editor
- Side panel or bottom panel: the MP3 player

The player auto-sizes to fit the terminal dimensions. A minimum of about
80 columns x 20 rows works well. Wider terminals show more track names
and better visual animations.

### Example commands

```bash
# Basic — play from a folder
cargo run --release -- --root ~/Music

# Full scan — read ID3 tags and track durations
cargo run --release -- --root ~/Music --full-scan

# Skip cache — rescan everything fresh
cargo run --release -- --root ~/Music --full-scan --no-cache

# Start with a specific visual mode
cargo run --release -- --root ~/Music --visual-mode bars

# NAS music library
cargo run --release -- --root /mnt/nas/music --full-scan
```

### In-app controls

```
/ search       enter play      space pause/resume
←/→ seek 5s    </> seek 30s    s stop
a add queue    c clear queue   x remove from queue
u/d reorder    [/] queue nav   +/- volume
z shuffle      t repeat-all    o repeat-one
v visual mode  k skin          r rescan
n/↓ next       p/↑ prev        q quit
```

### Mouse support
- Left click: select track
- Right click: play track
- Scroll: navigate list
