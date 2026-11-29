//! Screen 1 (Profiles) & Screen 2 (Stremio Login).
//! Zero header bar, zero app logo, zero hint text, strictly 1 focused element.

use crate::pointer::HitAction;
use crate::state::{App, Screen};
use crate::ui;
use nier_gfx::palette;
use nier_gfx::qr;
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_platform::input::RemoteKey;

const KB_CHARS: &[u8] = b"abcdefghijklmnopqrstuvwxyz0123456789@._-";

pub fn draw_profiles(app: &App, r: &mut Renderer, t: &mut TextEngine) {
    if app.adding_profile {
        draw_add_profile_modal(app, r, t);
        return;
    }

    t.draw_centered(r, "PROFILES", 0.0, 290.0, 22.0, 1920.0, true, palette::MUTED);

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
        let focused = i == app.prof_idx;
        let border = if focused { palette::INK } else { palette::LINE_HI };
        let fill = if focused { palette::CARD } else { palette::PANEL };
        r.fill_chamfer_bordered(x, y, tile_w, tile_h, 6.0, if focused { 2.5 } else { 1.5 }, border, fill);

        let initial = p
            .name
            .chars()
            .next()
            .unwrap_or('P')
            .to_ascii_uppercase()
            .to_string();
        let box_bg = if focused { palette::INK } else { palette::SURFACE_HI };
        let box_fg = if focused { palette::INK_INV } else { palette::INK };
        r.fill_rect(x + 24.0, y + 24.0, 68.0, 68.0, box_bg);
        t.draw_centered(r, &initial, x + 24.0, y + 40.0, 34.0, 68.0, true, box_fg);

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
            t.draw_text(r, "Main", x + 24.0, y + tile_h - 36.0, 19.0, 140.0, false, palette::MUTED);
        }
    }

    // "+ Add" tile (up to 6 profiles)
    if can_add {
        let add_idx = app.profiles.profiles.len();
        let ax = start_x + add_idx as f32 * (tile_w + gap);
        app.record_hit(ax, y, tile_w, tile_h, HitAction::ProfileAdd);
        let add_focused = app.prof_idx == add_idx;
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
}

fn draw_add_profile_modal(app: &App, r: &mut Renderer, t: &mut TextEngine) {
    let x = 560.0;
    let y = 210.0;
    let w = 800.0;
    let h = 640.0;
    app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
    app.record_hit(x, y, w, h, HitAction::PopupBody);
    r.fill_rect(x, y, w, h, palette::PANEL);
    r.stroke_rect(x, y, w, h, 1.5, palette::LINE_HI);
    t.draw_text(r, "New Profile", x + 36.0, y + 30.0, 28.0, 400.0, true, palette::INK);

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
    if app.adding_profile {
        if let Some(done) = handle_compact_kb_key(
            key,
            &mut app.profile_kb_idx,
            &mut app.profile_name_buf,
        ) {
            if done && !app.profile_name_buf.trim().is_empty() {
                let name = app.profile_name_buf.trim().to_string();
                if let Some(id) = app.profiles.add_local_profile(&name).map(|p| p.id.clone()) {
                    app.profiles.save(&app.data_dir);
                    app.adding_profile = false;
                    app.profile_name_buf.clear();
                    app.select_profile(&id);
                    return;
                }
            }
            app.adding_profile = false;
            app.profile_name_buf.clear();
        }
        return;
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
        RemoteKey::Ok => {
            if can_add && app.prof_idx == app.profiles.profiles.len() {
                app.adding_profile = true;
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
