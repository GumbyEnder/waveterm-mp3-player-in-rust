use crate::library::{self, AppConfig, AppState, Track};
use crate::player::{PlaybackState, PlayerBackend};
use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyModifiers};
use crossterm::execute;
use crossterm::style::{Attribute, Print, SetAttribute};
use crossterm::terminal::{
    self, Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
    enable_raw_mode,
};
use std::error::Error;
use std::io::{stdout, Stdout, Write};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};

const SCAN_BATCH_SIZE: usize = 64;

pub fn run(config: AppConfig) -> Result<(), Box<dyn Error>> {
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
    search_query: String,
    search_mode: bool,
    loading: bool,
    scan_rx: Option<Receiver<ScanMsg>>,
    player: PlayerBackend,
    visual_tick: usize,
    persisted_state: Option<AppState>,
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
            search_query: String::new(),
            search_mode: false,
            loading: true,
            scan_rx: None,
            player: PlayerBackend::new(),
            visual_tick: 0,
            persisted_state,
            should_quit: false,
        };
        if let Some(state) = app.persisted_state.as_ref() {
            app.search_query = state.search_query.clone();
        }
        app
    }

    fn run(&mut self) -> Result<(), Box<dyn Error>> {
        enable_raw_mode()?;
        let mut out = stdout();
        execute!(out, EnterAlternateScreen, Hide)?;

        let result = self.event_loop(&mut out);

        let _ = execute!(out, Show, LeaveAlternateScreen);
        let _ = disable_raw_mode();
        self.save_state();
        result
    }

    fn event_loop(&mut self, out: &mut Stdout) -> Result<(), Box<dyn Error>> {
        self.start_scan();
        let mut last_draw = Instant::now() - Duration::from_secs(1);

        loop {
            self.drain_scan_messages();
            if self.should_quit {
                break;
            }

            if event::poll(Duration::from_millis(40))? {
                match event::read()? {
                    Event::Key(key) => self.handle_key(key),
                    Event::Resize(_, _) => self.draw(out)?,
                    _ => {}
                }
            }

            if last_draw.elapsed() >= Duration::from_millis(100) {
                self.visual_tick = self.visual_tick.wrapping_add(1);
                self.draw(out)?;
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
                    self.search_query = format!("scan error: {err}");
                    self.rebuild_filter();
                    break;
                }
            }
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
            KeyCode::Char('c') => self.queue.clear(),
            KeyCode::Char('n') | KeyCode::Down => self.move_selection(1),
            KeyCode::Char('p') | KeyCode::Up => self.move_selection(-1),
            KeyCode::Enter => self.play_selected(),
            KeyCode::Char(' ') => self.toggle_playback(),
            KeyCode::Home => self.selected = 0,
            KeyCode::End => self.selected = self.filtered.len().saturating_sub(1),
            _ => {}
        }
    }

    fn move_selection(&mut self, delta: isize) {
        if self.filtered.is_empty() {
            self.selected = 0;
            return;
        }
        let max = self.filtered.len().saturating_sub(1);
        self.selected = if delta < 0 {
            self.selected.saturating_sub(delta.unsigned_abs() as usize)
        } else {
            (self.selected + delta as usize).min(max)
        };
    }

    fn play_selected(&mut self) {
        if let Some(track) = self.selected_track().cloned() {
            self.player.play(track.path.clone());
            self.now_playing = Some(track.path);
            self.save_state();
        }
    }

    fn toggle_playback(&mut self) {
        match self.player.state() {
            PlaybackState::Playing => self.player.pause(),
            PlaybackState::Paused => self.player.resume(),
            PlaybackState::Stopped => self.play_selected(),
        }
    }

    fn stop_playback(&mut self) {
        self.player.stop();
        self.now_playing = None;
        self.save_state();
    }

    fn enqueue_selected(&mut self) {
        if let Some(track) = self.selected_track() {
            self.queue.push(track.path.clone());
            self.save_state();
        }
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
                        self.player.play(track.path);
                    }
                }
            }
        }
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
            visuals: self.config.visuals,
            visual_mode: self.config.visual_mode.clone(),
        };
        library::save_state(&state);
    }

    fn draw(&self, out: &mut Stdout) -> Result<(), Box<dyn Error>> {
        let (width, height) = terminal::size()?;
        execute!(out, MoveTo(0, 0), Clear(ClearType::All))?;

        let selected_text = self
            .selected_track()
            .map(|track| track.display())
            .unwrap_or_else(|| String::from("<none>"));
        let now_text = self
            .now_playing
            .as_ref()
            .and_then(|path| self.track_by_path(path.to_string_lossy().as_ref()))
            .map(|track| track.display())
            .unwrap_or_else(|| String::from("idle"));
        let filter_text = if self.search_mode {
            format!("/{}", self.search_query)
        } else if self.search_query.is_empty() {
            String::from("all")
        } else {
            self.search_query.clone()
        };

        let status = format!(
            "root: {} | tracks: {}/{} | filter: {} | queue: {} | now: {} | backend: {}",
            self.config.root.display(),
            self.filtered.len(),
            self.tracks.len(),
            filter_text,
            self.queue.len(),
            now_text,
            self.player.status_text(),
        );
        let controls = "controls: / search | enter play | space pause/resume | a queue | c clear | n/p next/prev | r rescan | q quit";
        let visual = self.visual_line(width as usize);

        queue_line(out, 0, 0, &truncate(&status, width as usize))?;
        queue_line(out, 0, 1, &truncate(controls, width as usize))?;
        queue_line(out, 0, 2, &truncate(&visual, width as usize))?;
        queue_line(out, 0, 3, &truncate(&format!("selected: {}", selected_text), width as usize))?;

        let start_row = 5;
        let footer_rows = 3;
        let available_rows = height.saturating_sub(start_row + footer_rows) as usize;
        let visible_rows = available_rows.max(1);
        let top = self.selected.saturating_sub(visible_rows / 2);
        let bottom = (top + visible_rows).min(self.filtered.len());

        for (screen_offset, idx) in (top..bottom).enumerate() {
            let actual_row = start_row + screen_offset as u16;
            let track = &self.tracks[self.filtered[idx]];
            let prefix = if Some(track.path.as_path()) == self.now_playing.as_deref() { "▶" } else { " " };
            let line = format!("{} {:>4}  {}", prefix, idx + 1, track.display());
            if idx == self.selected {
                execute!(out, MoveTo(0, actual_row), SetAttribute(Attribute::Reverse), Print(truncate(&line, width as usize)), SetAttribute(Attribute::Reset))?;
            } else {
                queue_line(out, 0, actual_row, &truncate(&line, width as usize))?;
            }
        }

        let details_row = height.saturating_sub(3);
        let details = self.selected_track().map(|track| {
            format!("band: {} | album: {} | song: {} | file: {}", track.band, track.album, track.song, track.path.display())
        }).unwrap_or_else(|| String::from("no tracks loaded yet"));
        queue_line(out, 0, details_row, &truncate(&details, width as usize))?;
        queue_line(out, 0, details_row + 1, &truncate(if self.loading { "loading library..." } else { "ready" }, width as usize))?;
        queue_line(out, 0, details_row + 2, &truncate(&format!("search mode: {} | queue state: {}", self.search_mode, self.player.status_text()), width as usize))?;
        out.flush()?;
        Ok(())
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
            "minimal" => format!("{} · {}", label, self.now_playing.as_ref().and_then(|p| self.track_by_path(p.to_string_lossy().as_ref())).map(|t| t.display()).unwrap_or_else(|| String::from("idle"))),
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

fn queue_line(out: &mut Stdout, x: u16, y: u16, text: &str) -> Result<(), Box<dyn Error>> {
    execute!(out, MoveTo(x, y), Print(text))?;
    Ok(())
}

fn truncate(text: &str, width: usize) -> String {
    if width == 0 {
        return String::new();
    }
    text.chars().take(width).collect()
}
