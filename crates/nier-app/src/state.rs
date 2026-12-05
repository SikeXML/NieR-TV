use crate::pointer::{HitAction, HitZone};
use nier_core::anime;
use nier_core::cache::DiskCache;
use nier_core::log;
use nier_core::models::{
    Addon, CatalogDef, LibraryItem, LibraryState, LinkCode, MediaItem, MetaDetail, Session,
    StreamItem,
};
use nier_core::ongoing::{self, CwCard, OngoingInfo};
use nier_core::orig_lang::{self, AudioTrack};
use nier_core::other_shows;
use nier_core::profiles::ProfileStore;
use nier_core::settings::{PictureSize, Settings, HOVER_TRAILER_DELAY_SECS, HOVER_TRAILER_VOLUME, SKIP_BUTTON_SECS};
use nier_core::skip::{self, SkipSegment};
use nier_core::streams;
use nier_core::stremio;
use nier_core::subtitles::{self, RemoteSub, SubCue};
use nier_core::trailer;
use nier_gfx::textures::{TexTier, TextureCache};
use nier_platform::env::PlatformEnv;
use nier_platform::video::{VideoBackend, VideoState};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Instant;

const META_CACHE_TTL_SECS: u64 = 12 * 3600;
const DETAIL_RAM_CACHE_MAX: usize = 48;
const CACHE_PRUNE_INTERVAL_SECS: u64 = 180;
const CACHE_JSON_MAX_AGE_SECS: u64 = 48 * 3600;
const CACHE_IMG_MAX_AGE_SECS: u64 = 7 * 86400;

fn meta_cache_key(media_type: &str, id: &str) -> String {
    format!("meta_v1:{media_type}:{id}")
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum Screen {
    Profiles,
    Login,
    Home,
    Discover,
    Library,
    Search,
    Detail,
    OtherShows,
    Streams,
    Player,
    Settings,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LibFilter {
    All,
    Movies,
    Series,
    InProgress,
    Watched,
    Unwatched,
}

impl LibFilter {
    pub const ALL: [Self; 6] = [
        Self::All,
        Self::Movies,
        Self::Series,
        Self::InProgress,
        Self::Watched,
        Self::Unwatched,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Movies => "Movies",
            Self::Series => "Series",
            Self::InProgress => "In Progress",
            Self::Watched => "Watched",
            Self::Unwatched => "Unwatched",
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum LibSort {
    Recent,
    Watched,
    AZ,
    Year,
}

impl LibSort {
    pub const ALL: [Self; 4] = [Self::Recent, Self::Watched, Self::AZ, Self::Year];

    pub fn label(self) -> &'static str {
        match self {
            Self::Recent => "Recent",
            Self::Watched => "Watched",
            Self::AZ => "A–Z",
            Self::Year => "Year",
        }
    }
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PlayerMenu {
    None,
    Audio,
    Subtitles,
    Picture,
}

#[derive(Debug, Copy, Clone)]
pub struct ActiveSkip {
    pub idx: usize,
    pub shown_secs: f64,
    pub last_tick: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileModal {
    None,
    Add,
    Menu { profile_idx: usize, sel: usize },
    Rename { profile_id: String },
    ChoosePfp { profile_id: String, sel: usize },
}

#[derive(Debug, Copy, Clone)]
pub struct PointerHold {
    pub action: HitAction,
    pub start_x: f32,
    pub start_y: f32,
    pub started_at: Instant,
    pub fired: bool,
}

pub struct CatalogRow {
    pub title: String,
    pub key: String,
    pub items: Vec<MediaItem>,
}

pub enum AsyncMsg {
    LinkCreated(Result<LinkCode, String>),
    LinkPolled(Option<Session>),
    LoginResult(Result<Session, String>),
    AddonsFetched(Vec<Addon>),
    AddonsFailed(String),
    LibrarySynced(Vec<LibraryItem>),
    HomeCatalog { key: String, title: String, items: Vec<MediaItem> },
    AnimeAiring(Vec<MediaItem>),
    DiscoverLoaded { gen: u64, items: Vec<MediaItem> },
    DiscoverMoreLoaded { gen: u64, items: Vec<MediaItem>, page_len: usize },
    SearchLoaded { gen: u64, items: Vec<MediaItem> },
    MetaLoaded { gen: u64, detail: MetaDetail, orig_lang: String, ongoing: OngoingInfo },
    MetaPrefetched { detail: MetaDetail, orig_lang: String, ongoing: OngoingInfo },
    MetaPrefetchFailed(String),
    OtherShowsLoaded { gen: u64, items: Vec<MediaItem> },
    StreamsLoaded { gen: u64, items: Vec<StreamItem> },
    InstantPlayResult { gen: u64, stream: Option<StreamItem>, fallback_all: Vec<StreamItem> },
    TrailerResolved { gen: u64, url: Option<String>, hover: bool },
    SubtitlesListed { gen: u64, subs: Vec<RemoteSub> },
    SubtitleLoaded { gen: u64, cues: Vec<SubCue>, label: String, url: String },
    SubtitleFailed { gen: u64, reason: String },
    SubtitleSynced { gen: u64, offset_s: Option<f64> },
    SkipSegmentsLoaded { gen: u64, segs: Vec<SkipSegment> },
    CachePruned { removed_files: usize, freed_bytes: u64, remaining_bytes: u64 },
    LogsShared(Result<String, String>),
    P2pReady { gen: u64, url: Option<String> },
}

pub struct App {
    pub env: PlatformEnv,
    pub video: Box<dyn VideoBackend>,
    pub data_dir: PathBuf,
    pub screen: Screen,
    pub return_stack: Vec<Screen>,
    pub running: bool,

    // Account, Profiles & Settings
    pub session: Option<Session>,
    pub profiles: ProfileStore,
    pub settings: Settings,
    pub addons: Vec<Addon>,
    pub library: Vec<LibraryItem>,
    pub ongoing_map: HashMap<String, OngoingInfo>,
    pub meta_cache: HashMap<String, MediaItem>,
    /// Bounded RAM cache of full MetaDetail + resolved orig_lang so clicking a show opens episodes in 0ms.
    pub detail_cache: HashMap<String, (MetaDetail, String, OngoingInfo)>,
    pub detail_cache_order: VecDeque<String>,
    pub meta_prefetch_focus: String,
    pub meta_prefetch_since: Instant,
    pub meta_prefetch_inflight: HashSet<String>,

    // Top Floating Nav (0=Settings, 1=Search, 2=Discover, 3=Home, 4=Library)
    pub nav_focused: bool,
    pub nav_idx: usize,

    // Profiles screen
    pub prof_idx: usize,
    pub profile_modal: ProfileModal,
    pub profile_name_buf: String,
    pub profile_kb_idx: usize,
    /// When set, desktop host opens a native image file picker for this profile ID.
    pub pending_pfp_browse: Option<String>,

    // Login screen
    pub login_zone: usize, // 0=email, 1=password, 2=sign in
    pub login_editing: bool,
    pub login_kb_idx: usize,
    pub login_email: String,
    pub login_pass: String,
    pub login_err: String,
    pub link_code: Option<LinkCode>,
    pub last_link_poll: Instant,

    // Home screen
    pub cw_cards: Vec<CwCard>,
    pub home_rows: Vec<CatalogRow>,
    pub anime_airing: Vec<MediaItem>,
    pub home_row_idx: usize,
    pub home_col_idx: usize,
    pub home_scroll_x: f32,
    pub home_cw_menu: bool,

    // Hover Poster trailer state (idle-only, 70% vol, killed immediately on keypress)
    pub hover_focus_id: String,
    pub hover_finished_id: String,
    pub hover_since: Instant,
    pub hover_active: bool,
    pub hover_gen: u64,

    // Discover screen
    pub disc_catalogs: Vec<CatalogDef>,
    pub disc_type_idx: usize,     // 0=Movies, 1=Series, 2=Anime
    pub disc_cat_idx: usize,      // index within active type's catalogs
    pub disc_genre_idx: usize,    // 0 = All Genres, 1.. = genres
    pub disc_zone: usize,         // 0 = filters, 1 = grid
    pub disc_filter_col: usize,   // 0 = Type, 1 = Catalog, 2 = Genre
    pub disc_open_menu: Option<usize>,
    pub disc_menu_idx: usize,
    pub disc_items: Vec<MediaItem>,
    pub disc_grid_idx: usize,
    pub disc_gen: u64,
    pub disc_loading_more: bool,
    pub disc_has_more: bool,
    pub disc_skip: usize,

    // Library screen
    pub lib_filter_idx: usize,
    pub lib_bar_focus: usize,
    pub lib_sort: LibSort,
    pub lib_sort_open: bool,
    pub lib_sort_menu_idx: usize,
    pub lib_zone: usize, // 0 = filters, 1 = grid
    pub lib_grid_idx: usize,
    pub lib_action_menu: bool,
    pub lib_action_idx: usize,

    // Search screen
    pub search_query: String,
    pub search_zone: usize, // 0 = suggestions, 1 = keyboard, 2 = actions, 3 = grid
    pub search_kb_idx: usize,
    pub search_act_idx: usize,
    pub search_sug_idx: usize,
    pub search_grid_idx: usize,
    pub search_items: Vec<MediaItem>,
    pub search_gen: u64,

    // Detail & Other Shows
    pub detail_item: MediaItem,
    pub detail_meta: Option<MetaDetail>,
    pub detail_orig_lang: String,
    pub detail_zone: usize, // 0 = 4 action buttons, 1 = seasons, 2 = episodes
    pub detail_btn_idx: usize,
    pub detail_season_idx: usize,
    pub detail_ep_idx: usize,
    pub detail_gen: u64,
    pub other_shows_gen: u64,
    pub other_shows_loading: bool,
    pub other_shows_items: Vec<MediaItem>,
    pub other_shows_idx: usize,

    // Streams drawer
    pub streams_target_title: String,
    pub streams_target_vid: String,
    pub streams_target_type: String,
    pub streams_all: Vec<StreamItem>,
    pub streams_addon_idx: usize, // 0 = All, 1.. = unique addons
    pub streams_row_idx: usize,
    pub streams_zone: usize, // 0 = addon tabs, 1 = list
    pub streams_loading: bool,
    pub streams_gen: u64,

    // Player
    pub player_title: String,
    pub player_video_id: String,
    pub player_media_type: String,
    pub player_media_id: String,
    pub player_season: i32,
    pub player_episode: i32,
    pub player_osd_until: Instant,
    pub player_osd_focus: usize, // 0=Audio, 1=Subtitles, 2=Picture, 3=Streams
    pub player_controls_focused: bool,
    pub player_menu: PlayerMenu,
    pub player_menu_idx: usize,
    pub player_sub_lang_group: Option<String>,
    pub player_sub_active_url: String,
    pub player_audio_applied: bool,
    pub player_remote_subs: Vec<RemoteSub>,
    pub player_cues: Vec<SubCue>,
    pub player_sub_label: String,
    pub player_sub_offset_s: f64,
    pub player_sub_syncing: bool,
    pub player_sub_sync_note: String,
    pub player_skips: Vec<SkipSegment>,
    pub player_active_skip: Option<ActiveSkip>,
    pub player_dismissed_skips: Vec<usize>,
    pub player_gen: u64,
    pub player_is_trailer: bool,
    pub player_p2p_child: Option<Child>,
    pub player_last_save: Instant,
    pub player_scrubbing: bool,

    // Settings (13 items) & Smart Global Cache Budget
    pub set_idx: usize,
    pub addons_sync_status: String,
    pub share_logs_status: String,
    pub disk_cache_bytes: u64,
    pub last_cache_prune: Instant,
    pub cache_prune_in_flight: bool,

    // Shared Mouse & Touch hit-test regions recorded each frame
    pub hits: RefCell<Vec<HitZone>>,
    pub hover_hit: Option<HitAction>,
    pub pointer_y: f32,
    pub pointer_hold: Option<PointerHold>,
    /// Explicit active text-input lock (Login Email/Password, Search bar, New/Rename Profile modal).
    /// Hovering never mutates this; only clicking, Tab, or keyboard navigation into a text box sets it.
    pub text_input_focused: bool,

    // Async bus
    pub tx: mpsc::Sender<AsyncMsg>,
    pub rx: mpsc::Receiver<AsyncMsg>,
}

impl App {
    pub fn new(env: PlatformEnv, video: Box<dyn VideoBackend>) -> Self {
        let data_dir = env.data_dir.clone();
        let session = stremio::load_session(&data_dir);
        let profiles = ProfileStore::load(&data_dir);
        let settings = Settings::load(&data_dir);
        let addons = stremio::load_addons(&data_dir);
        let library = stremio::load_library(&profiles.active_library_path(&data_dir));
        let disc_catalogs = stremio::build_discover_catalogs(&addons);

        let screen = if session.is_none() {
            Screen::Login
        } else if profiles.should_show_picker() {
            Screen::Profiles
        } else {
            Screen::Home
        };

        // Touch devices open the soft keyboard on focus, which would cover the QR code at
        // launch; there the email box only takes focus once the user taps it.
        let initial_text_focus =
            screen == Screen::Login && env.caps.direct_text_input && !env.caps.touch_enabled;
        let (tx, rx) = mpsc::channel();
        let mut app = Self {
            env,
            video,
            data_dir,
            screen,
            return_stack: Vec::new(),
            running: true,
            session,
            profiles,
            settings,
            addons,
            library,
            ongoing_map: HashMap::new(),
            meta_cache: HashMap::new(),
            detail_cache: HashMap::with_capacity(DETAIL_RAM_CACHE_MAX),
            detail_cache_order: VecDeque::with_capacity(DETAIL_RAM_CACHE_MAX),
            meta_prefetch_focus: String::new(),
            meta_prefetch_since: Instant::now(),
            meta_prefetch_inflight: HashSet::new(),
            nav_focused: false,
            nav_idx: 3,
            prof_idx: 0,
            profile_modal: ProfileModal::None,
            profile_name_buf: String::new(),
            profile_kb_idx: 0,
            pending_pfp_browse: None,
            login_zone: 0,
            login_editing: false,
            login_kb_idx: 0,
            login_email: String::new(),
            login_pass: String::new(),
            login_err: String::new(),
            link_code: None,
            last_link_poll: Instant::now(),
            cw_cards: Vec::new(),
            home_rows: Vec::new(),
            anime_airing: Vec::new(),
            home_row_idx: 0,
            home_col_idx: 0,
            home_scroll_x: 0.0,
            home_cw_menu: false,
            hover_focus_id: String::new(),
            hover_finished_id: String::new(),
            hover_since: Instant::now(),
            hover_active: false,
            hover_gen: 1,
            disc_catalogs,
            disc_type_idx: 0,
            disc_cat_idx: 0,
            disc_genre_idx: 0,
            disc_zone: 1,
            disc_filter_col: 0,
            disc_open_menu: None,
            disc_menu_idx: 0,
            disc_items: Vec::new(),
            disc_grid_idx: 0,
            disc_gen: 1,
            disc_loading_more: false,
            disc_has_more: true,
            disc_skip: 0,
            lib_filter_idx: 0,
            lib_bar_focus: 0,
            lib_sort: LibSort::Recent,
            lib_sort_open: false,
            lib_sort_menu_idx: 0,
            lib_zone: 1,
            lib_grid_idx: 0,
            lib_action_menu: false,
            lib_action_idx: 0,
            search_query: String::new(),
            search_zone: 1,
            search_kb_idx: 0,
            search_act_idx: 0,
            search_sug_idx: 0,
            search_grid_idx: 0,
            search_items: Vec::new(),
            search_gen: 1,
            detail_item: MediaItem::default(),
            detail_meta: None,
            detail_orig_lang: "eng".into(),
            detail_zone: 0,
            detail_btn_idx: 0,
            detail_season_idx: 0,
            detail_ep_idx: 0,
            detail_gen: 1,
            other_shows_gen: 1,
            other_shows_loading: false,
            other_shows_items: Vec::new(),
            other_shows_idx: 0,
            streams_target_title: String::new(),
            streams_target_vid: String::new(),
            streams_target_type: String::new(),
            streams_all: Vec::new(),
            streams_addon_idx: 0,
            streams_row_idx: 0,
            streams_zone: 1,
            streams_loading: false,
            streams_gen: 1,
            player_title: String::new(),
            player_video_id: String::new(),
            player_media_type: String::new(),
            player_media_id: String::new(),
            player_season: 0,
            player_episode: 0,
            player_osd_until: Instant::now(),
            player_osd_focus: 0,
            player_controls_focused: false,
            player_menu: PlayerMenu::None,
            player_menu_idx: 0,
            player_sub_lang_group: None,
            player_sub_active_url: String::new(),
            player_audio_applied: false,
            player_remote_subs: Vec::new(),
            player_cues: Vec::new(),
            player_sub_label: "Off".into(),
            player_sub_offset_s: 0.0,
            player_sub_syncing: false,
            player_sub_sync_note: String::new(),
            player_skips: Vec::new(),
            player_active_skip: None,
            player_dismissed_skips: Vec::new(),
            player_gen: 1,
            player_is_trailer: false,
            player_p2p_child: None,
            player_last_save: Instant::now(),
            player_scrubbing: false,
            set_idx: 0,
            addons_sync_status: String::new(),
            share_logs_status: String::new(),
            disk_cache_bytes: 0,
            last_cache_prune: Instant::now(),
            cache_prune_in_flight: false,
            hits: RefCell::new(Vec::with_capacity(96)),
            hover_hit: None,
            pointer_y: 540.0,
            pointer_hold: None,
            text_input_focused: initial_text_focus,
            tx,
            rx,
        };

        app.rebuild_cw();
        app.prune_cache_bg();
        if app.session.is_none() {
            app.request_link_code();
        } else {
            app.bootstrap_signed_in();
        }
        app
    }

    pub fn bootstrap_signed_in(&mut self) {
        self.load_cached_home_instant();
        self.sync_addons_bg();
        self.sync_active_profile_library_bg();
        self.enrich_cw_metadata_bg();
        self.refresh_home_bg();
        self.refresh_discover_bg();
    }

    /// Background-fetches metadata + ongoing drop-day for recent Continue Watching items
    /// (cached 12h on disk) so Home hero artwork/ratings/drop-days populate with zero lag.
    pub fn enrich_cw_metadata_bg(&self) {
        let mut targets: Vec<(String, String)> = Vec::new();
        for cw in self.cw_cards.iter().take(12) {
            if !self.meta_cache.contains_key(&cw.item.id) {
                targets.push((cw.item.id.clone(), cw.item.media_type.clone()));
            }
        }
        // Also check recently watched series in library (even if >96% on latest ep -> ongoing check!)
        let mut recent_series: Vec<&LibraryItem> = self
            .library
            .iter()
            .filter(|i| i.media_type == "series" && !(i.removed && !i.temp) && !i.state.video_id.is_empty())
            .collect();
        recent_series.sort_by(|a, b| b.state.last_watched.cmp(&a.state.last_watched));
        for li in recent_series.into_iter().take(12) {
            if !targets.iter().any(|(id, _)| id == &li.id) && !self.meta_cache.contains_key(&li.id) {
                targets.push((li.id.clone(), li.media_type.clone()));
            }
        }
        if targets.is_empty() {
            return;
        }
        let addons = self.addons.clone();
        let dir = self.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cache = DiskCache::new(&dir);
            let now = ongoing::now_secs();
            for (id, mtype) in targets {
                let ckey = meta_cache_key(&mtype, &id);
                let legacy_key = format!("cwmeta_v1:{id}");
                let detail = if let Some(raw) = cache
                    .get_json(&ckey, META_CACHE_TTL_SECS)
                    .or_else(|| cache.get_json(&legacy_key, META_CACHE_TTL_SECS))
                {
                    serde_json::from_str::<MetaDetail>(&raw).ok()
                } else if let Ok(d) = stremio::fetch_meta(&addons, &mtype, &id) {
                    if let Ok(s) = serde_json::to_string(&d) {
                        cache.put_json(&ckey, &s);
                    }
                    Some(d)
                } else {
                    None
                };
                if let Some(mut d) = detail {
                    let og = ongoing::analyze_ongoing(&d, now);
                    d.item.ongoing = og.ongoing;
                    d.item.drop_day = og.drop_day_long.clone();
                    let orig = orig_lang::resolve_original_language(&cache, &d);
                    let _ = tx.send(AsyncMsg::MetaPrefetched {
                        detail: d,
                        orig_lang: orig,
                        ongoing: og,
                    });
                }
            }
        });
    }

    pub fn hover_trailer_playing(&self) -> bool {
        self.hover_active
            && matches!(self.screen, Screen::Home | Screen::Discover)
            && self.video.snapshot().state == VideoState::Playing
    }

    /// Global smart auto-cache cleaner running asynchronously off the render thread.
    pub fn prune_cache_bg(&mut self) {
        if self.cache_prune_in_flight {
            return;
        }
        self.cache_prune_in_flight = true;
        self.last_cache_prune = Instant::now();
        let dir = self.data_dir.clone();
        let max_bytes = self.env.caps.disk_cache_max_bytes;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let stats = DiskCache::new(&dir).prune_to_budget(
                max_bytes,
                CACHE_JSON_MAX_AGE_SECS,
                CACHE_IMG_MAX_AGE_SECS,
            );
            let _ = tx.send(AsyncMsg::CachePruned {
                removed_files: stats.removed_files,
                freed_bytes: stats.freed_bytes,
                remaining_bytes: stats.remaining_bytes,
            });
        });
    }

    pub fn tick_cache_prune(&mut self) {
        if !self.cache_prune_in_flight
            && self.last_cache_prune.elapsed().as_secs() >= CACHE_PRUNE_INTERVAL_SECS
        {
            self.prune_cache_bg();
        }
    }

    pub fn rebuild_cw(&mut self) {
        self.cw_cards = ongoing::build_continue_watching(&self.library, &self.ongoing_map);
        if self.home_row_idx == 0 && !self.cw_cards.is_empty() {
            self.home_col_idx = self.home_col_idx.min(self.cw_cards.len() - 1);
        }
    }

    /// Loads cached catalogs + Anime Airing Now immediately on frame 1 (<10ms cold start).
    fn load_cached_home_instant(&mut self) {
        let cache = DiskCache::new(&self.data_dir);
        let defs = stremio::build_home_catalogs(&self.addons);
        self.home_rows.clear();
        for def in defs {
            let url = def.build_url(None, 0);
            let items = cache
                .get_json_stale(&format!("cat:{url}"))
                .and_then(|raw| serde_json::from_str::<Vec<MediaItem>>(&raw).ok())
                .unwrap_or_default();
            self.home_rows.push(CatalogRow {
                title: def.title,
                key: def.key,
                items,
            });
        }
        if let Some(airing) = anime::load_cached_airing(&cache) {
            self.anime_airing = airing;
        }
    }

    pub fn request_link_code(&self) {
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(AsyncMsg::LinkCreated(stremio::create_link_code()));
        });
    }

    pub fn poll_link_if_due(&mut self) {
        if self.screen != Screen::Login {
            return;
        }
        if let Some(ref lc) = self.link_code {
            if self.last_link_poll.elapsed().as_secs() >= 4 {
                self.last_link_poll = Instant::now();
                let code = lc.code.clone();
                let tx = self.tx.clone();
                thread::spawn(move || {
                    if let Ok(sess) = stremio::poll_link_code(&code) {
                        let _ = tx.send(AsyncMsg::LinkPolled(sess));
                    }
                });
            }
        }
    }

    pub fn submit_email_login(&mut self) {
        if self.login_email.trim().is_empty() || self.login_pass.is_empty() {
            self.login_err = "Enter email and password".into();
            return;
        }
        self.login_err.clear();
        let email = self.login_email.trim().to_string();
        let pass = self.login_pass.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(AsyncMsg::LoginResult(stremio::login_email(&email, &pass)));
        });
    }

    pub fn sync_addons_bg(&self) {
        let Some(ref sess) = self.session else { return };
        let ak = sess.auth_key.clone();
        let tx = self.tx.clone();
        thread::spawn(move || match stremio::fetch_addons(&ak) {
            Ok(addons) => {
                let _ = tx.send(AsyncMsg::AddonsFetched(addons));
            }
            Err(e) => {
                let _ = tx.send(AsyncMsg::AddonsFailed(e));
            }
        });
    }

    pub fn refresh_addons_manual(&mut self) {
        if self.session.is_none() {
            self.addons_sync_status = "Not signed in".into();
            return;
        }
        self.addons_sync_status = "Refreshing…".into();
        self.sync_addons_bg();
    }

    pub fn sync_active_profile_library_bg(&self) {
        // Only the Main Profile syncs 2-way with Stremio Cloud; extra profiles stay strictly local!
        if !self.profiles.active().is_main {
            return;
        }
        let Some(ref sess) = self.session else { return };
        let ak = sess.auth_key.clone();
        let local = self.library.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            if let Ok(merged) = stremio::sync_library_two_way(&ak, local) {
                let _ = tx.send(AsyncMsg::LibrarySynced(merged));
            }
        });
    }

    pub fn refresh_home_bg(&self) {
        let defs = stremio::build_home_catalogs(&self.addons);
        let dir = self.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cache = DiskCache::new(&dir);
            for def in defs {
                let url = def.build_url(None, 0);
                if let Ok(items) = stremio::fetch_catalog(&url, &def.media_type) {
                    if let Ok(s) = serde_json::to_string(&items) {
                        cache.put_json(&format!("cat:{url}"), &s);
                    }
                    let _ = tx.send(AsyncMsg::HomeCatalog {
                        key: def.key,
                        title: def.title,
                        items,
                    });
                }
            }
            if let Ok(airing) = anime::fetch_airing_now(&cache) {
                let _ = tx.send(AsyncMsg::AnimeAiring(airing));
            }
        });
    }

    pub fn disc_type_entries(&self) -> Vec<(&'static str, &'static str)> {
        let mut out = Vec::new();
        for (cat, label) in [("movie", "Movies"), ("series", "Series"), ("anime", "Anime")] {
            if self.disc_catalogs.iter().any(|c| c.category == cat) {
                out.push((cat, label));
            }
        }
        if out.is_empty() {
            out.push(("movie", "Movies"));
            out.push(("series", "Series"));
        }
        out
    }

    pub fn disc_catalogs_for_active_type(&self) -> Vec<&CatalogDef> {
        let types = self.disc_type_entries();
        let cat = types
            .get(self.disc_type_idx.min(types.len().saturating_sub(1)))
            .map(|(c, _)| *c)
            .unwrap_or("movie");
        self.disc_catalogs
            .iter()
            .filter(|c| c.category == cat)
            .collect()
    }

    pub fn refresh_discover_bg(&mut self) {
        self.disc_gen = self.disc_gen.wrapping_add(1);
        self.disc_loading_more = false;
        self.disc_has_more = true;
        self.disc_skip = 0;
        let gen = self.disc_gen;
        let cats = self.disc_catalogs_for_active_type();
        let Some(def) = cats
            .get(self.disc_cat_idx.min(cats.len().saturating_sub(1)))
            .copied()
            .cloned()
        else {
            self.disc_has_more = false;
            return;
        };
        let genre = if self.disc_genre_idx == 0 {
            None
        } else {
            def.genres.get(self.disc_genre_idx - 1).cloned()
        };
        let url = def.build_page_url(genre.as_deref(), 0);
        let mtype = def.media_type.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let items = stremio::fetch_catalog(&url, &mtype).unwrap_or_default();
            let _ = tx.send(AsyncMsg::DiscoverLoaded { gen, items });
        });
    }

    /// Infinite-scroll pagination for Discover: triggers automatically within 4 rows of the bottom.
    pub fn maybe_load_more_discover(&mut self, cols: usize) {
        if !self.disc_has_more || self.disc_loading_more || self.disc_items.is_empty() {
            return;
        }
        let cols = cols.max(1);
        let focus_row = self.disc_grid_idx / cols;
        let total_rows = self.disc_items.len().div_ceil(cols);
        if focus_row + 4 < total_rows && total_rows >= 4 {
            return;
        }
        let cats = self.disc_catalogs_for_active_type();
        let Some(def) = cats
            .get(self.disc_cat_idx.min(cats.len().saturating_sub(1)))
            .copied()
            .cloned()
        else {
            self.disc_has_more = false;
            return;
        };
        let genre = if self.disc_genre_idx == 0 {
            None
        } else {
            def.genres.get(self.disc_genre_idx - 1).cloned()
        };
        self.disc_loading_more = true;
        let gen = self.disc_gen;
        let skip = self.disc_skip.max(self.disc_items.len());
        let url = def.build_page_url(genre.as_deref(), skip);
        let mtype = def.media_type.clone();
        let tx = self.tx.clone();
        thread::spawn(move || match stremio::fetch_catalog(&url, &mtype) {
            Ok(items) => {
                let page_len = items.len();
                let _ = tx.send(AsyncMsg::DiscoverMoreLoaded {
                    gen,
                    items,
                    page_len,
                });
            }
            Err(_) => {
                let _ = tx.send(AsyncMsg::DiscoverMoreLoaded {
                    gen,
                    items: Vec::new(),
                    page_len: 0,
                });
            }
        });
    }

    pub fn refresh_search_bg(&mut self) {
        self.search_gen = self.search_gen.wrapping_add(1);
        let gen = self.search_gen;
        let q = self.search_query.clone();
        if q.trim().is_empty() {
            self.search_items.clear();
            return;
        }
        let addons = self.addons.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let items = stremio::search_imdb_and_addons(&addons, &q);
            let _ = tx.send(AsyncMsg::SearchLoaded { gen, items });
        });
    }

    fn cache_detail(&mut self, detail: MetaDetail, orig_lang: String, ongoing: OngoingInfo) {
        let id = detail.item.id.clone();
        self.meta_cache.insert(id.clone(), detail.item.clone());
        self.ongoing_map.insert(id.clone(), ongoing.clone());
        if !self.detail_cache.contains_key(&id) {
            if self.detail_cache_order.len() >= DETAIL_RAM_CACHE_MAX {
                if let Some(evict_id) = self.detail_cache_order.pop_front() {
                    self.detail_cache.remove(&evict_id);
                }
            }
            self.detail_cache_order.push_back(id.clone());
        }
        self.detail_cache.insert(id, (detail, orig_lang, ongoing));
    }

    /// Speculatively prefetches full metadata + episodes for the focused card (+ adjacent neighbors)
    /// once focus settles for 120ms so clicking a show opens episodes instantaneously (0ms).
    pub fn tick_meta_prefetch(&mut self, focused: Option<MediaItem>, neighbors: &[MediaItem]) {
        let Some(focus) = focused else { return };
        if focus.id.is_empty() {
            return;
        }
        if self.meta_prefetch_focus != focus.id {
            self.meta_prefetch_focus = focus.id.clone();
            self.meta_prefetch_since = Instant::now();
            return;
        }
        if self.meta_prefetch_since.elapsed().as_millis() < 120 {
            return;
        }
        if self.meta_prefetch_inflight.len() >= 4 {
            return;
        }

        let mut batch: Vec<(String, String)> = Vec::new();
        for item in std::iter::once(&focus).chain(neighbors.iter().take(2)) {
            if item.id.is_empty()
                || self.detail_cache.contains_key(&item.id)
                || self.meta_prefetch_inflight.contains(&item.id)
            {
                continue;
            }
            self.meta_prefetch_inflight.insert(item.id.clone());
            batch.push((item.id.clone(), item.media_type.clone()));
            if self.meta_prefetch_inflight.len() >= 4 || batch.len() >= 3 {
                break;
            }
        }
        if batch.is_empty() {
            return;
        }

        let addons = self.addons.clone();
        let dir = self.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cache = DiskCache::new(&dir);
            let now = ongoing::now_secs();
            for (id, mtype) in batch {
                let ckey = meta_cache_key(&mtype, &id);
                let detail = if let Some(raw) = cache.get_json(&ckey, META_CACHE_TTL_SECS) {
                    serde_json::from_str::<MetaDetail>(&raw).ok()
                } else if let Ok(d) = stremio::fetch_meta(&addons, &mtype, &id) {
                    if let Ok(s) = serde_json::to_string(&d) {
                        cache.put_json(&ckey, &s);
                    }
                    Some(d)
                } else {
                    None
                };
                if let Some(mut d) = detail {
                    let og = ongoing::analyze_ongoing(&d, now);
                    d.item.ongoing = og.ongoing;
                    d.item.drop_day = og.drop_day_long.clone();
                    let orig = orig_lang::resolve_original_language(&cache, &d);
                    let _ = tx.send(AsyncMsg::MetaPrefetched {
                        detail: d,
                        orig_lang: orig,
                        ongoing: og,
                    });
                } else {
                    let _ = tx.send(AsyncMsg::MetaPrefetchFailed(id));
                }
            }
        });
    }

    pub fn open_detail(&mut self, item: MediaItem) {
        self.stop_hover_trailer();
        if self.screen != Screen::Detail {
            self.return_stack.push(self.screen);
        }
        self.screen = Screen::Detail;
        self.nav_focused = false;
        self.detail_item = item.clone();
        self.detail_meta = None;
        self.detail_zone = 0;
        self.detail_btn_idx = 0;
        self.detail_season_idx = 0;
        self.detail_ep_idx = 0;
        self.detail_gen = self.detail_gen.wrapping_add(1);

        // Fast path 1 (0ms): already prefetched in RAM!
        if let Some((detail, orig_lang, _)) = self.detail_cache.get(&item.id).cloned() {
            let needs_refresh = detail.item.media_type == "series" && detail.episodes.is_empty();
            self.select_resume_episode(&detail);
            self.detail_item = detail.item.clone();
            self.detail_meta = Some(detail);
            self.detail_orig_lang = orig_lang;
            if !needs_refresh {
                return;
            }
        } else {
            // Fast path 2 (<2ms): already cached on disk -> show episodes immediately on frame 1!
            let cache = DiskCache::new(&self.data_dir);
            let ckey = meta_cache_key(&item.media_type, &item.id);
            if let Some(raw) = cache.get_json(&ckey, META_CACHE_TTL_SECS) {
                if let Ok(mut detail) = serde_json::from_str::<MetaDetail>(&raw) {
                    let og = ongoing::analyze_ongoing(&detail, ongoing::now_secs());
                    detail.item.ongoing = og.ongoing;
                    detail.item.drop_day = og.drop_day_long.clone();
                    self.select_resume_episode(&detail);
                    self.detail_item = detail.item.clone();
                    self.detail_meta = Some(detail.clone());
                    let gen = self.detail_gen;
                    let dir = self.data_dir.clone();
                    let tx = self.tx.clone();
                    thread::spawn(move || {
                        let c = DiskCache::new(&dir);
                        let orig = orig_lang::resolve_original_language(&c, &detail);
                        let _ = tx.send(AsyncMsg::MetaLoaded {
                            gen,
                            detail,
                            orig_lang: orig,
                            ongoing: og,
                        });
                    });
                    return;
                }
            }
        }

        let gen = self.detail_gen;
        let addons = self.addons.clone();
        let dir = self.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cache = DiskCache::new(&dir);
            if let Ok(mut detail) = stremio::fetch_meta(&addons, &item.media_type, &item.id) {
                if let Ok(s) = serde_json::to_string(&detail) {
                    cache.put_json(&meta_cache_key(&item.media_type, &item.id), &s);
                }
                let og = ongoing::analyze_ongoing(&detail, ongoing::now_secs());
                detail.item.ongoing = og.ongoing;
                detail.item.drop_day = og.drop_day_long.clone();
                // Pre-resolve original audio language right on Detail open (0 wait when pressing Play!)
                let orig = orig_lang::resolve_original_language(&cache, &detail);
                let _ = tx.send(AsyncMsg::MetaLoaded {
                    gen,
                    detail,
                    orig_lang: orig,
                    ongoing: og,
                });
            }
        });
    }

    pub fn open_other_shows(&mut self) {
        self.stop_hover_trailer();
        self.return_stack.push(self.screen);
        self.screen = Screen::OtherShows;
        self.other_shows_items.clear();
        self.other_shows_idx = 0;
        self.other_shows_loading = true;
        self.other_shows_gen = self.other_shows_gen.wrapping_add(1);
        let gen = self.other_shows_gen;
        let id = self.detail_item.id.clone();
        let name = self.detail_item.name.clone();
        let mtype = self.detail_item.media_type.clone();
        let dir = self.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cache = DiskCache::new(&dir);
            let items = other_shows::fetch_other_shows(&cache, &id, &name, &mtype);
            log::write_line("other_shows", &format!("{id} ({name}) -> {} item(s)", items.len()));
            let _ = tx.send(AsyncMsg::OtherShowsLoaded { gen, items });
        });
    }

    pub fn open_streams_drawer(&mut self, title: String, media_type: String, video_id: String) {
        self.stop_hover_trailer();
        if self.screen != Screen::Streams {
            self.return_stack.push(self.screen);
        }
        self.screen = Screen::Streams;
        self.streams_target_title = title;
        self.streams_target_type = media_type.clone();
        self.streams_target_vid = video_id.clone();
        self.streams_all.clear();
        self.streams_addon_idx = 0;
        self.streams_row_idx = 0;
        self.streams_zone = 1;
        self.streams_loading = true;
        self.streams_gen = self.streams_gen.wrapping_add(1);

        let gen = self.streams_gen;
        let addons = self.addons.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let items = streams::fetch_all_streams(&addons, &media_type, &video_id);
            let _ = tx.send(AsyncMsg::StreamsLoaded { gen, items });
        });
    }

    /// Tap Play: queries ONLY Default Addon first for instant start at Target Quality.
    /// If Default Addon returns no match, automatically opens Streams drawer!
    pub fn instant_play(&mut self, title: String, media_type: String, video_id: String, season: i32, episode: i32) {
        self.stop_hover_trailer();
        self.streams_target_title = title.clone();
        self.streams_target_type = media_type.clone();
        self.streams_target_vid = video_id.clone();
        self.player_season = season;
        self.player_episode = episode;
        self.player_media_id = self.detail_item.id.clone();
        self.streams_gen = self.streams_gen.wrapping_add(1);

        let gen = self.streams_gen;
        let addons = self.addons.clone();
        let def_addon = self.settings.default_addon.clone();
        let quality = self.settings.target_quality;
        let tx = self.tx.clone();
        thread::spawn(move || {
            let picked =
                streams::pick_instant_stream(&addons, &def_addon, quality, &media_type, &video_id);
            let fallback_all = if picked.is_none() {
                streams::fetch_all_streams(&addons, &media_type, &video_id)
            } else {
                Vec::new()
            };
            let _ = tx.send(AsyncMsg::InstantPlayResult {
                gen,
                stream: picked,
                fallback_all,
            });
        });
    }

    pub fn play_trailer_fullscreen(&mut self) {
        self.stop_hover_trailer();
        self.hover_gen = self.hover_gen.wrapping_add(1);
        let gen = self.hover_gen;
        let imdb = self.detail_item.id.clone();
        let dir = self.data_dir.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let cache = DiskCache::new(&dir);
            let url = trailer::resolve_trailer_mp4(&cache, &imdb);
            let _ = tx.send(AsyncMsg::TrailerResolved {
                gen,
                url,
                hover: false,
            });
        });
    }

    pub fn start_stream_playback(&mut self, stream: &StreamItem, is_trailer: bool) {
        self.stop_hover_trailer();
        self.kill_p2p_helper();

        if self.screen != Screen::Player {
            self.return_stack.push(self.screen);
        }
        self.screen = Screen::Player;
        self.nav_focused = false;
        self.player_title = self.streams_target_title.clone();
        self.player_video_id = self.streams_target_vid.clone();
        self.player_media_type = self.streams_target_type.clone();
        let fallback_mid = if self.player_media_id.is_empty() {
            self.detail_item.id.clone()
        } else {
            self.player_media_id.clone()
        };
        let (canon_mid, canon_s, canon_e) = skip::parse_video_coords(
            &self.player_video_id,
            &fallback_mid,
            self.player_season,
            self.player_episode,
        );
        self.player_media_id = canon_mid;
        self.player_season = canon_s;
        self.player_episode = canon_e;
        self.player_is_trailer = is_trailer;
        self.player_osd_until = Instant::now() + std::time::Duration::from_secs(4);
        self.player_controls_focused = false;
        self.player_menu = PlayerMenu::None;
        self.player_sub_lang_group = None;
        self.player_sub_active_url.clear();
        self.player_audio_applied = false;
        self.player_cues.clear();
        self.player_remote_subs.clear();
        self.player_sub_label = "Off".into();
        self.player_sub_offset_s = 0.0;
        self.player_sub_syncing = false;
        self.player_sub_sync_note.clear();
        self.player_skips.clear();
        self.player_active_skip = None;
        self.player_dismissed_skips.clear();
        self.player_gen = self.player_gen.wrapping_add(1);
        self.player_last_save = Instant::now();

        let resume_sec = if is_trailer {
            0.0
        } else {
            self.library
                .iter()
                .find(|l| l.id == self.player_media_id && l.state.video_id == self.player_video_id)
                .filter(|l| l.progress_fraction() < 0.90)
                .map(|l| l.state.time_offset as f64 / 1000.0)
                .unwrap_or(0.0)
        };

        if let Some(ref url) = stream.url {
            log::write_line("play", &format!("Debrid/HTTPS: {}", stream.title));
            self.video.load(url, resume_sec, None);
            self.video.apply_aspect(self.settings.picture_size as u8);
        } else if let Some(ref hash) = stream.info_hash {
            self.video.unload();
            self.video.set_loading();
            if self.env.caps.p2p_helper_name.is_empty() {
                let p2p_uri = match stream.file_idx {
                    Some(idx) => format!("p2p://{hash}?idx={idx}"),
                    None => format!("p2p://{hash}"),
                };
                log::write_line("play", &format!("Starting in-process P2P for {hash}"));
                self.video.load(&p2p_uri, resume_sec, None);
                self.video.apply_aspect(self.settings.picture_size as u8);
            } else {
                log::write_line("play", &format!("Spawning isolated nier-p2p for {hash}"));
                self.spawn_p2p_helper(hash, stream.file_idx);
            }
        }

        if !is_trailer {
            let gen = self.player_gen;
            let addons = self.addons.clone();
            let mt = self.player_media_type.clone();
            let vid = self.player_video_id.clone();
            let tx_sub = self.tx.clone();
            thread::spawn(move || {
                let subs = subtitles::fetch_addon_subtitles(&addons, &mt, &vid);
                let _ = tx_sub.send(AsyncMsg::SubtitlesListed { gen, subs });
            });

            // Fetch skip segments on an independent parallel thread so slow subtitle addons
            // never delay Skip Intro / Recap / Credits!
            let dir = self.data_dir.clone();
            let mid = self.player_media_id.clone();
            let s = self.player_season;
            let e = self.player_episode;
            let tx_skip = self.tx.clone();
            thread::spawn(move || {
                let cache = DiskCache::new(&dir);
                let segs = skip::fetch_skip_segments(&cache, &mid, s, e);
                let desc: Vec<String> = segs
                    .iter()
                    .map(|sg| match sg.end_s {
                        Some(end) => format!("{} {:.1}..{:.1}s", sg.label, sg.start_s, end),
                        None => format!("{} {:.1}..end", sg.label, sg.start_s),
                    })
                    .collect();
                log::write_line(
                    "skip",
                    &format!("{mid} S{s:02}E{e:02} -> {} seg(s): {}", segs.len(), desc.join(", ")),
                );
                let _ = tx_skip.send(AsyncMsg::SkipSegmentsLoaded { gen, segs });
            });
        }
    }

    fn spawn_p2p_helper(&mut self, info_hash: &str, file_idx: Option<u32>) {
        self.kill_p2p_helper();
        let helper_name = self.env.caps.p2p_helper_name;
        let helper = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join(helper_name)))
            .unwrap_or_else(|| PathBuf::from(helper_name));
        if !helper.exists() {
            log::write_line("p2p", "nier-p2p helper missing");
            return;
        }
        let mut cmd = Command::new(&helper);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        }
        cmd.arg("--hash")
            .arg(info_hash)
            .arg("--cache")
            .arg(self.data_dir.join("p2p-tmp"))
            // Our end of its stdin stays open (inside `player_p2p_child`) while we live; the OS
            // closes it if this app is killed, and the helper then stops and cleans up.
            .arg("--exit-with-parent")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        if let Some(idx) = file_idx {
            cmd.arg("--idx").arg(idx.to_string());
        }
        if let Ok(mut child) = cmd.spawn() {
            let gen = self.player_gen;
            let tx = self.tx.clone();
            if let Some(stdout) = child.stdout.take() {
                thread::spawn(move || {
                    let reader = BufReader::new(stdout);
                    for line in reader.lines().map_while(Result::ok) {
                        if let Some(url) = line.strip_prefix("READY ") {
                            let _ = tx.send(AsyncMsg::P2pReady {
                                gen,
                                url: Some(url.trim().to_string()),
                            });
                            return;
                        }
                    }
                    let _ = tx.send(AsyncMsg::P2pReady { gen, url: None });
                });
            }
            self.player_p2p_child = Some(child);
        }
    }

    pub fn kill_p2p_helper(&mut self) {
        if let Some(mut child) = self.player_p2p_child.take() {
            // Closing its stdin asks it to stop and delete its pieces; force it after 2 s.
            // Off the UI thread so leaving the player never stalls.
            drop(child.stdin.take());
            thread::spawn(move || {
                let deadline = Instant::now() + std::time::Duration::from_secs(2);
                while Instant::now() < deadline {
                    if let Ok(Some(_)) = child.try_wait() {
                        log::write_line("p2p", "isolated nier-p2p stopped");
                        return;
                    }
                    thread::sleep(std::time::Duration::from_millis(50));
                }
                let _ = child.kill();
                let _ = child.wait();
                log::write_line("p2p", "isolated nier-p2p killed after 2 s");
            });
        }
    }

    pub fn stop_player(&mut self) {
        self.save_playback_progress(false);
        self.video.unload();
        self.kill_p2p_helper();
        self.screen = self.return_stack.pop().unwrap_or(Screen::Home);
    }

    pub fn save_playback_progress(&mut self, force_ended: bool) {
        if self.player_is_trailer || self.player_media_id.is_empty() {
            return;
        }
        let snap = self.video.snapshot();
        if snap.duration_s <= 10.0 {
            return;
        }
        let now = stremio::now_iso();
        let pos_ms = if force_ended {
            (snap.duration_s * 1000.0) as u64
        } else {
            (snap.position_s * 1000.0) as u64
        };
        let dur_ms = (snap.duration_s * 1000.0) as u64;

        let item = if let Some(existing) = self.library.iter_mut().find(|l| l.id == self.player_media_id) {
            existing.state.time_offset = pos_ms;
            existing.state.duration = dur_ms;
            existing.state.video_id = self.player_video_id.clone();
            existing.state.last_watched = now.clone();
            existing.state.no_notif = false;
            existing.mtime = now;
            if force_ended {
                existing.state.times_watched = existing.state.times_watched.saturating_add(1);
            }
            existing.clone()
        } else {
            let li = LibraryItem {
                id: self.player_media_id.clone(),
                name: self.detail_item.name.clone(),
                media_type: self.player_media_type.clone(),
                poster: self.detail_item.poster.clone(),
                background: self.detail_item.background.clone(),
                poster_shape: "poster".into(),
                removed: true,
                temp: true,
                ctime: now.clone(),
                mtime: now.clone(),
                state: LibraryState {
                    last_watched: now,
                    time_offset: pos_ms,
                    duration: dur_ms,
                    video_id: self.player_video_id.clone(),
                    times_watched: if force_ended { 1 } else { 0 },
                    ..Default::default()
                },
            };
            self.library.insert(0, li.clone());
            li
        };

        self.persist_library_and_sync(&item);
        self.rebuild_cw();
    }

    pub fn persist_library_and_sync(&self, changed: &LibraryItem) {
        let path = self.profiles.active_library_path(&self.data_dir);
        stremio::save_library(&path, &self.library);
        if self.profiles.active().is_main {
            if let Some(ref sess) = self.session {
                let ak = sess.auth_key.clone();
                let it = changed.clone();
                thread::spawn(move || stremio::push_library_item(&ak, &it));
            }
        }
    }

    pub fn toggle_in_library(&mut self, item: &MediaItem) {
        let now = stremio::now_iso();
        let changed = if let Some(existing) = self.library.iter_mut().find(|l| l.id == item.id) {
            existing.removed = !existing.removed;
            existing.temp = false;
            existing.mtime = now;
            existing.clone()
        } else {
            let li = LibraryItem {
                id: item.id.clone(),
                name: item.name.clone(),
                media_type: item.media_type.clone(),
                poster: item.poster.clone(),
                background: item.background.clone(),
                poster_shape: "poster".into(),
                removed: false,
                temp: false,
                ctime: now.clone(),
                mtime: now,
                state: LibraryState::default(),
            };
            self.library.insert(0, li.clone());
            li
        };
        self.persist_library_and_sync(&changed);
        self.rebuild_cw();
    }

    pub fn is_in_library(&self, id: &str) -> bool {
        self.library.iter().any(|l| l.id == id && !l.removed && !l.temp)
    }

    /// Idle-only Hover Poster trailer logic (0 background work while navigating, killed on first keypress).
    pub fn on_navigation_activity(&mut self) {
        self.stop_hover_trailer();
        self.hover_finished_id.clear();
        self.hover_since = Instant::now();
    }

    pub fn stop_hover_trailer(&mut self) {
        if self.hover_active {
            self.video.unload();
            self.hover_active = false;
        }
        self.hover_gen = self.hover_gen.wrapping_add(1);
    }

    pub fn tick_hover_trailer(&mut self, focused_imdb: Option<&str>) {
        if !self.settings.hover_trailers
            || !matches!(self.screen, Screen::Home | Screen::Discover)
            || self.nav_focused
            || self.home_cw_menu
            || self.disc_open_menu.is_some()
            || (self.screen == Screen::Discover && self.disc_zone != 1)
        {
            if self.hover_active {
                self.stop_hover_trailer();
            }
            return;
        }
        let Some(id) = focused_imdb else {
            if self.hover_active {
                self.stop_hover_trailer();
            }
            return;
        };
        if !id.starts_with("tt") {
            if self.hover_active {
                self.stop_hover_trailer();
            }
            return;
        }
        if self.hover_focus_id != id {
            self.hover_focus_id = id.to_string();
            self.hover_finished_id.clear();
            self.hover_since = Instant::now();
            self.stop_hover_trailer();
            return;
        }
        if self.hover_active {
            let snap = self.video.snapshot();
            if matches!(snap.state, VideoState::Ended | VideoState::Error) {
                if snap.state == VideoState::Error {
                    log::write_line(
                        "trailer",
                        &format!("hover playback error ({id}): {}", snap.error_msg),
                    );
                }
                self.video.unload();
                self.hover_active = false;
                self.hover_finished_id = id.to_string();
            }
            return;
        }
        if self.hover_finished_id != id
            && self.hover_since.elapsed().as_secs_f64() >= HOVER_TRAILER_DELAY_SECS
        {
            self.hover_active = true;
            let gen = self.hover_gen;
            let imdb = id.to_string();
            let dir = self.data_dir.clone();
            let tx = self.tx.clone();
            thread::spawn(move || {
                let cache = DiskCache::new(&dir);
                let url = trailer::resolve_trailer_mp4(&cache, &imdb);
                let _ = tx.send(AsyncMsg::TrailerResolved {
                    gen,
                    url,
                    hover: true,
                });
            });
        }
    }

    pub fn tick_player(&mut self) {
        if self.screen != Screen::Player {
            return;
        }
        let snap = self.video.snapshot();

        // Auto-select 100% Original Audio Language once sourceInfo delivers audio tracks
        if !self.player_audio_applied && !snap.audio_tracks.is_empty() {
            self.player_audio_applied = true;
            let want = if self.settings.default_audio_lang == "original" {
                self.detail_orig_lang.as_str()
            } else {
                self.settings.default_audio_lang.as_str()
            };
            let tracks: Vec<AudioTrack> = snap
                .audio_tracks
                .iter()
                .map(|t| AudioTrack {
                    index: t.index,
                    language: t.language.clone(),
                    title: t.title.clone(),
                })
                .collect();
            if let Some(best_idx) = orig_lang::pick_audio_track(&tracks, want) {
                if best_idx != snap.current_audio {
                    log::write_line("audio", &format!("auto-selected track #{best_idx} for {want}"));
                    self.video.select_audio(best_idx);
                }
            }
        }

        // Recover gracefully from playback error -> open Streams drawer so user can switch
        if snap.state == VideoState::Error && !self.player_is_trailer {
            log::write_line("play", &format!("playback error ({}) -> opening Streams", snap.error_msg));
            self.video.unload();
            self.kill_p2p_helper();
            let title = self.player_title.clone();
            let mt = self.player_media_type.clone();
            let vid = self.player_video_id.clone();
            self.screen = self.return_stack.pop().unwrap_or(Screen::Detail);
            self.open_streams_drawer(title, mt, vid);
            return;
        }

        // Auto-play Next Episode on end of stream
        if snap.state == VideoState::Ended {
            if self.player_is_trailer {
                self.stop_player();
                return;
            }
            self.save_playback_progress(true);
            if self.settings.autoplay_next {
                if let Some((next_title, next_vid, next_s, next_e)) = self.find_next_episode() {
                    self.video.unload();
                    self.kill_p2p_helper();
                    self.instant_play(
                        next_title,
                        self.player_media_type.clone(),
                        next_vid,
                        next_s,
                        next_e,
                    );
                    return;
                }
            }
            self.stop_player();
            return;
        }

        // Pause/buffer/menu-aware 15-second Skip Intro / Recap / Credits window
        let playing_clean = snap.state == VideoState::Playing
            && self.player_menu == PlayerMenu::None
            && !self.player_controls_focused;

        // If user rewound well before a previously dismissed segment, allow it to appear again.
        self.player_dismissed_skips.retain(|&idx| {
            self.player_skips
                .get(idx)
                .map(|seg| snap.position_s >= seg.start_s - 4.0)
                .unwrap_or(false)
        });

        let now = Instant::now();
        if let Some(mut active) = self.player_active_skip {
            let seg_opt = self.player_skips.get(active.idx).cloned();
            match seg_opt {
                None => self.player_active_skip = None,
                Some(seg) if snap.position_s < seg.start_s - 1.5 => {
                    // User rewound before segment start: hide without permanently dismissing.
                    self.player_active_skip = None;
                }
                Some(seg) if seg.is_passed_at(snap.position_s, snap.duration_s) => {
                    self.player_dismissed_skips.push(active.idx);
                    self.player_active_skip = None;
                }
                Some(_) => {
                    if snap.state == VideoState::Playing && self.player_menu == PlayerMenu::None {
                        let dt = now.duration_since(active.last_tick).as_secs_f64().min(0.5);
                        active.shown_secs += dt;
                    }
                    active.last_tick = now;
                    if active.shown_secs >= SKIP_BUTTON_SECS {
                        self.player_dismissed_skips.push(active.idx);
                        self.player_active_skip = None;
                    } else {
                        self.player_active_skip = Some(active);
                    }
                }
            }
        } else if playing_clean {
            for (idx, seg) in self.player_skips.iter().enumerate() {
                if !self.player_dismissed_skips.contains(&idx)
                    && seg.is_active_at(snap.position_s, snap.duration_s)
                {
                    self.player_active_skip = Some(ActiveSkip {
                        idx,
                        shown_secs: 0.0,
                        last_tick: now,
                    });
                    break;
                }
            }
        }

        // Periodic watch progress save every 15 seconds
        if self.player_last_save.elapsed().as_secs() >= 15 && snap.state == VideoState::Playing {
            self.player_last_save = Instant::now();
            self.save_playback_progress(false);
        }

        // Release OSD button focus automatically when OSD fades out during playback
        if self.player_controls_focused
            && self.player_menu == PlayerMenu::None
            && snap.state == VideoState::Playing
            && Instant::now() >= self.player_osd_until
        {
            self.player_controls_focused = false;
        }
    }

    pub fn find_next_episode(&self) -> Option<(String, String, i32, i32)> {
        if self.player_is_trailer {
            return None;
        }
        let meta = self.detail_meta.as_ref()?;
        let mut eps: Vec<&nier_core::models::Episode> =
            meta.episodes.iter().filter(|e| e.season > 0).collect();
        eps.sort_by_key(|e| (e.season, e.episode));
        let pos = eps.iter().position(|e| e.id == self.player_video_id)?;
        let next = eps.get(pos + 1)?;
        let t = format!(
            "{} · S{:02}E{:02}",
            meta.item.name, next.season, next.episode
        );
        Some((t, next.id.clone(), next.season, next.episode))
    }

    pub fn execute_active_skip(&mut self) -> bool {
        let Some(active) = self.player_active_skip.take() else {
            return false;
        };
        if !self.player_dismissed_skips.contains(&active.idx) {
            self.player_dismissed_skips.push(active.idx);
        }
        let Some(seg) = self.player_skips.get(active.idx).cloned() else {
            return false;
        };
        let snap = self.video.snapshot();
        let runs_to_end = match seg.end_s {
            None => true,
            Some(end) => snap.duration_s > 0.0 && end >= snap.duration_s - 5.0,
        };
        if runs_to_end {
            if self.play_next_episode() {
                return true;
            }
            if snap.duration_s > 2.0 {
                self.video.seek_debounced((snap.duration_s - 1.0).max(seg.start_s));
            }
        } else if let Some(end) = seg.end_s {
            self.video.seek_debounced(end);
        }
        true
    }

    pub fn play_next_episode(&mut self) -> bool {
        let Some((next_title, next_vid, next_s, next_e)) = self.find_next_episode() else {
            return false;
        };
        self.save_playback_progress(true);
        self.video.unload();
        self.kill_p2p_helper();
        self.instant_play(
            next_title,
            self.player_media_type.clone(),
            next_vid,
            next_s,
            next_e,
        );
        true
    }

    fn prefetch_episode_thumbs(detail: &MetaDetail, tex: &mut TextureCache) {
        if detail.episodes.is_empty() {
            return;
        }
        let fallback = if !detail.item.background.is_empty() {
            detail.item.background.as_str()
        } else {
            detail.item.poster.as_str()
        };
        let first_season = detail
            .episodes
            .iter()
            .filter(|e| e.season > 0)
            .map(|e| e.season)
            .min()
            .unwrap_or(1);
        for ep in detail
            .episodes
            .iter()
            .filter(|e| e.season == first_season)
            .take(4)
        {
            tex.prefetch_fallback(&ep.thumbnail, fallback, TexTier::Card);
        }
    }

    pub fn pump_async(&mut self, tex: &mut TextureCache) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                AsyncMsg::LinkCreated(Ok(lc)) => {
                    self.link_code = Some(lc);
                    self.last_link_poll = Instant::now();
                }
                AsyncMsg::LinkCreated(Err(e)) => {
                    log::write_line("auth", &format!("link create failed: {e}"));
                }
                AsyncMsg::LinkPolled(Some(sess)) | AsyncMsg::LoginResult(Ok(sess)) => {
                    self.complete_sign_in(sess);
                }
                AsyncMsg::LinkPolled(None) => {}
                AsyncMsg::LoginResult(Err(e)) => {
                    self.login_err = e;
                }
                AsyncMsg::AddonsFetched(addons) => {
                    let count = addons.len();
                    log::write_line("addons", &format!("synced {count} addon(s)"));
                    stremio::save_addons(&self.data_dir, &addons);
                    self.addons = addons;
                    if self.addons_sync_status == "Refreshing…" || self.screen == Screen::Settings {
                        self.addons_sync_status = format!("Refreshed · {count}");
                    }
                    self.disc_catalogs = stremio::build_discover_catalogs(&self.addons);
                    self.enrich_cw_metadata_bg();
                    self.refresh_home_bg();
                    self.refresh_discover_bg();
                }
                AsyncMsg::AddonsFailed(e) => {
                    log::write_line("addons", &format!("sync failed: {e}"));
                    if self.addons_sync_status == "Refreshing…" || self.screen == Screen::Settings {
                        self.addons_sync_status = "Refresh failed".into();
                    }
                }
                AsyncMsg::LibrarySynced(merged) => {
                    log::write_line("sync", &format!("library synced: {} item(s)", merged.len()));
                    self.library = merged;
                    let path = self.profiles.active_library_path(&self.data_dir);
                    stremio::save_library(&path, &self.library);
                    self.rebuild_cw();
                    self.enrich_cw_metadata_bg();
                }
                AsyncMsg::HomeCatalog { key, title, items } => {
                    if let Some(row) = self.home_rows.iter_mut().find(|r| r.key == key) {
                        row.items = items;
                    } else if !items.is_empty() {
                        self.home_rows.push(CatalogRow { title, key, items });
                    }
                }
                AsyncMsg::AnimeAiring(items) => {
                    self.anime_airing = items;
                }
                AsyncMsg::DiscoverLoaded { gen, items } => {
                    if gen == self.disc_gen {
                        self.disc_skip = items.len();
                        self.disc_has_more = !items.is_empty();
                        self.disc_loading_more = false;
                        self.disc_items = items;
                        self.disc_grid_idx = 0;
                        if self.disc_items.len() < crate::screens::browse::DISCOVER_COLS * 4 {
                            self.maybe_load_more_discover(crate::screens::browse::DISCOVER_COLS);
                        }
                    }
                }
                AsyncMsg::DiscoverMoreLoaded {
                    gen,
                    items,
                    page_len,
                } => {
                    if gen == self.disc_gen {
                        self.disc_loading_more = false;
                        if page_len == 0 || items.is_empty() {
                            self.disc_has_more = false;
                        } else {
                            let prev_len = self.disc_items.len();
                            let existing: HashSet<String> =
                                self.disc_items.iter().map(|i| i.id.clone()).collect();
                            let mut added = 0usize;
                            for it in items {
                                if !existing.contains(&it.id) {
                                    self.disc_items.push(it);
                                    added += 1;
                                }
                            }
                            self.disc_skip += page_len;
                            if added == 0 {
                                self.disc_has_more = false;
                            } else if self.disc_items.len() / 80 > prev_len / 80 {
                                self.prune_cache_bg();
                            }
                        }
                    }
                }
                AsyncMsg::SearchLoaded { gen, items } => {
                    if gen == self.search_gen {
                        self.search_items = items;
                        self.search_grid_idx = 0;
                    }
                }
                AsyncMsg::MetaLoaded {
                    gen,
                    detail,
                    orig_lang,
                    ongoing,
                } => {
                    self.meta_prefetch_inflight.remove(&detail.item.id);
                    Self::prefetch_episode_thumbs(&detail, tex);
                    self.cache_detail(detail.clone(), orig_lang.clone(), ongoing);
                    self.rebuild_cw();
                    if gen == self.detail_gen {
                        // Auto-select user's resume season & episode (or next episode if >96% done)
                        self.select_resume_episode(&detail);
                        self.detail_item = detail.item.clone();
                        self.detail_meta = Some(detail);
                        self.detail_orig_lang = orig_lang;
                    }
                }
                AsyncMsg::MetaPrefetched {
                    detail,
                    orig_lang,
                    ongoing,
                } => {
                    self.meta_prefetch_inflight.remove(&detail.item.id);
                    if detail.item.id == self.meta_prefetch_focus {
                        Self::prefetch_episode_thumbs(&detail, tex);
                    }
                    self.cache_detail(detail, orig_lang, ongoing);
                    self.rebuild_cw();
                }
                AsyncMsg::MetaPrefetchFailed(id) => {
                    self.meta_prefetch_inflight.remove(&id);
                }
                AsyncMsg::OtherShowsLoaded { gen, items } => {
                    if gen == self.other_shows_gen {
                        self.other_shows_loading = false;
                        self.other_shows_items = items;
                        self.other_shows_idx = 0;
                    }
                }
                AsyncMsg::StreamsLoaded { gen, items } => {
                    if gen == self.streams_gen {
                        self.streams_all = items;
                        self.streams_loading = false;
                        self.streams_row_idx = 0;
                    }
                }
                AsyncMsg::InstantPlayResult {
                    gen,
                    stream,
                    fallback_all,
                } => {
                    if gen != self.streams_gen {
                        continue;
                    }
                    if let Some(st) = stream {
                        self.start_stream_playback(&st, false);
                    } else {
                        // Auto-fallback: open Streams drawer so user can pick manually!
                        if self.screen != Screen::Streams {
                            self.return_stack.push(self.screen);
                        }
                        self.screen = Screen::Streams;
                        self.streams_all = fallback_all;
                        self.streams_loading = false;
                        self.streams_addon_idx = 0;
                        self.streams_row_idx = 0;
                        self.streams_zone = 1;
                    }
                }
                AsyncMsg::TrailerResolved { gen, url, hover } => {
                    if gen != self.hover_gen {
                        continue;
                    }
                    let Some(u) = url else {
                        if hover {
                            self.hover_finished_id = self.hover_focus_id.clone();
                        }
                        self.hover_active = false;
                        continue;
                    };
                    if hover
                        && matches!(self.screen, Screen::Home | Screen::Discover)
                        && self.hover_active
                    {
                        log::write_line("trailer", &format!("hover play {}", self.hover_focus_id));
                        self.video
                            .set_video_rect(0, 0, self.env.drawable_w, self.env.drawable_h);
                        self.video.load(&u, 0.0, Some(HOVER_TRAILER_VOLUME));
                        self.video.apply_aspect(1);
                    } else if !hover {
                        let st = StreamItem {
                            addon_name: "Trailer".into(),
                            title: format!("{} · Trailer", self.detail_item.name),
                            description: String::new(),
                            url: Some(u),
                            info_hash: None,
                            file_idx: None,
                            is_debrid: true,
                            resolution: 1080,
                            peers: 0,
                            size_label: String::new(),
                        };
                        self.streams_target_title = st.title.clone();
                        self.start_stream_playback(&st, true);
                    }
                }
                AsyncMsg::SubtitlesListed { gen, subs } => {
                    if gen != self.player_gen {
                        continue;
                    }
                    log::write_line("subs", &format!("listed {} addon subtitle(s)", subs.len()));
                    self.player_remote_subs = subs.clone();
                    // Auto-load user's configured default subtitle language (tries fallbacks if first returns 0 cues).
                    if !self.settings.subtitle_lang.is_empty() && self.player_cues.is_empty() {
                        let want = subtitles::normalize_sub_lang(&self.settings.subtitle_lang);
                        let matches: Vec<RemoteSub> = subs
                            .into_iter()
                            .filter(|s| subtitles::normalize_sub_lang(&s.lang) == want)
                            .take(4)
                            .collect();
                        if !matches.is_empty() {
                            let tx = self.tx.clone();
                            thread::spawn(move || {
                                for cand in matches {
                                    match subtitles::download_and_parse(&cand.url, &cand.lang) {
                                        Ok(cues) if !cues.is_empty() => {
                                            let _ = tx.send(AsyncMsg::SubtitleLoaded {
                                                gen,
                                                cues,
                                                label: cand.lang_name,
                                                url: cand.url,
                                            });
                                            return;
                                        }
                                        Ok(_) => {
                                            log::write_line("subs", &format!("0 cues parsed for {}", cand.label));
                                        }
                                        Err(e) => {
                                            log::write_line("subs", &format!("download failed ({}): {e}", cand.label));
                                        }
                                    }
                                }
                            });
                        }
                    }
                }
                AsyncMsg::SubtitleLoaded { gen, cues, label, url } => {
                    if gen == self.player_gen {
                        log::write_line("subs", &format!("loaded {} cue(s) for {label}", cues.len()));
                        self.player_cues = cues;
                        self.player_sub_label = label;
                        self.player_sub_active_url = url;
                        self.player_sub_offset_s = 0.0;
                        self.player_sub_syncing = false;
                        self.player_sub_sync_note.clear();
                        if self.settings.sub_auto_sync {
                            self.trigger_auto_sub_sync();
                        }
                    }
                }
                AsyncMsg::SubtitleFailed { gen, reason } => {
                    if gen == self.player_gen {
                        log::write_line("subs", &format!("load failed: {reason}"));
                        self.player_sub_label = "Off".into();
                        self.player_sub_active_url.clear();
                        self.player_sub_syncing = false;
                        self.player_sub_sync_note.clear();
                    }
                }
                AsyncMsg::SubtitleSynced { gen, offset_s } => {
                    if gen == self.player_gen {
                        self.player_sub_syncing = false;
                        if self.settings.sub_auto_sync {
                            if let Some(off) = offset_s {
                                self.player_sub_offset_s = off;
                                self.player_sub_sync_note = if off.abs() < 0.05 {
                                    "In Sync".into()
                                } else {
                                    format!("{off:+.1}s")
                                };
                                log::write_line("subs", &format!("auto-sync offset {off:+.1}s"));
                            } else {
                                self.player_sub_sync_note = "In Sync".into();
                            }
                        }
                    }
                }
                AsyncMsg::SkipSegmentsLoaded { gen, segs } => {
                    if gen == self.player_gen {
                        self.player_skips = segs;
                    }
                }
                AsyncMsg::CachePruned {
                    removed_files,
                    freed_bytes,
                    remaining_bytes,
                } => {
                    self.cache_prune_in_flight = false;
                    self.disk_cache_bytes = remaining_bytes;
                    if removed_files > 0 {
                        log::write_line(
                            "cache",
                            &format!(
                                "auto-pruned {removed_files} file(s), freed {:.1} MB, remaining {:.1} MB",
                                freed_bytes as f64 / (1024.0 * 1024.0),
                                remaining_bytes as f64 / (1024.0 * 1024.0)
                            ),
                        );
                    }
                }
                AsyncMsg::LogsShared(res) => {
                    self.share_logs_status = match res {
                        Ok(url) => url,
                        Err(e) => format!("Failed: {e}"),
                    };
                }
                AsyncMsg::P2pReady { gen, url } => {
                    if gen != self.player_gen {
                        continue;
                    }
                    if let Some(u) = url {
                        self.video.load(&u, 0.0, None);
                        self.video.apply_aspect(self.settings.picture_size as u8);
                    } else if self.screen == Screen::Player {
                        let title = self.player_title.clone();
                        let mt = self.player_media_type.clone();
                        let vid = self.player_video_id.clone();
                        self.stop_player();
                        self.open_streams_drawer(title, mt, vid);
                    }
                }
            }
        }
    }

    fn complete_sign_in(&mut self, sess: Session) {
        let name = sess
            .email
            .split('@')
            .next()
            .unwrap_or("Main")
            .to_string();
        if self.profiles.profiles.len() == 1 && self.profiles.profiles[0].name == "Main" {
            self.profiles.set_main_name(&name);
            self.profiles.save(&self.data_dir);
        }
        stremio::save_session(&self.data_dir, &sess);
        self.session = Some(sess);
        self.login_err.clear();
        self.login_pass.clear();
        self.screen = if self.profiles.should_show_picker() {
            Screen::Profiles
        } else {
            Screen::Home
        };
        self.bootstrap_signed_in();
    }

    pub fn select_profile(&mut self, id: &str) {
        if self.profiles.select(id) {
            self.profiles.save(&self.data_dir);
            self.library = stremio::load_library(&self.profiles.active_library_path(&self.data_dir));
            self.rebuild_cw();
            self.sync_active_profile_library_bg();
            self.screen = Screen::Home;
            self.nav_idx = 3;
            self.nav_focused = false;
        }
    }

    pub fn trigger_auto_sub_sync(&mut self) {
        if self.player_cues.is_empty() || self.player_remote_subs.len() < 2 {
            self.player_sub_syncing = false;
            return;
        }
        self.player_sub_syncing = true;
        self.player_sub_sync_note.clear();
        let target = self.player_cues.clone();
        let active_url = self.player_sub_active_url.clone();
        // Prefer comparing against English or alternate reference subtitles (skipping the active file itself)
        let mut candidates: Vec<RemoteSub> = self
            .player_remote_subs
            .iter()
            .filter(|c| c.url != active_url)
            .cloned()
            .collect();
        candidates.sort_by_key(|c| if c.lang == "eng" { 0 } else { 1 });
        let gen = self.player_gen;
        let tx = self.tx.clone();
        thread::spawn(move || {
            for cand in candidates.iter().take(4) {
                if let Ok(ref_cues) = subtitles::download_and_parse(&cand.url, &cand.lang) {
                    if let Some(off) = subtitles::estimate_sync_offset(&target, &ref_cues) {
                        let _ = tx.send(AsyncMsg::SubtitleSynced {
                            gen,
                            offset_s: Some(off),
                        });
                        return;
                    }
                }
            }
            let _ = tx.send(AsyncMsg::SubtitleSynced { gen, offset_s: None });
        });
    }

    pub fn step_manual_sub_sync(&mut self, delta_s: f64) {
        let next = ((self.player_sub_offset_s + delta_s) * 10.0).round() / 10.0;
        let clamped = next.clamp(-30.0, 30.0);
        self.player_sub_offset_s = if clamped.abs() < 0.05 { 0.0 } else { clamped };
        self.player_sub_sync_note.clear();
    }

    pub fn trigger_share_logs(&mut self) {
        self.share_logs_status = "Uploading…".into();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let _ = tx.send(AsyncMsg::LogsShared(log::share_logs()));
        });
    }

    pub fn do_logout(&mut self) {
        self.stop_hover_trailer();
        self.video.unload();
        self.kill_p2p_helper();
        if let Some(ref s) = self.session {
            let ak = s.auth_key.clone();
            thread::spawn(move || stremio::logout(&ak));
        }
        stremio::clear_session(&self.data_dir);
        self.session = None;
        self.addons.clear();
        self.addons_sync_status.clear();
        self.library.clear();
        self.cw_cards.clear();
        self.home_rows.clear();
        self.detail_cache.clear();
        self.detail_cache_order.clear();
        self.meta_prefetch_inflight.clear();
        self.screen = Screen::Login;
        self.nav_focused = false;
        self.request_link_code();
    }

    fn select_resume_episode(&mut self, detail: &MetaDetail) {
        let Some(li) = self.library.iter().find(|l| l.id == detail.item.id) else {
            return;
        };
        if li.state.video_id.is_empty() {
            return;
        }
        let mut seasons: Vec<i32> = Vec::new();
        for e in &detail.episodes {
            if e.season > 0 && !seasons.contains(&e.season) {
                seasons.push(e.season);
            }
        }
        seasons.sort_unstable();
        if seasons.is_empty() {
            return;
        }
        let ordered: Vec<&nier_core::models::Episode> = seasons
            .iter()
            .flat_map(|&s| detail.episodes.iter().filter(move |e| e.season == s))
            .collect();
        let Some(pos) = ordered.iter().position(|e| e.id == li.state.video_id) else {
            return;
        };
        let target_pos = if li.progress_fraction() > 0.96 && pos + 1 < ordered.len() {
            pos + 1
        } else {
            pos
        };
        let ep = ordered[target_pos];
        if let Some(si) = seasons.iter().position(|&s| s == ep.season) {
            self.detail_season_idx = si;
            let ep_in_s = detail
                .episodes
                .iter()
                .filter(|e| e.season == ep.season)
                .position(|e| e.id == ep.id)
                .unwrap_or(0);
            self.detail_ep_idx = ep_in_s;
        }
    }

    pub fn filtered_library(&self) -> Vec<&LibraryItem> {
        let f = LibFilter::ALL[self.lib_filter_idx.min(LibFilter::ALL.len() - 1)];
        let mut out: Vec<&LibraryItem> = self
            .library
            .iter()
            .filter(|i| !i.removed && !i.temp)
            .filter(|i| match f {
                LibFilter::All => true,
                LibFilter::Movies => i.media_type == "movie",
                LibFilter::Series => i.media_type == "series",
                LibFilter::InProgress => i.is_in_progress(),
                LibFilter::Watched => i.is_watched(),
                LibFilter::Unwatched => !i.is_watched(),
            })
            .collect();
        match self.lib_sort {
            LibSort::Recent => out.sort_by(|a, b| b.ctime.cmp(&a.ctime)),
            LibSort::Watched => out.sort_by(|a, b| b.state.last_watched.cmp(&a.state.last_watched)),
            LibSort::AZ => out.sort_by_key(|a| a.name.to_lowercase()),
            LibSort::Year => out.sort_by(|a, b| b.mtime.cmp(&a.mtime)),
        }
        out
    }

    pub fn cycle_picture_size(&mut self, delta: i8) {
        self.settings.picture_size = if delta >= 0 {
            self.settings.picture_size.next()
        } else {
            self.settings.picture_size.prev()
        };
        self.settings.save(&self.data_dir);
        self.video.apply_aspect(self.settings.picture_size as u8);
    }

    pub fn focus_nav_bar(&mut self) {
        self.nav_idx = match self.screen {
            Screen::Settings => 0,
            Screen::Search => 1,
            Screen::Discover => 2,
            Screen::Home => 3,
            Screen::Library => 4,
            _ => self.nav_idx,
        };
        self.nav_focused = true;
    }

    /// True when keyboard typing (`WM_CHAR`, `Backspace`, `Enter`, `Ctrl+V`) should route directly
    /// into the active text box instead of acting as navigation shortcuts.
    pub fn wants_direct_text_input(&self) -> bool {
        if !self.env.caps.direct_text_input {
            return false;
        }
        match self.screen {
            Screen::Login => {
                self.login_editing || (self.text_input_focused && self.login_zone <= 1)
            }
            Screen::Search => {
                self.text_input_focused && !self.nav_focused && self.search_zone != 3
            }
            Screen::Profiles => {
                matches!(self.profile_modal, ProfileModal::Add | ProfileModal::Rename { .. })
                    && self.text_input_focused
            }
            _ => false,
        }
    }

    pub fn apply_profile_avatar_file(&mut self, profile_id: &str, path: &std::path::Path) -> bool {
        if self.profiles.set_avatar_from_file(profile_id, path, &self.data_dir) {
            self.profiles.save(&self.data_dir);
            self.profile_modal = ProfileModal::None;
            true
        } else {
            false
        }
    }

    pub fn reload_active_profile_library(&mut self) {
        self.library = stremio::load_library(&self.profiles.active_library_path(&self.data_dir));
        self.rebuild_cw();
        self.sync_active_profile_library_bg();
    }

    pub fn switch_nav_tab(&mut self, idx: usize) {
        self.on_navigation_activity();
        self.nav_idx = idx;
        self.nav_focused = false;
        self.disc_open_menu = None;
        self.lib_sort_open = false;
        self.lib_action_menu = false;
        self.home_cw_menu = false;
        self.hover_hit = None;
        self.return_stack.clear();
        self.screen = match idx {
            0 => Screen::Settings,
            1 => Screen::Search,
            2 => Screen::Discover,
            3 => Screen::Home,
            _ => Screen::Library,
        };
        if self.screen == Screen::Settings {
            self.addons_sync_status.clear();
            self.prune_cache_bg();
        }
        self.text_input_focused =
            self.screen == Screen::Search && self.env.caps.direct_text_input;
    }

    pub fn format_drop_day_short(&self, id: &str) -> String {
        self.ongoing_map
            .get(id)
            .filter(|o| o.ongoing)
            .map(|o| o.drop_day_short.clone())
            .unwrap_or_default()
    }

    pub fn format_time(sec: f64) -> String {
        let total = sec.max(0.0) as u64;
        let h = total / 3600;
        let m = (total % 3600) / 60;
        let s = total % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }

    pub fn picture_size_code(p: PictureSize) -> u8 {
        p as u8
    }

    pub fn record_hit(&self, x: f32, y: f32, w: f32, h: f32, action: HitAction) {
        self.hits.borrow_mut().push(HitZone { x, y, w, h, action });
    }
}
