//! Unified Mouse & Touch hit-testing across all 11 screens (shared by Windows & Android).
//! Widgets record their exact logical 1920x1080 bounds during rendering so pointer/touch
//! targets never drift from visual geometry.

use crate::screens;
use crate::state::{App, PlayerMenu, Screen};
use nier_gfx::textures::TextureCache;
use nier_platform::input::{PointerButton, RemoteKey};
use nier_platform::video::VideoState;
use std::time::{Duration, Instant};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum HitAction {
    NavTab(usize),
    Profile(usize),
    ProfileAdd,
    CompactKb(usize),
    LoginZone(usize),
    HomeCard(usize),
    HomeDismiss,
    DiscoverFilter(usize),
    DiscoverCard(usize),
    DiscoverMenuItem(usize),
    LibraryFilter(usize),
    LibrarySortBtn,
    LibraryCard(usize),
    LibrarySortItem(usize),
    LibraryActionItem(usize),
    SearchSug(usize),
    SearchKb(usize),
    SearchAct(usize),
    SearchCard(usize),
    DetailBtn(usize),
    DetailSeason(usize),
    DetailEpisode(usize),
    OtherShowCard(usize),
    StreamsTab(usize),
    StreamsRow(usize),
    PlayerSkip,
    PlayerTimeline,
    PlayerCtrl(usize),
    PlayerMenuItem(usize),
    PlayerMenuBack,
    SettingRow(usize),
    Back,
}

#[derive(Debug, Copy, Clone)]
pub struct HitZone {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub action: HitAction,
}

impl HitZone {
    #[inline]
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && px <= self.x + self.w && py >= self.y && py <= self.y + self.h
    }
}

pub fn hit_test(app: &App, x: f32, y: f32) -> Option<HitAction> {
    let hits = app.hits.borrow();
    hits.iter()
        .rev()
        .find(|z| z.contains(x, y))
        .map(|z| z.action)
}

/// Applies hover focus without activating (desktop mouse UX).
pub fn handle_pointer_move(app: &mut App, x: f32, y: f32) {
    if app.screen == Screen::Player {
        // Wake OSD smoothly on mouse movement over the player window.
        app.player_osd_until = Instant::now() + Duration::from_secs(4);
        if app.player_scrubbing {
            scrub_player_to_x(app, x);
            return;
        }
    }

    let Some(action) = hit_test(app, x, y) else {
        return;
    };
    focus_action(app, action);
}

pub fn handle_pointer_down(
    app: &mut App,
    x: f32,
    y: f32,
    button: PointerButton,
    tex: &mut TextureCache,
) {
    if button == PointerButton::Secondary {
        crate::dispatch_key(app, RemoteKey::Back, tex);
        return;
    }

    if app.screen == Screen::Player && app.player_menu == PlayerMenu::None {
        if let Some(HitAction::PlayerTimeline) = hit_test(app, x, y) {
            app.player_scrubbing = true;
            app.player_controls_focused = false;
            app.player_osd_until = Instant::now() + Duration::from_secs(5);
            scrub_player_to_x(app, x);
            return;
        }
    }

    activate_at(app, x, y, tex);
}

pub fn handle_pointer_up(app: &mut App, _x: f32, _y: f32, button: PointerButton) {
    if button == PointerButton::Primary {
        app.player_scrubbing = false;
    }
}

pub fn handle_touch_tap(app: &mut App, x: f32, y: f32, tex: &mut TextureCache) {
    if app.screen == Screen::Player && app.player_menu == PlayerMenu::None {
        if let Some(HitAction::PlayerTimeline) = hit_test(app, x, y) {
            app.player_controls_focused = false;
            app.player_osd_until = Instant::now() + Duration::from_secs(5);
            scrub_player_to_x(app, x);
            return;
        }
    }
    activate_at(app, x, y, tex);
}

pub fn handle_touch_long_press(app: &mut App, x: f32, y: f32, tex: &mut TextureCache) {
    if let Some(action) = hit_test(app, x, y) {
        focus_action(app, action);
    }
    crate::dispatch_key(app, RemoteKey::OkHold, tex);
}

pub fn handle_touch_drag(
    app: &mut App,
    x: f32,
    y: f32,
    dx: f32,
    dy: f32,
    finished: bool,
    tex: &mut TextureCache,
) {
    if app.screen == Screen::Player && app.player_menu == PlayerMenu::None {
        if app.player_scrubbing || matches!(hit_test(app, x, y), Some(HitAction::PlayerTimeline)) {
            app.player_scrubbing = !finished;
            app.player_controls_focused = false;
            app.player_osd_until = Instant::now() + Duration::from_secs(5);
            scrub_player_to_x(app, x);
            return;
        }
    }
    if finished {
        app.player_scrubbing = false;
        if dx.abs() > 48.0 || dy.abs() > 48.0 {
            if dx.abs() >= dy.abs() {
                let key = if dx > 0.0 { RemoteKey::Left } else { RemoteKey::Right };
                crate::dispatch_key(app, key, tex);
            } else {
                let key = if dy > 0.0 { RemoteKey::Up } else { RemoteKey::Down };
                crate::dispatch_key(app, key, tex);
            }
        }
    }
}

fn scrub_player_to_x(app: &mut App, x: f32) {
    let snap = app.video.snapshot();
    if snap.duration_s <= 0.0 {
        return;
    }
    let frac = ((x - 56.0) / 1808.0).clamp(0.0, 1.0) as f64;
    let target = frac * snap.duration_s;
    app.video.seek_immediate(target);
}

fn focus_action(app: &mut App, action: HitAction) {
    match action {
        HitAction::NavTab(i) => {
            app.nav_focused = true;
            app.nav_idx = i.min(4);
        }
        HitAction::Profile(i) => {
            app.prof_idx = i;
        }
        HitAction::ProfileAdd => {
            app.prof_idx = app.profiles.profiles.len();
        }
        HitAction::CompactKb(i) => {
            if app.screen == Screen::Profiles {
                app.profile_kb_idx = i;
            } else if app.screen == Screen::Login {
                app.login_kb_idx = i;
            }
        }
        HitAction::LoginZone(z) => {
            app.login_zone = z.min(2);
        }
        HitAction::HomeCard(ci) => {
            app.nav_focused = false;
            if app.home_col_idx != ci {
                app.on_navigation_activity();
                app.home_col_idx = ci;
            }
        }
        HitAction::HomeDismiss => {}
        HitAction::DiscoverFilter(col) => {
            app.nav_focused = false;
            app.disc_zone = 0;
            app.disc_filter_col = col.min(2);
        }
        HitAction::DiscoverCard(idx) => {
            app.nav_focused = false;
            app.disc_zone = 1;
            app.disc_grid_idx = idx;
        }
        HitAction::DiscoverMenuItem(idx) => {
            app.disc_menu_idx = idx;
        }
        HitAction::LibraryFilter(i) => {
            app.nav_focused = false;
            app.lib_zone = 0;
            app.lib_bar_focus = i;
        }
        HitAction::LibrarySortBtn => {
            app.nav_focused = false;
            app.lib_zone = 0;
            app.lib_bar_focus = crate::state::LibFilter::ALL.len();
        }
        HitAction::LibraryCard(idx) => {
            app.nav_focused = false;
            app.lib_zone = 1;
            app.lib_grid_idx = idx;
        }
        HitAction::LibrarySortItem(idx) => {
            app.lib_sort_menu_idx = idx;
        }
        HitAction::LibraryActionItem(idx) => {
            app.lib_action_idx = idx.min(1);
        }
        HitAction::SearchSug(i) => {
            app.nav_focused = false;
            app.search_zone = 0;
            app.search_sug_idx = i;
        }
        HitAction::SearchKb(i) => {
            app.nav_focused = false;
            app.search_zone = 1;
            app.search_kb_idx = i;
        }
        HitAction::SearchAct(i) => {
            app.nav_focused = false;
            app.search_zone = 2;
            app.search_act_idx = i;
        }
        HitAction::SearchCard(idx) => {
            app.nav_focused = false;
            app.search_zone = 3;
            app.search_grid_idx = idx;
        }
        HitAction::DetailBtn(i) => {
            app.detail_zone = 0;
            app.detail_btn_idx = i.min(3);
        }
        HitAction::DetailSeason(si) => {
            app.detail_zone = 1;
            if app.detail_season_idx != si {
                app.detail_season_idx = si;
                app.detail_ep_idx = 0;
            }
        }
        HitAction::DetailEpisode(ei) => {
            app.detail_zone = 2;
            app.detail_ep_idx = ei;
        }
        HitAction::OtherShowCard(idx) => {
            app.other_shows_idx = idx;
        }
        HitAction::StreamsTab(i) => {
            app.streams_zone = 0;
            app.streams_addon_idx = i;
        }
        HitAction::StreamsRow(idx) => {
            app.streams_zone = 1;
            app.streams_row_idx = idx;
        }
        HitAction::PlayerSkip => {}
        HitAction::PlayerTimeline => {
            app.player_controls_focused = false;
        }
        HitAction::PlayerCtrl(i) => {
            app.player_controls_focused = true;
            app.player_osd_focus = i;
        }
        HitAction::PlayerMenuItem(idx) => {
            app.player_menu_idx = idx;
        }
        HitAction::PlayerMenuBack => {}
        HitAction::SettingRow(i) => {
            app.nav_focused = false;
            app.set_idx = i.min(12);
        }
        HitAction::Back => {}
    }
}

fn activate_at(app: &mut App, x: f32, y: f32, tex: &mut TextureCache) {
    let hit = hit_test(app, x, y);

    // Handle clicking outside popups/dropdowns/player video area cleanly.
    let Some(action) = hit else {
        if app.screen == Screen::Discover && app.disc_open_menu.is_some() {
            app.disc_open_menu = None;
        } else if app.screen == Screen::Library && (app.lib_sort_open || app.lib_action_menu) {
            app.lib_sort_open = false;
            app.lib_action_menu = false;
        } else if app.screen == Screen::Home && app.home_cw_menu {
            app.home_cw_menu = false;
        } else if app.screen == Screen::Player {
            if app.player_menu != PlayerMenu::None {
                app.player_menu = PlayerMenu::None;
                app.player_sub_lang_group = None;
            } else {
                let snap = app.video.snapshot();
                let osd_up = Instant::now() < app.player_osd_until
                    || matches!(snap.state, VideoState::Loading | VideoState::Buffering | VideoState::Paused);
                if osd_up {
                    app.video.toggle_pause();
                    app.player_osd_until = Instant::now() + Duration::from_secs(4);
                } else {
                    app.player_osd_until = Instant::now() + Duration::from_secs(4);
                }
            }
        }
        return;
    };

    match action {
        HitAction::Back => {
            crate::dispatch_key(app, RemoteKey::Back, tex);
        }
        HitAction::PlayerMenuBack => {
            crate::dispatch_key(app, RemoteKey::Back, tex);
        }
        HitAction::NavTab(i) => {
            tex.bump_generation();
            app.switch_nav_tab(i);
        }
        HitAction::DetailSeason(si) => {
            app.detail_zone = 1;
            app.detail_season_idx = si;
            app.detail_ep_idx = 0;
        }
        HitAction::StreamsTab(i) => {
            app.streams_zone = 0;
            app.streams_addon_idx = i;
            app.streams_row_idx = 0;
        }
        HitAction::PlayerSkip => {
            app.execute_active_skip();
        }
        HitAction::PlayerCtrl(i) => {
            if let Some(active) = app.player_active_skip.take() {
                if !app.player_dismissed_skips.contains(&active.idx) {
                    app.player_dismissed_skips.push(active.idx);
                }
            }
            app.player_controls_focused = true;
            app.player_osd_focus = i;
            app.player_osd_until = Instant::now() + Duration::from_secs(6);
            screens::player::handle_player_key(app, RemoteKey::Ok);
        }
        HitAction::LoginZone(z) if z <= 1 && app.env.caps.direct_text_input => {
            // On Windows/Android with physical/IME keyboard, clicking Email or Password focuses
            // the field directly without forcing the TV D-pad modal keyboard!
            app.login_zone = z;
            app.login_editing = false;
        }
        other => {
            focus_action(app, other);
            crate::dispatch_key(app, RemoteKey::Ok, tex);
        }
    }
}
