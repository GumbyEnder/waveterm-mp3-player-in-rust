use rodio::{Decoder, OutputStream, OutputStreamHandle, Sink, Source};
use std::fs::File;
use std::io::BufReader;
use std::path::PathBuf;
use std::time::{Duration, Instant};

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
    volume: f32,
    started_at: Option<Instant>,
    accumulated: Duration,
    total_duration: Option<Duration>,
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
                volume: 1.0,
                started_at: None,
                accumulated: Duration::ZERO,
                total_duration: None,
            },
            Err(err) => Self {
                _stream: None,
                handle: None,
                sink: None,
                state: PlaybackState::Stopped,
                current: None,
                reason: format!("audio unavailable: {err}"),
                volume: 1.0,
                started_at: None,
                accumulated: Duration::ZERO,
                total_duration: None,
            },
        }
    }

    pub fn play(&mut self, path: PathBuf) -> Result<(), String> {
        self.play_from(path, Duration::ZERO)
    }

    pub fn play_from(&mut self, path: PathBuf, offset: Duration) -> Result<(), String> {
        let handle = self.handle.as_ref().ok_or_else(|| self.reason.clone())?;

        if let Some(old) = self.sink.take() {
            old.stop();
        }

        let file = File::open(&path).map_err(|err| format!("{}: {}", path.display(), err))?;
        let source = Decoder::new(BufReader::new(file))
            .map_err(|err| format!("failed to decode {}: {err}", path.display()))?;
        let total_duration = source.total_duration();

        let sink = Sink::try_new(handle).map_err(|err| format!("audio sink error: {err}"))?;
        sink.set_volume(self.volume);
        if offset.is_zero() {
            sink.append(source);
        } else {
            sink.append(source.skip_duration(offset));
        }
        sink.play();

        self.sink = Some(sink);
        self.current = Some(path);
        self.state = PlaybackState::Playing;
        self.reason = String::from("playing");
        self.started_at = Some(Instant::now());
        self.accumulated = offset;
        self.total_duration = total_duration;
        Ok(())
    }

    pub fn pause(&mut self) {
        if let Some(sink) = self.sink.as_ref() {
            sink.pause();
            if let Some(started_at) = self.started_at.take() {
                self.accumulated = self.accumulated.saturating_add(started_at.elapsed());
            }
            self.state = PlaybackState::Paused;
            self.reason = String::from("paused");
        }
    }

    pub fn resume(&mut self) {
        if let Some(sink) = self.sink.as_ref() {
            sink.play();
            self.started_at = Some(Instant::now());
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
        self.started_at = None;
        self.accumulated = Duration::ZERO;
        self.total_duration = None;
    }

    pub fn seek_relative(&mut self, delta: Duration) -> Result<(), String> {
        let current = self.current.clone().ok_or_else(|| String::from("nothing to seek"))?;
        let current_pos = self.elapsed();
        let target = current_pos.saturating_add(delta);
        self.play_from(current, target)
    }

    pub fn seek_back(&mut self, delta: Duration) -> Result<(), String> {
        let current = self.current.clone().ok_or_else(|| String::from("nothing to seek"))?;
        let current_pos = self.elapsed();
        let target = current_pos.saturating_sub(delta);
        self.play_from(current, target)
    }

    pub fn set_volume(&mut self, volume: f32) {
        self.volume = volume.clamp(0.0, 2.0);
        if let Some(sink) = self.sink.as_ref() {
            sink.set_volume(self.volume);
        }
    }

    pub fn volume(&self) -> f32 {
        self.volume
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

    pub fn elapsed(&self) -> Duration {
        match (self.state, self.started_at) {
            (PlaybackState::Playing, Some(started_at)) => self.accumulated + started_at.elapsed(),
            _ => self.accumulated,
        }
    }

    pub fn progress_ratio(&self) -> f64 {
        match self.total_duration {
            Some(total) if total.as_nanos() > 0 => {
                let elapsed = self.elapsed().as_secs_f64();
                let total = total.as_secs_f64().max(f64::EPSILON);
                (elapsed / total).clamp(0.0, 1.0)
            }
            _ => 0.0,
        }
    }

    pub fn progress_text(&self) -> String {
        let elapsed = format_duration(self.elapsed());
        let total = self
            .total_duration
            .map(format_duration)
            .unwrap_or_else(|| String::from("--:--"));
        format!("{} / {}", elapsed, total)
    }

    pub fn remaining_text(&self) -> String {
        match self.total_duration {
            Some(total) if total > self.elapsed() => format_duration(total - self.elapsed()),
            Some(_) => String::from("00:00"),
            None => String::from("--:--"),
        }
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

fn format_duration(duration: Duration) -> String {
    let total_seconds = duration.as_secs();
    let minutes = total_seconds / 60;
    let seconds = total_seconds % 60;
    format!("{:02}:{:02}", minutes, seconds)
}
