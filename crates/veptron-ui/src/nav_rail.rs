//! Persistent `84px` left `SideNavRail` matching Flutter's `side_nav_rail.dart` 100%:
//! vertical gradient background (`#1565C0 -> #1976D2` Light / `#12161F -> #0A0D13` Dark),
//! 1px right border (`#1E88E5` / `#1E2430`), `vertical: 32` padding,
//! `MainAxisAlignment.spaceEvenly` across the 5 nav icons + horizontal divider +
//! rotating Light/Dark theme toggle button, animated `3×26px` edge indicator bar,
//! and natively anti-aliased diagonal-gradient `48×48px` active pill.

use std::f32::consts::TAU;
use std::time::Instant;

use egui::{
    Color32, ColorImage, CornerRadius, Frame, Id, Image, Margin, Pos2, Rect, RichText, Sense,
    Shadow, Shape, Stroke, TextureHandle, TextureOptions, Ui, Vec2,
};

use crate::icons::{icon_image, LucideIcon};
use crate::state::ActivePage;
use crate::theme::{Radii, Spacing, ThemeMode, ThemeTokens};

/// Crisp HiDPI-antialiased filled crescent moon SVG matching Flutter `Icons.dark_mode_rounded`.
const MOON_FILLED_SVG: &[u8] = br##"<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24" viewBox="0 0 24 24" fill="#ffffff"><path d="M12.3 3.2c.4-.1.7.3.5.7A7.5 7.5 0 0 0 20.1 11.2c.4-.1.8.2.7.6A9.0 9.0 0 1 1 12.3 3.2z"/></svg>"##;

/// Draw the fixed `84px` left navigation rail matching Flutter `SideNavRail` 100%.
pub fn show_side_nav_rail(
    ui: &mut Ui,
    t: &ThemeTokens,
    active_page: &mut ActivePage,
    theme_mode: &mut ThemeMode,
    theme_anim_at: &mut Option<Instant>,
) {
    egui::Panel::left("veptron_side_nav_rail")
        .exact_size(Spacing::RAIL_WIDTH)
        .resizable(false)
        .show_separator_line(false)
        .frame(Frame::new().fill(t.rail_bg).inner_margin(Margin::ZERO))
        .show(ui, |ui| {
            let full = ui.max_rect();

            // 1. Vertical gradient background (`topCenter` -> `bottomCenter`)
            paint_vertical_gradient(ui, full, t.rail_top, t.rail_bottom);

            // 2. Right border ONLY (`1.0px`, `#1E88E5` Light / `#1E2430` Dark)
            ui.painter().line_segment(
                [
                    Pos2::new(full.right() - 0.5, full.top()),
                    Pos2::new(full.right() - 0.5, full.bottom()),
                ],
                Stroke::new(1.0, t.rail_right_border),
            );

            // 3. Exact Flutter `Padding(vertical: 32)` + `Column(mainAxisAlignment: spaceEvenly)`
            //    7 children: 5 nav buttons (48px each) + 1 divider (1px) + 1 theme toggle (48px)
            let pad_v = 32.0_f32;
            let inner_top = full.top() + pad_v;
            let inner_h = (full.height() - pad_v * 2.0).max(296.0);
            let total_children_h = 5.0 * 48.0 + 1.0 + 48.0; // 289px
            let gap = ((inner_h - total_children_h) / 8.0).max(6.0);

            let mut cursor_y = inner_top + gap;

            for page in ActivePage::ALL {
                let is_active = *active_page == page;
                let row_rect = Rect::from_min_size(
                    Pos2::new(full.left(), cursor_y),
                    Vec2::new(full.width(), 48.0),
                );
                if paint_rail_button(ui, t, row_rect, page.icon(), page.label(), is_active) {
                    *active_page = page;
                }
                cursor_y += 48.0 + gap;
            }

            // Thin horizontal divider (`padding: horizontal 16` -> 52px wide, 1px thick)
            let div_y = cursor_y + 0.5;
            ui.painter().line_segment(
                [Pos2::new(full.left() + 16.0, div_y), Pos2::new(full.right() - 16.0, div_y)],
                Stroke::new(1.0, t.rail_divider),
            );
            cursor_y += 1.0 + gap;

            // Bottom Theme Toggle Button (`48×48`, centered horizontally, 300ms rotation transition)
            let toggle_rect = Rect::from_center_size(
                Pos2::new(full.center().x, cursor_y + 24.0),
                Vec2::splat(48.0),
            );
            if paint_theme_toggle_button(ui, t, toggle_rect, theme_anim_at) {
                *theme_mode = theme_mode.toggled();
                *theme_anim_at = Some(Instant::now());
            }
        });
}

/// Flutter `_RailButton`: `[3px × 26px animated bar] + 8px + [48×48 smooth diagonal-gradient pill]`
/// centered horizontally inside the `84px` rail.
fn paint_rail_button(
    ui: &mut Ui,
    t: &ThemeTokens,
    row_rect: Rect,
    icon: LucideIcon,
    label: &str,
    active: bool,
) -> bool {
    let id = ui.make_persistent_id(("veptron_rail_btn", label));

    // Centered `Row(mainAxisSize: min)`: 3px bar + 8px gap + 48px pill = 59px total width
    let total_w = 3.0 + 8.0 + 48.0;
    let group_left = row_rect.center().x - total_w * 0.5;
    let pill_rect =
        Rect::from_min_size(Pos2::new(group_left + 11.0, row_rect.top()), Vec2::splat(48.0));

    let resp = ui.interact(pill_rect, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    // Smooth 200ms active animation (`AnimatedContainer(duration: 200ms)`)
    let anim_t = ui.ctx().animate_bool_with_time(id, active, 0.20);
    let ease = 1.0 - (1.0 - anim_t).powi(3);

    // 1. Thin `3×26px` animated edge indicator bar with soft glow (natively anti-aliased)
    let bar_h = 26.0 * ease;
    if bar_h > 0.5 {
        let bar_rect = Rect::from_min_size(
            Pos2::new(group_left, row_rect.center().y - bar_h * 0.5),
            Vec2::new(3.0, bar_h),
        );
        let glow_alpha = (f32::from(t.rail_edge_glow.a()) * ease).round() as u8;
        let glow = Color32::from_rgba_unmultiplied(
            t.rail_edge_glow.r(),
            t.rail_edge_glow.g(),
            t.rail_edge_glow.b(),
            glow_alpha,
        );
        let bar_shadow = Shadow { offset: [0, 0], blur: 8, spread: 1, color: glow };
        ui.painter().add(bar_shadow.as_shape(bar_rect, CornerRadius::same(2)));
        ui.painter().rect_filled(bar_rect, CornerRadius::same(2), t.rail_edge_bar);
    }

    // 2. `48×48` rounded pill (`radius 14px`) using egui's native feathered RectShape tessellator
    //    for buttery-smooth anti-aliased corners (zero jagged raw-mesh edges!)
    let base_fill = if resp.hovered() { t.rail_hover_bg } else { t.rail_inactive_bg };
    if ease < 0.98 {
        ui.painter().rect_filled(pill_rect, CornerRadius::same(Radii::RAIL_PILL), base_fill);
    }
    if ease > 0.02 {
        let sh_alpha = (f32::from(t.rail_active_shadow.a()) * ease).round() as u8;
        let pill_shadow = Shadow {
            offset: [0, 3],
            blur: 14,
            spread: 0,
            color: Color32::from_rgba_unmultiplied(
                t.rail_active_shadow.r(),
                t.rail_active_shadow.g(),
                t.rail_active_shadow.b(),
                sh_alpha,
            ),
        };
        ui.painter().add(pill_shadow.as_shape(pill_rect, CornerRadius::same(Radii::RAIL_PILL)));

        let grad_tex = get_or_create_active_pill_gradient(ui.ctx(), t);
        Image::from_texture((grad_tex.id(), pill_rect.size()))
            .corner_radius(CornerRadius::same(Radii::RAIL_PILL))
            .tint(Color32::from_white_alpha((ease * 255.0).round() as u8))
            .paint_at(ui, pill_rect);
    }

    // 3. Crisp 22px Lucide icon with smooth color interpolation
    let fg = lerp_color(t.rail_inactive_fg, t.rail_active_fg, ease);
    let icon_rect = Rect::from_center_size(pill_rect.center(), Vec2::splat(22.0));
    icon_image(icon, 22.0, fg).paint_at(ui, icon_rect);

    let clicked = resp.clicked();
    resp.on_hover_text(RichText::new(label).size(12.0));
    clicked
}

/// Flutter `_ThemeToggleButton`: `48×48` rounded pill (`radius 14px`) with soft ambient shadow
/// and smooth `300ms` 360° `RotationTransition` when toggling Light ↔ Dark.
fn paint_theme_toggle_button(
    ui: &mut Ui,
    t: &ThemeTokens,
    rect: Rect,
    anim_at: &mut Option<Instant>,
) -> bool {
    let id = ui.make_persistent_id("veptron_rail_theme_toggle");
    let resp = ui.interact(rect, id, Sense::click());
    if resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }

    let tooltip = if t.mode.is_dark() { "Light Mode" } else { "Dark Mode" };

    let shadow = Shadow { offset: [0, 0], blur: 12, spread: 0, color: t.rail_theme_glow };
    ui.painter().add(shadow.as_shape(rect, CornerRadius::same(Radii::RAIL_PILL)));

    let bg = if resp.hovered() {
        Color32::from_rgba_unmultiplied(
            t.rail_theme_bg.r(),
            t.rail_theme_bg.g(),
            t.rail_theme_bg.b(),
            t.rail_theme_bg.a().saturating_add(24),
        )
    } else {
        t.rail_theme_bg
    };
    ui.painter().rect_filled(rect, CornerRadius::same(Radii::RAIL_PILL), bg);

    // 300ms smooth rotation transition matching Flutter `RotationTransition(turns: anim)`
    let angle = if let Some(started) = *anim_at {
        let p = (started.elapsed().as_secs_f32() / 0.30).clamp(0.0, 1.0);
        if p < 1.0 {
            ui.ctx().request_repaint();
            let ease = 1.0 - (1.0 - p).powi(3);
            ease * TAU
        } else {
            *anim_at = None;
            0.0
        }
    } else {
        0.0
    };

    // Crisp HiDPI-antialiased SVG icons matching Flutter `Icons.dark_mode_rounded` / `light_mode_rounded`
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(22.0));
    if t.mode.is_dark() {
        icon_image(LucideIcon::Sun, 22.0, t.rail_theme_fg)
            .rotate(angle, Vec2::splat(0.5))
            .paint_at(ui, icon_rect);
    } else {
        Image::from_bytes("bytes://veptron/moon_filled.svg", MOON_FILLED_SVG)
            .fit_to_exact_size(Vec2::splat(22.0))
            .tint(t.rail_theme_fg)
            .rotate(angle, Vec2::splat(0.5))
            .paint_at(ui, icon_rect);
    }

    let clicked = resp.clicked();
    resp.on_hover_text(RichText::new(tooltip).size(12.0));
    clicked
}

/// Cached `2×2` bilinear GPU diagonal-gradient texture for the active pill so `egui::Image`
/// paints silky-smooth anti-aliased rounded corners via `RectShape` feathering.
fn get_or_create_active_pill_gradient(ctx: &egui::Context, t: &ThemeTokens) -> TextureHandle {
    let key = if t.mode.is_dark() {
        Id::unique("veptron_rail_grad_dark")
    } else {
        Id::unique("veptron_rail_grad_light")
    };
    if let Some(tex) = ctx.data(|d| d.get_temp::<TextureHandle>(key)) {
        return tex;
    }
    let tl = t.rail_active_grad_start;
    let br = t.rail_active_grad_end;
    let mid = lerp_color(tl, br, 0.5);
    let img = ColorImage::new([2, 2], vec![tl, mid, mid, br]);
    let name = if t.mode.is_dark() { "veptron_rail_grad_dark" } else { "veptron_rail_grad_light" };
    let tex = ctx.load_texture(name, img, TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

fn paint_vertical_gradient(ui: &Ui, rect: Rect, top: Color32, bottom: Color32) {
    let mut mesh = egui::Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

fn lerp_color(a: Color32, b: Color32, t: f32) -> Color32 {
    let f = t.clamp(0.0, 1.0);
    let mix =
        |x: u8, y: u8| -> u8 { (f32::from(x) + (f32::from(y) - f32::from(x)) * f).round() as u8 };
    Color32::from_rgba_unmultiplied(
        mix(a.r(), b.r()),
        mix(a.g(), b.g()),
        mix(a.b(), b.b()),
        mix(a.a(), b.a()),
    )
}
