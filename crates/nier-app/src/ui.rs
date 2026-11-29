//! Shared QA-audited industrial UI primitives:
//! - Matte charcoal + anodized off-white palette (zero yellow, zero gradients, zero pills)
//! - Borderless floating nav (zero app watermark on browsing screens)
//! - Strict 3-state single focus (resting / selected-underlined / focused)
//! - Seamless 4px selective corner cuts on CTA buttons & Profile tiles
//! - Zero hint/helper text anywhere

use crate::pointer::HitAction;
use crate::state::App;
use nier_gfx::palette::{self, Color};
use nier_gfx::renderer::Renderer;
use nier_gfx::text::TextEngine;
use nier_gfx::textures::TextureCache;

pub const NAV_LABELS: [&str; 5] = ["Settings", "Search", "Discover", "Home", "Library"];

/// Floating borderless top nav: zero logo, zero border-b box, zero loud colors.
pub fn draw_floating_nav(app: &App, r: &mut Renderer, t: &mut TextEngine, active_tab: usize) {
    let mut x = 56.0;
    let y = 26.0;
    for (i, label) in NAV_LABELS.iter().enumerate() {
        let w = t.measure_width(label, 24.0, true).max(60.0);
        let is_focused = app.nav_focused && i == app.nav_idx;
        let is_selected = i == active_tab;
        app.record_hit(x - 12.0, y - 4.0, w + 24.0, 38.0, HitAction::NavTab(i));
        if is_focused {
            r.fill_rect(x - 12.0, y - 4.0, w + 24.0, 38.0, palette::INK);
            t.draw_text(r, label, x, y, 24.0, w + 20.0, true, palette::INK_INV);
        } else if is_selected {
            t.draw_text(r, label, x, y, 24.0, w + 20.0, true, palette::INK);
            r.fill_rect(x, y + 34.0, w, 3.0, palette::INK);
        } else {
            t.draw_text(r, label, x, y, 24.0, w + 20.0, false, palette::MUTED);
        }
        x += w + 48.0;
    }

    // Quiet profile name on far right ONLY when multiple profiles exist
    if app.profiles.should_show_picker() {
        t.draw_right(
            r,
            &app.profiles.active().name,
            1500.0,
            y + 2.0,
            22.0,
            364.0,
            false,
            palette::MUTED,
        );
    }
}

/// Smooth multi-stop backdrop scrim fading cleanly into matte #16181B.
/// Uses dedicated 1280px Hero GPU tier & holds previous sharp hero while loading (zero blur/black flash).
pub fn draw_hero_backdrop(
    r: &mut Renderer,
    tex: &mut TextureCache,
    primary_url: &str,
    fallback_url: &str,
    h: f32,
) {
    if let Some(handle) = tex.get_or_request_hero(primary_url, fallback_url) {
        r.draw_texture_cover(handle.id, handle.w, handle.h, 0.0, 0.0, 1920.0, h, 1.0);
    }
    // Seamless horizontal scrim fading smoothly across full width to 0.0 (zero seam)
    r.fill_scrim_h(0.0, 0.0, 760.0, h, Color::rgba(0x16181B, 0.96), Color::rgba(0x16181B, 0.50));
    r.fill_scrim_h(760.0, 0.0, 1160.0, h, Color::rgba(0x16181B, 0.50), Color::rgba(0x16181B, 0.0));
    // Vertical scrim top edge + smooth bottom fade into matte #16181B
    r.fill_scrim_v(0.0, 0.0, 1920.0, 120.0, Color::rgba(0x16181B, 0.52), Color::rgba(0x16181B, 0.0));
    let fade_h = (h * 0.42).clamp(200.0, 440.0);
    r.fill_scrim_v(0.0, h - fade_h, 1920.0, fade_h, Color::rgba(0x16181B, 0.0), palette::BG);
}

/// Sharp 90-degree 2:3 portrait poster card with optional top-right chip, bottom progress, and crisp focus ring.
#[allow(clippy::too_many_arguments)]
pub fn draw_poster_card(
    r: &mut Renderer,
    t: &mut TextEngine,
    tex: &mut TextureCache,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    poster_url: &str,
    title: &str,
    top_right_tag: &str,
    progress: f32,
    focused: bool,
) {
    r.fill_rect(x, y, w, h, palette::CARD);
    if let Some(handle) = tex.get_or_request(poster_url, 480) {
        r.draw_texture_cover(handle.id, handle.w, handle.h, x, y, w, h, 1.0);
    }
    r.fill_scrim_v(
        x,
        y + h * 0.55,
        w,
        h * 0.45,
        Color::rgba(0x16181B, 0.0),
        Color::rgba(0x16181B, 0.92),
    );

    if !top_right_tag.is_empty() {
        let tw = t.measure_width(top_right_tag, 18.0, true) + 16.0;
        r.fill_rect(x + w - tw - 8.0, y + 8.0, tw, 26.0, Color::rgba(0x16181B, 0.88));
        t.draw_centered(
            r,
            top_right_tag,
            x + w - tw - 8.0,
            y + 10.0,
            18.0,
            tw,
            true,
            palette::INK,
        );
    }

    t.draw_text(
        r,
        title,
        x + 12.0,
        y + h - 34.0,
        20.0,
        w - 24.0,
        focused,
        palette::INK,
    );

    if progress > 0.02 && progress <= 0.96 {
        r.fill_rect(x, y + h - 4.0, w, 4.0, palette::LINE);
        r.fill_rect(x, y + h - 4.0, w * progress.clamp(0.0, 1.0), 4.0, palette::INK);
    }

    if focused {
        r.draw_card_focus(x, y, w, h);
    } else {
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE);
    }
}

/// 16:9 Continue Watching card with NEW / drop-day badge and flush progress bar.
#[allow(clippy::too_many_arguments)]
pub fn draw_wide_card(
    r: &mut Renderer,
    t: &mut TextEngine,
    tex: &mut TextureCache,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    img_url: &str,
    fallback_url: &str,
    title: &str,
    badge: &str,
    badge_inverted: bool,
    progress: f32,
    focused: bool,
) {
    r.fill_rect(x, y, w, h, palette::CARD);
    if let Some(handle) = tex.get_or_request_fallback(img_url, fallback_url, 560) {
        r.draw_texture_cover(handle.id, handle.w, handle.h, x, y, w, h, 1.0);
    }
    r.fill_scrim_v(
        x,
        y + h * 0.45,
        w,
        h * 0.55,
        Color::rgba(0x16181B, 0.0),
        Color::rgba(0x16181B, 0.94),
    );

    if !badge.is_empty() {
        let bw = t.measure_width(badge, 18.0, true) + 18.0;
        let bx = if badge_inverted { x + 10.0 } else { x + w - bw - 10.0 };
        let bg = if badge_inverted { palette::INK } else { Color::rgba(0x16181B, 0.90) };
        let fg = if badge_inverted { palette::INK_INV } else { palette::INK_DIM };
        r.fill_rect(bx, y + 10.0, bw, 28.0, bg);
        t.draw_centered(r, badge, bx, y + 13.0, 18.0, bw, true, fg);
    }

    t.draw_text(
        r,
        title,
        x + 14.0,
        y + h - 38.0,
        21.0,
        w - 28.0,
        focused,
        palette::INK,
    );

    if progress > 0.02 && progress <= 0.96 {
        r.fill_rect(x, y + h - 4.0, w, 4.0, palette::LINE);
        r.fill_rect(x, y + h - 4.0, w * progress.clamp(0.0, 1.0), 4.0, palette::INK);
    }

    if focused {
        r.draw_card_focus(x, y, w, h);
    } else {
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE);
    }
}

/// Seamless unbroken 5px chamfered CTA button (strictly 3-state).
pub fn draw_chamfer_btn(
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    focused: bool,
) {
    if focused {
        r.fill_chamfer(x, y, w, h, 6.0, palette::INK);
        t.draw_centered(r, label, x, y + (h - 24.0) * 0.5, 22.0, w, true, palette::INK_INV);
    } else {
        r.fill_chamfer_bordered(x, y, w, h, 6.0, 1.5, palette::LINE_HI, palette::CARD);
        t.draw_centered(r, label, x, y + (h - 24.0) * 0.5, 22.0, w, false, palette::INK_DIM);
    }
}

/// Crisp 90-degree filter/OSD tab with strict 3-state separation:
/// focused = inverted white; selected = dark + 2px white underline; resting = quiet matte.
pub fn draw_tab(
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    selected: bool,
    focused: bool,
) {
    if focused {
        r.fill_rect(x, y, w, h, palette::INK);
        t.draw_centered(r, label, x, y + (h - 22.0) * 0.5, 20.0, w, true, palette::INK_INV);
    } else if selected {
        r.fill_rect(x, y, w, h, palette::CARD);
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE_HI);
        r.fill_rect(x, y + h - 3.0, w, 3.0, palette::INK);
        t.draw_centered(r, label, x, y + (h - 22.0) * 0.5, 20.0, w, true, palette::INK);
    } else {
        r.fill_rect(x, y, w, h, palette::PANEL);
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE);
        t.draw_centered(r, label, x, y + (h - 22.0) * 0.5, 20.0, w, false, palette::MUTED);
    }
}

/// Crisp 90-degree dropdown trigger button with geometric vector chevron (zero missing-glyph boxes).
#[allow(clippy::too_many_arguments)]
pub fn draw_dropdown_btn(
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    label: &str,
    active: bool,
    focused: bool,
    open: bool,
) {
    let fg = if focused || open {
        r.fill_rect(x, y, w, h, palette::INK);
        palette::INK_INV
    } else if active {
        r.fill_rect(x, y, w, h, palette::CARD);
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE_HI);
        r.fill_rect(x, y + h - 3.0, w, 3.0, palette::INK);
        palette::INK
    } else {
        r.fill_rect(x, y, w, h, palette::PANEL);
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE);
        palette::INK_DIM
    };
    t.draw_text(
        r,
        label,
        x + 14.0,
        y + (h - 22.0) * 0.5,
        20.0,
        w - 42.0,
        focused || open || active,
        fg,
    );
    r.draw_chevron_down(x + w - 18.0, y + h * 0.52, 10.0, fg);
}

/// Crisp matte floating dropdown menu anchored cleanly beneath a filter button.
#[allow(clippy::too_many_arguments)]
pub fn draw_dropdown_menu(
    app: &App,
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    items: &[String],
    selected_idx: usize,
    focus_idx: usize,
    make_action: impl Fn(usize) -> HitAction,
) {
    if items.is_empty() {
        return;
    }
    let max_vis = items.len().min(8);
    let row_h = 46.0;
    let pad = 6.0;
    let total_h = pad * 2.0 + max_vis as f32 * row_h;
    let clamped_x = x.min(1864.0 - w).max(56.0);

    // Full-screen modal backdrop absorbs clicks outside dropdown; PopupBody absorbs inner padding clicks.
    app.record_hit(0.0, 0.0, 1920.0, 1080.0, HitAction::PopupBackdrop);
    app.record_hit(clamped_x, y, w, total_h, HitAction::PopupBody);

    // Subtle dark backdrop shadow for clean depth over poster cards
    r.fill_rect(clamped_x + 4.0, y + 6.0, w, total_h, Color::rgba(0x000000, 0.55));
    r.fill_rect(clamped_x, y, w, total_h, palette::PANEL);
    r.stroke_rect(clamped_x, y, w, total_h, 1.5, palette::LINE_HI);

    let scroll = if focus_idx >= max_vis {
        (focus_idx + 1 - max_vis).min(items.len().saturating_sub(max_vis))
    } else {
        0
    };

    for vi in 0..max_vis {
        let idx = scroll + vi;
        let Some(label) = items.get(idx) else { break };
        let ry = y + pad + vi as f32 * row_h;
        app.record_hit(clamped_x + 4.0, ry, w - 8.0, row_h, make_action(idx));
        let is_foc = idx == focus_idx;
        let is_sel = idx == selected_idx;
        if is_foc {
            r.fill_rect(clamped_x + 4.0, ry, w - 8.0, row_h, palette::SURFACE_HI);
            r.fill_rect(clamped_x + 4.0, ry, 4.0, row_h, palette::INK);
        }
        t.draw_text(
            r,
            label,
            clamped_x + 18.0,
            ry + (row_h - 22.0) * 0.5,
            20.0,
            w - 52.0,
            is_foc || is_sel,
            if is_foc || is_sel { palette::INK } else { palette::INK_DIM },
        );
        if is_sel {
            t.draw_right(
                r,
                "✓",
                clamped_x + w - 42.0,
                ry + (row_h - 22.0) * 0.5,
                20.0,
                28.0,
                true,
                palette::INK,
            );
        }
    }
}

/// Crisp 90-degree list row (Settings / Streams): lifted surface + 4px crisp left bar on focus.
pub fn draw_list_row(
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    left: &str,
    right: &str,
    focused: bool,
) {
    if focused {
        r.fill_rect(x, y, w, h, palette::SURFACE_HI);
        r.stroke_rect(x, y, w, h, 1.0, Color::rgba(0xE8EAE6, 0.48));
        r.fill_rect(x, y, 4.0, h, palette::INK);
        t.draw_text(r, left, x + 18.0, y + (h - 24.0) * 0.5, 22.0, w * 0.55, true, palette::INK);
        t.draw_right(r, right, x + w * 0.45, y + (h - 22.0) * 0.5, 21.0, w * 0.55 - 16.0, true, palette::INK);
    } else {
        r.fill_rect(x, y, w, h, palette::PANEL);
        r.stroke_rect(x, y, w, h, 1.0, palette::LINE);
        t.draw_text(r, left, x + 18.0, y + (h - 24.0) * 0.5, 22.0, w * 0.55, false, palette::INK_DIM);
        t.draw_right(r, right, x + w * 0.45, y + (h - 22.0) * 0.5, 21.0, w * 0.55 - 16.0, false, palette::MUTED);
    }
}

/// Compact inline metadata line: quiet IMDb chip + borderless year/runtime + drop day (ongoing only).
pub fn draw_meta_strip(
    r: &mut Renderer,
    t: &mut TextEngine,
    x: f32,
    y: f32,
    imdb: &str,
    year: &str,
    runtime: &str,
    drop_day: &str,
    ongoing: bool,
) {
    let mut cx = x;
    if !imdb.is_empty() {
        let label = format!("IMDb {imdb}");
        let w = t.measure_width(&label, 20.0, true) + 20.0;
        r.fill_rect(cx, y, w, 30.0, palette::CARD);
        r.stroke_rect(cx, y, w, 30.0, 1.0, palette::LINE_HI);
        t.draw_centered(r, &label, cx, y + 4.0, 20.0, w, true, palette::INK);
        cx += w + 16.0;
    }

    let mut plain = String::new();
    if !year.is_empty() {
        plain.push_str(year);
    }
    if !runtime.is_empty() {
        if !plain.is_empty() {
            plain.push_str("  ·  ");
        }
        plain.push_str(runtime);
    }
    if !plain.is_empty() {
        let pw = t.measure_width(&plain, 21.0, false);
        t.draw_text(r, &plain, cx, y + 3.0, 21.0, pw + 20.0, false, palette::INK_DIM);
        cx += pw + 18.0;
    }

    // Episode drop day badge strictly ONLY on ongoing shows!
    if ongoing && !drop_day.is_empty() {
        let w = t.measure_width(drop_day, 20.0, true) + 20.0;
        r.fill_rect(cx, y, w, 30.0, palette::CARD);
        r.stroke_rect(cx, y, w, 30.0, 1.0, palette::LINE_HI);
        t.draw_centered(r, drop_day, cx, y + 4.0, 20.0, w, true, palette::INK);
    }
}
