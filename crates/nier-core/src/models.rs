use serde::{Deserialize, Deserializer, Serialize};

fn null_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub auth_key: String,
    pub email: String,
    pub user_id: String,
}

#[derive(Debug, Clone)]
pub struct LinkCode {
    pub code: String,
    pub url: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Addon {
    #[serde(rename = "transportUrl", deserialize_with = "null_default")]
    pub transport_url: String,
    #[serde(deserialize_with = "null_default")]
    pub manifest: AddonManifest,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AddonManifest {
    #[serde(deserialize_with = "null_default")]
    pub id: String,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub version: String,
    #[serde(deserialize_with = "null_default")]
    pub types: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub resources: Vec<serde_json::Value>,
    #[serde(deserialize_with = "null_default")]
    pub catalogs: Vec<AddonCatalog>,
    #[serde(rename = "idPrefixes", deserialize_with = "null_default")]
    pub id_prefixes: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AddonCatalog {
    #[serde(rename = "type", deserialize_with = "null_default")]
    pub media_type: String,
    #[serde(deserialize_with = "null_default")]
    pub id: String,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub extra: Vec<CatalogExtra>,
    #[serde(rename = "extraSupported", deserialize_with = "null_default")]
    pub extra_supported: Vec<String>,
    #[serde(deserialize_with = "null_default")]
    pub genres: Vec<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogExtra {
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(rename = "isRequired", deserialize_with = "null_default")]
    pub is_required: bool,
    #[serde(deserialize_with = "null_default")]
    pub options: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct CatalogDef {
    pub key: String,
    pub title: String,
    pub media_type: String,
    /// Normalized Discover group: "movie", "series", or "anime".
    pub category: String,
    pub base_path: String,
    pub genres: Vec<String>,
    pub supports_skip: bool,
}

impl CatalogDef {
    pub fn build_url(&self, genre: Option<&str>, skip: usize) -> String {
        let mut parts = Vec::new();
        if let Some(g) = genre {
            if !g.is_empty() {
                parts.push(format!("genre={}", crate::http::url_encode(g)));
            }
        }
        if skip > 0 && self.supports_skip {
            parts.push(format!("skip={skip}"));
        }
        if parts.is_empty() {
            format!("{}.json", self.base_path)
        } else {
            format!("{}/{}.json", self.base_path, parts.join("&"))
        }
    }

    /// Pagination URL builder for infinite Discover scrolling (always requests `skip` when > 0;
    /// callers deduplicate by ID and stop automatically if an addon ignores `skip`).
    pub fn build_page_url(&self, genre: Option<&str>, skip: usize) -> String {
        let mut parts = Vec::new();
        if let Some(g) = genre {
            if !g.is_empty() {
                parts.push(format!("genre={}", crate::http::url_encode(g)));
            }
        }
        if skip > 0 {
            parts.push(format!("skip={skip}"));
        }
        if parts.is_empty() {
            format!("{}.json", self.base_path)
        } else {
            format!("{}/{}.json", self.base_path, parts.join("&"))
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MediaItem {
    #[serde(deserialize_with = "null_default")]
    pub id: String,
    #[serde(rename = "type", deserialize_with = "null_default")]
    pub media_type: String,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(deserialize_with = "null_default")]
    pub poster: String,
    #[serde(deserialize_with = "null_default")]
    pub background: String,
    #[serde(deserialize_with = "null_default")]
    pub logo: String,
    #[serde(deserialize_with = "null_default")]
    pub description: String,
    #[serde(deserialize_with = "null_default")]
    pub imdb_rating: String,
    #[serde(deserialize_with = "null_default")]
    pub year: String,
    #[serde(deserialize_with = "null_default")]
    pub runtime: String,
    /// Only populated for ongoing/airing shows (e.g. "Mondays"). Empty for finished shows.
    #[serde(deserialize_with = "null_default")]
    pub drop_day: String,
    #[serde(deserialize_with = "null_default")]
    pub ongoing: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Episode {
    pub id: String,
    pub title: String,
    pub season: i32,
    pub episode: i32,
    pub thumbnail: String,
    pub overview: String,
    pub released: String,
    pub released_epoch: i64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct MetaDetail {
    pub item: MediaItem,
    pub status: String,
    pub language: String,
    pub country: String,
    pub genres: Vec<String>,
    pub episodes: Vec<Episode>,
    pub trailer_yt: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryState {
    #[serde(rename = "lastWatched", deserialize_with = "null_default")]
    pub last_watched: String,
    #[serde(rename = "timeWatched", deserialize_with = "null_default")]
    pub time_watched: u64,
    #[serde(rename = "timeOffset", deserialize_with = "null_default")]
    pub time_offset: u64,
    #[serde(rename = "overallTimeWatched", deserialize_with = "null_default")]
    pub overall_time_watched: u64,
    #[serde(rename = "timesWatched", deserialize_with = "null_default")]
    pub times_watched: u32,
    #[serde(rename = "flaggedWatched", deserialize_with = "null_default")]
    pub flagged_watched: u32,
    #[serde(deserialize_with = "null_default")]
    pub duration: u64,
    #[serde(deserialize_with = "null_default")]
    pub video_id: String,
    #[serde(deserialize_with = "null_default")]
    pub watched: String,
    #[serde(rename = "noNotif", deserialize_with = "null_default")]
    pub no_notif: bool,
}

/// Official Stremio-compatible libraryItem schema for clean 2-way cloud sync.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct LibraryItem {
    #[serde(rename = "_id", deserialize_with = "null_default")]
    pub id: String,
    #[serde(deserialize_with = "null_default")]
    pub name: String,
    #[serde(rename = "type", deserialize_with = "null_default")]
    pub media_type: String,
    #[serde(deserialize_with = "null_default")]
    pub poster: String,
    #[serde(deserialize_with = "null_default")]
    pub background: String,
    #[serde(rename = "posterShape", deserialize_with = "null_default")]
    pub poster_shape: String,
    #[serde(deserialize_with = "null_default")]
    pub removed: bool,
    #[serde(deserialize_with = "null_default")]
    pub temp: bool,
    #[serde(rename = "_ctime", deserialize_with = "null_default")]
    pub ctime: String,
    #[serde(rename = "_mtime", deserialize_with = "null_default")]
    pub mtime: String,
    #[serde(deserialize_with = "null_default")]
    pub state: LibraryState,
}

impl LibraryItem {
    pub fn progress_fraction(&self) -> f32 {
        if self.state.duration == 0 {
            return 0.0;
        }
        (self.state.time_offset as f32 / self.state.duration as f32).clamp(0.0, 1.0)
    }

    pub fn is_watched(&self) -> bool {
        self.state.flagged_watched > 0
            || self.state.times_watched > 0
            || self.progress_fraction() >= 0.96
    }

    /// Matches Stremio's Continue Watching threshold: any non-zero progress up to 96%
    /// (and series episodes with a video_id & timeOffset > 0 even right at episode start).
    pub fn is_in_progress(&self) -> bool {
        if self.state.time_offset == 0 {
            return false;
        }
        if self.state.duration > 0 {
            self.progress_fraction() <= 0.96
        } else {
            true
        }
    }
}

#[derive(Debug, Clone)]
pub struct StreamItem {
    pub addon_name: String,
    pub title: String,
    pub description: String,
    pub url: Option<String>,
    pub info_hash: Option<String>,
    pub file_idx: Option<u32>,
    pub is_debrid: bool,
    pub resolution: u16,
    pub peers: u32,
    pub size_label: String,
}
