use clap::{Parser, Subcommand};
use mf::{
    config::Config,
    player,
    torrent::DownloadsCleanupGuard,
    tui::{App, AppState},
};

/// mf — minimal anime tracker and player.
///
/// Fetches your AniList watchlist and lists shows with new episodes.
///
/// Examples:
///   mf                 Launch the TUI and list new episodes
///   mf add             Launch the TUI in Add mode to search/add shows
///   mf config          Open the configuration file in your editor
///   mf config --path   Print the configuration file path
#[derive(Parser)]
#[command(name = "mf", version, author)]
#[command(about = "A minimal anime tracker")]
struct Cli {
    /// Play on a Google TV Streamer (needs adb and mpvNova)
    #[arg(long, global = true)]
    tv: bool,

    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Launch the TUI in Add mode to search and add shows
    Add,
    /// Manage the configuration file
    ///
    /// By default, opens the config in your default editor.
    /// Use --path to print the config path and exit.
    Config {
        /// Print only the configuration file path and exit
        #[arg(long)]
        path: bool,
    },
    /// Play a torrent link or magnet URI directly (no AniList integration)
    Play {
        /// Torrent file URL, magnet link, or .torrent file path
        link: String,
    },
}

#[tokio::main]
async fn main() -> color_eyre::Result<()> {
    color_eyre::install()?;
    let _downloads_cleanup = DownloadsCleanupGuard::new();
    let cli = Cli::parse();

    match cli.command {
        Some(cmd) => match cmd {
            Commands::Add => {
                Config::check_auth()?;
                let terminal = ratatui::init();
                let result = App::new_with_state(AppState::AddingSearchInput(String::new()))
                    .with_tv(cli.tv)
                    .run(terminal)
                    .await;
                ratatui::restore();
                result
            }
            Commands::Config { path } => {
                // Ensure config file exists
                let cfg = Config::load()?;
                cfg.save()?;

                let path_buf = Config::path()?;
                if path {
                    println!("{}", path_buf.display());
                } else {
                    edit::edit_file(&path_buf)?;
                }
                Ok(())
            }
            Commands::Play { link } => {
                println!("Playing: {}", link);
                player::play_torrent_raw(&link, cli.tv)
                    .await
                    .map_err(|e| color_eyre::eyre::eyre!(e))?;
                Ok(())
            }
        },
        None => {
            Config::check_auth()?;
            let terminal = ratatui::init();
            let result = App::new().with_tv(cli.tv).run(terminal).await;
            ratatui::restore();
            result
        }
    }
}

// use std::process::Stdio;
// const MAGNET: &str = "magnet:?xt=urn:btih:939f70e1382ceb977962e47ed300c0c79b55f00d&dn=I%20Was%20Reincarnated%20as%20the%207th%20Prince%20so%20I%20Can%20Take%20My%20Time%20Perfecting%20My%20Magical%20Ability%20S02E12%201080p%20NF%20WEB-DL%20AAC2.0%20H%20264-VARYG%20%28Tensei%20Shitara%20Dai%20Nana%20Ouji%20Dattanode%2C%20Kimamani%20Majutsu%20wo%20Kiwamemasu%202nd%20Season%2C%20Multi-Subs%29&tr=http%3A%2F%2Fnyaa.tracker.wf%3A7777%2Fannounce&tr=udp%3A%2F%2Fopen.stealth.si%3A80%2Fannounce&tr=udp%3A%2F%2Ftracker.opentrackr.org%3A1337%2Fannounce&tr=udp%3A%2F%2Fexodus.desync.com%3A6969%2Fannounce&tr=udp%3A%2F%2Ftracker.torrent.eu.org%3A451%2Fannounce";
// use tokio::process::Command;

// // #[tokio::main]
// async fn main2() -> anyhow::Result<()> {
//     // Logging
//     // tracing_subscriber::fmt().init();
//
//     let stream = mf2::torrent::download_torrent(MAGNET).await?;
//
//     let (url, server_handle) = mf2::http::start_http_server(stream.clone()).await?;
//     // Launch mpv as subprocess
//     let mut child = Command::new("mpv")
//         .arg(&url)
//         .stdout(Stdio::null())
//         .stderr(Stdio::null())
//         .spawn()
//         .map_err(|e| anyhow::anyhow!("Failed to launch mpv: {}", e))?;
//
//     // Wait for mpv to exit
//     let _status = child.wait().await?;
//
//     // Cancel the server when mpv closes
//     server_handle.abort();
//
//     // Clean up downloaded files from temp directory
//     let temp_dir = std::env::temp_dir().join("mf2_downloads");
//     let download_path = temp_dir.join(&stream.torrent_name);
//     if download_path.exists() {
//         if download_path.is_dir() {
//             match std::fs::remove_dir_all(&download_path) {
//                 Ok(_) => {}
//                 Err(e) => eprintln!(
//                     "Failed to delete directory {}: {}",
//                     download_path.display(),
//                     e
//                 ),
//             }
//         } else {
//             match std::fs::remove_file(&download_path) {
//                 Ok(_) => {}
//                 Err(e) => eprintln!("Failed to delete file {}: {}", download_path.display(), e),
//             }
//         }
//     } else {
//         eprintln!("Download path not found: {}", download_path.display());
//     }
//
//     Ok(())
// }
