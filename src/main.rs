mod app;
mod library;
mod player;

#[derive(Debug, Clone)]
struct Cli {
    root: Option<String>,
    full_scan: bool,
    visuals: bool,
    visual_mode: String,
    no_cache: bool,
    help: bool,
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = parse_args();
    if cli.help {
        print_usage();
        return Ok(());
    }

    let config = library::AppConfig {
        root: library::resolve_root(cli.root.as_deref()),
        full_scan: cli.full_scan,
        cache_enabled: !cli.no_cache,
        visuals: cli.visuals,
        visual_mode: cli.visual_mode,
    };

    app::run(config)
}

fn parse_args() -> Cli {
    let mut root = None;
    let mut full_scan = false;
    let mut visuals = false;
    let mut visual_mode = String::from("pulse");
    let mut no_cache = false;
    let mut help = false;

    let mut args = std::env::args().skip(1).peekable();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--help" | "-h" => help = true,
            "--root" => root = args.next(),
            "--full-scan" => full_scan = true,
            "--visuals" => visuals = true,
            "--visual-mode" => {
                if let Some(mode) = args.next() {
                    visual_mode = mode;
                }
            }
            "--no-cache" => no_cache = true,
            value if root.is_none() && !value.starts_with('-') => root = Some(value.to_string()),
            _ => {}
        }
    }

    Cli { root, full_scan, visuals, visual_mode, no_cache, help }
}

fn print_usage() {
    println!(
        "waveterm-mp3-player-in-rust

Usage:
  waveterm-mp3-player-in-rust [ROOT] [--root PATH] [--full-scan] [--visuals] [--visual-mode MODE] [--no-cache]

Flags:
  -h, --help        Show this help text
  --root PATH       Set the MP3 library root
  --full-scan       Scan deeper for full-tag metadata later
  --visuals         Enable the terminal visual line
  --visual-mode MODE Choose pulse, bars, wave, minimal, or auto
  --no-cache        Skip library cache reads/writes
"
    );
}
