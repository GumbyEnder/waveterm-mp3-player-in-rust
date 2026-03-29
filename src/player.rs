use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink};
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PlaybackState {
    Stopped,
    Playing,
    Paused,
}

pub struct PlayerBackend {
    _stream: Option<OutputStream>,
    handle: Option<OutputStreamHandle>,
    sink: Option<Sink>,
    state: PlaybackState,
    current: Option<PathBuf>,
    reason: String,
}

impl PlayerBackend {
    pub fn new() -> Self {
        match OutputStream::try_default() {
            Ok((stream, handle)) => Self {
                _stream: Some(stream),
                handle: Some(handle),
                sink: None,
                state: PlaybackState::Stopped,
                current: None,
                reason: String::from("ready"),
            },
            Err(err) => Self {
                _stream: None,
                handle: None,
                sink: None,
                state: PlaybackState::Stopped,
                current: None,
                reason: format!("audio unavailable: {err}"),
            },
        }
    }

    pub fn play(&mut self, path: PathBuf) -> Result<(), String> {
        let handle = self
            .handle
            .as_ref()
            .ok_or_else(|| self.reason.clone())?;

        let file = File::open(&path).map_err(|err| format!("{}: {}", path.display(), err))?;
        let source = Decoder::new(BufReader::new(file))
            .map_err(|err| format!("failed to decode {}: {err}", path.display()))?;

        let sink = Sink::try_new(handle).map_err(|err| format!("audio sink error: {err}"))?;
        sink.append(source);
        sink.play();

        self.sink = Some(sink);
        self.current = Some(path);
        self.state = PlaybackState::Playing;
        self.reason = String::from("playing");
        Ok(())
    }

    pub fn pause(&mut self) {
        if let Some(sink) = self.sink.as_ref() {
            sink.pause();
            self.state = PlaybackState::Paused;
            self.reason = String::from("paused");
        }
    }

    pub fn resume(&mut self) {
        if let Some(sink) = self.sink.as_ref() {
            sink.play();
            self.state = PlaybackState::Playing;
            self.reason = String::from("playing");
        }
    }

    pub fn stop(&mut self) {
        if let Some(sink) = self.sink.take() {
            sink.stop();
        }
        self.current = None;
        self.state = PlaybackState::Stopped;
        self.reason = String::from("stopped");
    }

    pub fn is_playing(&self) -> bool {
        self.state == PlaybackState::Playing
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.state, PlaybackState::Playing)
            && self.sink.as_ref().map(|sink| sink.empty()).unwrap_or(false)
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
            PlaybackState::Paused => self
                .current
                .as_ref()
                .and_then(|p| p.file_name())
                .and_then(|v| v.to_str())
                .map(|name| format!("paused: {name}"))
                .unwrap_or_else(|| String::from("paused")),
        }
    }
}
