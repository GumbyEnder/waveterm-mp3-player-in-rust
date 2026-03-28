use std::error::Error;

use crate::library::AppConfig;

pub fn run(config: AppConfig) -> Result<(), Box<dyn Error>> {
    println!("waveterm-mp3-player-in-rust scaffold");
    println!("root: {}", config.root.display());
    println!("full_scan: {}", config.full_scan);
    println!("cache_enabled: {}", config.cache_enabled);
    println!("visuals: {}", config.visuals);
    println!("visual_mode: {}", config.visual_mode);
    println!("Next step: build the ratatui UI, incremental scanner, queue, and player backend.");

    Ok(())
}
