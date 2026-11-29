#![deny(dead_code, unused_imports, unused_variables)]

pub mod pointer;
pub mod screens;
pub mod state;
pub mod ui;

use nier_gfx::palette::{self, Color};
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::TextureCache;
use nier_platform::env::VideoPlaneMode;
use nier_platform::input::{InputEvent, RemoteKey};
use state::{App, ProfileModal, Screen};

pub const APP_ID: &str = "tv.niertv.app";
pub const LOGICAL_W: f32 = 1920.0;
pub const LOGICAL_H: f32 = 1080.0;

pub fn dispatch_key(app: &mut App, key: RemoteKey, tex: &mut TextureCache) {
    if key == RemoteKey::Exit {
        app.running = false;
        return;
    }

    // Global remote shortcuts (Blue = Library, Yellow = Home) outside Player/Login/Profiles
    if !matches!(app.screen, Screen::Player | Screen::Login | Screen::Profiles) {
        match key {
            RemoteKey::Blue => {
                tex.bump_generation();
                app.switch_nav_tab(4);
                return;
            }
            RemoteKey::Yellow => {
                tex.bump_generation();
                app.switch_nav_tab(3);
                return;
            }
            _ => {}
        }
    }

    let prev = app.screen;
    match app.screen {
        Screen::Profiles => screens::auth::handle_profiles_key(app, key),
        Screen::Login => screens::auth::handle_login_key(app, key),
        Screen::Home => screens::browse::handle_home_key(app, key),
        Screen::Discover => screens::browse::handle_discover_key(app, key),
        Screen::Library => screens::browse::handle_library_key(app, key),
        Screen::Search => screens::browse::handle_search_key(app, key),
        Screen::Detail => screens::detail::handle_detail_key(app, key),
        Screen::OtherShows => screens::detail::handle_other_shows_key(app, key),
        Screen::Streams => screens::detail::handle_streams_key(app, key),
        Screen::Player => screens::player::handle_player_key(app, key),
        Screen::Settings => screens::settings::handle_settings_key(app, key, tex),
    }
    if app.screen != prev {
        tex.bump_generation();
    }
}

/// Handles any platform-agnostic input event (TV remote, keyboard, mouse, touch, resize, quit).
pub fn handle_event(app: &mut App, ev: InputEvent, tex: &mut TextureCache) {
    match ev {
        InputEvent::Quit => app.running = false,
        InputEvent::Resize { width, height } => {
            app.env.drawable_w = width.max(1);
            app.env.drawable_h = height.max(1);
            app.video.set_video_rect(0, 0, app.env.drawable_w, app.env.drawable_h);
        }
        InputEvent::Key(key) => dispatch_key(app, key, tex),
        InputEvent::TextChar(ch) => handle_text_char(app, ch),
        InputEvent::TextBackspace => handle_text_backspace(app),
        InputEvent::TextSubmit => handle_text_submit(app, tex),
        InputEvent::TextTab { reverse } => handle_text_tab(app, reverse),
        InputEvent::Scroll { dx, dy } => {
            if dy > 0.0 {
                dispatch_key(app, RemoteKey::Up, tex);
            } else if dy < 0.0 {
                dispatch_key(app, RemoteKey::Down, tex);
            } else if dx < 0.0 {
                dispatch_key(app, RemoteKey::Left, tex);
            } else if dx > 0.0 {
                dispatch_key(app, RemoteKey::Right, tex);
            }
        }
        InputEvent::PointerMove { x, y } => pointer::handle_pointer_move(app, x, y),
        InputEvent::PointerDown { x, y, button } => {
            pointer::handle_pointer_down(app, x, y, button, tex);
        }
        InputEvent::PointerUp { x, y, button } => {
            pointer::handle_pointer_up(app, x, y, button, tex);
        }
        InputEvent::TouchTap { x, y } => pointer::handle_touch_tap(app, x, y, tex),
        InputEvent::TouchLongPress { x, y } => pointer::handle_touch_long_press(app, x, y, tex),
        InputEvent::TouchDrag { x, y, dx, dy, finished } => {
            pointer::handle_touch_drag(app, x, y, dx, dy, finished, tex);
        }
        InputEvent::TouchSwipe { dx, dy } => {
            if dx.abs() >= dy.abs() {
                if dx > 24.0 {
                    dispatch_key(app, RemoteKey::Left, tex);
                } else if dx < -24.0 {
                    dispatch_key(app, RemoteKey::Right, tex);
                }
            } else if dy > 24.0 {
                dispatch_key(app, RemoteKey::Up, tex);
            } else if dy < -24.0 {
                dispatch_key(app, RemoteKey::Down, tex);
            }
        }
    }
}

fn handle_text_char(app: &mut App, ch: char) {
    if ch.is_control() || !app.wants_direct_text_input() {
        return;
    }
    match app.screen {
        Screen::Search => {
            app.nav_focused = false;
            app.search_query.push(ch);
            app.refresh_search_bg();
        }
        Screen::Login => {
            if app.login_zone == 0 {
                app.login_email.push(ch);
            } else if app.login_zone == 1 {
                app.login_pass.push(ch);
            }
        }
        Screen::Profiles
            if matches!(app.profile_modal, ProfileModal::Add | ProfileModal::Rename { .. }) =>
        {
            if app.profile_name_buf.chars().count() < 24 {
                app.profile_name_buf.push(ch);
            }
        }
        _ => {}
    }
}

fn handle_text_backspace(app: &mut App) {
    if !app.wants_direct_text_input() {
        return;
    }
    match app.screen {
        Screen::Search => {
            if app.search_query.pop().is_some() {
                app.refresh_search_bg();
            }
        }
        Screen::Login => {
            if app.login_zone == 0 {
                app.login_email.pop();
            } else if app.login_zone == 1 {
                app.login_pass.pop();
            }
        }
        Screen::Profiles
            if matches!(app.profile_modal, ProfileModal::Add | ProfileModal::Rename { .. }) =>
        {
            app.profile_name_buf.pop();
        }
        _ => {}
    }
}

fn handle_text_submit(app: &mut App, tex: &mut TextureCache) {
    match app.screen {
        Screen::Search => {
            if app.nav_focused || app.search_zone == 0 || app.search_zone == 3 {
                dispatch_key(app, RemoteKey::Ok, tex);
            } else {
                app.refresh_search_bg();
            }
        }
        Screen::Login => {
            if app.login_editing {
                app.login_editing = false;
            } else if app.login_zone == 0 {
                app.login_zone = 1;
                app.text_input_focused = app.env.caps.direct_text_input;
            } else {
                app.text_input_focused = false;
                app.submit_email_login();
            }
        }
        Screen::Profiles => match app.profile_modal.clone() {
            ProfileModal::Add => {
                let name = app.profile_name_buf.trim().to_string();
                if !name.is_empty() {
                    if let Some(id) = app.profiles.add_local_profile(&name).map(|p| p.id.clone()) {
                        app.profiles.save(&app.data_dir);
                        app.profile_modal = ProfileModal::None;
                        app.profile_name_buf.clear();
                        app.text_input_focused = false;
                        app.select_profile(&id);
                    }
                }
            }
            ProfileModal::Rename { profile_id } => {
                let name = app.profile_name_buf.trim().to_string();
                if !name.is_empty() && app.profiles.rename_profile(&profile_id, &name) {
                    app.profiles.save(&app.data_dir);
                }
                app.profile_modal = ProfileModal::None;
                app.profile_name_buf.clear();
                app.text_input_focused = false;
            }
            _ => dispatch_key(app, RemoteKey::Ok, tex),
        },
        _ => dispatch_key(app, RemoteKey::Ok, tex),
    }
}

fn handle_text_tab(app: &mut App, reverse: bool) {
    match app.screen {
        Screen::Login if !app.login_editing => {
            app.login_zone = if reverse {
                (app.login_zone + 2) % 3
            } else {
                (app.login_zone + 1) % 3
            };
            app.text_input_focused = app.env.caps.direct_text_input && app.login_zone <= 1;
        }
        Screen::Search => {
            if app.text_input_focused && !app.search_items.is_empty() {
                app.text_input_focused = false;
                app.nav_focused = false;
                app.search_zone = 3;
                app.search_grid_idx = app.search_grid_idx.min(app.search_items.len() - 1);
            } else {
                app.nav_focused = false;
                app.search_zone = 1;
                app.text_input_focused = app.env.caps.direct_text_input;
            }
        }
        _ => {}
    }
}

pub fn tick(app: &mut App, tex: &mut TextureCache) {
    pointer::tick_pointer_hold(app, tex);
    app.poll_link_if_due();
    app.pump_async(tex);
    app.tick_cache_prune();
    app.video.pump();
    app.tick_player();
    match app.screen {
        Screen::Home => {
            screens::browse::tick_home_scroll(app);
            let (focused, neighbors) = screens::browse::focused_home_meta_targets(app);
            let focus_id = focused.as_ref().map(|m| m.id.clone());
            app.tick_hover_trailer(focus_id.as_deref());
            app.tick_meta_prefetch(focused, &neighbors);
        }
        Screen::Discover => {
            app.maybe_load_more_discover(screens::browse::DISCOVER_COLS);
            let (focused, neighbors) = screens::browse::focused_discover_meta_targets(app);
            let focus_id = focused.as_ref().map(|m| m.id.clone());
            app.tick_hover_trailer(focus_id.as_deref());
            app.tick_meta_prefetch(focused, &neighbors);
        }
        Screen::Library => {
            let (focused, neighbors) = screens::browse::focused_library_meta_targets(app);
            app.tick_meta_prefetch(focused, &neighbors);
        }
        Screen::Search => {
            let (focused, neighbors) = screens::browse::focused_search_meta_targets(app);
            app.tick_meta_prefetch(focused, &neighbors);
        }
        Screen::OtherShows => {
            let focused = app.other_shows_items.get(app.other_shows_idx).cloned();
            app.tick_meta_prefetch(focused, &[]);
        }
        _ => {}
    }
    tex.pump_uploads();
}

pub fn render(
    app: &mut App,
    renderer: &mut Renderer,
    text: &mut TextEngine,
    tex: &mut TextureCache,
    drawable_w: i32,
    drawable_h: i32,
) {
    let video_active = app.screen == Screen::Player || app.hover_trailer_playing();
    let video_in_gl = if video_active
        && app.env.caps.video_plane_mode == VideoPlaneMode::OpenGlRender
    {
        app.video.render_frame_if_needed(0, drawable_w, drawable_h)
    } else {
        false
    };

    if video_in_gl {
        renderer.begin_frame_overlay(drawable_w, drawable_h);
    } else {
        let clear = if video_active {
            if app.env.caps.video_plane_mode == VideoPlaneMode::Underlay {
                Color::rgba(0x000000, 0.0)
            } else {
                palette::BLACK
            }
        } else {
            palette::BG
        };
        renderer.begin_frame(clear, drawable_w, drawable_h);
    }

    app.hits.borrow_mut().clear();

    match app.screen {
        Screen::Profiles => screens::auth::draw_profiles(app, renderer, text, tex),
        Screen::Login => screens::auth::draw_login(app, renderer, text),
        Screen::Home => screens::browse::draw_home(app, renderer, text, tex),
        Screen::Discover => screens::browse::draw_discover(app, renderer, text, tex),
        Screen::Library => screens::browse::draw_library(app, renderer, text, tex),
        Screen::Search => screens::browse::draw_search(app, renderer, text, tex),
        Screen::Detail => screens::detail::draw_detail(app, renderer, text, tex),
        Screen::OtherShows => screens::detail::draw_other_shows(app, renderer, text, tex),
        Screen::Streams => screens::detail::draw_streams(app, renderer, text, tex),
        Screen::Player => screens::player::draw_player(app, renderer, text),
        Screen::Settings => screens::settings::draw_settings(app, renderer, text, tex),
    }

    renderer.flush();
}

pub fn shutdown(app: &mut App) {
    app.stop_hover_trailer();
    app.video.unload();
    app.kill_p2p_helper();
}
