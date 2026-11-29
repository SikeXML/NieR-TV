//! Screen 1 (Profiles) & Screen 2 (Stremio Login).
//! Zero header bar, zero app logo, zero hint text, strictly 1 focused element.

use crate::pointer::HitAction;
use crate::state::{App, ProfileModal, Screen};
use crate::ui;
use nier_core::profiles::{Profile, ProfileStore, AVATAR_PRESETS};
use nier_gfx::palette::{self, Color};
use nier_gfx::qr;
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::TextureCache;
use nier_platform::env::PlatformKind;
use nier_platform::input::RemoteKey;

const KB_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789@._-";

pub fn draw_profiles(app: &App, r: &mut Renderer, t: &mut TextEngine, tex: &mut TextureCache) {
    t.draw_centered(r, "PROFILES", 0.0, 290.0, 22.0, 1920.0, true, palette::MUTED);

    let modal_open = app.profile_modal != ProfileModal::None;
    let can_add = app.profiles.profiles.len() < 6;
    let count = app.profiles.profiles.len() + usize::from(can_add);
    let tile_w = 220.0;
    let tile_h = 230.0;
    let gap = 28.0;
    let total_w = count as f32 * tile_w + (count.saturating_sub(1)) as f32 * gap;
    let start_x = (1920.0 - total_w) * 0.5;
    let y = 370.0;

    for (i, p) in app.profiles.profiles.iter().enumerate() {
        let x = start_x + i as f32 * (tile_w + gap);
        app.record_hit(x, y, tile_w, tile_h, HitAction::Profile(i));
        let focused = !modal_open && i == app.prof_idx;
        let border = if focused { palette::INK } else { palette::LINE_HI };
        let fill = if focused { palette::CARD } else { palette::PANEL };
        r.fill_chamfer_bordered(x, y, tile_w, tile_h, 6.0, if focused { 2.5 } else { 1.5 }, border, fill);

        draw_profile_avatar(app, r, t, tex, p, x + 24.0, y + 24.0, 68.0, focused);

        if p.is_main {
            t.draw_right(r, "★", x + 130.0, y + 26.0, 24.0, 66.0, true, palette::INK_DIM);
        }

        t.draw_text(
            r,
            &p.name,
            x + 24.0,
            y + tile_h - 68.0,
            26.0,
            tile_w - 48.0,
            focused,
            if focused { palette::INK } else { palette::INK_DIM },
        );
        if p.is_main {
            t.draw_text(r, "Primary", x + 24.0, y + tile_h - 36.0, 19.0, 140.0, false, palette::MUTED);
        }
    }

    // "+ Add" tile (up to 6 profiles)
    if can_add {
        let add_idx = app.profiles.profiles.len();
        let ax = start_x + add_idx as f32 * (tile_w + gap);
        app.record_hit(ax, y, tile_w, tile_h, HitAction::ProfileAdd);
        let add_focused = !modal_open && app.prof_idx == add_idx;
        let border = if add_focused { palette::INK } else { palette::LINE };
        r.fill_chamfer_bordered(
            ax,
            y,
            tile_w,
            tile_h,
            6.0,
            if add_focused { 2.5 } else { 1.0 },
            border,
            palette::PANEL,
        );
        r.stroke_rect(ax + 24.0, y + 24.0, 68.0, 68.0, 1.5, palette::LINE_HI);
        t.draw_centered(r, "+", ax + 24.0, y + 36.0, 38.0, 68.0, false, palette::MUTED);
        t.draw_text(
            r,
            "Add",
            ax + 24.0,
            y + tile_h - 56.0,
            24.0,
            160.0,
            add_focused,
            if add_focused { palette::INK } else { palette::MUTED },
        );
    }

    match &app.profile_modal {
        ProfileModal::None => {}
        ProfileModal::Add => draw_profile_name_modal(app, r, t, "New Profile"),
        ProfileModal::Rename { .. } => draw_profile_name_modal(app, r, t, "Rename Profile"),
        ProfileModal::Menu { profile_idx, sel } => {
            draw_profile_menu_modal(app, r, t, *profile_idx, *sel);
        }
        ProfileModal::ChoosePfp { profile_id, sel } => {
            draw_choose_pfp_modal(app, r, t, profile_id, *sel);
        }
    }
}

fn draw_profile_avatar(
    app: &App,
    r: &mut Renderer,
    t: &mut TextEngine,
    tex: &mut TextureCache,
    p: &Profile,
    x: f32,
    y: f32,
    size: f32,
    focused: bool,
) {
    if let Some(url) = ProfileStore::avatar_file_url(p, &app.data_dir) {
        r.fill_rect(x, y, size, size, palette::SURFACE_HI);
        if let Some(h) = tex.get_or_request(&url, 256) {
            r.draw_texture_cover(h.id, h.w, h.h, x, y, size, size, 1.0);
        }
        r.stroke_rect(
            x,
            y,
            size,
            size,
            1.5,
            if focused { palette::INK } else { palette::LINE_HI },
        );
        return;
    }
    draw_preset_avatar(r, t, &p.avatar, &p.name, x, y, size, focused);
}

fn draw_preset_avatar(
    r: &mut Renderer,
    t: &mut TextEngine,
    avatar: &str,
    name: &str,
    x: f32,
    y: f32,
    size: f32,
    focused: bool,
) {
    let bg = if focused { palette::INK } else { palette::SURFACE_HI };
    let fg = if focused { palette::INK_INV } else { palette::INK };
    let dim = if focused {
        Color::rgba(0x16181B, 0.35)
    } else {
        palette::LINE_HI
    };
    r.fill_rect(x, y, size, size, bg);

    let cx = x + size * 0.5;
    let cy = y + size * 0.5;
    let u = size / 68.0;

    match avatar {
        "preset:lily" => {
            // Minimalist geometric lunar lily (vertical + crossed diagonal petals + core)
            r.stroke_rect(x + 8.0 * u, y + 8.0 * u, size - 16.0 * u, size - 16.0 * u, 1.0 * u, dim);
            r.fill_rect(cx - 4.0 * u, cy - 22.0 * u, 8.0 * u, 44.0 * u, fg);
            r.fill_rect(cx - 22.0 * u, cy - 4.0 * u, 44.0 * u, 8.0 * u, fg);
            r.fill_chamfer(cx - 14.0 * u, cy - 14.0 * u, 28.0 * u, 28.0 * u, 7.0 * u, fg);
            r.fill_rect(cx - 4.0 * u, cy - 4.0 * u, 8.0 * u, 8.0 * u, bg);
        }
        "preset:reticle" => {
            // Precision YoRHa-inspired targeting reticle + corner brackets
            let p = 10.0 * u;
            let b = 12.0 * u;
            let th = 2.0 * u;
            // 4 corner ticks
            r.fill_rect(x + p, y + p, b, th, fg);
            r.fill_rect(x + p, y + p, th, b, fg);
            r.fill_rect(x + size - p - b, y + p, b, th, fg);
            r.fill_rect(x + size - p - th, y + p, th, b, fg);
            r.fill_rect(x + p, y + size - p - th, b, th, fg);
            r.fill_rect(x + p, y + size - p - b, th, b, fg);
            r.fill_rect(x + size - p - b, y + size - p - th, b, th, fg);
            r.fill_rect(x + size - p - th, y + size - p - b, th, b, fg);
            // Crosshair + center dot
            r.fill_rect(cx - 18.0 * u, cy - 0.8 * u, 36.0 * u, 1.6 * u, dim);
            r.fill_rect(cx - 0.8 * u, cy - 18.0 * u, 1.6 * u, 36.0 * u, dim);
            r.fill_rect(cx - 4.0 * u, cy - 4.0 * u, 8.0 * u, 8.0 * u, fg);
        }
        "preset:diamond" => {
            // Nested architectural chamfered frames
            r.fill_chamfer_bordered(
                cx - 21.0 * u,
                cy - 21.0 * u,
                42.0 * u,
                42.0 * u,
                14.0 * u,
                2.0 * u,
                fg,
                bg,
            );
            r.fill_chamfer(cx - 9.0 * u, cy - 9.0 * u, 18.0 * u, 18.0 * u, 6.0 * u, fg);
        }
        "preset:blade" => {
            // Twin stepped monolith blades
            for k in 0..5 {
                let off = (k as f32 - 2.0) * 7.5 * u;
                r.fill_rect(cx + off - 4.0 * u, cy + off - 4.0 * u, 8.0 * u, 8.0 * u, fg);
                r.fill_rect(cx - off - 3.0 * u, cy + off - 3.0 * u, 6.0 * u, 6.0 * u, dim);
            }
        }
        "preset:eclipse" => {
            // Concentric dark-core eclipse ring
            r.fill_chamfer(cx - 20.0 * u, cy - 20.0 * u, 40.0 * u, 40.0 * u, 14.0 * u, fg);
            r.fill_chamfer(cx - 10.0 * u, cy - 14.0 * u, 26.0 * u, 26.0 * u, 10.0 * u, bg);
        }
        "preset:crest" => {
            // Minimalist chamfered architectural shield + vertical spine
            r.fill_chamfer_bordered(
                cx - 18.0 * u,
                cy - 20.0 * u,
                36.0 * u,
                40.0 * u,
                9.0 * u,
                2.0 * u,
                fg,
                bg,
            );
            r.fill_rect(cx - 2.0 * u, cy - 13.0 * u, 4.0 * u, 26.0 * u, fg);
            r.fill_rect(cx - 11.0 * u, cy - 3.0 * u, 22.0 * u, 4.0 * u, fg);
        }
        "preset:signal" => {
            // 4-bar stepped monolith equalizer
            let heights = [16.0, 32.0, 24.0, 38.0];
            let bw = 7.0 * u;
            let gap = 5.0 * u;
            let total = 4.0 * bw + 3.0 * gap;
            let sx = cx - total * 0.5;
            let base_y = cy + 19.0 * u;
            for (idx, &h) in heights.iter().enumerate() {
                let bh = h * u;
                r.fill_rect(sx + idx as f32 * (bw + gap), base_y - bh, bw, bh, fg);
            }
        }
        _ => {
            let initial = name
                .chars()
                .next()
                .unwrap_or('P')
                .to_ascii_uppercase()
                .to_string();
            t.draw_centered(r, &initial, x, y + size * 0.23, 34.0 * u, size, true, fg);
        }
    }
}

fn profile_menu_options(is_main: bool) -> &'static [&'static str] {
    if is_main {
        &["Rename Profile", "Choose PFP"]
    } else {
        &["Rename Profile", "Choose PFP", "Make Primary", "Delete Profile"]
    }
}

fn draw_profile_menu_modal(
    app: &App,
    r: &mut Renderer,
    t: &mut TextEngine,
    profile_idx: usize,
    sel: usize,
) {
    let Some(p) = app.profiles.profiles.get(profile_idx) else {
        return;
    };
    let opts = profile_menu_options(p.is_main);
    let w = 480.0;
    let h = 112.0 + opts.len() as f32 * 64.0;
    let x = (1920.0 - w) * 0.5;
    let y = (1080.0 - h) * 0.5;

    app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
    app.record_hit(x, y, w, h, HitAction::PopupBody);
    r.fill_rect(0.0, 0.0, 1920.0, 1080.0, Color::rgba(0x000000, 0.52));
    r.fill_rect(x, y, w, h, palette::PANEL);
    r.stroke_rect(x, y, w, h, 1.5, palette::LINE_HI);

    let title = if p.is_main {
        format!("{} · Primary", p.name)
    } else {
        p.name.clone()
    };
    t.draw_text(r, &title, x + 28.0, y + 26.0, 24.0, w - 56.0, true, palette::INK);
    r.fill_rect(x + 28.0, y + 66.0, w - 56.0, 1.0, palette::LINE);

    let foc_sel = sel.min(opts.len() - 1);
    for (i, &label) in opts.iter().enumerate() {
        let ry = y + 84.0 + i as f32 * 64.0;
        app.record_hit(x + 24.0, ry, w - 48.0, 56.0, HitAction::ProfileMenuItem(i));
        ui::draw_list_row(r, t, x + 24.0, ry, w - 48.0, 56.0, label, "", i == foc_sel);
    }
}

fn draw_choose_pfp_modal(
    app: &App,
    r: &mut Renderer,
    t: &mut TextEngine,
    profile_id: &str,
    sel: usize,
) {
    let Some(p) = app.profiles.profiles.iter().find(|pr| pr.id == profile_id) else {
        return;
    };
    let allow_file = app.env.kind == PlatformKind::Windows;
    let w = 680.0;
    let h = if allow_file { 470.0 } else { 392.0 };
    let x = (1920.0 - w) * 0.5;
    let y = (1080.0 - h) * 0.5;

    app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
    app.record_hit(x, y, w, h, HitAction::PopupBody);
    r.fill_rect(0.0, 0.0, 1920.0, 1080.0, Color::rgba(0x000000, 0.52));
    r.fill_rect(x, y, w, h, palette::PANEL);
    r.stroke_rect(x, y, w, h, 1.5, palette::LINE_HI);

    let title = format!("Choose PFP · {}", p.name);
    t.draw_text(r, &title, x + 32.0, y + 26.0, 24.0, w - 64.0, true, palette::INK);
    r.fill_rect(x + 32.0, y + 66.0, w - 64.0, 1.0, palette::LINE);

    let cols = 4usize;
    let cell_w = 142.0;
    let cell_h = 128.0;
    let gap = 16.0;
    let gx0 = x + 32.0;
    let gy0 = y + 86.0;

    for (i, &(key, label)) in AVATAR_PRESETS.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let cx = gx0 + col as f32 * (cell_w + gap);
        let cy = gy0 + row as f32 * (cell_h + gap);
        let focused = sel == i;
        let current = p.avatar == key;
        app.record_hit(cx, cy, cell_w, cell_h, HitAction::ProfilePfpItem(i));
        r.fill_rect(cx, cy, cell_w, cell_h, if focused { palette::SURFACE_HI } else { palette::CARD });
        r.stroke_rect(
            cx,
            cy,
            cell_w,
            cell_h,
            if focused { 2.0 } else { 1.0 },
            if focused { palette::INK } else { palette::LINE },
        );
        draw_preset_avatar(r, t, key, &p.name, cx + (cell_w - 64.0) * 0.5, cy + 16.0, 64.0, focused);
        let lb = if current { format!("{label} ✓") } else { label.to_string() };
        t.draw_centered(
            r,
            &lb,
            cx,
            cy + 92.0,
            18.0,
            cell_w,
            focused || current,
            if focused || current { palette::INK } else { palette::INK_DIM },
        );
    }

    if allow_file {
        let by = gy0 + 2.0 * (cell_h + gap) + 8.0;
        let bw = w - 64.0;
        let foc = sel == AVATAR_PRESETS.len();
        let right = if p.avatar.starts_with("file:") { "Custom ✓" } else { "" };
        app.record_hit(gx0, by, bw, 54.0, HitAction::ProfilePfpBrowse);
        ui::draw_list_row(r, t, gx0, by, bw, 54.0, "Browse Image File…", right, foc);
    }
}

fn draw_profile_name_modal(app: &App, r: &mut Renderer, t: &mut TextEngine, heading: &str) {
    let x = 560.0;
    let y = 210.0;
    let w = 800.0;
    let h = 640.0;
    app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
    app.record_hit(x, y, w, h, HitAction::PopupBody);
    r.fill_rect(0.0, 0.0, 1920.0, 1080.0, Color::rgba(0x000000, 0.52));
    r.fill_rect(x, y, w, h, palette::PANEL);
    r.stroke_rect(x, y, w, h, 1.5, palette::LINE_HI);
    t.draw_text(r, heading, x + 36.0, y + 30.0, 28.0, 400.0, true, palette::INK);

    app.record_hit(x + 36.0, y + 86.0, w - 72.0, 52.0, HitAction::ProfileInput);
    r.fill_rect(x + 36.0, y + 86.0, w - 72.0, 52.0, palette::CARD);
    r.stroke_rect(
        x + 36.0,
        y + 86.0,
        w - 72.0,
        52.0,
        if app.text_input_focused { 2.0 } else { 1.5 },
        if app.text_input_focused || !app.env.caps.direct_text_input {
            palette::INK
        } else {
            palette::LINE_HI
        },
    );
    let shown = if app.text_input_focused || !app.env.caps.direct_text_input {
        format!("{}|", app.profile_name_buf)
    } else if app.profile_name_buf.is_empty() {
        "Profile Name".to_string()
    } else {
        app.profile_name_buf.clone()
    };
    let col = if app.profile_name_buf.is_empty() && !app.text_input_focused && app.env.caps.direct_text_input {
        palette::MUTED
    } else {
        palette::INK
    };
    t.draw_text(r, &shown, x + 52.0, y + 98.0, 26.0, w - 104.0, false, col);

    draw_compact_kb(app, r, t, x + 36.0, y + 168.0, app.profile_kb_idx);
}

pub fn handle_profiles_key(app: &mut App, key: RemoteKey) {
    match app.profile_modal.clone() {
        ProfileModal::Add => {
            if let Some(done) = handle_compact_kb_key(
                key,
                &mut app.profile_kb_idx,
                &mut app.profile_name_buf,
            ) {
                if done && !app.profile_name_buf.trim().is_empty() {
                    let name = app.profile_name_buf.trim().to_string();
                    if let Some(id) = app.profiles.add_local_profile(&name).map(|p| p.id.clone()) {
                        app.profiles.save(&app.data_dir);
                        app.profile_modal = ProfileModal::None;
                        app.profile_name_buf.clear();
                        app.text_input_focused = false;
                        app.select_profile(&id);
                        return;
                    }
                }
                app.profile_modal = ProfileModal::None;
                app.profile_name_buf.clear();
                app.text_input_focused = false;
            }
            return;
        }
        ProfileModal::Rename { profile_id } => {
            if let Some(done) = handle_compact_kb_key(
                key,
                &mut app.profile_kb_idx,
                &mut app.profile_name_buf,
            ) {
                if done && !app.profile_name_buf.trim().is_empty() {
                    let name = app.profile_name_buf.trim().to_string();
                    if app.profiles.rename_profile(&profile_id, &name) {
                        app.profiles.save(&app.data_dir);
                    }
                }
                app.profile_modal = ProfileModal::None;
                app.profile_name_buf.clear();
                app.text_input_focused = false;
            }
            return;
        }
        ProfileModal::Menu { profile_idx, sel } => {
            let Some(p) = app.profiles.profiles.get(profile_idx).cloned() else {
                app.profile_modal = ProfileModal::None;
                return;
            };
            let max_opt = profile_menu_options(p.is_main).len().saturating_sub(1);
            match key {
                RemoteKey::Up => {
                    app.profile_modal = ProfileModal::Menu {
                        profile_idx,
                        sel: sel.saturating_sub(1),
                    };
                }
                RemoteKey::Down => {
                    app.profile_modal = ProfileModal::Menu {
                        profile_idx,
                        sel: (sel + 1).min(max_opt),
                    };
                }
                RemoteKey::Back => {
                    app.profile_modal = ProfileModal::None;
                }
                RemoteKey::Ok => match sel.min(max_opt) {
                    0 => {
                        // Rename Profile
                        app.profile_name_buf = p.name.clone();
                        app.profile_kb_idx = 0;
                        app.text_input_focused = app.env.caps.direct_text_input;
                        app.profile_modal = ProfileModal::Rename { profile_id: p.id };
                    }
                    1 => {
                        // Choose PFP
                        let cur_sel = AVATAR_PRESETS
                            .iter()
                            .position(|&(k, _)| k == p.avatar)
                            .unwrap_or(0);
                        app.profile_modal = ProfileModal::ChoosePfp {
                            profile_id: p.id,
                            sel: cur_sel,
                        };
                    }
                    2 if !p.is_main => {
                        // Make Primary (normal profiles only)
                        if app.profiles.set_primary(&p.id) {
                            app.profiles.save(&app.data_dir);
                            app.prof_idx = 0;
                        }
                        app.profile_modal = ProfileModal::None;
                    }
                    3 if !p.is_main => {
                        // Delete Profile (normal profiles only)
                        let was_active = app.profiles.active_id == p.id;
                        if app.profiles.remove_local_profile(&p.id, &app.data_dir) {
                            app.profiles.save(&app.data_dir);
                            app.prof_idx = app
                                .prof_idx
                                .min(app.profiles.profiles.len().saturating_sub(1));
                            if was_active {
                                app.reload_active_profile_library();
                            }
                        }
                        app.profile_modal = ProfileModal::None;
                    }
                    _ => {
                        app.profile_modal = ProfileModal::None;
                    }
                },
                _ => {}
            }
            return;
        }
        ProfileModal::ChoosePfp { profile_id, sel } => {
            let allow_file = app.env.kind == PlatformKind::Windows;
            let presets_n = AVATAR_PRESETS.len();
            let max_sel = if allow_file { presets_n } else { presets_n - 1 };
            match key {
                RemoteKey::Left => {
                    let next = if sel == presets_n { presets_n - 1 } else { sel.saturating_sub(1) };
                    app.profile_modal = ProfileModal::ChoosePfp { profile_id, sel: next };
                }
                RemoteKey::Right => {
                    let next = (sel + 1).min(max_sel);
                    app.profile_modal = ProfileModal::ChoosePfp { profile_id, sel: next };
                }
                RemoteKey::Up => {
                    let next = if sel == presets_n {
                        4
                    } else {
                        sel.saturating_sub(4)
                    };
                    app.profile_modal = ProfileModal::ChoosePfp { profile_id, sel: next };
                }
                RemoteKey::Down => {
                    let next = if sel + 4 < presets_n {
                        sel + 4
                    } else if allow_file {
                        presets_n
                    } else {
                        sel
                    };
                    app.profile_modal = ProfileModal::ChoosePfp { profile_id, sel: next };
                }
                RemoteKey::Back => {
                    app.profile_modal = ProfileModal::None;
                }
                RemoteKey::Ok => {
                    if sel < presets_n {
                        let key = AVATAR_PRESETS[sel].0;
                        if app.profiles.set_avatar(&profile_id, key, &app.data_dir) {
                            app.profiles.save(&app.data_dir);
                        }
                        app.profile_modal = ProfileModal::None;
                    } else if allow_file && sel == presets_n {
                        app.pending_pfp_browse = Some(profile_id);
                    }
                }
                _ => {}
            }
            return;
        }
        ProfileModal::None => {}
    }

    let can_add = app.profiles.profiles.len() < 6;
    let max_idx = if can_add {
        app.profiles.profiles.len()
    } else {
        app.profiles.profiles.len().saturating_sub(1)
    };
    match key {
        RemoteKey::Left => app.prof_idx = app.prof_idx.saturating_sub(1),
        RemoteKey::Right => app.prof_idx = (app.prof_idx + 1).min(max_idx),
        RemoteKey::OkHold => {
            if app.prof_idx < app.profiles.profiles.len() {
                app.profile_modal = ProfileModal::Menu {
                    profile_idx: app.prof_idx,
                    sel: 0,
                };
            }
        }
        RemoteKey::Ok => {
            if can_add && app.prof_idx == app.profiles.profiles.len() {
                app.profile_modal = ProfileModal::Add;
                app.profile_name_buf.clear();
                app.profile_kb_idx = 0;
                app.text_input_focused = app.env.caps.direct_text_input;
            } else if let Some(p) = app.profiles.profiles.get(app.prof_idx) {
                let id = p.id.clone();
                app.select_profile(&id);
            }
        }
        RemoteKey::Back => {
            if let Some(prev) = app.return_stack.pop() {
                app.screen = prev;
            } else if !app.env.caps.pointer_enabled {
                app.running = false;
            }
        }
        _ => {}
    }
}

pub fn draw_login(app: &App, r: &mut Renderer, t: &mut TextEngine) {
    if app.login_editing {
        let title = if app.login_zone == 0 { "Email" } else { "Password" };
        let val = if app.login_zone == 0 {
            format!("{}|", app.login_email)
        } else {
            format!("{}|", "•".repeat(app.login_pass.chars().count()))
        };
        let x = 560.0;
        let y = 210.0;
        let w = 800.0;
        let h = 640.0;
        app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
        app.record_hit(x, y, w, h, HitAction::PopupBody);
        r.fill_rect(x, y, w, h, palette::PANEL);
        r.stroke_rect(x, y, w, h, 1.5, palette::LINE_HI);
        t.draw_text(r, title, x + 36.0, y + 30.0, 28.0, 400.0, true, palette::INK);
        r.fill_rect(x + 36.0, y + 86.0, w - 72.0, 52.0, palette::CARD);
        r.stroke_rect(x + 36.0, y + 86.0, w - 72.0, 52.0, 1.5, palette::INK);
        t.draw_text(r, &val, x + 52.0, y + 98.0, 24.0, w - 104.0, false, palette::INK);
        draw_compact_kb(app, r, t, x + 36.0, y + 168.0, app.login_kb_idx);
        return;
    }

    // Centered compact 2-column block split by one quiet 1px hairline (zero brand header)
    let bx = 430.0;
    let by = 290.0;
    // Left column: Stremio QR + link.stremio.com + code
    let qr_url = app
        .link_code
        .as_ref()
        .map(|l| l.url.as_str())
        .unwrap_or("https://link.stremio.com");
    qr::draw_qr(r, qr_url, bx + 40.0, by + 20.0, 260.0);
    t.draw_centered(r, "link.stremio.com", bx, by + 304.0, 22.0, 340.0, false, palette::MUTED);
    let code_txt = app
        .link_code
        .as_ref()
        .map(|l| l.code.as_str())
        .unwrap_or("••••••");
    t.draw_centered(r, code_txt, bx, by + 340.0, 34.0, 340.0, true, palette::INK);

    // Center 1px vertical hairline
    r.fill_rect(bx + 390.0, by + 16.0, 1.5, 370.0, palette::LINE);

    // Right column: Stremio Email / Password / Sign In (strictly 1 focused element)
    let rx = bx + 450.0;
    let rw = 520.0;
    t.draw_text(r, "Stremio", rx, by + 20.0, 32.0, rw, true, palette::INK);

    // Email box
    let email_foc = app.login_zone == 0;
    let email_typing = email_foc && app.wants_direct_text_input();
    let email_hover = app.hover_hit == Some(HitAction::LoginZone(0));
    app.record_hit(rx, by + 84.0, rw, 58.0, HitAction::LoginZone(0));
    r.fill_rect(
        rx,
        by + 84.0,
        rw,
        58.0,
        if email_typing {
            palette::SURFACE_HI
        } else if email_foc {
            palette::CARD
        } else {
            palette::PANEL
        },
    );
    r.stroke_rect(
        rx,
        by + 84.0,
        rw,
        58.0,
        if email_typing || email_foc { 2.0 } else { 1.0 },
        if email_typing || email_foc {
            palette::INK
        } else if email_hover {
            palette::LINE_HI
        } else {
            palette::LINE
        },
    );
    let email_disp = if email_typing {
        format!("{}|", app.login_email)
    } else if app.login_email.is_empty() {
        "Email".to_string()
    } else {
        app.login_email.clone()
    };
    let email_col = if app.login_email.is_empty() && !email_typing {
        palette::MUTED
    } else {
        palette::INK
    };
    t.draw_text(
        r,
        &email_disp,
        rx + 18.0,
        by + 100.0,
        24.0,
        rw - 36.0,
        false,
        email_col,
    );

    // Password box
    let pass_foc = app.login_zone == 1;
    let pass_typing = pass_foc && app.wants_direct_text_input();
    let pass_hover = app.hover_hit == Some(HitAction::LoginZone(1));
    app.record_hit(rx, by + 160.0, rw, 58.0, HitAction::LoginZone(1));
    r.fill_rect(
        rx,
        by + 160.0,
        rw,
        58.0,
        if pass_typing {
            palette::SURFACE_HI
        } else if pass_foc {
            palette::CARD
        } else {
            palette::PANEL
        },
    );
    r.stroke_rect(
        rx,
        by + 160.0,
        rw,
        58.0,
        if pass_typing || pass_foc { 2.0 } else { 1.0 },
        if pass_typing || pass_foc {
            palette::INK
        } else if pass_hover {
            palette::LINE_HI
        } else {
            palette::LINE
        },
    );
    let pass_disp = if pass_typing {
        format!("{}|", "•".repeat(app.login_pass.chars().count()))
    } else if app.login_pass.is_empty() {
        "Password".to_string()
    } else {
        "•".repeat(app.login_pass.chars().count())
    };
    let pass_col = if app.login_pass.is_empty() && !pass_typing {
        palette::MUTED
    } else {
        palette::INK
    };
    t.draw_text(
        r,
        &pass_disp,
        rx + 18.0,
        by + 176.0,
        24.0,
        rw - 36.0,
        false,
        pass_col,
    );

    // Sign In button (only inverted white when login_zone == 2)
    app.record_hit(rx, by + 246.0, 200.0, 54.0, HitAction::LoginZone(2));
    ui::draw_chamfer_btn(r, t, rx, by + 246.0, 200.0, 54.0, "Sign In", app.login_zone == 2);

    if !app.login_err.is_empty() {
        t.draw_text(r, &app.login_err, rx, by + 324.0, 21.0, rw, false, palette::INK_DIM);
    }
}

pub fn handle_login_key(app: &mut App, key: RemoteKey) {
    if app.login_editing {
        let buf = if app.login_zone == 0 {
            &mut app.login_email
        } else {
            &mut app.login_pass
        };
        if let Some(_done) = handle_compact_kb_key(key, &mut app.login_kb_idx, buf) {
            app.login_editing = false;
        }
        return;
    }

    match key {
        RemoteKey::Up => {
            app.login_zone = app.login_zone.saturating_sub(1);
            app.text_input_focused = app.env.caps.direct_text_input && app.login_zone <= 1;
        }
        RemoteKey::Down => {
            app.login_zone = (app.login_zone + 1).min(2);
            app.text_input_focused = app.env.caps.direct_text_input && app.login_zone <= 1;
        }
        RemoteKey::Ok => {
            if app.login_zone <= 1 {
                if app.env.caps.direct_text_input {
                    app.text_input_focused = true;
                } else {
                    app.login_editing = true;
                    app.login_kb_idx = 0;
                }
            } else {
                app.text_input_focused = false;
                app.submit_email_login();
            }
        }
        RemoteKey::Back => {
            if app.text_input_focused {
                app.text_input_focused = false;
            } else if app.session.is_some() {
                app.screen = Screen::Home;
            } else if !app.env.caps.pointer_enabled {
                app.running = false;
            }
        }
        _ => {}
    }
}

/// Shared 8x5 compact keyboard + Space / Del / Done row for Profile Name & Email/Pass inputs.
fn draw_compact_kb(app: &App, r: &mut Renderer, t: &mut TextEngine, x: f32, y: f32, idx: usize) {
    let cols = 8;
    let kw = 84.0;
    let kh = 62.0;
    let gap = 8.0;
    for (i, &ch) in KB_CHARS.iter().enumerate() {
        let col = i % cols;
        let row = i / cols;
        let kx = x + col as f32 * (kw + gap);
        let ky = y + row as f32 * (kh + gap);
        app.record_hit(kx, ky, kw, kh, HitAction::CompactKb(i));
        let foc = idx == i;
        r.fill_rect(kx, ky, kw, kh, if foc { palette::INK } else { palette::CARD });
        if !foc {
            r.stroke_rect(kx, ky, kw, kh, 1.0, palette::LINE);
        }
        let s = (ch as char).to_string();
        t.draw_centered(
            r,
            &s,
            kx,
            ky + 17.0,
            24.0,
            kw,
            foc,
            if foc { palette::INK_INV } else { palette::INK },
        );
    }

    let ay = y + 5.0 * (kh + gap) + 8.0;
    let aw = (cols as f32 * kw + (cols - 1) as f32 * gap - 2.0 * gap) / 3.0;
    for (ai, label) in ["Space", "Del", "Done"].iter().enumerate() {
        let i = KB_CHARS.len() + ai;
        let ax = x + ai as f32 * (aw + gap);
        app.record_hit(ax, ay, aw, 54.0, HitAction::CompactKb(i));
        let foc = idx == i;
        r.fill_rect(ax, ay, aw, 54.0, if foc { palette::INK } else { palette::CARD });
        if !foc {
            r.stroke_rect(ax, ay, aw, 54.0, 1.0, palette::LINE);
        }
        t.draw_centered(
            r,
            label,
            ax,
            ay + 15.0,
            22.0,
            aw,
            foc,
            if foc { palette::INK_INV } else { palette::INK_DIM },
        );
    }
}

fn handle_compact_kb_key(key: RemoteKey, idx: &mut usize, buf: &mut String) -> Option<bool> {
    let n = KB_CHARS.len();
    let total = n + 3;
    match key {
        RemoteKey::Left => *idx = idx.saturating_sub(1),
        RemoteKey::Right => *idx = (*idx + 1).min(total - 1),
        RemoteKey::Up => {
            if *idx >= n {
                *idx = n - 8 + (*idx - n) * 2;
            } else if *idx >= 8 {
                *idx -= 8;
            }
        }
        RemoteKey::Down => {
            if *idx < n - 8 {
                *idx += 8;
            } else if *idx < n {
                *idx = n + ((*idx % 8) / 3).min(2);
            }
        }
        RemoteKey::Ok => {
            if *idx < n {
                buf.push(KB_CHARS[*idx] as char);
            } else if *idx == n {
                buf.push(' ');
            } else if *idx == n + 1 {
                buf.pop();
            } else {
                return Some(true);
            }
        }
        RemoteKey::Back => return Some(false),
        _ => {}
    }
    None
}
