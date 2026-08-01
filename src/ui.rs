use ratatui::{
    Frame,
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Gauge, List, ListItem, ListState, Paragraph, Wrap},
};
use unicode_width::UnicodeWidthStr;

use crate::{
    api::QUALITY_LEVELS,
    app::{App, InputMode, View},
};

const INK: Color = Color::Rgb(32, 36, 40);
const MUTED: Color = Color::Rgb(122, 128, 133);
const SILVER: Color = Color::Rgb(212, 215, 216);
const PAPER: Color = Color::Rgb(242, 241, 236);
const BLUE: Color = Color::Rgb(45, 112, 181);
const SOFT_BLUE: Color = Color::Rgb(126, 174, 220);

pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    frame.render_widget(
        Block::default().style(Style::default().bg(PAPER).fg(INK)),
        area,
    );

    if area.width < 64 || area.height < 18 {
        frame.render_widget(
            Paragraph::new("Rotune 需要至少 64×18 的终端窗口")
                .alignment(Alignment::Center)
                .style(Style::default().fg(INK).bg(PAPER)),
            area,
        );
        return;
    }

    let rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(7),
            Constraint::Length(2),
        ])
        .split(area);

    draw_header(frame, rows[0], app);
    draw_body(frame, rows[1], app);
    draw_now_playing(frame, rows[2], app);
    draw_footer(frame, rows[3], app);
}

fn draw_header(frame: &mut Frame, area: Rect, app: &App) {
    let title = Line::from(vec![
        Span::styled(
            "  ROTUNE",
            Style::default().fg(INK).add_modifier(Modifier::BOLD),
        ),
        Span::styled("  music, with a turn", Style::default().fg(MUTED)),
    ]);
    let quality = QUALITY_LEVELS
        .get(app.state.quality)
        .map(|(_, label)| *label)
        .unwrap_or("自动");
    let right = if app.busy {
        format!("处理中  ·  {quality}  ")
    } else if app.player_ready {
        format!("● READY  ·  {quality}  ")
    } else {
        format!("○ NO MPV  ·  {quality}  ")
    };
    let right_width = right.width() as u16;
    frame.render_widget(
        Paragraph::new(title)
            .block(
                Block::default()
                    .borders(Borders::BOTTOM)
                    .border_style(Style::default().fg(SILVER)),
            )
            .style(Style::default().bg(PAPER)),
        area,
    );
    let right_area = Rect::new(
        area.right().saturating_sub(right_width + 1),
        area.y,
        (right_width + 1).min(area.width),
        2,
    );
    frame.render_widget(
        Paragraph::new(right)
            .alignment(Alignment::Right)
            .style(Style::default().fg(if app.player_ready { BLUE } else { MUTED })),
        right_area,
    );
}

fn draw_body(frame: &mut Frame, area: Rect, app: &App) {
    let show_wheel = area.width >= 104;
    let constraints = if show_wheel {
        vec![
            Constraint::Length(21),
            Constraint::Min(42),
            Constraint::Length(24),
        ]
    } else {
        vec![Constraint::Length(21), Constraint::Min(42)]
    };
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(constraints)
        .split(area);
    draw_menu(frame, columns[0], app);
    draw_content(frame, columns[1], app);
    if show_wheel {
        draw_wheel(frame, columns[2], app);
    }
}

fn draw_menu(frame: &mut Frame, area: Rect, app: &App) {
    let items = View::ALL
        .iter()
        .enumerate()
        .map(|(index, view)| {
            let count = match view {
                View::Search => app.results.len(),
                View::Queue => app.state.queue.len(),
                View::History => app.state.play_history.len(),
                View::Lyrics => usize::from(!app.lyrics.is_empty()),
            };
            ListItem::new(Line::from(vec![
                Span::styled(format!(" {}  ", index + 1), Style::default().fg(MUTED)),
                Span::raw(view.title()),
                Span::styled(format!("  {count}"), Style::default().fg(MUTED)),
            ]))
        })
        .collect::<Vec<_>>();
    let selected = View::ALL.iter().position(|view| *view == app.view);
    let mut state = ListState::default().with_selected(selected);
    let list = List::new(items)
        .block(panel(" MENU "))
        .highlight_style(
            Style::default()
                .fg(Color::White)
                .bg(BLUE)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("▶");
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_content(frame: &mut Frame, area: Rect, app: &App) {
    if app.view == View::Lyrics {
        draw_lyrics(frame, area, app);
        return;
    }
    let tracks = app.visible_tracks();
    let items = tracks
        .iter()
        .enumerate()
        .map(|(index, track)| {
            let duration = format_duration(track.duration_ms as f64 / 1000.0);
            let first = Line::from(vec![
                Span::styled(format!(" {:02}  ", index + 1), Style::default().fg(MUTED)),
                Span::styled(
                    track.name.clone(),
                    Style::default().add_modifier(Modifier::BOLD),
                ),
            ]);
            let second = Line::from(vec![
                Span::raw("      "),
                Span::styled(
                    format!("{}  ·  {}", track.artist, duration),
                    Style::default().fg(MUTED),
                ),
            ]);
            ListItem::new(vec![first, second])
        })
        .collect::<Vec<_>>();
    let title = format!(
        " {} · {} 首 ",
        app.view.title().to_uppercase(),
        tracks.len()
    );
    let mut state = ListState::default().with_selected((!tracks.is_empty()).then_some(app.cursor));
    let list = List::new(items)
        .block(panel(&title))
        .highlight_style(Style::default().fg(Color::White).bg(BLUE))
        .highlight_symbol("▸");
    frame.render_stateful_widget(list, area, &mut state);
}

fn draw_lyrics(frame: &mut Frame, area: Rect, app: &App) {
    let text = if app.lyrics.trim().is_empty() {
        "播放歌曲后，这里会显示歌词。".to_owned()
    } else {
        strip_lrc_timestamps(&app.lyrics)
    };
    frame.render_widget(
        Paragraph::new(text)
            .block(panel(" 歌词 "))
            .style(Style::default().fg(INK).bg(PAPER))
            .alignment(Alignment::Center)
            .wrap(Wrap { trim: true }),
        area,
    );
}

fn draw_wheel(frame: &mut Frame, area: Rect, app: &App) {
    let icon = if app.snapshot.paused { "▶" } else { "Ⅱ" };
    let wheel = vec![
        Line::from(""),
        Line::from(Span::styled(
            "MENU",
            Style::default().fg(MUTED).add_modifier(Modifier::BOLD),
        )),
        Line::from(Span::styled("╭─────────╮", Style::default().fg(SILVER))),
        Line::from(vec![
            Span::styled("│  ◀  ", Style::default().fg(MUTED)),
            Span::styled(icon, Style::default().fg(BLUE).add_modifier(Modifier::BOLD)),
            Span::styled("  ▶  │", Style::default().fg(MUTED)),
        ]),
        Line::from(Span::styled("╰─────────╯", Style::default().fg(SILVER))),
        Line::from(Span::styled("  CLICK WHEEL", Style::default().fg(MUTED))),
    ];
    frame.render_widget(
        Paragraph::new(wheel)
            .block(panel(" CONTROLS "))
            .alignment(Alignment::Center)
            .style(Style::default().bg(PAPER)),
        area,
    );
}

fn draw_now_playing(frame: &mut Frame, area: Rect, app: &App) {
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Length(10),
            Constraint::Min(36),
            Constraint::Length(18),
        ])
        .split(area);
    let playing = app.current.as_ref();
    let state_label = if app.current.is_none() {
        "  ○\n STOPPED"
    } else if app.snapshot.paused {
        "  ▶\n PAUSED"
    } else {
        "  ♪\n PLAYING"
    };
    frame.render_widget(
        Paragraph::new(state_label)
            .block(panel(" NOW "))
            .alignment(Alignment::Center)
            .style(
                Style::default()
                    .fg(BLUE)
                    .bg(PAPER)
                    .add_modifier(Modifier::BOLD),
            ),
        columns[0],
    );

    let detail_rows = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(2),
            Constraint::Length(2),
            Constraint::Length(2),
        ])
        .split(columns[1]);
    let title = playing
        .map(|track| track.name.as_str())
        .unwrap_or("尚未播放");
    let subtitle = playing
        .map(|track| format!("{}  ·  {}", track.artist, app.current_quality))
        .unwrap_or_else(|| "按 / 开始搜索".to_owned());
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("  {title}"),
                Style::default().fg(INK).add_modifier(Modifier::BOLD),
            ),
            Span::styled(format!("\n  {subtitle}"), Style::default().fg(MUTED)),
        ]))
        .style(Style::default().bg(PAPER)),
        detail_rows[0],
    );
    let duration = app.snapshot.duration.max(
        playing
            .map(|track| track.duration_ms as f64 / 1000.0)
            .unwrap_or_default(),
    );
    let ratio = if duration > 0.0 {
        (app.snapshot.elapsed / duration).clamp(0.0, 1.0)
    } else {
        0.0
    };
    frame.render_widget(
        Gauge::default()
            .ratio(ratio)
            .gauge_style(Style::default().fg(BLUE).bg(SILVER))
            .label(format!(
                "{}  /  {}",
                format_duration(app.snapshot.elapsed),
                format_duration(duration)
            )),
        Rect::new(
            detail_rows[1].x + 2,
            detail_rows[1].y,
            detail_rows[1].width.saturating_sub(4),
            1,
        ),
    );

    frame.render_widget(
        Paragraph::new(vec![
            Line::from(Span::styled("VOLUME", Style::default().fg(MUTED))),
            Line::from(Span::styled(
                format!(
                    "{:>3.0}%  {}",
                    app.snapshot.volume,
                    volume_bar(app.snapshot.volume)
                ),
                Style::default().fg(SOFT_BLUE).add_modifier(Modifier::BOLD),
            )),
        ])
        .block(panel(" LEVEL "))
        .alignment(Alignment::Center)
        .style(Style::default().bg(PAPER)),
        columns[2],
    );
}

fn draw_footer(frame: &mut Frame, area: Rect, app: &App) {
    let (status, help) = match &app.input {
        InputMode::Normal => (
            app.status.clone(),
            "↑↓ 选择  Enter 播放  Space 暂停  ←→ 跳转  +/- 音量  Tab 页面  q 退出".to_owned(),
        ),
        InputMode::Search(value) => (
            format!("搜索 › {value}▌"),
            "Enter 确认  Esc 取消".to_owned(),
        ),
        InputMode::Playlist(value) => (
            format!("歌单 ID › {value}▌"),
            "Enter 确认  Esc 取消".to_owned(),
        ),
    };
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(48), Constraint::Percentage(52)])
        .split(area);
    frame.render_widget(
        Paragraph::new(format!("  {status}"))
            .style(Style::default().fg(BLUE).bg(Color::Rgb(228, 230, 228))),
        columns[0],
    );
    frame.render_widget(
        Paragraph::new(format!("{help}  "))
            .alignment(Alignment::Right)
            .style(Style::default().fg(MUTED).bg(Color::Rgb(228, 230, 228))),
        columns[1],
    );
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .title(title)
        .borders(Borders::ALL)
        .border_style(Style::default().fg(SILVER))
        .style(Style::default().fg(INK).bg(PAPER))
}

fn format_duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "--:--".to_owned();
    }
    let seconds = seconds.round() as u64;
    format!("{}:{:02}", seconds / 60, seconds % 60)
}

fn volume_bar(volume: f64) -> String {
    let filled = ((volume.clamp(0.0, 100.0) / 20.0).round() as usize).min(5);
    format!("{}{}", "●".repeat(filled), "○".repeat(5 - filled))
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
        .join("\n\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn removes_all_lrc_timestamps() {
        assert_eq!(
            strip_lrc_timestamps("[00:01.00]one\n[00:02][00:03]two"),
            "one\n\ntwo"
        );
    }

    #[test]
    fn formats_duration() {
        assert_eq!(format_duration(125.0), "2:05");
        assert_eq!(format_duration(0.0), "--:--");
    }
}
