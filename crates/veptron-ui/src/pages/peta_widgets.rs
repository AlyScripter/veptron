//! Floating overlay HUD widgets for `Peta` matching Flutter's `navigation_widget.dart`,
//! `search_bar_widget.dart`, `search_results_widget.dart`, `weather_time_widget.dart`,
//! `heading_hud.dart`, `in_app_notification_widget.dart`, and `dashboard_layout.dart`.

use std::time::{Duration, Instant};

use egui::{
    Align, Align2, Area, Color32, CornerRadius, Frame, Id, Layout, Margin, Order, Pos2, Rect,
    RichText, Sense, Stroke, Ui, Vec2,
};
use veptron_core::{AppCommand, RouteState};

use crate::icons::{icon_image, LucideIcon};
use crate::map_data::{heading_to_cardinal, PredefinedTrip, TripCategory, WeatherUiIcon};
use crate::state::{
    ActivePage, DashboardUiState, DashboardViewData, ToastKind, TripDispatchStatus,
};
use crate::theme::{Radii, Spacing, ThemeTokens};

/// Top-left `SearchBarWidget` + `SearchResultsWidget` dropdown (350ms debounce spinner).
pub(crate) fn show_search_bar_and_dropdown(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &mut DashboardUiState,
) {
    let bar_w = 360.0_f32.min((rect.width() - 40.0).max(240.0));
    let bar_h = 46.0_f32;
    let inset_left = 20.0_f32;
    let inset_top = 20.0_f32;

    if state.map.search_loading {
        if let Some(until) = state.map.search_debounce_until {
            if Instant::now() >= until {
                state.map.search_loading = false;
                state.map.search_debounce_until = None;
            } else {
                ui.ctx().request_repaint();
            }
        }
    }

    Area::new(Id::unique("veptron_peta_search"))
        .order(Order::Foreground)
        .fixed_pos(Pos2::new(rect.left() + inset_left, rect.top() + inset_top))
        .show(ui.ctx(), |ui| {
            ui.set_width(bar_w);
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(Radii::CARD))
                .inner_margin(Margin::symmetric(14, 6))
                .shadow(t.card_shadow)
                .show(ui, |ui| {
                    ui.set_min_height(bar_h - 12.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.add(icon_image(LucideIcon::Search, 16.0, t.text_secondary));

                        let edit = egui::TextEdit::singleline(&mut state.map.search_query)
                            .hint_text("Search destination...")
                            .frame(egui::Frame::NONE)
                            .desired_width(bar_w - 92.0);
                        let resp = ui.add(edit);
                        if resp.clicked() || resp.gained_focus() {
                            state.map.search_dropdown_open = true;
                        }
                        if resp.changed() {
                            state.map.search_dropdown_open = true;
                            if state.map.search_query.is_empty() {
                                state.map.search_loading = false;
                                state.map.search_debounce_until = None;
                            } else {
                                state.map.search_loading = true;
                                state.map.search_debounce_until =
                                    Some(Instant::now() + Duration::from_millis(350));
                            }
                        }

                        if !state.map.search_query.is_empty() || state.map.search_dropdown_open {
                            let (c_rect, c_resp) =
                                ui.allocate_exact_size(Vec2::splat(22.0), Sense::click());
                            ui.painter().circle_filled(c_rect.center(), 11.0, t.bg_raised);
                            icon_image(LucideIcon::X, 13.0, t.text_secondary).paint_at(
                                ui,
                                Rect::from_center_size(c_rect.center(), Vec2::splat(13.0)),
                            );
                            if c_resp.clicked() {
                                state.map.search_query.clear();
                                state.map.search_dropdown_open = false;
                                state.map.search_loading = false;
                            }
                        }
                    });
                });

            if state.map.search_dropdown_open {
                ui.add_space(Spacing::S8);
                show_search_results_dropdown(ui, t, bar_w, state);
            }
        });
}

fn show_search_results_dropdown(
    ui: &mut Ui,
    t: &ThemeTokens,
    width: f32,
    state: &mut DashboardUiState,
) {
    let q = state.map.search_query.trim().to_lowercase();
    let matching: Vec<usize> = state
        .map
        .map_bundle
        .predefined_trips
        .iter()
        .enumerate()
        .filter(|(_, trip)| {
            q.is_empty()
                || trip.name.to_lowercase().contains(&q)
                || trip.description.to_lowercase().contains(&q)
                || trip.dest_label.to_lowercase().contains(&q)
        })
        .map(|(i, _)| i)
        .collect();

    let mut preview_idx: Option<usize> = None;
    let mut confirm_idx: Option<usize> = None;

    Frame::new()
        .fill(t.bg_surface)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::CARD))
        .inner_margin(Margin::symmetric(0, 8))
        .shadow(t.hud_shadow)
        .show(ui, |ui| {
            ui.set_width(width);
            if state.map.search_loading {
                ui.vertical_centered(|ui| {
                    ui.add_space(Spacing::S24);
                    paint_arc_spinner(ui, t.accent_primary, 24.0, 2.5);
                    ui.add_space(Spacing::S24);
                });
            } else if matching.is_empty() {
                ui.vertical_centered(|ui| {
                    ui.add_space(Spacing::S24);
                    ui.add(icon_image(LucideIcon::SearchX, 32.0, t.text_muted));
                    ui.add_space(Spacing::S12);
                    ui.label(RichText::new("No results found").size(14.0).color(t.text_secondary));
                    ui.add_space(Spacing::S24);
                });
            } else {
                // Render all 6 predefined BRIN trips directly so dropdown is never clipped to 1 row
                for (pos, &idx) in matching.iter().enumerate() {
                    if pos > 0 {
                        let (div_r, _) =
                            ui.allocate_exact_size(Vec2::new(width, 1.0), Sense::hover());
                        ui.painter().line_segment(
                            [
                                Pos2::new(div_r.left() + 56.0, div_r.center().y),
                                Pos2::new(div_r.right() - 16.0, div_r.center().y),
                            ],
                            Stroke::new(1.0, t.border_hairline),
                        );
                    }
                    let trip = &state.map.map_bundle.predefined_trips[idx];
                    let (clicked_row, clicked_eye) = show_trip_result_row(ui, t, width, trip);
                    if clicked_eye {
                        preview_idx = Some(idx);
                    } else if clicked_row {
                        confirm_idx = Some(idx);
                    }
                }
            }
        });

    if let Some(idx) = preview_idx {
        let trip = state.map.map_bundle.predefined_trips[idx].clone();
        state.map.search_query.clone_from(&trip.name);
        state.map.search_dropdown_open = false;
        state.map.active_trip_name.clone_from(&trip.name);
        state.map.active_trip_dest_label.clone_from(&trip.dest_label);
        state.map.active_trip_waypoints = trip.waypoints.clone();
        state.map.active_trip_dest = Some(trip.destination);
        state.map.active_trip_dist_km = Some(trip.total_distance_km());
        state.map.active_trip_eta = Some(trip.formatted_duration());
        state.map.local_route_state = RouteState::Preview;
        state.map.state_transition_at = None;
        state.map.arrival_notified = false;
        state.map.fit_to_waypoints(&trip.waypoints);
        state.map.show_toast(
            Some(&format!("Route: {}", trip.name)),
            format!(
                "{} waypoints • Est: {} • {:.2} km",
                trip.waypoints.len(),
                trip.formatted_duration(),
                trip.total_distance_km()
            ),
            ToastKind::Info,
            4,
        );
    } else if let Some(idx) = confirm_idx {
        state.map.search_dropdown_open = false;
        state.map.pending_confirm_trip = Some(idx);
    }
}

fn show_trip_result_row(
    ui: &mut Ui,
    t: &ThemeTokens,
    width: f32,
    trip: &PredefinedTrip,
) -> (bool, bool) {
    let (row_rect, row_resp) = ui.allocate_exact_size(Vec2::new(width, 60.0), Sense::click());
    if row_resp.hovered() {
        ui.painter().rect_filled(row_rect, CornerRadius::ZERO, t.bg_raised);
    }

    let (fg, bg, icon) = trip_badge_style(t, trip.category);
    let badge_rect = Rect::from_min_size(
        Pos2::new(row_rect.left() + 14.0, row_rect.center().y - 19.0),
        Vec2::splat(38.0),
    );
    ui.painter().rect_filled(badge_rect, CornerRadius::same(10), bg);
    icon_image(icon, 18.0, fg)
        .paint_at(ui, Rect::from_center_size(badge_rect.center(), Vec2::splat(18.0)));

    let text_left = badge_rect.right() + 12.0;
    ui.painter().text(
        Pos2::new(text_left, row_rect.top() + 20.0),
        Align2::LEFT_CENTER,
        &trip.name,
        ThemeTokens::font_semibold(13.0),
        t.text_primary,
    );

    // Sub-row with real MapPin and Clock Lucide icons (matching Screenshot 2)
    let sub_y = row_rect.bottom() - 18.0;
    icon_image(LucideIcon::MapPin, 12.0, t.text_secondary)
        .paint_at(ui, Rect::from_center_size(Pos2::new(text_left + 6.0, sub_y), Vec2::splat(12.0)));
    let pts_text = format!("{} pts", trip.waypoints.len());
    let pts_galley =
        ui.painter().layout_no_wrap(pts_text, ThemeTokens::font_medium(11.5), t.text_secondary);
    let pts_w = pts_galley.size().x;
    ui.painter().galley(
        Pos2::new(text_left + 16.0, sub_y - pts_galley.size().y * 0.5),
        pts_galley,
        t.text_secondary,
    );

    let clock_x = text_left + 16.0 + pts_w + 14.0;
    icon_image(LucideIcon::Clock, 12.0, t.text_secondary)
        .paint_at(ui, Rect::from_center_size(Pos2::new(clock_x, sub_y), Vec2::splat(12.0)));
    ui.painter().text(
        Pos2::new(clock_x + 10.0, sub_y),
        Align2::LEFT_CENTER,
        trip.formatted_duration(),
        ThemeTokens::font_medium(11.5),
        t.text_secondary,
    );

    // Right Eye preview button + ChevronRight
    let eye_rect = Rect::from_center_size(
        Pos2::new(row_rect.right() - 44.0, row_rect.center().y),
        Vec2::splat(30.0),
    );
    let eye_resp = ui.interact(eye_rect, ui.scope_id().with(&trip.name), Sense::click());
    if eye_resp.hovered() {
        ui.painter().circle_filled(eye_rect.center(), 14.0, t.accent_subtle);
    }
    icon_image(LucideIcon::Eye, 17.0, t.accent_primary)
        .paint_at(ui, Rect::from_center_size(eye_rect.center(), Vec2::splat(17.0)));
    let eye_clicked = eye_resp.clicked();
    eye_resp.on_hover_text("Preview route & waypoints");

    icon_image(LucideIcon::ChevronRight, 16.0, t.text_muted).paint_at(
        ui,
        Rect::from_center_size(
            Pos2::new(row_rect.right() - 18.0, row_rect.center().y),
            Vec2::splat(16.0),
        ),
    );

    (row_resp.clicked() && !eye_clicked, eye_clicked)
}

fn trip_badge_style(t: &ThemeTokens, cat: TripCategory) -> (Color32, Color32, LucideIcon) {
    match cat {
        TripCategory::Tour => (t.trip_tour_fg, t.trip_tour_bg, LucideIcon::Navigation),
        TripCategory::Building => (t.trip_building_fg, t.trip_building_bg, LucideIcon::Building2),
        TripCategory::Lab => (t.trip_lab_fg, t.trip_lab_bg, LucideIcon::FlaskConical),
        TripCategory::Park => (t.trip_park_fg, t.trip_park_bg, LucideIcon::Trees),
        TripCategory::Gate => (t.trip_gate_fg, t.trip_gate_bg, LucideIcon::Shield),
    }
}

/// Compact top-right `WeatherTimeWidget(compactMode: true)` for `Kamera`, `LiDAR 3D`, and `Data`
/// matching Flutter's `dashboard_layout.dart` (`top: 12, right: 16`, height `38px`, radius `10px`).
pub(crate) fn show_weather_time_compact(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let is_large = rect.width() >= 1100.0;
    let right_inset = if is_large { 16.0 } else { 14.0 };
    let top_inset = if is_large { 12.0 } else { 10.0 };
    let time_font = if is_large { 15.0 } else { 13.0 };
    let weather_font = if is_large { 12.0 } else { 11.0 };
    let icon_size = if is_large { 16.0 } else { 14.0 };
    let gap = if is_large { 8.0 } else { 6.0 };
    let time_str = if view.local_time_hhmm.is_empty() { "00.00" } else { &view.local_time_hhmm };

    Area::new(Id::unique("veptron_compact_weather_time"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-right_inset, top_inset))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(10))
                .inner_margin(Margin::symmetric(10, 0))
                .shadow(t.card_shadow)
                .show(ui, |ui| {
                    ui.set_height(38.0);
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = gap;
                        ui.label(
                            RichText::new(time_str)
                                .font(ThemeTokens::font_semibold(time_font))
                                .color(t.text_primary),
                        );

                        if view.weather.is_loading {
                            paint_arc_spinner(ui, t.accent_primary, icon_size, 2.0);
                        } else if let Some(temp) = view.weather.temp_c {
                            let w_icon = match view.weather.icon {
                                WeatherUiIcon::Clear => LucideIcon::Sun,
                                WeatherUiIcon::Rain => LucideIcon::CloudRain,
                                WeatherUiIcon::Storm => LucideIcon::CloudLightning,
                                WeatherUiIcon::Fog => LucideIcon::CloudFog,
                                WeatherUiIcon::Cloudy => LucideIcon::Cloud,
                            };
                            ui.add(icon_image(w_icon, icon_size, t.accent_primary));
                            ui.label(
                                RichText::new(format!(
                                    "{} {:.0}°C",
                                    view.weather.condition,
                                    temp.round()
                                ))
                                .font(ThemeTokens::font_medium(weather_font))
                                .color(t.text_primary),
                            );
                        } else {
                            let resp = ui
                                .add(
                                    egui::Button::image(icon_image(
                                        LucideIcon::RefreshCw,
                                        icon_size,
                                        if view.weather.has_error {
                                            t.status_danger
                                        } else {
                                            t.text_muted
                                        },
                                    ))
                                    .frame(false),
                                )
                                .on_hover_text("Retry");
                            if resp.clicked() {
                                actions.push(AppCommand::RefreshWeather);
                            }
                        }
                    });
                });
        });
}

/// Top-right `WeatherTimeWidget` pill matching Screenshot 1 (`13.14 [rain] Light rain shower 27°C`).
pub(crate) fn show_weather_time_widget(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let is_large = rect.width() >= 1400.0;
    let right_inset = if is_large { 40.0 } else { 20.0 };
    let top_inset = if is_large { 24.0 } else { 14.0 };
    let time_str = if view.local_time_hhmm.is_empty() { "00.00" } else { &view.local_time_hhmm };

    Area::new(Id::unique("veptron_peta_weather_time"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-right_inset, top_inset))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(Radii::CARD))
                .inner_margin(Margin::symmetric(16, 12))
                .shadow(t.card_shadow)
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 10.0;
                        ui.label(
                            RichText::new(time_str)
                                .font(ThemeTokens::font_semibold(19.0))
                                .color(t.text_primary),
                        );

                        if view.weather.is_loading {
                            paint_arc_spinner(ui, t.accent_primary, 18.0, 2.0);
                        } else if let Some(temp) = view.weather.temp_c {
                            let w_icon = match view.weather.icon {
                                WeatherUiIcon::Clear => LucideIcon::Sun,
                                WeatherUiIcon::Rain => LucideIcon::CloudRain,
                                WeatherUiIcon::Storm => LucideIcon::CloudLightning,
                                WeatherUiIcon::Fog => LucideIcon::CloudFog,
                                WeatherUiIcon::Cloudy => LucideIcon::Cloud,
                            };
                            ui.add(icon_image(w_icon, 20.0, t.accent_primary));
                            ui.label(
                                RichText::new(format!(
                                    "{} {:.0}°C",
                                    view.weather.condition,
                                    temp.round()
                                ))
                                .font(ThemeTokens::font_medium(13.5))
                                .color(t.text_primary),
                            );
                        } else {
                            let resp = ui
                                .add(
                                    egui::Button::image(icon_image(
                                        LucideIcon::RefreshCw,
                                        16.0,
                                        if view.weather.has_error {
                                            t.status_danger
                                        } else {
                                            t.text_muted
                                        },
                                    ))
                                    .frame(false),
                                )
                                .on_hover_text("Retry");
                            if resp.clicked() {
                                actions.push(AppCommand::RefreshWeather);
                            }
                        }
                    });
                });
        });
}

/// Flush right-aligned `HeadingHUD` directly underneath `WeatherTimeWidget` (Screenshot 1).
pub(crate) fn show_heading_hud(ui: &Ui, t: &ThemeTokens, rect: Rect, heading_deg: f64) {
    let is_large = rect.width() >= 1400.0;
    let right_inset = if is_large { 40.0 } else { 20.0 };
    let top_inset = if is_large { 92.0 } else { 78.0 };

    let h = heading_deg.rem_euclid(360.0);
    let cardinal = heading_to_cardinal(h);

    Area::new(Id::unique("veptron_peta_heading_hud"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_TOP, Vec2::new(-right_inset, top_inset))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(Radii::CARD))
                .inner_margin(Margin::symmetric(12, 8))
                .shadow(t.card_shadow)
                .show(ui, |ui| {
                    ui.set_min_width(76.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 8.0;
                        let (arrow_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        let rad = (h as f32).to_radians();
                        let fwd = Vec2::new(rad.sin(), -rad.cos());
                        let right = Vec2::new(-fwd.y, fwd.x);
                        let c = arrow_rect.center();
                        let pts = vec![
                            c + fwd * 8.5,
                            c - fwd * 6.5 + right * 6.0,
                            c - fwd * 3.0,
                            c - fwd * 6.5 - right * 6.0,
                        ];
                        ui.painter().add(egui::Shape::convex_polygon(
                            pts,
                            t.accent_primary,
                            Stroke::NONE,
                        ));

                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            ui.label(
                                RichText::new(format!("{h:.0}°"))
                                    .font(ThemeTokens::font_semibold(15.5))
                                    .color(t.text_primary),
                            );
                            ui.label(
                                RichText::new(cardinal)
                                    .font(ThemeTokens::font_medium(11.0))
                                    .color(t.text_secondary),
                            );
                        });
                    });
                });
        });
}

/// Bottom-left route info card (`dashboard_layout.dart`) with exact fixed `360×68` geometry
/// matching Flutter's sleek card proportions on both `Map` and `Camera` at any window size.
pub(crate) fn show_bottom_destination_pill(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &mut DashboardUiState,
    actions: &mut Vec<AppCommand>,
) {
    let is_camera = state.active_page == ActivePage::Kamera;
    let width = 360.0_f32;
    let height = 68.0_f32;
    // On Camera, sit cleanly inside the dark `#0A0D12` video frame (`16+4+12 = 32` left,
    // `12+4+12 = 28` bottom) matching the Top-Left status badge & Bottom-Right host pill.
    // On Map, align vertically with the top-left SearchBar (`left: 20, bottom: 20`).
    let left_inset = if is_camera { 32.0 } else { 20.0 };
    let bottom_inset = if is_camera { 28.0 } else { 20.0 };

    let st = state.map.local_route_state;
    let dest_title = if state.map.active_trip_dest_label.is_empty() {
        &state.map.active_trip_name
    } else {
        &state.map.active_trip_dest_label
    };

    let (title, dist_str, eta_str, icon, badge_fg, badge_bg, show_cancel) = match st {
        RouteState::NoDestination => (
            "Set your destination".to_owned(),
            "-".to_owned(),
            "-".to_owned(),
            LucideIcon::MapPin,
            t.text_secondary,
            t.bg_raised,
            false,
        ),
        RouteState::Preview => (
            format!("Route: {}", state.map.active_trip_name),
            state
                .map
                .active_trip_dist_km
                .map_or_else(|| "-".to_owned(), |km| format!("{km:.1} KM")),
            state.map.active_trip_eta.clone().unwrap_or_else(|| "-".to_owned()),
            LucideIcon::Route,
            t.accent_primary,
            t.accent_subtle,
            true,
        ),
        RouteState::DestinationSet => (
            format!("Ready to head to {dest_title}"),
            state
                .map
                .active_trip_dist_km
                .map_or_else(|| "-".to_owned(), |km| format!("{km:.1} KM")),
            state.map.active_trip_eta.clone().unwrap_or_else(|| "-".to_owned()),
            LucideIcon::Play,
            t.accent_primary,
            t.accent_subtle,
            true,
        ),
        RouteState::Navigating => (
            format!("Heading to {dest_title}"),
            state
                .map
                .active_trip_dist_km
                .map_or_else(|| "-".to_owned(), |km| format!("{km:.1} KM")),
            state.map.active_trip_eta.clone().unwrap_or_else(|| "-".to_owned()),
            LucideIcon::Navigation,
            t.status_ok,
            t.status_ok_subtle,
            true,
        ),
        RouteState::Completed => (
            "You have arrived".to_owned(),
            "Arrived".to_owned(),
            "Done".to_owned(),
            LucideIcon::CircleCheck,
            t.status_ok,
            t.status_ok_subtle,
            false,
        ),
    };

    let is_non_map_page = state.active_page != ActivePage::Peta;
    let card_pos = Pos2::new(rect.left() + left_inset, rect.bottom() - bottom_inset - height);

    Area::new(Id::unique("veptron_peta_dest_pill"))
        .order(Order::Foreground)
        .fixed_pos(card_pos)
        .show(ui.ctx(), |ui| {
            let (card_rect, card_resp) =
                ui.allocate_exact_size(Vec2::new(width, height), Sense::click());

            // 1. Card surface + subtle shadow + hairline border (`12px` radius)
            if t.card_shadow != egui::Shadow::NONE {
                ui.painter()
                    .add(t.card_shadow.as_shape(card_rect, CornerRadius::same(Radii::CARD)));
            }
            ui.painter().rect_filled(card_rect, CornerRadius::same(Radii::CARD), t.bg_surface);
            ui.painter().rect_stroke(
                card_rect,
                CornerRadius::same(Radii::CARD),
                Stroke::new(1.0, t.border_hairline),
                egui::StrokeKind::Inside,
            );

            // 2. Left `34×34` status icon badge (exact Flutter proportions)
            let badge_rect = Rect::from_min_size(
                Pos2::new(card_rect.left() + 14.0, card_rect.center().y - 17.0),
                Vec2::splat(34.0),
            );
            ui.painter().rect_filled(badge_rect, CornerRadius::same(8), badge_bg);
            icon_image(icon, 17.0, badge_fg)
                .paint_at(ui, Rect::from_center_size(badge_rect.center(), Vec2::splat(17.0)));

            // 3. Optional right `30×30` red cancel circle
            let mut cancel_clicked = false;
            if show_cancel {
                let x_rect = Rect::from_center_size(
                    Pos2::new(card_rect.right() - 14.0 - 15.0, card_rect.center().y),
                    Vec2::splat(30.0),
                );
                let x_resp =
                    ui.interact(x_rect, Id::unique("veptron_dest_pill_cancel_btn"), Sense::click());
                if x_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                ui.painter().circle_filled(x_rect.center(), 14.0, t.status_danger);
                icon_image(LucideIcon::X, 14.0, Color32::WHITE)
                    .paint_at(ui, Rect::from_center_size(x_rect.center(), Vec2::splat(14.0)));
                if x_resp.clicked() {
                    cancel_clicked = true;
                    if st == RouteState::Preview {
                        state.map.clear_trip();
                        actions.push(AppCommand::CancelNavigation);
                    } else {
                        state.map.confirm_cancel_nav = true;
                    }
                }
            }

            // 4. Title + compact metrics row (exact pixel-centered vertical stack)
            let text_left = badge_rect.right() + 12.0;
            let text_right = card_rect.right() - if show_cancel { 52.0 } else { 14.0 };
            let text_clip = Rect::from_min_max(
                Pos2::new(text_left, card_rect.top() + 8.0),
                Pos2::new(text_right.max(text_left + 40.0), card_rect.bottom() - 8.0),
            );
            let painter = ui.painter_at(text_clip);

            let title_y = card_rect.center().y - 10.0;
            painter.text(
                Pos2::new(text_left, title_y),
                Align2::LEFT_CENTER,
                &title,
                ThemeTokens::font_semibold(13.0),
                t.text_primary,
            );

            let sub_y = card_rect.center().y + 10.5;
            let mut cursor_x = text_left;
            icon_image(LucideIcon::Car, 13.0, t.text_secondary).paint_at(
                ui,
                Rect::from_center_size(Pos2::new(cursor_x + 6.5, sub_y), Vec2::splat(13.0)),
            );
            cursor_x += 18.0;
            let dist_galley =
                painter.layout_no_wrap(dist_str, ThemeTokens::font_medium(12.0), t.text_primary);
            let dist_w = dist_galley.size().x;
            painter.galley(
                Pos2::new(cursor_x, sub_y - dist_galley.size().y * 0.5),
                dist_galley,
                t.text_primary,
            );
            cursor_x += dist_w + 14.0;

            icon_image(LucideIcon::Clock, 13.0, t.text_secondary).paint_at(
                ui,
                Rect::from_center_size(Pos2::new(cursor_x + 6.5, sub_y), Vec2::splat(13.0)),
            );
            cursor_x += 18.0;
            painter.text(
                Pos2::new(cursor_x, sub_y),
                Align2::LEFT_CENTER,
                eta_str,
                ThemeTokens::font_medium(12.0),
                t.text_primary,
            );

            // On non-map pages (e.g. Camera), clicking the route pill navigates to Map
            // (matching Flutter dashboard_layout.dart lines 519-524).
            if is_non_map_page && !cancel_clicked {
                if card_resp.hovered() {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                if card_resp.clicked() {
                    state.active_page = ActivePage::Peta;
                }
            }
        });
}

/// Bottom-right `CenterOnCarButton` aligned strictly with the fixed `68px` Destination Card.
pub(crate) fn show_bottom_right_controls(
    ui: &Ui,
    t: &ThemeTokens,
    _rect: Rect,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
) {
    let right_inset = 20.0_f32;
    let btn_size = 44.0_f32;
    let pill_bottom = 20.0_f32;
    let pill_h = 68.0_f32;
    let btn_bottom = pill_bottom + (pill_h - btn_size) * 0.5;
    let has_route = !state.map.active_trip_waypoints.is_empty();

    Area::new(Id::unique("veptron_peta_br_controls"))
        .order(Order::Foreground)
        .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-right_inset, -btn_bottom))
        .show(ui.ctx(), |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 10.0;
                if has_route {
                    let btn = egui::Button::image_and_text(
                        icon_image(LucideIcon::Maximize2, 16.0, t.text_primary),
                        RichText::new("View Route")
                            .font(ThemeTokens::font_medium(12.5))
                            .color(t.text_primary),
                    )
                    .fill(t.bg_surface)
                    .stroke(Stroke::new(1.0, t.border_hairline))
                    .corner_radius(CornerRadius::same(Radii::CARD))
                    .min_size(Vec2::new(0.0, btn_size));
                    if ui.add(btn).clicked() {
                        let wps = state.map.active_trip_waypoints.clone();
                        state.map.fit_to_waypoints(&wps);
                    }
                }

                let (c_rect, c_resp) =
                    ui.allocate_exact_size(Vec2::splat(btn_size), Sense::click());
                ui.painter().rect_filled(
                    c_rect,
                    CornerRadius::same(Radii::CARD),
                    if c_resp.hovered() { t.bg_raised } else { t.bg_surface },
                );
                ui.painter().rect_stroke(
                    c_rect,
                    CornerRadius::same(Radii::CARD),
                    Stroke::new(1.0, t.border_hairline),
                    egui::StrokeKind::Inside,
                );
                icon_image(LucideIcon::Crosshair, 18.0, t.accent_primary)
                    .paint_at(ui, Rect::from_center_size(c_rect.center(), Vec2::splat(18.0)));
                if c_resp.clicked() {
                    let ego = view
                        .telemetry
                        .gps
                        .filter(|g| g.is_valid())
                        .unwrap_or_else(|| state.map.map_bundle.default_center());
                    state.map.animate_to(ego, 19.0);
                }
                c_resp.on_hover_text("Center on car");
            });
        });
}

/// Dead-center `CenterNotificationCard` matching Flutter Screenshots 5 & 6 (`in_app_notification_widget.dart`).
pub(crate) fn show_center_toast(
    ui: &Ui,
    t: &ThemeTokens,
    _rect: Rect,
    state: &mut DashboardUiState,
) {
    let Some(toast) = state.map.toast.clone() else {
        return;
    };
    let elapsed = toast.created_at.elapsed().as_secs_f32();
    let dur = toast.duration.as_secs_f32().max(1.0);
    if elapsed >= dur {
        state.map.toast = None;
        return;
    }
    ui.ctx().request_repaint();

    let enter = (elapsed / 0.16).clamp(0.0, 1.0);
    let ease = 1.0 - (1.0 - enter).powi(3);
    let offset_y = (1.0 - ease) * -10.0;

    let (accent, badge_bg, icon) = match toast.kind {
        ToastKind::Success => (t.status_ok, t.status_ok_subtle, LucideIcon::CircleCheck),
        ToastKind::Warning => (t.status_warn, t.status_warn_subtle, LucideIcon::TriangleAlert),
        ToastKind::Error => (t.status_danger, t.status_danger_subtle, LucideIcon::CircleAlert),
        ToastKind::Info => (t.accent_primary, t.accent_subtle, LucideIcon::Info),
    };

    let half_rail = Spacing::RAIL_WIDTH * 0.5;
    Area::new(Id::unique("veptron_peta_center_toast"))
        .order(Order::Tooltip)
        .anchor(Align2::CENTER_CENTER, Vec2::new(half_rail, offset_y))
        .show(ui.ctx(), |ui| {
            Frame::new()
                .fill(t.bg_surface)
                .stroke(Stroke::new(1.0, t.border_hairline))
                .corner_radius(CornerRadius::same(Radii::CARD))
                .inner_margin(Margin::symmetric(16, 12))
                .shadow(t.hud_shadow)
                .show(ui, |ui| {
                    ui.set_min_width(260.0);
                    ui.set_max_width(400.0);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 12.0;
                        let (b_rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
                        ui.painter().rect_filled(b_rect, CornerRadius::same(8), badge_bg);
                        icon_image(icon, 16.0, accent).paint_at(
                            ui,
                            Rect::from_center_size(b_rect.center(), Vec2::splat(16.0)),
                        );

                        ui.vertical(|ui| {
                            ui.set_max_width(280.0);
                            if let Some(ref title) = toast.title {
                                ui.label(
                                    RichText::new(title)
                                        .font(ThemeTokens::font_semibold(13.0))
                                        .color(t.text_primary),
                                );
                                ui.label(
                                    RichText::new(&toast.message)
                                        .size(12.5)
                                        .color(t.text_secondary),
                                );
                            } else {
                                ui.label(
                                    RichText::new(&toast.message)
                                        .font(ThemeTokens::font_semibold(13.0))
                                        .color(t.text_primary),
                                );
                            }
                        });

                        let (c_rect, c_resp) =
                            ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                        ui.painter().circle_filled(c_rect.center(), 13.0, t.bg_raised);
                        icon_image(LucideIcon::X, 14.0, t.text_secondary).paint_at(
                            ui,
                            Rect::from_center_size(c_rect.center(), Vec2::splat(14.0)),
                        );
                        if c_resp.clicked() {
                            state.map.toast = None;
                        }
                    });
                });
        });
}

/// Dimmed backdrop + Confirmation Modal (`Konfirmasi Perjalanan` — Screenshot 3)
/// + Loading Modal (`Mengirim tujuan ke kendaraan...` — Screenshot 4)
/// + Cancel Confirmation Modal (`Batalkan Navigasi?`).
pub(crate) fn show_peta_modals(
    ui: &Ui,
    t: &ThemeTokens,
    rect: Rect,
    state: &mut DashboardUiState,
    view: &DashboardViewData,
    actions: &mut Vec<AppCommand>,
) {
    let show_loading = matches!(view.trip_dispatch, TripDispatchStatus::Sending { .. });
    let has_modal =
        state.map.pending_confirm_trip.is_some() || show_loading || state.map.confirm_cancel_nav;
    if !has_modal {
        return;
    }

    // Dim full screen (matching Flutter showDialog scrim)
    Area::new(Id::unique("veptron_peta_modal_backdrop"))
        .order(Order::Middle)
        .fixed_pos(rect.min)
        .show(ui.ctx(), |ui| {
            let (full, _) = ui.allocate_exact_size(rect.size(), Sense::click());
            ui.painter().rect_filled(
                full,
                CornerRadius::ZERO,
                Color32::from_rgba_unmultiplied(0, 0, 0, 128),
            );
        });

    let half_rail = Spacing::RAIL_WIDTH * 0.5;
    if show_loading {
        ui.ctx().request_repaint();
        Area::new(Id::unique("veptron_peta_loading_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::new(half_rail, 0.0))
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(t.bg_surface)
                    .stroke(Stroke::new(1.0, t.border_hairline))
                    .corner_radius(CornerRadius::same(Radii::CARD))
                    .inner_margin(Margin::symmetric(36, 28))
                    .show(ui, |ui| {
                        ui.vertical_centered(|ui| {
                            paint_arc_spinner(ui, t.accent_primary, 38.0, 3.0);
                            ui.add_space(Spacing::S20);
                            ui.label(
                                RichText::new("Sending destination to vehicle...")
                                    .size(14.0)
                                    .color(t.text_primary),
                            );
                        });
                    });
            });
        return;
    }

    if let Some(idx) = state.map.pending_confirm_trip {
        if let Some(trip) = state.map.map_bundle.predefined_trips.get(idx).cloned() {
            Area::new(Id::unique("veptron_peta_confirm_modal"))
                .order(Order::Foreground)
                .anchor(Align2::CENTER_CENTER, Vec2::new(half_rail, 0.0))
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(t.bg_surface)
                        .stroke(Stroke::new(1.0, t.border_hairline))
                        .corner_radius(CornerRadius::same(Radii::CARD))
                        .inner_margin(Margin::same(24))
                        .show(ui, |ui| {
                            ui.set_width(480.0);
                            ui.horizontal(|ui| {
                                ui.add(icon_image(LucideIcon::Navigation, 18.0, t.accent_primary));
                                ui.label(
                                    RichText::new("Trip Confirmation")
                                        .font(ThemeTokens::font_semibold(16.0))
                                        .color(t.text_primary),
                                );
                            });
                            ui.add_space(Spacing::S16);
                            ui.label(
                                RichText::new(&trip.name)
                                    .font(ThemeTokens::font_semibold(16.0))
                                    .color(t.text_primary),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(&trip.dest_label).size(13.0).color(t.text_secondary),
                            );
                            ui.add_space(Spacing::S16);

                            Frame::new()
                                .fill(t.bg_canvas)
                                .stroke(Stroke::new(1.0, t.border_hairline))
                                .corner_radius(CornerRadius::same(Radii::CARD))
                                .inner_margin(Margin::same(16))
                                .show(ui, |ui| {
                                    ui.set_min_width(ui.available_width());
                                    ui.label(
                                        RichText::new(&trip.description)
                                            .size(13.0)
                                            .color(t.text_secondary),
                                    );
                                    ui.add_space(Spacing::S12);
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 12.0;
                                        detail_chip(
                                            ui,
                                            t,
                                            LucideIcon::MapPin,
                                            &format!("{} waypoints", trip.waypoints.len()),
                                        );
                                        detail_chip(
                                            ui,
                                            t,
                                            LucideIcon::Clock,
                                            &trip.formatted_duration_long(),
                                        );
                                    });
                                });

                            ui.add_space(Spacing::S20);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.spacing_mut().item_spacing.x = 12.0;
                                let start_btn = egui::Button::image_and_text(
                                    icon_image(LucideIcon::Play, 16.0, Color32::WHITE),
                                    RichText::new("Start Trip")
                                        .font(ThemeTokens::font_medium(13.5))
                                        .color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(0x25, 0x63, 0xEB))
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(Radii::CONTROL))
                                .min_size(Vec2::new(0.0, 38.0));

                                if ui.add(start_btn).clicked() {
                                    state.map.pending_confirm_trip = None;
                                    state.map.pending_trip_idx = Some(idx);
                                    state.map.search_query.clone_from(&trip.name);
                                    actions.push(AppCommand::StartTrip {
                                        trip_name: trip.name,
                                        description: trip.description,
                                        destination: trip.destination,
                                        waypoints: trip.waypoints,
                                    });
                                }

                                let cancel_btn = egui::Button::new(
                                    RichText::new("Cancel")
                                        .font(ThemeTokens::font_medium(13.5))
                                        .color(t.text_secondary),
                                )
                                .fill(Color32::TRANSPARENT)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(0.0, 38.0));
                                if ui.add(cancel_btn).clicked() {
                                    state.map.pending_confirm_trip = None;
                                }
                            });
                        });
                });
            return;
        }
    }

    if state.map.confirm_cancel_nav {
        Area::new(Id::unique("veptron_peta_cancel_modal"))
            .order(Order::Foreground)
            .anchor(Align2::CENTER_CENTER, Vec2::new(half_rail, 0.0))
            .show(ui.ctx(), |ui| {
                Frame::new()
                    .fill(t.bg_surface)
                    .stroke(Stroke::new(1.0, t.border_hairline))
                    .corner_radius(CornerRadius::same(Radii::CARD))
                    .inner_margin(Margin::same(24))
                    .show(ui, |ui| {
                        ui.set_width(380.0);
                        ui.horizontal(|ui| {
                            ui.add(icon_image(LucideIcon::TriangleAlert, 24.0, t.status_warn));
                            ui.label(
                                RichText::new("Cancel Navigation?")
                                    .font(ThemeTokens::font_semibold(16.0))
                                    .color(t.text_primary),
                            );
                        });
                        ui.add_space(Spacing::S12);
                        let target_name = if state.map.active_trip_dest_label.is_empty() {
                            &state.map.active_trip_name
                        } else {
                            &state.map.active_trip_dest_label
                        };
                        ui.label(
                            RichText::new(format!(
                                "The vehicle will stop and navigation to \"{target_name}\" will be canceled."
                            ))
                            .size(14.0)
                            .color(t.text_primary),
                        );
                        ui.add_space(Spacing::S12);

                        Frame::new()
                            .fill(t.status_warn_subtle)
                            .stroke(Stroke::new(1.0, t.status_warn))
                            .corner_radius(CornerRadius::same(Radii::CONTROL))
                            .inner_margin(Margin::same(12))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.add(icon_image(LucideIcon::Info, 17.0, t.status_warn));
                                    ui.label(
                                        RichText::new("A stop command will be sent to the vehicle")
                                            .size(13.0)
                                            .color(t.status_warn),
                                    );
                                });
                            });

                        ui.add_space(Spacing::S16);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.spacing_mut().item_spacing.x = 12.0;
                            let stop_btn = egui::Button::image_and_text(
                                icon_image(LucideIcon::OctagonAlert, 16.0, Color32::WHITE),
                                RichText::new("Stop")
                                    .font(ThemeTokens::font_medium(13.5))
                                    .color(Color32::WHITE),
                            )
                            .fill(t.status_danger)
                            .stroke(Stroke::NONE)
                            .corner_radius(CornerRadius::same(Radii::CARD))
                            .min_size(Vec2::new(0.0, 38.0));

                            if ui.add(stop_btn).clicked() {
                                state.map.confirm_cancel_nav = false;
                                state.map.clear_trip();
                                state.map.show_toast(
                                    Some("Navigation Canceled"),
                                    "Navigation canceled, vehicle stopping.",
                                    ToastKind::Warning,
                                    3,
                                );
                                actions.push(AppCommand::CancelNavigation);
                            }

                            let keep_btn = egui::Button::new(
                                RichText::new("Continue")
                                    .font(ThemeTokens::font_medium(13.5))
                                    .color(t.text_secondary),
                            )
                            .fill(Color32::TRANSPARENT)
                            .stroke(Stroke::NONE)
                            .min_size(Vec2::new(0.0, 38.0));
                            if ui.add(keep_btn).clicked() {
                                state.map.confirm_cancel_nav = false;
                            }
                        });
                    });
            });
    }
}

fn detail_chip(ui: &mut Ui, t: &ThemeTokens, icon: LucideIcon, text: &str) {
    Frame::new()
        .fill(t.bg_raised)
        .stroke(Stroke::new(1.0, t.border_hairline))
        .corner_radius(CornerRadius::same(Radii::TAG))
        .inner_margin(Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.add(icon_image(icon, 14.0, t.accent_primary));
                ui.label(
                    RichText::new(text)
                        .font(ThemeTokens::font_medium(12.0))
                        .color(t.text_secondary),
                );
            });
        });
}

pub(crate) fn paint_arc_spinner(ui: &mut Ui, color: Color32, size: f32, stroke_w: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let t = ui.input(|i| i.time) as f32;
    let start = t * 4.5;
    let r = size * 0.42;
    let c = rect.center();
    let segs = 16usize;
    let sweep = std::f32::consts::PI * 1.35;
    let mut pts = Vec::with_capacity(segs + 1);
    for i in 0..=segs {
        let ang = start + sweep * (i as f32 / segs as f32);
        pts.push(Pos2::new(c.x + r * ang.cos(), c.y + r * ang.sin()));
    }
    ui.painter().add(egui::Shape::line(pts, Stroke::new(stroke_w, color)));
}
