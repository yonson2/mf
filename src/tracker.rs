use std::fmt::Display;

use anilist_sdk::{
    AniListClient,
    models::{MediaList, MediaStatus},
};

//TODO: do a trait so we can change providers if needed?
// atm I don't care, anilist is fine.
pub struct TrackerClient {
    pub client: AniListClient,
}

impl TrackerClient {
    pub fn new(token: String) -> Self {
        Self {
            client: AniListClient::with_token(token),
        }
    }
}

/// `Show` represents an anime being currently watched
#[derive(Debug)]
pub struct Show {
    pub title: String,
    pub anilist_id: i32,
    /// the number of episodes watched
    pub progress: i32,
    /// the latest episode currently available
    pub latest: i32,
}

impl Display for Show {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.latest > self.progress {
            write!(f, "{} - ({} NEW!)", self.title, self.latest - self.progress)
        } else {
            write!(f, "{}", self.title)
        }
    }
}

impl From<MediaList> for Show {
    fn from(media_list: MediaList) -> Self {
        let progress = media_list.progress.unwrap_or(0);

        let (title, latest) = if let Some(media) = media_list.media {
            let title = media
                .title
                .and_then(|t| t.english)
                .unwrap_or_else(|| format!("Unknown Title (ID: {})", media_list.media_id));

            let latest = match media.status {
                Some(MediaStatus::Finished) => media.episodes.unwrap_or(progress),
                Some(MediaStatus::Releasing) => media
                    .next_airing_episode
                    .map(|next| next.episode - 1)
                    .unwrap_or(progress),
                _ => progress,
            };

            (title, latest)
        } else {
            (
                format!("Unknown Title (ID: {})", media_list.media_id),
                progress,
            )
        };

        Show {
            title,
            anilist_id: media_list.media_id,
            progress,
            latest,
        }
    }
}
