use std::cmp::Ordering;

use eframe::egui::{
    self, Align, Align2, Color32, FontId, Frame, Id, Layout, Margin, Rect, Response, RichText,
    Sense, Stroke, StrokeKind, pos2, vec2,
};

use crate::{
    api::Track,
    app::{App, View},
};

const BG: Color32 = Color32::from_rgb(16, 17, 20);
const PANEL: Color32 = Color32::from_rgb(24, 25, 29);
const PANEL_RAISED: Color32 = Color32::from_rgb(35, 36, 42);
const TEXT: Color32 = Color32::from_rgb(246, 246, 248);
const MUTED: Color32 = Color32::from_rgb(158, 159, 166);
const ACCENT: Color32 = Color32::from_rgb(244, 74, 91);
const BORDER: Color32 = Color32::from_rgb(55, 56, 63);

pub fn configure(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = BG;
    visuals.override_text_color = Some(TEXT);
    visuals.selection.bg_fill = Color32::from_rgb(87, 35, 44);
    visuals.selection.stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.widgets.inactive.bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
    visuals.widgets.inactive.bg_stroke = Stroke::NONE;
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(45, 38, 42);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(45, 38, 42);
    visuals.widgets.hovered.bg_stroke = Stroke::NONE;
    visuals.widgets.active.bg_fill = Color32::from_rgb(95, 38, 48);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = vec2(8.0, 8.0);
    style.spacing.button_padding = vec2(10.0, 7.0);
    style.visuals.widgets.inactive.corner_radius = egui::CornerRadius::same(8);
    style.visuals.widgets.hovered.corner_radius = egui::CornerRadius::same(8);
    style.visuals.widgets.active.corner_radius = egui::CornerRadius::same(8);
    ctx.set_style(style);
}

pub fn draw(ctx: &egui::Context, app: &mut App) {
    draw_player_bar(ctx, app);
    draw_sidebar(ctx, app);

    egui::CentralPanel::default()
        .frame(Frame::new().fill(BG).inner_margin(Margin::same(24)))
        .show(ctx, |ui| {
            draw_header(ui, app);
            ui.add_space(12.0);

            if app.view == View::Lyrics {
                draw_lyrics(ui, app);
            } else {
                draw_cover_flow(ui, app);
                draw_selected_track(ui, app, ctx);
            }
        });
}

fn draw_sidebar(ctx: &egui::Context, app: &mut App) {
    egui::SidePanel::left("library")
        .exact_width(270.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(PANEL)
                .inner_margin(Margin::symmetric(18, 22)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("coda").size(23.0).strong().color(TEXT));
                ui.label(RichText::new("MUSIC").size(9.0).strong().color(ACCENT));
            });
            ui.add_space(18.0);

            for view in View::ALL {
                let count = match view {
                    View::Search => app.results.len(),
                    View::Queue => app.state.queue.len(),
                    View::History => app.state.play_history.len(),
                    View::Lyrics => usize::from(!app.lyrics.is_empty()),
                };
                let label = format!("{}   {count}", view.title());
                if ui
                    .add_sized(
                        [ui.available_width(), 34.0],
                        egui::Button::new(
                            RichText::new(label).size(13.0).color(if app.view == view {
                                TEXT
                            } else {
                                MUTED
                            }),
                        )
                        .selected(app.view == view),
                    )
                    .clicked()
                {
                    app.set_view(view);
                }
            }

            ui.add_space(16.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                RichText::new(app.view.title().to_uppercase())
                    .size(10.0)
                    .strong()
                    .color(MUTED),
            );

            let tracks = app.visible_tracks().to_vec();
            let list_height = (ui.available_height() - 178.0).max(120.0);
            egui::ScrollArea::vertical()
                .id_salt("track-list")
                .auto_shrink([false, false])
                .max_height(list_height)
                .show(ui, |ui| {
                    if tracks.is_empty() {
                        ui.add_space(20.0);
                        ui.label(RichText::new(empty_message(app.view)).color(MUTED));
                    }
                    for (index, track) in tracks.iter().enumerate() {
                        let selected = index == app.cursor;
                        let response = ui.add_sized(
                            [ui.available_width(), 50.0],
                            egui::Button::new(
                                RichText::new(format!("{}\n{}", track.name, track.artist))
                                    .size(12.0)
                                    .color(if selected { TEXT } else { MUTED }),
                            )
                            .selected(selected),
                        );
                        if response.clicked() {
                            app.select_index(index);
                        }
                        if response.double_clicked() {
                            app.select_index(index);
                            app.prepare_selected(ctx.clone());
                        }
                    }
                });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            ui.label(
                RichText::new("PLAYLIST ID")
                    .size(10.0)
                    .strong()
                    .color(MUTED),
            );
            let response = ui.add_sized(
                [ui.available_width(), 32.0],
                egui::TextEdit::singleline(&mut app.playlist_id).hint_text("NetEase playlist ID"),
            );
            let submit =
                response.lost_focus() && ui.input(|input| input.key_pressed(egui::Key::Enter));
            if ui
                .add_sized(
                    [ui.available_width(), 31.0],
                    egui::Button::new("Load playlist"),
                )
                .clicked()
                || submit
            {
                app.start_playlist(ui.ctx().clone());
            }
            if app.view == View::Queue && !tracks.is_empty() {
                ui.add_space(6.0);
                if ui
                    .add_sized(
                        [ui.available_width(), 29.0],
                        egui::Button::new("Remove selected"),
                    )
                    .clicked()
                {
                    app.remove_selected();
                }
            }
        });
}

fn draw_header(ui: &mut egui::Ui, app: &mut App) {
    let height = 56.0;
    let full_width = ui.available_width();
    ui.allocate_ui_with_layout(
        vec2(full_width, height),
        Layout::left_to_right(Align::Center),
        |ui| {
            let side_width = (full_width * 0.22).clamp(140.0, 190.0);
            let right_width = (full_width * 0.20).clamp(132.0, 180.0);
            ui.allocate_ui_with_layout(
                vec2(side_width, height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(app.view.title())
                                .size(22.0)
                                .strong()
                                .color(TEXT),
                        );
                        ui.label(RichText::new(&app.status).size(11.0).color(MUTED));
                    });
                },
            );

            let center_width = (full_width - side_width - right_width).max(220.0);
            ui.allocate_ui_with_layout(
                vec2(center_width, height),
                Layout::left_to_right(Align::Center),
                |ui| {
                    let input_width = (center_width - 68.0).max(130.0);
                    let response = ui.add_sized(
                        [input_width, 36.0],
                        egui::TextEdit::singleline(&mut app.search_query)
                            .hint_text("Search songs, artists, albums"),
                    );
                    let submit = response.lost_focus()
                        && ui.input(|input| input.key_pressed(egui::Key::Enter));
                    if ui
                        .add_sized(
                            [60.0, 36.0],
                            egui::Button::new(RichText::new("Search").size(12.0)),
                        )
                        .clicked()
                        || submit
                    {
                        app.start_search(ui.ctx().clone());
                    }
                },
            );

            ui.allocate_ui_with_layout(
                vec2(right_width, height),
                Layout::right_to_left(Align::Center),
                |ui| {
                    let ready = app.player_ready;
                    if app.busy {
                        ui.spinner();
                    }
                    ui.label(
                        RichText::new(if ready { "READY" } else { "OFFLINE" })
                            .size(10.0)
                            .strong()
                            .color(if ready { ACCENT } else { MUTED }),
                    );
                    if ui
                        .add_sized(
                            [58.0, 30.0],
                            egui::Button::new(
                                RichText::new(app.quality_label()).size(11.0).color(ACCENT),
                            ),
                        )
                        .on_hover_text("Change audio quality")
                        .clicked()
                    {
                        app.cycle_quality();
                    }
                },
            );
        },
    );
}

fn draw_cover_flow(ui: &mut egui::Ui, app: &mut App) {
    let tracks = app.visible_tracks().to_vec();
    let height = (ui.available_height() - 116.0).max(300.0);
    let (rect, response) =
        ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());

    if tracks.is_empty() {
        draw_empty_state(ui, rect, app.view);
        return;
    }

    if response.hovered() {
        let scroll = ui.input(|input| input.smooth_scroll_delta);
        let amount = if scroll.x.abs() > scroll.y.abs() {
            scroll.x
        } else {
            -scroll.y
        };
        if amount > 4.0 {
            app.move_selection(1);
        } else if amount < -4.0 {
            app.move_selection(-1);
        }
    }

    let preload_start = app.cursor.saturating_sub(3);
    let preload_end = (app.cursor + 4).min(tracks.len());
    for track in &tracks[preload_start..preload_end] {
        app.ensure_cover(track, ui.ctx().clone());
    }

    let max_size = (rect.height() * 0.62)
        .min(rect.width() * 0.34)
        .clamp(190.0, 330.0);
    let card_center_y = rect.top() + rect.height() * 0.43;
    let mut visible = tracks
        .iter()
        .enumerate()
        .filter_map(|(index, track)| {
            let offset = index as f32 - app.flow_position;
            (offset.abs() <= 3.4).then_some((index, track, offset))
        })
        .collect::<Vec<_>>();
    visible.sort_by(|left, right| {
        right
            .2
            .abs()
            .partial_cmp(&left.2.abs())
            .unwrap_or(Ordering::Equal)
    });

    for (index, track, offset) in visible {
        let distance = offset.abs();
        let center_weight = (1.0 - distance).clamp(0.0, 1.0);
        let height = max_size * (0.68 + center_weight * 0.32);
        let width = height * (0.72 + center_weight * 0.28);
        let first_step = max_size * 0.56;
        let extra_step = max_size * 0.23;
        let x_offset = if distance <= 1.0 {
            offset * first_step
        } else {
            offset.signum() * (first_step + (distance - 1.0) * extra_step)
        };
        let center = pos2(rect.center().x + x_offset, card_center_y + distance * 8.0);
        let card = Rect::from_center_size(center, vec2(width, height));

        draw_cover_card(ui, app, track, card, center_weight, index == app.cursor);
        let interaction = ui.interact(card, Id::new(("cover", &track.id)), Sense::click());
        if interaction.clicked() {
            app.select_index(index);
        }
        if interaction.double_clicked() {
            app.select_index(index);
            app.prepare_selected(ui.ctx().clone());
        }
    }

    ui.painter().text(
        pos2(rect.center().x, rect.bottom() - 12.0),
        Align2::CENTER_BOTTOM,
        "左右键 / 触控板 / 点击封面",
        FontId::proportional(11.0),
        MUTED,
    );
}

fn draw_cover_card(
    ui: &egui::Ui,
    app: &App,
    track: &Track,
    rect: Rect,
    center_weight: f32,
    selected: bool,
) {
    let painter = ui.painter();
    let radius = 12;
    let shadow = rect.translate(vec2(0.0, 12.0)).expand(7.0);
    painter.rect_filled(
        shadow,
        radius,
        Color32::from_black_alpha((72.0 + center_weight * 70.0) as u8),
    );
    painter.rect_filled(rect, radius, PANEL_RAISED);

    if let Some(texture) = app.cover_texture(&track.cover_url) {
        painter.image(
            texture.id(),
            rect,
            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
            Color32::WHITE,
        );

        let reflection_height = rect.height() * 0.22;
        let reflection = Rect::from_min_size(
            pos2(rect.left(), rect.bottom() + 8.0),
            vec2(rect.width(), reflection_height),
        );
        painter.image(
            texture.id(),
            reflection,
            Rect::from_min_max(pos2(0.0, 1.0), pos2(1.0, 0.78)),
            Color32::from_white_alpha((18.0 + center_weight * 16.0) as u8),
        );
    } else {
        let initial = track.name.chars().next().unwrap_or('R');
        painter.text(
            rect.center(),
            Align2::CENTER_CENTER,
            initial,
            FontId::proportional(rect.height() * 0.28),
            Color32::from_rgb(102, 112, 134),
        );
    }

    painter.rect_stroke(
        rect,
        radius,
        Stroke::new(
            1.0_f32,
            if selected {
                Color32::from_white_alpha(92)
            } else {
                BORDER
            },
        ),
        StrokeKind::Inside,
    );

    if !selected {
        painter.rect_filled(
            rect,
            radius,
            Color32::from_black_alpha((72.0 * (1.0 - center_weight)) as u8),
        );
    }
}

fn draw_selected_track(ui: &mut egui::Ui, app: &mut App, ctx: &egui::Context) {
    let Some(track) = app.selected().cloned() else {
        return;
    };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(RichText::new(&track.name).size(22.0).strong().color(TEXT));
            let album = if track.album.is_empty() {
                track.artist.clone()
            } else {
                format!("{}  ·  {}", track.artist, track.album)
            };
            ui.label(RichText::new(album).size(12.0).color(MUTED));
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if ui
                .add_sized(
                    [100.0, 36.0],
                    egui::Button::new(RichText::new("Play").size(12.0).color(TEXT)),
                )
                .clicked()
            {
                app.prepare_selected(ctx.clone());
            }
            if ui
                .add_sized(
                    [100.0, 36.0],
                    egui::Button::new(RichText::new("Add to queue").size(12.0).color(MUTED)),
                )
                .clicked()
            {
                app.add_selected();
            }
        });
    });
}

fn draw_empty_state(ui: &egui::Ui, rect: Rect, view: View) {
    let painter = ui.painter();
    let disc = Rect::from_center_size(rect.center() - vec2(0.0, 28.0), vec2(150.0, 150.0));
    painter.circle_filled(disc.center(), 75.0, PANEL_RAISED);
    painter.circle_stroke(disc.center(), 75.0, Stroke::new(1.0_f32, BORDER));
    painter.circle_filled(disc.center(), 22.0, BG);
    painter.circle_filled(disc.center(), 7.0, ACCENT);
    painter.text(
        rect.center() + vec2(0.0, 82.0),
        Align2::CENTER_CENTER,
        empty_message(view),
        FontId::proportional(15.0),
        MUTED,
    );
}

fn draw_lyrics(ui: &mut egui::Ui, app: &App) {
    let title = app
        .current
        .as_ref()
        .map(|track| track.name.as_str())
        .unwrap_or("尚未播放");
    ui.add_space(18.0);
    ui.vertical_centered(|ui| {
        ui.label(RichText::new(title).size(24.0).strong());
        if let Some(track) = &app.current {
            ui.label(RichText::new(&track.artist).color(MUTED));
        }
    });
    ui.add_space(24.0);

    let lyrics = strip_lrc_timestamps(&app.lyrics);
    egui::ScrollArea::vertical()
        .id_salt("lyrics")
        .auto_shrink([false, false])
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.vertical_centered(|ui| {
                if lyrics.is_empty() {
                    ui.label(
                        RichText::new("播放歌曲后，这里会显示歌词")
                            .size(16.0)
                            .color(MUTED),
                    );
                } else {
                    for line in lyrics.lines() {
                        ui.label(RichText::new(line).size(17.0).line_height(Some(27.0)));
                    }
                }
            });
        });
}

fn draw_player_bar(ctx: &egui::Context, app: &mut App) {
    egui::TopBottomPanel::bottom("player")
        .exact_height(112.0)
        .resizable(false)
        .frame(
            Frame::new()
                .fill(Color32::from_rgb(22, 23, 27))
                .inner_margin(Margin::symmetric(24, 12))
                .stroke(Stroke::new(1.0_f32, BORDER)),
        )
        .show(ctx, |ui| {
            let height = 86.0;
            let width = ui.available_width();
            let side_width = (width * 0.26).clamp(220.0, 250.0);
            let center_width = (width - side_width * 2.0).max(250.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.allocate_ui_with_layout(
                    vec2(side_width, height),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        if let Some(track) = &app.current {
                            let cover_rect =
                                ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover()).0;
                            if let Some(texture) = app.cover_texture(&track.cover_url) {
                                ui.painter().image(
                                    texture.id(),
                                    cover_rect,
                                    Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                                    Color32::WHITE,
                                );
                            } else {
                                ui.painter().rect_filled(cover_rect, 7.0, PANEL_RAISED);
                                ui.painter().text(
                                    cover_rect.center(),
                                    Align2::CENTER_CENTER,
                                    track.name.chars().next().unwrap_or('♪'),
                                    FontId::proportional(22.0),
                                    MUTED,
                                );
                            }
                        } else {
                            let cover_rect =
                                ui.allocate_exact_size(vec2(52.0, 52.0), Sense::hover()).0;
                            ui.painter().rect_filled(cover_rect, 7.0, PANEL_RAISED);
                            ui.painter().text(
                                cover_rect.center(),
                                Align2::CENTER_CENTER,
                                "♪",
                                FontId::proportional(22.0),
                                MUTED,
                            );
                        }
                        ui.add_space(10.0);
                        let title = app
                            .current
                            .as_ref()
                            .map(|track| track.name.as_str())
                            .unwrap_or("Nothing playing");
                        let artist = app
                            .current
                            .as_ref()
                            .map(|track| track.artist.as_str())
                            .unwrap_or("Choose an album to start");
                        ui.vertical(|ui| {
                            ui.label(RichText::new(title).size(14.0).strong().color(TEXT));
                            ui.label(RichText::new(artist).size(11.0).color(MUTED));
                            if !app.current_quality.is_empty() {
                                ui.label(
                                    RichText::new(&app.current_quality).size(10.0).color(ACCENT),
                                );
                            }
                        });
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(center_width, height),
                    Layout::top_down(Align::Center),
                    |ui| {
                        ui.set_width(center_width);
                        ui.horizontal_centered(|ui| {
                            if control_button(ui, ControlIcon::Previous, false, 28.0).clicked() {
                                app.play_relative(-1, ctx.clone());
                            }
                            if control_button(ui, ControlIcon::Text("−10"), false, 34.0).clicked()
                            {
                                app.seek(-10);
                            }
                            let playing = app.current.is_some() && !app.snapshot.paused;
                            let icon = if playing {
                                ControlIcon::Pause
                            } else {
                                ControlIcon::Play
                            };
                            if control_button(ui, icon, true, 42.0).clicked() {
                                if app.current.is_some() {
                                    app.toggle_pause();
                                } else {
                                    app.prepare_selected(ctx.clone());
                                }
                            }
                            if control_button(ui, ControlIcon::Text("+10"), false, 34.0).clicked() {
                                app.seek(10);
                            }
                            if control_button(ui, ControlIcon::Next, false, 28.0).clicked() {
                                app.play_relative(1, ctx.clone());
                            }
                        });
                        ui.add_space(4.0);
                        let duration = app.snapshot.duration.max(
                            app.current
                                .as_ref()
                                .map(|track| track.duration_ms as f64 / 1000.0)
                                .unwrap_or_default(),
                        );
                        let ratio = if duration > 0.0 {
                            (app.snapshot.elapsed / duration).clamp(0.0, 1.0) as f32
                        } else {
                            0.0
                        };
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format_duration(app.snapshot.elapsed))
                                    .size(10.0)
                                    .color(MUTED),
                            );
                            ui.add_sized(
                                [(center_width - 100.0).max(134.0), 4.0],
                                egui::ProgressBar::new(ratio).fill(ACCENT),
                            );
                            ui.label(
                                RichText::new(format_duration(duration))
                                    .size(10.0)
                                    .color(MUTED),
                            );
                        });
                    },
                );
                ui.allocate_ui_with_layout(
                    vec2(side_width, height),
                    Layout::right_to_left(Align::Center),
                    |ui| {
                        let mut volume = app.snapshot.volume;
                        let changed = ui
                            .add(
                                egui::Slider::new(&mut volume, 0.0..=100.0)
                                    .show_value(false)
                                    .trailing_fill(true),
                            )
                            .on_hover_text(format!("Volume {volume:.0}%"))
                            .changed();
                        ui.label(
                            RichText::new(format!("{volume:.0}%"))
                                .size(11.0)
                                .color(MUTED),
                        );
                        ui.label(RichText::new("◖").size(15.0).color(MUTED));
                        if changed {
                            app.change_volume(volume);
                        }
                    },
                );
            });
        });
}

#[derive(Clone, Copy)]
enum ControlIcon {
    Previous,
    Play,
    Pause,
    Next,
    Text(&'static str),
}

fn control_button(ui: &mut egui::Ui, icon: ControlIcon, primary: bool, diameter: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(diameter, diameter), Sense::click());
    let painter = ui.painter();
    let hovered = response.hovered();
    if primary {
        painter.circle_filled(
            rect.center(),
            diameter * 0.5,
            if hovered {
                ACCENT.gamma_multiply(0.82)
            } else {
                ACCENT
            },
        );
    } else {
        if hovered {
            painter.circle_filled(
                rect.center(),
                diameter * 0.47,
                Color32::from_rgb(45, 38, 42),
            );
        }
    }
    paint_control_icon(
        painter,
        rect,
        icon,
        if primary || hovered { TEXT } else { MUTED },
    );
    response
}

fn paint_control_icon(painter: &egui::Painter, rect: Rect, icon: ControlIcon, color: Color32) {
    let center = rect.center();
    let unit = rect.width() / 10.0;
    match icon {
        ControlIcon::Play => {
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(center.x - unit, center.y - unit * 1.7),
                    pos2(center.x - unit, center.y + unit * 1.7),
                    pos2(center.x + unit * 1.8, center.y),
                ],
                color,
                Stroke::NONE,
            ));
        }
        ControlIcon::Pause => {
            let bar = vec2(unit * 0.75, unit * 3.2);
            painter.rect_filled(
                Rect::from_center_size(center - vec2(unit, 0.0), bar),
                1.0,
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(center + vec2(unit, 0.0), bar),
                1.0,
                color,
            );
        }
        ControlIcon::Previous | ControlIcon::Next => {
            let direction = if matches!(icon, ControlIcon::Previous) {
                -1.0
            } else {
                1.0
            };
            let bar_center = center + vec2(direction * unit * 1.65, 0.0);
            painter.rect_filled(
                Rect::from_center_size(bar_center, vec2(unit * 0.55, unit * 3.3)),
                1.0,
                color,
            );
            painter.add(egui::Shape::convex_polygon(
                vec![
                    pos2(center.x + direction * unit * 1.25, center.y),
                    pos2(center.x - direction * unit * 1.15, center.y - unit * 1.65),
                    pos2(center.x - direction * unit * 1.15, center.y + unit * 1.65),
                ],
                color,
                Stroke::NONE,
            ));
        }
        ControlIcon::Text(label) => {
            painter.text(
                center,
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(rect.width() * 0.34),
                color,
            );
        }
    }
}

fn empty_message(view: View) -> &'static str {
    match view {
        View::Search => "搜索音乐后，专辑封面会出现在这里",
        View::Queue => "播放队列还是空的",
        View::History => "还没有最近播放",
        View::Lyrics => "播放歌曲后显示歌词",
    }
}

fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "--:--".to_owned();
    }
    let seconds = seconds.round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn strip_lrc_timestamps(lyrics: &str) -> String {
    lyrics
        .lines()
        .map(|line| {
            let mut rest = line.trim();
            while rest.starts_with('[') {
                let Some(end) = rest.find(']') else { break };
                rest = &rest[end + 1..];
            }
            rest.trim()
        })
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_all_lrc_timestamps() {
        assert_eq!(
            strip_lrc_timestamps("[00:01.00]one\n[00:02][00:03]two"),
            "one\ntwo"
        );
    }

    #[test]
    fn formats_duration_value() {
        assert_eq!(format_duration(125.0), "2:05");
        assert_eq!(format_duration(0.0), "--:--");
    }
}
