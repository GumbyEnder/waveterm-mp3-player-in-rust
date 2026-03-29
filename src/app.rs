use crate::library::{self, AppConfig, AppState, Track};
use crate::player::{PlaybackState, PlayerBackend};
use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout};
use ratatui::prelude::*;
use ratatui::widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap};
use ratatui::Terminal;
use std::error::Error;
use std::io::{stdout, IsTerminal, Stdout};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const SCAN_BATCH_SIZE: usize = 64;

pub fn run(config: AppConfig) -> Result<(), Box<dyn Error>> {
    if !stdout().is_terminal() {
        return Err("waveterm-mp3-player-in-rust needs an interactive terminal".into());
    }

    let mut app = App::new(config);
    app.run()
}

struct App {
    config: AppConfig,
    tracks: Vec<Track>,
    filtered: Vec<usize>,
    selected: usize,
    now_playing: Option<PathBuf>,
    queue: Vec<PathBuf>,
    queue_selected: usize,
    shuffle: bool,
    repeat: bool,
    repeat_one: bool,
    skin_index: usize,
    search_query: String,
    search_mode: bool,
    loading: bool,
    scan_rx: Option<Receiver<ScanMsg>>,
    player: PlayerBackend,
    visual_tick: usize,
    rng_state: u64,
    state_applied: bool,
    last_nav_time: Instant,
    persisted_state: Option<AppState>,
    notice: Option<String>,
    should_quit: bool,
}

#[derive(Debug)]
enum ScanMsg {
    Batch(Vec<Track>),
    Finished,
    Error(String),
    Cached(Vec<Track>),
}

impl App {
    fn new(config: AppConfig) -> Self {
        let persisted_state = library::load_state().filter(|state| state.root == config.root.to_string_lossy());
        let mut app = Self {
            config,
            tracks: Vec::new(),
            filtered: Vec::new(),
            selected: 0,
            now_playing: None,
            queue: Vec::new(),
            queue_selected: 0,
            shuffle: false,
            repeat: false,
            repeat_one: false,
            skin_index: 0,
            search_query: String::new(),
            search_mode: false,
            loading: true,
            scan_rx: None,
            player: PlayerBackend::new(),
            visual_tick: 0,
            rng_state: 0x1234_5678_9abc_def0,
            state_applied: false,
            last_nav_time: Instant::now() - Duration::from_secs(1),
            persisted_state,
            notice: None,
            should_quit: false,
        };
        if let Some(state) = app.persisted_state.as_ref() {
            app.search_query = state.search_query.clone();
            app.shuffle = state.shuffle;
            app.repeat = state.repeat;
            app.repeat_one = state.repeat_one;
        }
        app
    }

    fn run(&mut self) -> Result<(), Box<dyn Error>> {
        enable_raw_mode()?;
        let mut stdout = stdout();
        execute!(stdout, EnterAlternateScreen, Hide, crossterm::event::EnableMouseCapture)?;
        let backend = CrosstermBackend::new(stdout);
        let mut terminal = Terminal::new(backend)?;

        let result = self.event_loop(&mut terminal);

        let _ = execute!(terminal.backend_mut(), Show, LeaveAlternateScreen, crossterm::event::DisableMouseCapture);
        let _ = disable_raw_mode();
        self.save_state();
        result
    }

    fn event_loop(&mut self, terminal: &mut Terminal<CrosstermBackend<Stdout>>) -> Result<(), Box<dyn Error>> {
        self.start_scan();
        let mut last_draw = Instant::now() - Duration::from_secs(1);

        loop {
            self.drain_scan_messages();
            self.tick_playback();
            if self.should_quit {
                break;
            }

            if event::poll(Duration::from_millis(40))? {
                match event::read()? {
                    Event::Key(key) => self.handle_key(key),
                    Event::Mouse(mouse) => self.handle_mouse(mouse),
                    Event::Resize(_, _) => {}
                    _ => {}
                }
            }

            if last_draw.elapsed() >= Duration::from_millis(100) {
                self.visual_tick = self.visual_tick.wrapping_add(1);
                terminal.draw(|frame| self.draw(frame))?;
                last_draw = Instant::now();
            }
        }

        Ok(())
    }

    fn start_scan(&mut self) {
        self.tracks.clear();
        self.filtered.clear();
        self.selected = 0;
        self.loading = true;

        let (tx, rx) = mpsc::channel();
        self.scan_rx = Some(rx);

        let root = self.config.root.clone();
        let full_scan = self.config.full_scan;
        let cache_enabled = self.config.cache_enabled;

        thread::spawn(move || scan_worker(root, full_scan, cache_enabled, tx));
    }

    fn drain_scan_messages(&mut self) {
        loop {
            let msg = match self.scan_rx.as_ref().and_then(|rx| rx.try_recv().ok()) {
                Some(msg) => msg,
                None => break,
            };

            match msg {
                ScanMsg::Batch(batch) => {
                    self.tracks.extend(batch);
                    self.rebuild_filter();
                    self.apply_persisted_state();
                }
                ScanMsg::Cached(tracks) => {
                    self.tracks = tracks;
                    self.rebuild_filter();
                    self.apply_persisted_state();
                }
                ScanMsg::Finished => {
                    self.loading = false;
                    if self.config.cache_enabled {
                        library::save_cache(&self.config.root, self.config.full_scan, &self.tracks);
                    }
                    self.apply_persisted_state();
                    break;
                }
                ScanMsg::Error(err) => {
                    self.loading = false;
                    self.notice = Some(format!("scan error: {err}"));
                    self.rebuild_filter();
                    break;
                }
            }
        }
    }

    fn tick_playback(&mut self) {
        if self.player.is_finished() {
            self.advance_after_track_end();
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if self.search_mode {
            match key.code {
                KeyCode::Esc | KeyCode::Enter => self.search_mode = false,
                KeyCode::Backspace => {
                    self.search_query.pop();
                    self.rebuild_filter();
                }
                KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                    self.search_query.push(c);
                    self.rebuild_filter();
                }
                _ => {}
            }
            return;
        }

        match key.code {
            KeyCode::Char('q') => self.should_quit = true,
            KeyCode::Char('/') => self.search_mode = true,
            KeyCode::Char('r') => self.start_scan(),
            KeyCode::Char('s') => self.stop_playback(),
            KeyCode::Char('a') => self.enqueue_selected(),
            KeyCode::Char('c') => {
                self.queue.clear();
                self.queue_selected = 0;
            }
            KeyCode::Char('x') => self.remove_selected_queue_item(),
            KeyCode::Char('[') => self.move_queue_selection(-1),
            KeyCode::Char(']') => self.move_queue_selection(1),
            KeyCode::Char('u') => self.move_queue_item(-1),
            KeyCode::Char('d') => self.move_queue_item(1),
            KeyCode::Char('z') => self.toggle_shuffle(),
            KeyCode::Char('t') => self.toggle_repeat(),
            KeyCode::Char('o') => self.toggle_repeat_one(),
            KeyCode::Char('k') => self.cycle_skin(),
            KeyCode::Char('v') => self.cycle_visual_mode(),
            KeyCode::Left => self.seek_back(Duration::from_secs(5)),
            KeyCode::Right => self.seek_forward(Duration::from_secs(5)),
            KeyCode::Char('<') => self.seek_back(Duration::from_secs(30)),
            KeyCode::Char('>') => self.seek_forward(Duration::from_secs(30)),
            KeyCode::Char('+') | KeyCode::Char('=') => self.adjust_volume(0.05),
            KeyCode::Char('-') => self.adjust_volume(-0.05),
            KeyCode::Down | KeyCode::Char('n') => self.move_selection(1),
            KeyCode::Up | KeyCode::Char('p') => self.move_selection(-1),
            KeyCode::Enter => { let _ = self.play_selected(); },
            KeyCode::Char(' ') => self.toggle_playback(),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.filtered.len().saturating_sub(1),
            _ => {}
        }
    }

    fn handle_mouse(&mut self, mouse: crossterm::event::MouseEvent) {
        use crossterm::event::{MouseEventKind, MouseButton};
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                // Layout: areas[0]=3, areas[1]=3, areas[2]=5, areas[3]=tracks/queue
                let header_rows: u16 = 3 + 3 + 5; // status + progress + visual
                let list_content_start = header_rows + 1; // +1 for border
                let click_row = mouse.row;
                if click_row >= list_content_start {
                    let relative = (click_row - list_content_start) as usize;
                    let target = relative;
                    if target < self.filtered.len() {
                        self.selected = target;
                    }
                }
            }
            MouseEventKind::Down(MouseButton::Right) => {
                // Right-click: play the clicked track
                let header_rows: u16 = 3 + 3 + 5;
                let list_content_start = header_rows + 1;
                let click_row = mouse.row;
                if click_row >= list_content_start {
                    let relative = (click_row - list_content_start) as usize;
                    if relative < self.filtered.len() {
                        self.selected = relative;
                        let _ = self.play_selected();
                    }
                }
            }
            MouseEventKind::ScrollUp => {
                self.move_selection(-3);
            }
            MouseEventKind::ScrollDown => {
                self.move_selection(3);
            }
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            self.selected = 0;
            return;
        }
        if self.last_nav_time.elapsed() < Duration::from_millis(30) {
            return;
        }
        self.last_nav_time = Instant::now();
        let max = self.filtered.len().saturating_sub(1);
        self.selected = if delta < 0 {
            self.selected.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (self.selected + delta as usize).min(max)
        };
    }

    fn play_selected(&mut self) -> Result<(), String> {
        if let Some(track) = self.selected_track().cloned() {
            self.play_path(track.path.clone())?;
        }
        Ok(())
    }

    fn play_path(&mut self, path: PathBuf) -> Result<(), String> {
        self.player.play(path.clone())?;
        self.now_playing = Some(path);
        self.notice = None;
        self.save_state();
        Ok(())
    }

    fn toggle_playback(&mut self) {
        match self.player.state() {
            PlaybackState::Playing => self.player.pause(),
            PlaybackState::Paused => self.player.resume(),
            PlaybackState::Stopped => { let _ = self.play_selected(); },
        }
        self.save_state();
    }

    fn stop_playback(&mut self) {
        self.player.stop();
        self.now_playing = None;
        self.save_state();
    }

    fn enqueue_selected(&mut self) {
        if self.last_nav_time.elapsed() < Duration::from_millis(50) {
            return;
        }
        self.last_nav_time = Instant::now();
        if let Some(track) = self.selected_track() {
            self.queue.push(track.path.clone());
            self.queue_selected = self.queue.len().saturating_sub(1);
            self.save_state();
        }
    }

    fn adjust_volume(&mut self, delta: f32) {
        let new_volume = (self.player.volume() + delta).clamp(0.0, 2.0);
        self.player.set_volume(new_volume);
        self.notice = Some(format!("volume: {:>3}%", (new_volume * 100.0).round() as u32));
        self.save_state();
    }

    fn move_queue_selection(&mut self, delta: isize) {
        if self.queue.is_empty() {
            self.queue_selected = 0;
            return;
        }
        let max = self.queue.len().saturating_sub(1);
        self.queue_selected = if delta < 0 {
            self.queue_selected.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (self.queue_selected + delta as usize).min(max)
        };
    }

    fn remove_selected_queue_item(&mut self) {
        if self.queue.is_empty() || self.queue_selected >= self.queue.len() {
            return;
        }
        self.queue.remove(self.queue_selected);
        if self.queue_selected >= self.queue.len() {
            self.queue_selected = self.queue.len().saturating_sub(1);
        }
        self.save_state();
    }

    fn move_queue_item(&mut self, delta: isize) {
        if self.queue.is_empty() || self.queue_selected >= self.queue.len() {
            return;
        }
        let len = self.queue.len();
        let old = self.queue_selected;
        let new = if delta < 0 {
            old.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (old + delta as usize).min(len.saturating_sub(1))
        };
        if old != new {
            self.queue.swap(old, new);
            self.queue_selected = new;
            self.save_state();
        }
    }

    fn toggle_shuffle(&mut self) {
        self.shuffle = !self.shuffle;
        self.notice = Some(if self.shuffle { String::from("shuffle on") } else { String::from("shuffle off") });
        self.save_state();
    }

    fn toggle_repeat(&mut self) {
        self.repeat = !self.repeat;
        if self.repeat {
            self.repeat_one = false;
        }
        self.notice = Some(if self.repeat { String::from("repeat-all on") } else { String::from("repeat-all off") });
        self.save_state();
    }

    fn toggle_repeat_one(&mut self) {
        self.repeat_one = !self.repeat_one;
        if self.repeat_one {
            self.repeat = false;
        }
        self.notice = Some(if self.repeat_one { String::from("repeat-one on") } else { String::from("repeat-one off") });
        self.save_state();
    }

    fn cycle_skin(&mut self) {
        self.skin_index = (self.skin_index + 1) % Self::SKIN_COUNT;
        self.notice = Some(format!("skin: {}", Self::skin_name(self.skin_index)));
    }

    fn cycle_visual_mode(&mut self) {
        let modes = ["pulse", "bars", "wave", "spectrum", "bounce", "rain", "heartbeat", "equalizer", "minimal"];
        let current = modes.iter().position(|m| *m == self.config.visual_mode).unwrap_or(0);
        let next = (current + 1) % modes.len();
        self.config.visual_mode = modes[next].to_string();
        self.notice = Some(format!("visual: {}", modes[next]));
    }

    const SKIN_COUNT: usize = 5;

    fn skin_name(index: usize) -> &'static str {
        match index {
            0 => "default",
            1 => "neon",
            2 => "amber",
            3 => "mono",
            4 => "retro",
            _ => "default",
        }
    }

    fn skin_colors(&self) -> (Color, Color, Color, Color) {
        // (progress_fg, progress_bg, highlight_fg, border_fg)
        match self.skin_index {
            1 => (Color::Cyan, Color::DarkGray, Color::Magenta, Color::Cyan),          // neon
            2 => (Color::Yellow, Color::DarkGray, Color::Yellow, Color::Yellow),        // amber
            3 => (Color::White, Color::DarkGray, Color::White, Color::Gray),            // mono
            4 => (Color::Green, Color::Black, Color::Red, Color::Green),                // retro
            _ => (Color::Green, Color::Black, Color::White, Color::Reset),              // default
        }
    }

    fn seek_forward(&mut self, delta: Duration) {
        match self.player.seek_relative(delta) {
            Ok(()) => self.notice = Some(format!("seek +{}s", delta.as_secs())),
            Err(err) => self.notice = Some(err),
        }
        self.save_state();
    }

    fn seek_back(&mut self, delta: Duration) {
        match self.player.seek_back(delta) {
            Ok(()) => self.notice = Some(format!("seek -{}s", delta.as_secs())),
            Err(err) => self.notice = Some(err),
        }
        self.save_state();
    }

    fn advance_after_track_end(&mut self) {
        // Repeat-one: replay the same track
        if self.repeat_one {
            if let Some(path) = self.now_playing.clone() {
                if let Err(err) = self.play_path(path) {
                    self.notice = Some(err);
                }
                return;
            }
        }

        if let Some(path) = self.queue.first().cloned() {
            self.queue.remove(0);
            self.queue_selected = self.queue_selected.saturating_sub(1);
            if let Err(err) = self.play_path(path) {
                self.notice = Some(err);
            }
            return;
        }

        if self.filtered.is_empty() {
            self.player.stop();
            self.now_playing = None;
            self.save_state();
            return;
        }

        let current_index = self
            .now_playing
            .as_ref()
            .and_then(|path| self.find_filtered_index_by_path(path.to_string_lossy().as_ref()))
            .unwrap_or(self.selected);

        let next_index = if self.shuffle {
            self.random_filtered_index_excluding(Some(current_index)).unwrap_or(current_index)
        } else {
            current_index.saturating_add(1)
        };

        if next_index < self.filtered.len() {
            self.selected = next_index;
            let _ = self.play_selected();
        } else if self.repeat {
            self.selected = 0;
            let _ = self.play_selected();
        } else {
            self.player.stop();
            self.now_playing = None;
            self.save_state();
        }
    }

    fn random_filtered_index_excluding(&mut self, excluded: Option<usize>) -> Option<usize> {
        let len = self.filtered.len();
        if len == 0 {
            return None;
        }
        if len == 1 {
            return Some(0);
        }
        let mut idx = self.random_u64() as usize % len;
        if Some(idx) == excluded {
            idx = (idx + 1) % len;
        }
        Some(idx)
    }

    fn random_u64(&mut self) -> u64 {
        let mut x = self.rng_state;
        if x == 0 {
            x = 0x9E3779B97F4A7C15;
        }
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        self.rng_state = x;
        x
    }

    fn selected_track(&self) -> Option<&Track> {
        self.filtered.get(self.selected).and_then(|idx| self.tracks.get(*idx))
    }

    fn rebuild_filter(&mut self) {
        let query = self.search_query.to_lowercase();
        self.filtered = self
            .tracks
            .iter()
            .enumerate()
            .filter(|(_, track)| self.matches_query(track, &query))
            .map(|(idx, _)| idx)
            .collect();

        if self.selected >= self.filtered.len() {
            self.selected = self.filtered.len().saturating_sub(1);
        }
        if self.filtered.is_empty() {
            self.selected = 0;
        }
    }

    fn matches_query(&self, track: &Track, query: &str) -> bool {
        if query.is_empty() {
            return true;
        }
        let haystack = format!(
            "{} {} {} {}",
            track.band,
            track.album,
            track.song,
            track.path.to_string_lossy()
        )
        .to_lowercase();
        haystack.contains(query)
    }

    fn apply_persisted_state(&mut self) {
        if self.state_applied {
            return;
        }
        let Some(state) = self.persisted_state.clone() else { return; };
        if self.search_query.is_empty() {
            self.search_query = state.search_query;
            self.rebuild_filter();
        }

        if let Some(path) = state.selected_path.as_deref() {
            if let Some(index) = self.find_filtered_index_by_path(path) {
                self.selected = index;
            }
        }

        if self.queue.is_empty() && !state.queue_paths.is_empty() {
            self.queue = state
                .queue_paths
                .iter()
                .filter_map(|path| self.track_by_path(path).map(|track| track.path.clone()))
                .collect();
        }

        if self.now_playing.is_none() {
            if let Some(path) = state.now_playing_path.as_deref() {
                if let Some(track) = self.track_by_path(path).cloned() {
                    self.now_playing = Some(track.path.clone());
                    if state.was_playing {
                        let _ = self.player.play(track.path);
                    }
                }
            }
        }
        self.state_applied = true;
    }

    fn track_by_path(&self, path: &str) -> Option<&Track> {
        self.tracks.iter().find(|track| track.path.to_string_lossy() == path)
    }

    fn find_filtered_index_by_path(&self, path: &str) -> Option<usize> {
        self.filtered.iter().enumerate().find_map(|(filtered_idx, track_idx)| {
            self.tracks.get(*track_idx).and_then(|track| {
                if track.path.to_string_lossy() == path {
                    Some(filtered_idx)
                } else {
                    None
                }
            })
        })
    }

    fn save_state(&self) {
        let state = AppState {
            root: self.config.root.to_string_lossy().to_string(),
            search_query: self.search_query.clone(),
            selected_path: self.selected_track().map(|track| track.path.to_string_lossy().to_string()),
            queue_paths: self.queue.iter().map(|path| path.to_string_lossy().to_string()).collect(),
            now_playing_path: self.now_playing.as_ref().map(|path| path.to_string_lossy().to_string()),
            was_playing: self.player.is_playing(),
            shuffle: self.shuffle,
            repeat: self.repeat,
            repeat_one: self.repeat_one,
            visuals: self.config.visuals,
            visual_mode: self.config.visual_mode.clone(),
        };
        library::save_state(&state);
    }

    fn draw(&self, f: &mut Frame<'_>) {
        let areas = Layout::default()
            .direction(Direction::Vertical)
            .constraints([
                Constraint::Length(3),
                Constraint::Length(3),
                Constraint::Length(5),
                Constraint::Min(6),
                Constraint::Length(1),
            ])
            .split(f.size());

        let filter_text = if self.search_mode {
            format!("/{}", self.search_query)
        } else if self.search_query.is_empty() {
            String::from("all")
        } else {
            self.search_query.clone()
        };

        let shuffle_icon = if self.shuffle { "🔀" } else { "  " };
        let repeat_icon = if self.repeat_one { "🔂" } else if self.repeat { "🔁" } else { "  " };
        let status = format!(
            "tracks: {}/{} | filter: {} | queue: {} | vol: {:>3}% {} {} | visual: {} | skin: {}",
            self.filtered.len(),
            self.tracks.len(),
            filter_text,
            self.queue.len(),
            (self.player.volume() * 100.0).round() as u32,
            shuffle_icon,
            repeat_icon,
            self.config.visual_mode,
            Self::skin_name(self.skin_index),
        );
        let now_playing_text = self.now_playing
            .as_ref()
            .and_then(|path| self.track_by_path(path.to_string_lossy().as_ref()))
            .map(|track| {
                let dur = track.duration_seconds
                    .map(|s| format!(" [{:02}:{:02}]", s / 60, s % 60))
                    .unwrap_or_default();
                format!("♫ {}{}", track.display(), dur)
            })
            .unwrap_or_else(|| String::from("♫ idle — select a track and press enter"));
        let visual = self.visual_line(areas[2].width as usize);

        let (progress_fg, progress_bg, _, border_color) = self.skin_colors();
        f.render_widget(
            Paragraph::new(status)
                .block(Block::default().borders(Borders::ALL).title("Status")
                    .border_style(Style::default().fg(border_color)))
                .wrap(Wrap { trim: true }),
            areas[0],
        );
        f.render_widget(
            Gauge::default()
                .block(Block::default().borders(Borders::ALL).title(now_playing_text)
                    .border_style(Style::default().fg(border_color)))
                .gauge_style(Style::default().fg(progress_fg).bg(progress_bg).add_modifier(Modifier::BOLD))
                .ratio(self.player.progress_ratio())
                .label(self.player.progress_text()),
            areas[1],
        );
        f.render_widget(
            Paragraph::new(visual)
                .block(Block::default().borders(Borders::ALL).title("Visual")
                    .border_style(Style::default().fg(border_color)))
                .wrap(Wrap { trim: true }),
            areas[2],
        );

        // Bottom area: split horizontally into tracks (left) and queue sidebar (right)
        let main_split = Layout::default()
            .direction(Direction::Horizontal)
            .constraints([
                Constraint::Percentage(70),
                Constraint::Percentage(30),
            ])
            .split(areas[3]);

        // Track list (left)
        let mut list_state = ListState::default();
        if !self.filtered.is_empty() {
            list_state.select(Some(self.selected.min(self.filtered.len().saturating_sub(1))));
        }

        let items: Vec<ListItem> = self
            .filtered
            .iter()
            .enumerate()
            .map(|(visible_idx, track_idx)| {
                let track = &self.tracks[*track_idx];
                let prefix = if Some(track.path.as_path()) == self.now_playing.as_deref() {
                    "▶"
                } else {
                    " "
                };
                let duration = track.duration_seconds.map(|secs| format!(" [{:02}:{:02}]", secs / 60, secs % 60)).unwrap_or_default();
                ListItem::new(format!("{} {:>4}  {}{}", prefix, visible_idx + 1, track.display(), duration))
            })
            .collect();

        let (_, _, highlight_fg, _) = self.skin_colors();
        let list = List::new(items)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .border_style(Style::default().fg(border_color))
                    .title(format!("Tracks ({}/{})", self.filtered.len(), self.tracks.len())),
            )
            .highlight_style(Style::default().fg(highlight_fg).add_modifier(Modifier::REVERSED))
            .highlight_symbol("❯ ");
        f.render_stateful_widget(list, main_split[0], &mut list_state);

        // Queue sidebar (right)
        let mut queue_list_state = ListState::default();
        if !self.queue.is_empty() {
            queue_list_state.select(Some(self.queue_selected.min(self.queue.len().saturating_sub(1))));
        }

        let queue_items: Vec<ListItem> = self
            .queue
            .iter()
            .enumerate()
            .map(|(idx, path)| {
                let label = path
                    .file_name()
                    .and_then(|v| v.to_str())
                    .map(|s| s.to_string())
                    .unwrap_or_else(|| path.display().to_string());
                let prefix = format!("{:>2}.", idx + 1);
                ListItem::new(format!("{} {}", prefix, label))
            })
            .collect();

        let queue_title = format!("Queue ({})", self.queue.len());
        let queue_list = List::new(queue_items)
            .block(Block::default().borders(Borders::ALL).title(queue_title)
                .border_style(Style::default().fg(border_color)))
            .highlight_style(Style::default().fg(highlight_fg).add_modifier(Modifier::REVERSED))
            .highlight_symbol("❯ ");
        f.render_stateful_widget(queue_list, main_split[1], &mut queue_list_state);

        // Help line at the bottom
        let help = "/ search  enter play  space pause  ←→ seek  a queue  c clear  x rm  +- vol  z shuf  t rpt  o rpt1  v visual  k skin  q quit";
        f.render_widget(
            Paragraph::new(help)
                .style(Style::default().fg(Color::DarkGray)),
            areas[4],
        );
    }

    fn visual_line(&self, width: usize) -> String {
        let mode = if self.config.visual_mode == "auto" {
            if self.now_playing.is_some() { "pulse" } else { "minimal" }
        } else {
            self.config.visual_mode.as_str()
        };

        let label = match self.player.state() {
            PlaybackState::Playing => "playing",
            PlaybackState::Paused => "paused",
            PlaybackState::Stopped => "stopped",
        };

        let body = match mode {
            "bars" => self.bars_visual(width.saturating_sub(20)),
            "wave" => self.wave_visual(width.saturating_sub(20)),
            "spectrum" => self.spectrum_visual(width.saturating_sub(20)),
            "bounce" => self.bounce_visual(width.saturating_sub(20)),
            "rain" => self.rain_visual(width.saturating_sub(20)),
            "heartbeat" => self.heartbeat_visual(width.saturating_sub(20)),
            "equalizer" => self.equalizer_visual(width.saturating_sub(20)),
            "minimal" => format!(
                "{} · {}",
                label,
                self.now_playing
                    .as_ref()
                    .and_then(|p| self.track_by_path(p.to_string_lossy().as_ref()))
                    .map(|t| t.display())
                    .unwrap_or_else(|| String::from("idle"))
            ),
            _ => self.pulse_visual(width.saturating_sub(20)),
        };

        format!("visual [{}]: {}", mode, body)
    }

    fn pulse_visual(&self, width: usize) -> String {
        let frames = ["◐", "◓", "◑", "◒"];
        let frame = frames[self.visual_tick % frames.len()];
        let fill = "█".repeat((self.visual_tick % 8) + 1);
        truncate(&format!("{} {} {}", frame, fill, frame), width)
    }

    fn bars_visual(&self, width: usize) -> String {
        let heights = [1, 3, 5, 7, 4, 6, 2, 5];
        let glyphs = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
        let mut out = String::new();
        for (idx, height) in heights.iter().enumerate() {
            out.push_str(glyphs[(self.visual_tick + idx + height) % glyphs.len()]);
        }
        truncate(&out, width)
    }

    fn wave_visual(&self, width: usize) -> String {
        let frames = ["~", "≈", "≋", "≈"];
        let mut out = String::new();
        for i in 0..width.max(12) {
            out.push_str(frames[(self.visual_tick + i) % frames.len()]);
        }
        truncate(&out, width)
    }

    fn spectrum_visual(&self, width: usize) -> String {
        let glyphs = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
        let mut out = String::new();
        for i in 0..width.min(32) {
            let val = ((self.visual_tick as f64 * 0.3 + i as f64 * 0.7).sin() * 3.5 + 3.5) as usize;
            out.push_str(glyphs[val.min(7)]);
        }
        truncate(&out, width)
    }

    fn bounce_visual(&self, width: usize) -> String {
        let w = width.max(4);
        let pos = self.visual_tick % (w * 2);
        let ball_pos = if pos < w { pos } else { w * 2 - pos };
        let mut out: Vec<char> = vec![' '; w];
        if ball_pos < w {
            out[ball_pos] = '●';
        }
        if ball_pos > 0 && ball_pos - 1 < w {
            out[ball_pos - 1] = '·';
        }
        if ball_pos + 1 < w {
            out[ball_pos + 1] = '·';
        }
        out.iter().collect()
    }

    fn rain_visual(&self, width: usize) -> String {
        let drops = [".", ":", "|", "!", "│", "┃"];
        let mut out = String::new();
        for i in 0..width.min(48) {
            let seed = (self.visual_tick.wrapping_mul(7) + i.wrapping_mul(13)) % 17;
            if seed < 4 {
                out.push_str(drops[seed % drops.len()]);
            } else {
                out.push(' ');
            }
        }
        truncate(&out, width)
    }

    fn heartbeat_visual(&self, width: usize) -> String {
        let pattern = ["_", "_", "▁", "▃", "█", "▇", "▃", "▁", "_", "_", "_", "▁", "▅", "▃", "▁", "_"];
        let mut out = String::new();
        for i in 0..width.min(48) {
            let idx = (self.visual_tick + i) % pattern.len();
            out.push_str(pattern[idx]);
        }
        truncate(&out, width)
    }

    fn equalizer_visual(&self, width: usize) -> String {
        let bands = 16.min(width / 3);
        let glyphs = ["▁", "▂", "▃", "▄", "▅", "▆", "▇", "█"];
        let mut out = String::new();
        for band in 0..bands {
            let phase = self.visual_tick as f64 * 0.4 + band as f64 * 1.2;
            let level = ((phase.sin() + 1.0) * 3.5) as usize;
            out.push_str(glyphs[level.min(7)]);
            out.push_str(glyphs[level.min(7)]);
            out.push(' ');
        }
        truncate(&out, width)
    }
}

fn scan_worker(root: PathBuf, full_scan: bool, cache_enabled: bool, tx: Sender<ScanMsg>) {
    if cache_enabled {
        if let Some(tracks) = library::load_cache(&root, full_scan) {
            let _ = tx.send(ScanMsg::Cached(tracks));
            let _ = tx.send(ScanMsg::Finished);
            return;
        }
    }

    match library::scan_library_batches(&root, full_scan, SCAN_BATCH_SIZE) {
        Ok(batches) => {
            for batch in batches {
                if tx.send(ScanMsg::Batch(batch)).is_err() {
                    return;
                }
            }
            let _ = tx.send(ScanMsg::Finished);
        }
        Err(err) => {
            let _ = tx.send(ScanMsg::Error(err.to_string()));
        }
    }
}

fn truncate(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    text.chars().take(width).collect()
}
