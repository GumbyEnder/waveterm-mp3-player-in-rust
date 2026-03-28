use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

#[derive(Debug)]
pub struct PlayerBackend {
    state: PlaybackState,
    current: Option<PathBuf>,
    reason: String,
}

impl PlayerBackend {
    pub fn new() -> Self {
        Self {
            state: PlaybackState::Stopped,
            current: None,
            reason: String::from("stub backend (audio wiring next)"),
        }
    }

    pub fn play(&mut self, path: PathBuf) {
        self.current = Some(path);
        self.state = PlaybackState::Playing;
    }

    pub fn pause(&mut self) {
        if self.state == PlaybackState::Playing {
            self.state = PlaybackState::Paused;
        }
    }

    pub fn resume(&mut self) {
        if self.current.is_some() {
            self.state = PlaybackState::Playing;
        }
    }

    pub fn stop(&mut self) {
        self.current = None;
        self.state = PlaybackState::Stopped;
    }

    pub fn is_playing(&self) -> bool {
        self.state == PlaybackState::Playing
    }

    pub fn state(&self) -> PlaybackState {
        self.state
    }

    pub fn status_text(&self) -> String {
        match self.state {
            PlaybackState::Stopped => self.reason.clone(),
            PlaybackState::Playing => self
                .current
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|v| v.to_str())
                .map(|name| format!("playing: {name}"))
                .unwrap_or_else(|| String::from("playing")),
            PlaybackState::Paused => String::from("paused"),
        }
    }
}
