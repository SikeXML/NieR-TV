//! Unified Mouse & Touch hit-testing across all 11 screens (shared by Windows & Android).
//! Widgets record their exact logical 1920x1080 bounds during rendering so pointer/touch
//! targets never drift from visual geometry.
//!
//! Desktop pointer rules:
//! - Hovering NEVER steals active text-input focus or mutates scroll-driving indices
//!   (prevents runaway auto-scrolling and Login/Search focus loss).
//! - Clicking a text box explicitly locks `text_input_focused = true` with a visible caret.
//! - Clicking outside any open popup/dropdown/modal (`PopupBackdrop`) dismisses it cleanly
//!   without activating widgets behind it.
//! - Right-clicking an `OkHold`-capable item (CW card, Library card, Detail Play/Episode)
//!   opens its context action / Streams drawer on desktop; right-clicking elsewhere acts as Back.

use crate::screens;
use crate::state::{App, PlayerMenu, PointerHold, ProfileModal, Screen};
use nier_gfx::textures::TextureCache;
use nier_platform::input::{OkHoldTracker, PointerButton, RemoteKey};
use nier_platform::video::VideoState;
use std::time::{Duration, Instant};

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum PointerCursor {
    Arrow,
    Hand,
    IBeam,
}

#[derive(Debug, Copy, Clone, PartialEq, Eq)]
pub enum HitAction {
    PopupBackdrop,
    PopupBody,
    NavTab(usize),
    Profile(usize),
    ProfileAdd,
    ProfileInput,
    ProfileMenuItem(usize),
    ProfilePfpItem(usize),
    ProfilePfpBrowse,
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
    SearchInput,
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
    PlayerSubSyncStep(i8),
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

/// Cursor style for desktop platforms based on the widget currently beneath the pointer.
pub fn pointer_cursor_kind(app: &App) -> PointerCursor {
    match app.hover_hit {
        Some(HitAction::LoginZone(0 | 1) | HitAction::SearchInput | HitAction::ProfileInput) => {
            PointerCursor::IBeam
        }
        Some(HitAction::PopupBackdrop | HitAction::PopupBody) | None => PointerCursor::Arrow,
        Some(_) => PointerCursor::Hand,
    }
}

/// Tracks hover hit for desktop cursor feedback & Player OSD/scrubbing without mutating
/// active text-input focus or scroll-driving indices.
pub fn handle_pointer_move(app: &mut App, x: f32, y: f32) {
    app.pointer_y = y;
    if let Some(hold) = app.pointer_hold {
        let dx = x - hold.start_x;
        let dy = y - hold.start_y;
        if dx * dx + dy * dy > 24.0 * 24.0 {
            app.pointer_hold = None;
        }
    }
    if app.screen == Screen::Player {
        app.player_osd_until = Instant::now() + Duration::from_secs(4);
        if app.player_scrubbing {
            scrub_player_to_x(app, x, false);
            return;
        }
    }
    app.hover_hit = hit_test(app, x, y);
}

/// Polls an active left-button hold (>= 450ms) and dispatches `RemoteKey::OkHold` cleanly.
pub fn tick_pointer_hold(app: &mut App, tex: &mut TextureCache) {
    let should_fire = match app.pointer_hold {
        Some(h) if !h.fired && h.started_at.elapsed().as_millis() >= OkHoldTracker::HOLD_MS as u128 => {
            Some(h.action)
        }
        _ => None,
    };
    if let Some(action) = should_fire {
        if let Some(ref mut h) = app.pointer_hold {
            h.fired = true;
        }
        focus_action(app, action);
        crate::dispatch_key(app, RemoteKey::OkHold, tex);
    }
}

pub fn handle_pointer_down(
    app: &mut App,
    x: f32,
    y: f32,
    button: PointerButton,
    tex: &mut TextureCache,
) {
    app.pointer_y = y;
    app.pointer_hold = None;
    app.hover_hit = hit_test(app, x, y);

    if button == PointerButton::Secondary {
        if dismiss_open_popup(app) {
            return;
        }
        if let Some(action) = app.hover_hit {
            if supports_desktop_context_hold(app, action) {
                focus_action(app, action);
                crate::dispatch_key(app, RemoteKey::OkHold, tex);
                return;
            }
        }
        if app.text_input_focused {
            app.text_input_focused = false;
            return;
        }
        crate::dispatch_key(app, RemoteKey::Back, tex);
        return;
    }

    if app.screen == Screen::Player && app.player_menu == PlayerMenu::None {
        if let Some(HitAction::PlayerTimeline) = hit_test(app, x, y) {
            app.player_scrubbing = true;
            app.player_controls_focused = false;
            app.player_osd_until = Instant::now() + Duration::from_secs(5);
            scrub_player_to_x(app, x, true);
            return;
        }
    }

    // Hold-capable cards (Profiles, CW, Library, Detail Play/Episode) support true hold-click (>= 450ms)
    // while firing normal tap immediately on release (< 450ms).
    if let Some(action) = app.hover_hit {
        if supports_desktop_context_hold(app, action) {
            focus_action(app, action);
            app.pointer_hold = Some(PointerHold {
                action,
                start_x: x,
                start_y: y,
                started_at: Instant::now(),
                fired: false,
            });
            return;
        }
    }

    activate_at(app, x, y, tex);
}

pub fn handle_pointer_up(
    app: &mut App,
    _x: f32,
    _y: f32,
    button: PointerButton,
    tex: &mut TextureCache,
) {
    if button == PointerButton::Primary {
        app.player_scrubbing = false;
        if let Some(hold) = app.pointer_hold.take() {
            if !hold.fired {
                activate_action(app, hold.action, tex);
            }
        }
    }
}

pub fn handle_touch_tap(app: &mut App, x: f32, y: f32, tex: &mut TextureCache) {
    app.pointer_y = y;
    if app.screen == Screen::Player && app.player_menu == PlayerMenu::None {
        if let Some(HitAction::PlayerTimeline) = hit_test(app, x, y) {
            app.player_controls_focused = false;
            app.player_osd_until = Instant::now() + Duration::from_secs(5);
            scrub_player_to_x(app, x, true);
            return;
        }
    }
    activate_at(app, x, y, tex);
}

pub fn handle_touch_long_press(app: &mut App, x: f32, y: f32, tex: &mut TextureCache) {
    if let Some(action) = hit_test(app, x, y) {
        if !matches!(action, HitAction::PopupBackdrop | HitAction::PopupBody) {
            focus_action(app, action);
        }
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
    app.pointer_y = y;
    if app.screen == Screen::Player && app.player_menu == PlayerMenu::None {
        if app.player_scrubbing || matches!(hit_test(app, x, y), Some(HitAction::PlayerTimeline)) {
            app.player_scrubbing = !finished;
            app.player_controls_focused = false;
            app.player_osd_until = Instant::now() + Duration::from_secs(5);
            scrub_player_to_x(app, x, finished);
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

fn scrub_player_to_x(app: &mut App, x: f32, immediate: bool) {
    let snap = app.video.snapshot();
    if snap.duration_s <= 0.0 {
        return;
    }
    let frac = ((x - 56.0) / 1808.0).clamp(0.0, 1.0) as f64;
    let target = frac * snap.duration_s;
    if immediate {
        app.video.seek_immediate(target);
    } else {
        app.video.seek_debounced(target);
    }
}

fn supports_desktop_context_hold(app: &App, action: HitAction) -> bool {
    match action {
        HitAction::Profile(_) => app.profile_modal == ProfileModal::None,
        HitAction::HomeCard(_) => app.home_row_idx == 0 && !app.cw_cards.is_empty(),
        HitAction::LibraryCard(_) => true,
        HitAction::DetailBtn(0) | HitAction::DetailEpisode(_) => true,
        _ => false,
    }
}

fn dismiss_open_popup(app: &mut App) -> bool {
    if app.screen == Screen::Discover && app.disc_open_menu.is_some() {
        app.disc_open_menu = None;
        return true;
    }
    if app.screen == Screen::Library && (app.lib_sort_open || app.lib_action_menu) {
        app.lib_sort_open = false;
        app.lib_action_menu = false;
        return true;
    }
    if app.screen == Screen::Home && app.home_cw_menu {
        app.home_cw_menu = false;
        return true;
    }
    if app.screen == Screen::Player && app.player_menu != PlayerMenu::None {
        app.player_menu = PlayerMenu::None;
        app.player_sub_lang_group = None;
        return true;
    }
    if app.screen == Screen::Profiles && app.profile_modal != ProfileModal::None {
        app.profile_modal = ProfileModal::None;
        app.profile_name_buf.clear();
        app.text_input_focused = false;
        return true;
    }
    if app.screen == Screen::Login && app.login_editing {
        app.login_editing = false;
        return true;
    }
    false
}

fn focus_action(app: &mut App, action: HitAction) {
    match action {
        HitAction::PopupBackdrop | HitAction::PopupBody => {}
        HitAction::NavTab(i) => {
            app.nav_focused = true;
            app.nav_idx = i.min(4);
            app.text_input_focused = false;
        }
        HitAction::Profile(i) => {
            app.prof_idx = i;
        }
        HitAction::ProfileAdd => {
            app.prof_idx = app.profiles.profiles.len();
        }
        HitAction::ProfileInput => {
            app.text_input_focused = true;
        }
        HitAction::ProfileMenuItem(i) => {
            if let ProfileModal::Menu { ref mut sel, .. } = app.profile_modal {
                *sel = i;
            }
        }
        HitAction::ProfilePfpItem(i) => {
            if let ProfileModal::ChoosePfp { ref mut sel, .. } = app.profile_modal {
                *sel = i;
            }
        }
        HitAction::ProfilePfpBrowse => {
            if let ProfileModal::ChoosePfp { ref mut sel, .. } = app.profile_modal {
                *sel = nier_core::profiles::AVATAR_PRESETS.len();
            }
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
            app.on_navigation_activity();
            app.nav_focused = false;
            app.disc_zone = 0;
            app.disc_filter_col = col.min(2);
        }
        HitAction::DiscoverCard(idx) => {
            app.nav_focused = false;
            app.disc_zone = 1;
            if app.disc_grid_idx != idx {
                app.on_navigation_activity();
                app.disc_grid_idx = idx;
            }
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
        HitAction::SearchInput => {
            app.nav_focused = false;
            app.search_zone = 1;
            app.text_input_focused = true;
        }
        HitAction::SearchSug(i) => {
            app.nav_focused = false;
            app.text_input_focused = false;
            app.search_zone = 0;
            app.search_sug_idx = i;
        }
        HitAction::SearchKb(i) => {
            app.nav_focused = false;
            app.text_input_focused = true;
            app.search_zone = 1;
            app.search_kb_idx = i;
        }
        HitAction::SearchAct(i) => {
            app.nav_focused = false;
            app.text_input_focused = true;
            app.search_zone = 2;
            app.search_act_idx = i;
        }
        HitAction::SearchCard(idx) => {
            app.nav_focused = false;
            app.text_input_focused = false;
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
            app.streams_row_idx = 0;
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
        HitAction::PlayerSubSyncStep(_) => {}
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

    let Some(action) = hit else {
        // Clicking empty space blurs active text boxes and dismisses popups / toggles Player OSD.
        app.text_input_focused = false;
        if dismiss_open_popup(app) {
            return;
        }
        if app.screen == Screen::Player {
            let snap = app.video.snapshot();
            let osd_up = Instant::now() < app.player_osd_until
                || matches!(snap.state, VideoState::Loading | VideoState::Buffering | VideoState::Paused);
            if osd_up {
                app.video.toggle_pause();
            }
            app.player_osd_until = Instant::now() + Duration::from_secs(4);
        }
        return;
    };

    activate_action(app, action, tex);
}

fn activate_action(app: &mut App, action: HitAction, tex: &mut TextureCache) {
    match action {
        HitAction::PopupBackdrop => {
            dismiss_open_popup(app);
        }
        HitAction::PopupBody => {}
        HitAction::Back | HitAction::PlayerMenuBack => {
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
        HitAction::PlayerSubSyncStep(dir) => {
            app.player_menu_idx = 2;
            app.step_manual_sub_sync(if dir > 0 { 0.2 } else { -0.2 });
        }
        HitAction::PlayerCtrl(i) => {
            if let Some(active) = app.player_active_skip.take() {
                if !app.player_dismissed_skips.contains(&active.idx) {
                    app.player_dismissed_skips.push(active.idx);
                }
            }
            app.player_menu = PlayerMenu::None;
            app.player_sub_lang_group = None;
            app.player_controls_focused = true;
            app.player_osd_focus = i;
            app.player_osd_until = Instant::now() + Duration::from_secs(6);
            screens::player::handle_player_key(app, RemoteKey::Ok);
        }
        HitAction::LoginZone(z) if z <= 1 && app.env.caps.direct_text_input => {
            // Explicitly select Email or Password for direct physical/IME typing.
            app.login_zone = z;
            app.login_editing = false;
            app.text_input_focused = true;
        }
        HitAction::LoginZone(2) => {
            app.login_zone = 2;
            app.login_editing = false;
            app.text_input_focused = false;
            app.submit_email_login();
        }
        HitAction::SearchInput => {
            app.nav_focused = false;
            app.search_zone = 1;
            app.text_input_focused = true;
        }
        HitAction::ProfileInput => {
            app.text_input_focused = true;
        }
        HitAction::ProfileAdd => {
            app.prof_idx = app.profiles.profiles.len();
            crate::dispatch_key(app, RemoteKey::Ok, tex);
            if app.profile_modal == ProfileModal::Add && app.env.caps.direct_text_input {
                app.text_input_focused = true;
            }
        }
        other => {
            focus_action(app, other);
            crate::dispatch_key(app, RemoteKey::Ok, tex);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use nier_platform::env::{PlatformCaps, PlatformEnv, PlatformKind};
    use nier_platform::input::InputEvent;
    use nier_platform::video::NullVideoBackend;

    fn make_desktop_app() -> (App, TextureCache) {
        let dir = std::env::temp_dir().join(format!("nier_ptr_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(&dir);
        let env = PlatformEnv {
            kind: PlatformKind::Windows,
            asset_dir: dir.clone(),
            data_dir: dir.clone(),
            cache_dir: dir.clone(),
            device_name: "TestPC".into(),
            platform_label: "Windows x64".into(),
            drawable_w: 1920,
            drawable_h: 1080,
            dpi_scale: 1.0,
            caps: PlatformCaps::windows(),
        };
        let tex = TextureCache::new(dir, 1024 * 1024, 1024 * 1024);
        let app = App::new(env, Box::new(NullVideoBackend::default()));
        (app, tex)
    }

    #[test]
    fn login_click_locks_text_focus_and_hover_never_steals_it() {
        let (mut app, mut tex) = make_desktop_app();
        app.screen = Screen::Login;
        app.text_input_focused = false;
        app.login_zone = 0;
        app.record_hit(880.0, 374.0, 520.0, 58.0, HitAction::LoginZone(0));
        app.record_hit(880.0, 450.0, 520.0, 58.0, HitAction::LoginZone(1));
        app.record_hit(880.0, 536.0, 200.0, 54.0, HitAction::LoginZone(2));

        // Hovering Password before clicking must NOT enable typing or change login_zone.
        crate::handle_event(&mut app, InputEvent::PointerMove { x: 920.0, y: 470.0 }, &mut tex);
        assert_eq!(app.login_zone, 0);
        assert!(!app.wants_direct_text_input());
        assert_eq!(pointer_cursor_kind(&app), PointerCursor::IBeam);

        // Clicking Email locks text focus on Email.
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 920.0, y: 400.0, button: PointerButton::Primary },
            &mut tex,
        );
        assert_eq!(app.login_zone, 0);
        assert!(app.wants_direct_text_input());

        // Moving mouse over Password and Sign In MUST NOT steal focus away from Email!
        crate::handle_event(&mut app, InputEvent::PointerMove { x: 920.0, y: 470.0 }, &mut tex);
        crate::handle_event(&mut app, InputEvent::PointerMove { x: 920.0, y: 555.0 }, &mut tex);
        assert_eq!(app.login_zone, 0);
        assert!(app.wants_direct_text_input());

        crate::handle_event(&mut app, InputEvent::TextChar('a'), &mut tex);
        assert_eq!(app.login_email, "a");

        // Tab moves cleanly from Email -> Password and keeps text focus active.
        crate::handle_event(&mut app, InputEvent::TextTab { reverse: false }, &mut tex);
        assert_eq!(app.login_zone, 1);
        assert!(app.wants_direct_text_input());
        crate::handle_event(&mut app, InputEvent::TextChar('p'), &mut tex);
        assert_eq!(app.login_pass, "p");

        // Clicking empty space blurs cleanly without closing the desktop app.
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 40.0, y: 40.0, button: PointerButton::Primary },
            &mut tex,
        );
        assert!(!app.wants_direct_text_input());
        assert!(app.running);
    }

    #[test]
    fn popup_backdrop_dismisses_modal_without_clicking_cards_behind_it() {
        let (mut app, mut tex) = make_desktop_app();
        app.screen = Screen::Library;
        app.lib_action_menu = true;
        app.record_hit(56.0, 220.0, 220.0, 320.0, HitAction::LibraryCard(0));
        app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
        app.record_hit(720.0, 400.0, 480.0, 210.0, HitAction::PopupBody);

        // Clicking over the background card area hits PopupBackdrop and cleanly closes the menu.
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 120.0, y: 300.0, button: PointerButton::Primary },
            &mut tex,
        );
        assert!(!app.lib_action_menu);
    }

    #[test]
    fn search_input_click_enables_typing_and_card_focus_blurs_text_mode() {
        let (mut app, mut tex) = make_desktop_app();
        app.switch_nav_tab(1);
        assert!(app.wants_direct_text_input());

        app.record_hit(56.0, 100.0, 480.0, 54.0, HitAction::SearchInput);
        app.record_hit(600.0, 160.0, 260.0, 380.0, HitAction::SearchCard(0));

        // Clicking outside blurs Search input.
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 10.0, y: 10.0, button: PointerButton::Primary },
            &mut tex,
        );
        assert!(!app.wants_direct_text_input());

        // Clicking Search box re-focuses it.
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 150.0, y: 125.0, button: PointerButton::Primary },
            &mut tex,
        );
        assert!(app.wants_direct_text_input());
        crate::handle_event(&mut app, InputEvent::TextChar('d'), &mut tex);
        assert_eq!(app.search_query, "d");
    }

    #[test]
    fn profile_hold_click_menu_respects_primary_vs_normal_options() {
        let (mut app, mut tex) = make_desktop_app();
        app.screen = Screen::Profiles;
        let second_id = app.profiles.add_local_profile("Guest").unwrap().id.clone();
        app.record_hit(600.0, 370.0, 220.0, 230.0, HitAction::Profile(0));
        app.record_hit(848.0, 370.0, 220.0, 230.0, HitAction::Profile(1));

        // 1. Hold left-click on Primary profile (index 0) -> opens menu
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 650.0, y: 420.0, button: PointerButton::Primary },
            &mut tex,
        );
        assert!(app.pointer_hold.is_some());
        if let Some(ref mut h) = app.pointer_hold {
            h.started_at = Instant::now() - Duration::from_millis(500);
        }
        tick_pointer_hold(&mut app, &mut tex);
        assert_eq!(app.profile_modal, ProfileModal::Menu { profile_idx: 0, sel: 0 });
        // Primary profile has only 2 options (Rename=0, Choose PFP=1); Down clamps at 1
        crate::dispatch_key(&mut app, RemoteKey::Down, &mut tex);
        crate::dispatch_key(&mut app, RemoteKey::Down, &mut tex);
        assert_eq!(app.profile_modal, ProfileModal::Menu { profile_idx: 0, sel: 1 });
        // Dismiss cleanly
        crate::dispatch_key(&mut app, RemoteKey::Back, &mut tex);
        assert_eq!(app.profile_modal, ProfileModal::None);

        // 2. Hold left-click on Normal profile (index 1) -> all 4 options available
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 900.0, y: 420.0, button: PointerButton::Primary },
            &mut tex,
        );
        if let Some(ref mut h) = app.pointer_hold {
            h.started_at = Instant::now() - Duration::from_millis(500);
        }
        tick_pointer_hold(&mut app, &mut tex);
        assert_eq!(app.profile_modal, ProfileModal::Menu { profile_idx: 1, sel: 0 });
        // Down twice -> index 2 (Make Primary), OK promotes Guest to primary at index 0
        crate::dispatch_key(&mut app, RemoteKey::Down, &mut tex);
        crate::dispatch_key(&mut app, RemoteKey::Down, &mut tex);
        crate::dispatch_key(&mut app, RemoteKey::Ok, &mut tex);
        assert_eq!(app.profile_modal, ProfileModal::None);
        assert_eq!(app.profiles.profiles[0].id, second_id);
        assert!(app.profiles.profiles[0].is_main);

        // 3. Old primary is now normal at index 1 -> Delete Profile (index 3) removes it!
        crate::handle_event(
            &mut app,
            InputEvent::PointerDown { x: 900.0, y: 420.0, button: PointerButton::Secondary },
            &mut tex,
        );
        assert_eq!(app.profile_modal, ProfileModal::Menu { profile_idx: 1, sel: 0 });
        for _ in 0..3 {
            crate::dispatch_key(&mut app, RemoteKey::Down, &mut tex);
        }
        assert_eq!(app.profile_modal, ProfileModal::Menu { profile_idx: 1, sel: 3 });
        crate::dispatch_key(&mut app, RemoteKey::Ok, &mut tex);
        assert_eq!(app.profiles.profiles.len(), 1);
        assert_eq!(app.profiles.profiles[0].id, second_id);
    }

    #[test]
    fn instant_detail_cache_discover_pagination_and_addon_feedback() {
        use crate::state::AsyncMsg;
        use nier_core::models::{Addon, Episode, MediaItem, MetaDetail};
        use nier_core::ongoing::OngoingInfo;

        let (mut app, mut tex) = make_desktop_app();

        // 1. Pre-cached MetaDetail opens instantaneously (0ms) with episodes already populated!
        let show = MediaItem {
            id: "tt0903747".into(),
            media_type: "series".into(),
            name: "Breaking Bad".into(),
            ..Default::default()
        };
        let detail = MetaDetail {
            item: show.clone(),
            episodes: vec![
                Episode {
                    id: "tt0903747:1:1".into(),
                    title: "Pilot".into(),
                    season: 1,
                    episode: 1,
                    ..Default::default()
                },
                Episode {
                    id: "tt0903747:1:2".into(),
                    title: "Cat's in the Bag...".into(),
                    season: 1,
                    episode: 2,
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let _ = app.tx.send(AsyncMsg::MetaPrefetched {
            detail,
            orig_lang: "eng".into(),
            ongoing: OngoingInfo::default(),
        });
        app.pump_async(&mut tex);
        app.open_detail(show);
        let meta = app.detail_meta.as_ref().expect("episodes must be ready on frame 1");
        assert_eq!(meta.episodes.len(), 2);
        assert_eq!(app.detail_orig_lang, "eng");

        // 2. Discover infinite pagination deduplicates new pages and stops when 0 new items arrive.
        let gen = app.disc_gen;
        let page1: Vec<MediaItem> = (0..14)
            .map(|i| MediaItem {
                id: format!("tt{i:07}"),
                media_type: "movie".into(),
                name: format!("Film {i}"),
                ..Default::default()
            })
            .collect();
        let _ = app.tx.send(AsyncMsg::DiscoverLoaded { gen, items: page1 });
        app.pump_async(&mut tex);
        assert_eq!(app.disc_items.len(), 14);
        assert!(app.disc_has_more);

        let page2: Vec<MediaItem> = (10..24)
            .map(|i| MediaItem {
                id: format!("tt{i:07}"),
                media_type: "movie".into(),
                name: format!("Film {i}"),
                ..Default::default()
            })
            .collect();
        let _ = app.tx.send(AsyncMsg::DiscoverMoreLoaded {
            gen,
            page_len: page2.len(),
            items: page2,
        });
        app.pump_async(&mut tex);
        assert_eq!(app.disc_items.len(), 24);
        assert!(app.disc_has_more);

        // Repeated page with 0 unseen IDs stops pagination cleanly.
        let dup_page = vec![MediaItem {
            id: "tt0000001".into(),
            media_type: "movie".into(),
            name: "Film 1".into(),
            ..Default::default()
        }];
        let _ = app.tx.send(AsyncMsg::DiscoverMoreLoaded {
            gen,
            page_len: 1,
            items: dup_page,
        });
        app.pump_async(&mut tex);
        assert_eq!(app.disc_items.len(), 24);
        assert!(!app.disc_has_more);

        // 3. Refresh Addons reports clear feedback on both success and failure.
        app.screen = Screen::Settings;
        app.addons_sync_status = "Refreshing…".into();
        let _ = app.tx.send(AsyncMsg::AddonsFetched(vec![Addon::default(), Addon::default()]));
        app.pump_async(&mut tex);
        assert_eq!(app.addons_sync_status, "Refreshed · 2");

        app.addons_sync_status = "Refreshing…".into();
        let _ = app.tx.send(AsyncMsg::AddonsFailed("timeout".into()));
        app.pump_async(&mut tex);
        assert_eq!(app.addons_sync_status, "Refresh failed");
    }
}
