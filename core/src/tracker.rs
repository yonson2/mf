use crate::Result;
use std::fmt::Display;

use anilist_sdk::{
    AniListClient,
    models::{self, Anime, MediaList, MediaListStatus, MediaStatus},
};

//TODO: do a trait so we can change providers if needed?
// atm I don't care, anilist is fine.
#[derive(Clone)]
pub struct TrackerClient {
    pub client: AniListClient,
}

impl TrackerClient {
    pub fn new(token: String) -> Self {
        Self {
            client: AniListClient::with_token(token),
        }
    }

    /// `get_new_shows` fetches the user's current anime
    /// list and filters it by the shows with new episodes
    pub async fn get_new_shows(&self) -> Result<Vec<Show>> {
        let anime_list = self
            .client
            .user()
            .get_current_user_anime_list(Some("CURRENT"))
            .await?;

        let mut shows_with_new_episodes = Vec::new();
        for anime in anime_list {
            let show: Show = anime.into();
            if show.latest > show.progress {
                shows_with_new_episodes.push(show);
            }
        }

        Ok(shows_with_new_episodes)
    }

    pub async fn search_shows(&self, search: String) -> Result<Vec<SearchResult>> {
        let results = self.client.anime().search(&search, 1, 8).await?;
        Ok(results.into_iter().map(Into::into).collect())
    }

    pub async fn update_show_progress(&self, media_id: i32, progress: i32) -> Result<()> {
        self.client
            .user()
            .update_media_list_progress(media_id, progress)
            .await?;
        Ok(())
    }

    pub async fn add_show_to_list(&self, media_id: i32) -> Result<()> {
        self.client
            .user()
            .save_media_list_entry(media_id, MediaListStatus::Current)
            .await?;
        Ok(())
    }

    pub async fn drop_show(&self, entry_id: i32) -> Result<()> {
        self.client
            .user()
            .update_media_list_status(entry_id, MediaListStatus::Dropped, None)
            .await?;
        Ok(())
    }
}

/// `Show` represents an anime being currently watched
#[derive(Debug, Clone)]
pub struct Show {
    /// the title of the show
    pub title: String,
    /// other titles of the show (english title and synonyms)
    pub alt_titles: Vec<String>,
    /// the id of the media
    pub media_id: i32,
    /// the id of the entry of the media list this show is coming from
    /// not to be confused with the id of the media.
    pub entry_id: i32,
    /// the number of episodes watched
    pub progress: i32,
    /// the latest episode currently available
    pub latest: i32,
    /// The status of the show
    pub status: MediaStatus,
    /// the URL of the cover art
    pub cover_url: Option<String>,
    /// the main color of the cover art, as `#rrggbb`
    pub cover_color: Option<String>,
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
        let entry_id = media_list.id;
        let media_id = media_list.media_id;
        let cover = media_list
            .media
            .as_ref()
            .and_then(|m| m.cover_image.clone());
        let (cover_url, cover_color) =
            cover.map_or((None, None), |c| (c.extra_large.or(c.large), c.color));

        let (title, alt_titles, latest, status) = media_list.media.map_or_else(
            || {
                (
                    format!("Unknown Title (ID: {})", media_id),
                    Vec::new(),
                    progress,
                    MediaStatus::Releasing,
                )
            },
            |media| {
                let title = media
                    .title
                    .as_ref()
                    .and_then(|t| t.romaji.clone())
                    .unwrap_or_else(|| format!("Unknown Title (ID: {})", media_id));
                let alt_titles = media
                    .title
                    .as_ref()
                    .and_then(|t| t.english.clone())
                    .into_iter()
                    .chain(media.synonyms.clone().unwrap_or_default())
                    .collect();

                let latest = Self::calculate_latest_episode(&media, progress);
                let status = media.status.unwrap_or(MediaStatus::Releasing);

                (title, alt_titles, latest, status)
            },
        );

        Show {
            title,
            alt_titles,
            entry_id,
            media_id,
            progress,
            latest,
            status,
            cover_url,
            cover_color,
        }
    }
}

impl Show {
    fn calculate_latest_episode(media: &models::MediaListMedia, progress: i32) -> i32 {
        match media.status {
            Some(MediaStatus::Finished) => media.episodes.unwrap_or(progress),
            Some(MediaStatus::Releasing) => media
                .next_airing_episode
                .as_ref()
                .map(|next| next.episode - 1)
                .unwrap_or(progress),
            _ => progress,
        }
    }
}

#[derive(Debug, Clone)]
pub struct SearchResult {
    pub title: String,
    pub id: i32,
    pub year: Option<i32>,
}

impl From<Anime> for SearchResult {
    fn from(value: Anime) -> Self {
        let title = value
            .title
            .as_ref()
            .and_then(|t| t.romaji.clone())
            .unwrap_or_else(|| format!("Unknown Title (ID: {})", value.id));
        Self {
            title,
            id: value.id,
            year: value.start_date.and_then(|fd| fd.year),
        }
    }
}
