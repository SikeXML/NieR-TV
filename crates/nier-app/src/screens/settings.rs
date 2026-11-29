//! Screen 10: Full 16:9 Settings — the ONLY screen displaying the "Nier TV" app name.
//! Clean 2-column industrial instrument layout showing all 13 real settings without scrolling.

use crate::pointer::HitAction;
use crate::screens::browse::handle_nav_bar_key;
use crate::state::{App, Screen};
use crate::ui;
use nier_core::cache::DiskCache;
use nier_core::settings::{AUDIO_LANGS, SUB_LANGS};
use nier_core::stremio;
use nier_gfx::palette;
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::TextureCache;
use nier_platform::input::RemoteKey;

pub fn draw_settings(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &TextureCache) {
    ui::draw_floating_nav(app, r, t, 0);

    // Left Identity Rail — ONLY place "NIER TV" brand appears in the entire app
    let lx = 56.0;
    t.draw_text(r, "NIER TV", lx, 120.0, 32.0, 360.0, true, palette::INK);
    let ver_line = format!("v{} · {}", env!("CARGO_PKG_VERSION"), app.env.platform_label);
    t.draw_text(r, &ver_line, lx, 166.0, 20.0, 360.0, false, palette::MUTED);

    let sec = if app.set_idx < 6 {
        0
    } else if app.set_idx < 8 {
        1
    } else {
        2
    };
    for (i, label) in ["Playback", "Subtitles", "Account & System"].iter().enumerate() {
        let col = if i == sec { palette::INK } else { palette::MUTED };
        t.draw_text(r, label, lx, 250.0 + i as f32 * 44.0, 23.0, 340.0, i == sec, col);
    }

    if let Some(ref s) = app.session {
        t.draw_text(r, &s.email, lx, 920.0, 20.0, 360.0, false, palette::MUTED);
    }
    let prof_meta = if app.profiles.active().is_main {
        format!("{} · Primary", app.profiles.active().name)
    } else {
        app.profiles.active().name.clone()
    };
    t.draw_text(r, &prof_meta, lx, 954.0, 20.0, 360.0, false, palette::MUTED);

    // Quiet 1px vertical divider
    r.fill_rect(456.0, 114.0, 1.0, 880.0, palette::LINE);

    // Right single-column instrument list — ALL 13 real settings fit on 1 screen with ZERO scroll
    let rx = 508.0;
    let rw = 1356.0;
    let row_h = 48.0;
    let row_gap = 7.0;

    let def_addon = if app.settings.default_addon.is_empty() {
        "First Available".to_string()
    } else {
        app.settings.default_addon.clone()
    };
    let disk_mb = (app.disk_cache_bytes + tex.gpu_bytes() as u64) / (1024 * 1024);
    let cap_mb = app.env.caps.disk_cache_max_bytes / (1024 * 1024);
    let addons_val = if app.addons_sync_status.is_empty() {
        format!("{}", app.addons.len())
    } else {
        app.addons_sync_status.clone()
    };
    let share_val = if app.share_logs_status.is_empty() {
        "Upload ›".to_string()
    } else {
        app.share_logs_status.clone()
    };
    let email_val = app
        .session
        .as_ref()
        .map(|s| s.email.clone())
        .unwrap_or_default();

    let rows: [(&str, String, bool); 13] = [
        ("Default Addon", def_addon, true),
        ("Target Quality", app.settings.target_quality.label().into(), true),
        ("Default Audio", app.settings.audio_label().into(), true),
        ("Picture Size", app.settings.picture_size.label().into(), true),
        ("Auto-play Next", if app.settings.autoplay_next { "On".into() } else { "Off".into() }, true),
        ("Hover Poster", if app.settings.hover_trailers { "On".into() } else { "Off".into() }, true),
        ("Subtitle Language", app.settings.sub_label().into(), true),
        ("Subtitle Size", format!("{}%", app.settings.subtitle_size_pct), true),
        ("Profiles", format!("{} ›", app.profiles.active().name), false),
        ("Refresh Addons", addons_val, false),
        ("Clear Cache", format!("{disk_mb} / {cap_mb} MB"), false),
        ("Share Logs", share_val, false),
        ("Log Out", email_val, false),
    ];

    // Section 1: Playback (indices 0..6)
    let mut y = 104.0;
    t.draw_text(r, "PLAYBACK", rx, y, 18.0, 300.0, true, palette::MUTED);
    y += 28.0;
    for (i, item) in rows.iter().enumerate().take(6) {
        app.record_hit(rx, y, rw, row_h, HitAction::SettingRow(i));
        draw_setting_item(r, t, rx, y, rw, row_h, item, !app.nav_focused && app.set_idx == i);
        y += row_h + row_gap;
    }

    // Section 2: Subtitles (indices 6..8)
    y += 14.0;
    t.draw_text(r, "SUBTITLES", rx, y, 18.0, 300.0, true, palette::MUTED);
    y += 28.0;
    for (i, item) in rows.iter().enumerate().skip(6).take(2) {
        app.record_hit(rx, y, rw, row_h, HitAction::SettingRow(i));
        draw_setting_item(r, t, rx, y, rw, row_h, item, !app.nav_focused && app.set_idx == i);
        y += row_h + row_gap;
    }

    // Section 3: Account & System (indices 8..13)
    y += 14.0;
    t.draw_text(r, "ACCOUNT & SYSTEM", rx, y, 18.0, 400.0, true, palette::MUTED);
    y += 28.0;
    for (i, item) in rows.iter().enumerate().skip(8) {
        app.record_hit(rx, y, rw, row_h, HitAction::SettingRow(i));
        draw_setting_item(r, t, rx, y, rw, row_h, item, !app.nav_focused && app.set_idx == i);
        y += row_h + row_gap;
    }
}

fn draw_setting_item(
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    item: &(&str, String, bool),
    focused: bool,
) {
    let val = if focused && item.2 {
        format!("‹ {} ›", item.1)
    } else {
        item.1.clone()
    };
    ui::draw_list_row(r, t, x, y, w, h, item.0, &val, focused);
}

pub fn handle_settings_key(app: &mut App, key: RemoteKey, tex: &mut TextureCache) {
    if app.nav_focused {
        handle_nav_bar_key(app, key);
        return;
    }

    match key {
        RemoteKey::Up => {
            if app.set_idx == 0 {
                app.focus_nav_bar();
            } else {
                app.set_idx -= 1;
            }
        }
        RemoteKey::Down => {
            if app.set_idx < 12 {
                app.set_idx += 1;
            }
        }
        RemoteKey::Left => {
            if app.set_idx < 8 {
                adjust_setting(app, -1);
            }
        }
        RemoteKey::Right => {
            if app.set_idx < 8 {
                adjust_setting(app, 1);
            }
        }
        RemoteKey::Ok => match app.set_idx {
            0..=6 => adjust_setting(app, 1),
            7 => {
                // Wrap Subtitle Size cleanly on OK/Click so mouse & touch users never stick at 150%
                if app.settings.subtitle_size_pct >= 150 {
                    app.settings.subtitle_size_pct = 80;
                } else {
                    app.settings.step_sub_size(10);
                }
                app.settings.save(&app.data_dir);
            }
            8 => {
                app.return_stack.push(Screen::Settings);
                app.screen = Screen::Profiles;
                app.prof_idx = 0;
            }
            9 => app.refresh_addons_manual(),
            10 => {
                DiskCache::new(&app.data_dir).clear();
                tex.clear_gpu();
                app.detail_cache.clear();
                app.detail_cache_order.clear();
                app.disk_cache_bytes = 0;
            }
            11 => app.trigger_share_logs(),
            12 => app.do_logout(),
            _ => {}
        },
        RemoteKey::Back => app.focus_nav_bar(),
        _ => {}
    }
}

fn adjust_setting(app: &mut App, delta: i8) {
    match app.set_idx {
        0 => {
            let mut choices = vec![String::new()];
            choices.extend(stremio::stream_addon_names(&app.addons));
            let pos = choices
                .iter()
                .position(|c| c == &app.settings.default_addon)
                .unwrap_or(0);
            let next = if delta >= 0 {
                (pos + 1) % choices.len()
            } else {
                (pos + choices.len() - 1) % choices.len()
            };
            app.settings.default_addon = choices[next].clone();
        }
        1 => {
            app.settings.target_quality = if delta >= 0 {
                app.settings.target_quality.next()
            } else {
                app.settings.target_quality.prev()
            };
        }
        2 => {
            let pos = AUDIO_LANGS
                .iter()
                .position(|(c, _)| *c == app.settings.default_audio_lang)
                .unwrap_or(0);
            let next = if delta >= 0 {
                (pos + 1) % AUDIO_LANGS.len()
            } else {
                (pos + AUDIO_LANGS.len() - 1) % AUDIO_LANGS.len()
            };
            app.settings.default_audio_lang = AUDIO_LANGS[next].0.to_string();
        }
        3 => {
            app.cycle_picture_size(delta);
            return;
        }
        4 => app.settings.autoplay_next = !app.settings.autoplay_next,
        5 => {
            app.settings.hover_trailers = !app.settings.hover_trailers;
            if !app.settings.hover_trailers {
                app.stop_hover_trailer();
            }
        }
        6 => {
            let pos = SUB_LANGS
                .iter()
                .position(|(c, _)| *c == app.settings.subtitle_lang)
                .unwrap_or(0);
            let next = if delta >= 0 {
                (pos + 1) % SUB_LANGS.len()
            } else {
                (pos + SUB_LANGS.len() - 1) % SUB_LANGS.len()
            };
            app.settings.subtitle_lang = SUB_LANGS[next].0.to_string();
        }
        7 => app.settings.step_sub_size(if delta >= 0 { 10 } else { -10 }),
        _ => return,
    }
    app.settings.save(&app.data_dir);
}
