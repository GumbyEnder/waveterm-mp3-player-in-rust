use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct AppConfig {
    pub root: PathBuf,
    pub full_scan: bool,
    pub cache_enabled: bool,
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
