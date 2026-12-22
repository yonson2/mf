use anilist_sdk::models::MediaStatus;
use clap::Parser;
use mf::{Result, torrent::find_torrent, tracker::Show};
use tracing::Level;

#[derive(Debug, Parser)]
#[command(
    name = "find-torrent",
    about = "Run a single torrent search using mf's built-in logic."
)]
struct Args {
    title: String,
    #[arg(long = "alt")]
    alt_titles: Vec<String>,
    #[arg(long, default_value_t = 0)]
    progress: i32,
    #[arg(long)]
    latest: Option<i32>,
}

#[tokio::main]
async fn main() -> Result<()> {
    let args = Args::parse();

    let chosen_level = std::env::var("TORRENT_LOG_LEVEL")
        .or_else(|_| std::env::var("RUST_LOG"))
        .ok()
        .and_then(|lvl| lvl.parse::<Level>().ok())
        .unwrap_or(Level::INFO);

    let _ = tracing_subscriber::fmt()
        .with_max_level(chosen_level)
        .with_target(false)
        .try_init();

    let show = Show {
        title: args.title,
        alt_titles: args.alt_titles,
        media_id: 0,
        entry_id: 0,
        progress: args.progress,
        latest: args.latest.unwrap_or(args.progress),
        status: MediaStatus::Releasing,
        cover_url: None,
        cover_color: None,
    };

    let torrent_link = find_torrent(&show).await?;
    println!("Selected torrent link: {}", torrent_link);

    Ok(())
}
