
## 2026-03-29 — Major Visual Overhaul + Player Polish

### Visual System
- All visual modes upgraded to multi-row colored animations (3 inner rows)
- Visuals are skin-aware: each skin has its own color palette for animations
- 13 visual modes: pulse, bars, wave, spectrum, bounce, rain, heartbeat, equalizer, starfield, matrix, fireworks, dna, minimal
- Press `v` to cycle visual modes in-app
- Press `k` to cycle skins (default, neon, amber, mono, retro)

### New Visual Modes
- **starfield** — parallax star field with varying speeds and brightness
- **matrix** — Matrix-style falling characters with head/trail coloring
- **fireworks** — expanding burst patterns with colored sparks
- **dna** — double helix animation with base pair rungs

### Upgraded Visual Modes
- **bars** — full-height multi-row bar graph with sine-wave animation
- **spectrum** — dual-sine frequency analyzer with gradient coloring
- **equalizer** — paired band columns across full height
- **heartbeat** — EKG-style multi-row pulse with peak coloring
- **wave** — flowing multi-row pattern with size-varying characters
- **bounce** — 2D ball bouncing with midline and trail
- **rain** — multi-row falling drops with variable speed
- **pulse** — full-area animated block fill pattern

### Layout
- Removed redundant Info block
- Visual block doubled to 5 rows (3 inner)
- Added single-line help bar at bottom showing all key commands
- Merged Now Playing + Progress into one combined bar
- Cleaned up Status bar (removed duplicate info)

### Playback
- Added seek controls: ←/→ (5s), </> (30s)
- Added shuffle (z), repeat-all (t), repeat-one (o)
- Queue sidebar with reordering (u/d), remove (x), clear (c)
- Mouse click to select, right-click to play, scroll to navigate
- Volume up/down (+/-) with live feedback

### Bug Fixes
- Fixed all doubled keystrokes (filter, queue add, navigation)
  Root cause: handling key repeat/release events; now only handles Press
- Fixed double-step on Up/Down arrow keys
- Fixed state restoration running on every scan batch

### Skins (5 themes)
- **default** — green/cyan/yellow
- **neon** — cyan/magenta/blue
- **amber** — warm yellow/orange/red
- **mono** — white/gray/dark gray
- **retro** — green/red/yellow

### Technical
- Multi-row visual rendering using ratatui Span/Line system
- Skin-aware color palette for all visual modes
- Persisted shuffle/repeat/repeat-one state across sessions
- Track duration extraction via rodio decoder in full-scan mode
- Duration cached in library cache file
