use std::cmp::Ordering;
use std::fs;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use rodio::{Decoder, Source};

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub root: PathBuf,
    pub full_scan: bool,
    pub cache_enabled: bool,
    pub visuals: bool,
    pub visual_mode: String,
}

#[derive(Debug, Clone)]
pub struct Track {
    pub path: PathBuf,
    pub band: String,
    pub album: String,
    pub song: String,
    pub duration_seconds: Option<u32>,
}

impl Track {
    pub fn display(&self) -> String {
        format!("{} · {} · {}", self.band, self.album, self.song)
    }
}

#[derive(Debug, Clone)]
pub struct AppState {
    pub root: String,
    pub search_query: String,
    pub selected_path: Option<String>,
    pub queue_paths: Vec<String>,
    pub now_playing_path: Option<String>,
    pub was_playing: bool,
    pub shuffle: bool,
    pub repeat: bool,
    pub repeat_one: bool,
    pub visuals: bool,
    pub visual_mode: String,
}

pub fn resolve_root(explicit_root: Option<&str>) -> PathBuf {
    let root = explicit_root
        .map(ToOwned::to_owned)
        .or_else(|| std::env::var("MP3_ROOT").ok())
        .unwrap_or_else(default_music_root);
    PathBuf::from(root)
}

fn default_music_root() -> String {
    if cfg!(target_os = "windows") {
        r"K:\media vault\music".to_string()
    } else {
        std::env::var("HOME")
            .map(|home| format!("{home}/Music"))
            .unwrap_or_else(|_| "~/Music".to_string())
    }
}

pub fn cache_dir() -> PathBuf {
    if cfg!(target_os = "windows") {
        std::env::var("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join("waveterm-mp3-player-in-rust")
    } else {
        std::env::var("HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|_| std::env::temp_dir())
            .join(".waveterm-mp3-player-in-rust")
    }
}

pub fn cache_path() -> PathBuf {
    cache_dir().join("library-cache.txt")
}

pub fn state_path() -> PathBuf {
    cache_dir().join("player-state.txt")
}

pub fn load_cache(root: &Path, full_scan: bool) -> Option<Vec<Track>> {
    let text = fs::read_to_string(cache_path()).ok()?;
    let mut lines = text.lines();
    let cached_root = lines.next()?.to_string();
    let cached_full_scan = lines.next()? == "1";
    let cached_signature = lines.next()?.parse::<u128>().ok()?;
    if cached_root != root.to_string_lossy() || cached_full_scan != full_scan {
        return None;
    }
    if cached_signature != root_signature(root).ok()? {
        return None;
    }

    let mut tracks = Vec::new();
    for line in lines {
        if let Some(track) = decode_track_line(line) {
            tracks.push(track);
        }
    }
    Some(tracks)
}

pub fn save_cache(root: &Path, full_scan: bool, tracks: &[Track]) {
    let _ = fs::create_dir_all(cache_dir());
    let mut text = String::new();
    text.push_str(&root.to_string_lossy());
    text.push('\n');
    text.push_str(if full_scan { "1" } else { "0" });
    text.push('\n');
    text.push_str(&root_signature(root).unwrap_or(0).to_string());
    text.push('\n');
    for track in tracks {
        text.push_str(&encode_track_line(track));
        text.push('\n');
    }
    let _ = fs::write(cache_path(), text);
}

pub fn load_state() -> Option<AppState> {
    let text = fs::read_to_string(state_path()).ok()?;
    let mut root = String::new();
    let mut search_query = String::new();
    let mut selected_path = None;
    let mut queue_paths = Vec::new();
    let mut now_playing_path = None;
    let mut was_playing = false;
    let mut shuffle = false;
    let mut repeat = false;
    let mut repeat_one = false;
    let mut visuals = false;
    let mut visual_mode = String::from("pulse");

    for line in text.lines() {
        if let Some((key, value)) = line.split_once('=') {
            match key {
                "root" => root = decode_text(value),
                "search" => search_query = decode_text(value),
                "selected" => selected_path = decode_optional_text(value),
                "queue" => {
                    queue_paths = if value.is_empty() {
                        Vec::new()
                    } else {
                        value.split('|').map(decode_text).collect()
                    };
                }
                "now" => now_playing_path = decode_optional_text(value),
                "playing" => was_playing = value == "1",
                "shuffle" => shuffle = value == "1",
                "repeat" => repeat = value == "1",
                "repeat_one" => repeat_one = value == "1",
                "visuals" => visuals = value == "1",
                "mode" => visual_mode = decode_text(value),
                _ => {}
            }
        }
    }

    if root.is_empty() {
        return None;
    }

    Some(AppState {
        root,
        search_query,
        selected_path,
        queue_paths,
        now_playing_path,
        was_playing,
        shuffle,
        repeat,
        repeat_one,
        visuals,
        visual_mode,
    })
}

pub fn save_state(state: &AppState) {
    let _ = fs::create_dir_all(cache_dir());
    let mut text = String::new();
    text.push_str(&format!("root={}\n", encode_text(&state.root)));
    text.push_str(&format!("search={}\n", encode_text(&state.search_query)));
    text.push_str(&format!("selected={}\n", encode_optional_text(state.selected_path.as_deref())));
    text.push_str(&format!("queue={}\n", state.queue_paths.iter().map(|s| encode_text(s)).collect::<Vec<_>>().join("|")));
    text.push_str(&format!("now={}\n", encode_optional_text(state.now_playing_path.as_deref())));
    text.push_str(&format!("playing={}\n", if state.was_playing { "1" } else { "0" }));
    text.push_str(&format!("shuffle={}\n", if state.shuffle { "1" } else { "0" }));
    text.push_str(&format!("repeat={}\n", if state.repeat { "1" } else { "0" }));
    text.push_str(&format!("repeat_one={}\n", if state.repeat_one { "1" } else { "0" }));
    text.push_str(&format!("visuals={}\n", if state.visuals { "1" } else { "0" }));
    text.push_str(&format!("mode={}\n", encode_text(&state.visual_mode)));
    let _ = fs::write(state_path(), text);
}

pub fn scan_library_batches(root: &Path, full_scan: bool, batch_size: usize) -> io::Result<Vec<Vec<Track>>> {
    let mut batches = Vec::new();
    let mut current = Vec::new();
    for path in iter_mp3_paths(root)? {
        current.push(track_from_path(&path, full_scan));
        if current.len() >= batch_size {
            batches.push(current);
            current = Vec::new();
        }
    }
    if !current.is_empty() {
        batches.push(current);
    }
    Ok(batches)
}

fn iter_mp3_paths(root: &Path) -> io::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    visit_dir(root, &mut paths)?;
    paths.sort_by(compare_paths);
    Ok(paths)
}

fn visit_dir(dir: &Path, out: &mut Vec<PathBuf>) -> io::Result<()> {
    if !dir.exists() {
        return Ok(());
    }
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            visit_dir(&path, out)?;
        } else if is_mp3(&path) {
            out.push(path);
        }
    }
    Ok(())
}

fn is_mp3(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map(|ext| ext.eq_ignore_ascii_case("mp3"))
        .unwrap_or(false)
}

fn compare_paths(a: &PathBuf, b: &PathBuf) -> Ordering {
    let a_parent = a.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    let b_parent = b.parent().map(|p| p.to_string_lossy().to_string()).unwrap_or_default();
    a_parent
        .cmp(&b_parent)
        .then_with(|| a.file_name().unwrap_or_default().to_string_lossy().cmp(&b.file_name().unwrap_or_default().to_string_lossy()))
}

fn track_from_path(path: &Path, full_scan: bool) -> Track {
    let (path_band, path_album, path_song) = path_based_track(path);
    let mut band = path_band;
    let mut album = path_album;
    let mut song = path_song;

    if full_scan {
        if let Some((id3_band, id3_album, id3_song)) = read_id3v2_tags(path)
            .ok()
            .flatten()
            .or_else(|| read_id3v1_tags(path).ok().flatten())
        {
            if !id3_band.is_empty() {
                band = id3_band;
            }
            if !id3_album.is_empty() {
                album = id3_album;
            }
            if !id3_song.is_empty() {
                song = id3_song;
            }
        }
    }

    let duration_seconds = if full_scan { read_duration_seconds(path).ok().flatten() } else { None };

    Track {
        path: path.to_path_buf(),
        band,
        album,
        song,
        duration_seconds,
    }
}

fn path_based_track(path: &Path) -> (String, String, String) {
    let song = path
        .file_stem()
        .and_then(|v| v.to_str())
        .unwrap_or("Unknown Song")
        .to_string();
    let album = path
        .parent()
        .and_then(|p| p.file_name())
        .and_then(|v| v.to_str())
        .unwrap_or("Unknown Album")
        .to_string();
    let band = path
        .parent()
        .and_then(|p| p.parent())
        .and_then(|p| p.file_name())
        .and_then(|v| v.to_str())
        .unwrap_or(&album)
        .to_string();

    (band, album, song)
}

fn read_id3v1_tags(path: &Path) -> io::Result<Option<(String, String, String)>> {
    let mut file = fs::File::open(path)?;
    let len = file.metadata()?.len();
    if len < 128 {
        return Ok(None);
    }

    file.seek(SeekFrom::End(-128))?;
    let mut buf = [0u8; 128];
    file.read_exact(&mut buf)?;
    if &buf[0..3] != b"TAG" {
        return Ok(None);
    }

    let title = decode_tag_field(&buf[3..33]);
    let artist = decode_tag_field(&buf[33..63]);
    let album = decode_tag_field(&buf[63..93]);

    Ok(Some((artist, album, title)))
}

fn decode_tag_field(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
    String::from_utf8_lossy(&bytes[..end]).trim().to_string()
}


fn read_id3v2_tags(path: &Path) -> io::Result<Option<(String, String, String)>> {
    let mut file = fs::File::open(path)?;
    let mut header = [0u8; 10];
    if file.read_exact(&mut header).is_err() {
        return Ok(None);
    }
    if &header[0..3] != b"ID3" {
        return Ok(None);
    }

    let version = header[3];
    let tag_size = synchsafe_to_u32([header[6], header[7], header[8], header[9]]) as usize;
    let mut tag = vec![0u8; tag_size];
    file.read_exact(&mut tag)?;

    let mut band = String::new();
    let mut album = String::new();
    let mut song = String::new();
    let mut idx = 0usize;

    while idx + 10 <= tag.len() {
        let frame_id = &tag[idx..idx + 4];
        if frame_id.iter().all(|b| *b == 0) {
            break;
        }

        let frame_size = if version == 4 {
            synchsafe_to_u32([tag[idx + 4], tag[idx + 5], tag[idx + 6], tag[idx + 7]]) as usize
        } else {
            u32::from_be_bytes([tag[idx + 4], tag[idx + 5], tag[idx + 6], tag[idx + 7]]) as usize
        };
        let data_start = idx + 10;
        let data_end = data_start.saturating_add(frame_size).min(tag.len());
        if data_end <= data_start {
            break;
        }

        let frame_name = std::str::from_utf8(frame_id).unwrap_or("");
        let text = decode_id3_text(&tag[data_start..data_end]);
        match frame_name {
            "TPE1" | "TPE2" if band.is_empty() => band = text,
            "TALB" if album.is_empty() => album = text,
            "TIT2" if song.is_empty() => song = text,
            _ => {}
        }

        idx = data_end;
    }

    if band.is_empty() && album.is_empty() && song.is_empty() {
        Ok(None)
    } else {
        Ok(Some((band, album, song)))
    }
}

fn synchsafe_to_u32(bytes: [u8; 4]) -> u32 {
    ((bytes[0] as u32) << 21)
        | ((bytes[1] as u32) << 14)
        | ((bytes[2] as u32) << 7)
        | (bytes[3] as u32)
}

fn decode_id3_text(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return String::new();
    }

    let encoding = bytes[0];
    let payload = &bytes[1..];
    let text = match encoding {
        0 | 3 => String::from_utf8_lossy(payload).to_string(),
        1 => decode_utf16_payload(payload, true),
        2 => decode_utf16_payload(payload, false),
        _ => String::from_utf8_lossy(payload).to_string(),
    };
    text.trim_matches('\0').trim().to_string()
}

fn decode_utf16_payload(payload: &[u8], with_bom: bool) -> String {
    if payload.len() < 2 {
        return String::new();
    }
    let (little_endian, start) = if with_bom && payload.len() >= 2 {
        match (payload[0], payload[1]) {
            (0xFF, 0xFE) => (true, 2),
            (0xFE, 0xFF) => (false, 2),
            _ => (false, 0),
        }
    } else {
        (false, 0)
    };
    let mut units = Vec::new();
    let mut i = start;
    while i + 1 < payload.len() {
        let unit = if little_endian {
            u16::from_le_bytes([payload[i], payload[i + 1]])
        } else {
            u16::from_be_bytes([payload[i], payload[i + 1]])
        };
        if unit == 0 {
            break;
        }
        units.push(unit);
        i += 2;
    }
    String::from_utf16_lossy(&units)
}


fn read_duration_seconds(path: &Path) -> io::Result<Option<u32>> {
    let file = fs::File::open(path)?;
    let decoder = Decoder::new(BufReader::new(file))
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err.to_string()))?;
    Ok(decoder.total_duration().map(|duration| duration.as_secs() as u32))
}

fn root_signature(root: &Path) -> io::Result<u128> {
    let metadata = fs::metadata(root)?;
    let modified = metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH);
    Ok(modified.duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos())
}

fn encode_text(value: &str) -> String {
    value.replace('\\', "\\\\").replace('\n', "\\n").replace('|', "\\p").replace('=', "\\e")
}

fn decode_text(value: &str) -> String {
    let mut out = String::new();
    let mut chars = value.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('p') => out.push('|'),
                Some('e') => out.push('='),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn encode_optional_text(value: Option<&str>) -> String {
    value.map(encode_text).unwrap_or_default()
}

fn decode_optional_text(value: &str) -> Option<String> {
    if value.is_empty() {
        None
    } else {
        Some(decode_text(value))
    }
}

fn encode_track_line(track: &Track) -> String {
    format!(
        "{}\t{}\t{}\t{}\t{}",
        encode_text(&track.path.to_string_lossy()),
        encode_text(&track.band),
        encode_text(&track.album),
        encode_text(&track.song),
        track.duration_seconds.map(|d| d.to_string()).unwrap_or_default()
    )
}

fn decode_track_line(line: &str) -> Option<Track> {
    let parts: Vec<&str> = line.split('\t').collect();
    if parts.len() < 4 {
        return None;
    }
    Some(Track {
        path: PathBuf::from(decode_text(parts[0])),
        band: decode_text(parts[1]),
        album: decode_text(parts[2]),
        song: decode_text(parts[3]),
        duration_seconds: parts.get(4).and_then(|v| if v.is_empty() { None } else { v.parse().ok() }),
    })
}
