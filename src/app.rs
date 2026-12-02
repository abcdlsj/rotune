use std::{
    collections::HashMap,
    path::Path,
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use eframe::egui::{self, FontData, FontDefinitions, FontFamily, TextureHandle, TextureOptions};

use crate::{
    api::{MusicApi, QUALITY_LEVELS, Stream, Track},
    player::{Player, Snapshot},
    storage::State,
    ui,
};

const TICK_RATE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Search,
    Queue,
    History,
    Lyrics,
}

impl View {
    pub const ALL: [Self; 4] = [Self::Search, Self::Queue, Self::History, Self::Lyrics];

    pub fn title(self) -> &'static str {
        match self {
            Self::Search => "发现",
            Self::Queue => "播放队列",
            Self::History => "最近播放",
            Self::Lyrics => "歌词",
        }
    }
}

struct DecodedCover {
    size: [usize; 2],
    rgba: Vec<u8>,
}

enum TaskResult {
    Search(String, Result<Vec<Track>, String>),
    Playlist(Result<Vec<Track>, String>),
    Prepared(Track, Result<(Stream, String), String>),
    Cover(String, Result<DecodedCover, String>),
}

enum CoverState {
    Loading,
    Ready(TextureHandle),
    Failed,
}

pub struct App {
    pub view: View,
    pub search_query: String,
    pub playlist_id: String,
    pub results: Vec<Track>,
    pub state: State,
    pub cursor: usize,
    pub flow_position: f32,
    pub current: Option<Track>,
    pub current_quality: String,
    pub lyrics: String,
    pub snapshot: Snapshot,
    pub status: String,
    pub busy: bool,
    pub player_ready: bool,
    api: MusicApi,
    player: Option<Player>,
    covers: HashMap<String, CoverState>,
    tx: Sender<TaskResult>,
    rx: Receiver<TaskResult>,
    last_active: bool,
    last_tick: Instant,
}

impl App {
    pub fn new(creation_context: &eframe::CreationContext<'_>) -> Result<Self> {
        configure_fonts(&creation_context.egui_ctx);
        ui::configure(&creation_context.egui_ctx);

        let api = MusicApi::new()?;
        let state = State::load();
        let (tx, rx) = mpsc::channel();
        let player = Player::discover();
        let player_ready = player.is_ok();
        let status = if player_ready {
            "搜索一首歌，转动封面开始播放".to_owned()
        } else {
            "mpv not found. Browsing only.".to_owned()
        };

        Ok(Self {
            view: View::Search,
            search_query: String::new(),
            playlist_id: String::new(),
            results: Vec::new(),
            state,
            cursor: 0,
            flow_position: 0.0,
            current: None,
            current_quality: String::new(),
            lyrics: String::new(),
            snapshot: Snapshot {
                volume: 80.0,
                ..Snapshot::default()
            },
            status,
            busy: false,
            player_ready,
            api,
            player: player.ok(),
            covers: HashMap::new(),
            tx,
            rx,
            last_active: false,
            last_tick: Instant::now(),
        })
    }

    pub fn visible_tracks(&self) -> &[Track] {
        match self.view {
            View::Search => &self.results,
            View::Queue => &self.state.queue,
            View::History => &self.state.play_history,
            View::Lyrics => &[],
        }
    }

    pub fn selected(&self) -> Option<&Track> {
        self.visible_tracks().get(self.cursor)
    }

    pub fn set_view(&mut self, view: View) {
        self.view = view;
        self.cursor = 0;
        self.flow_position = 0.0;
    }

    pub fn select_index(&mut self, index: usize) {
        let len = self.visible_tracks().len();
        if len > 0 {
            self.cursor = index.min(len - 1);
        }
    }

    pub fn move_selection(&mut self, delta: isize) {
        let len = self.visible_tracks().len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = (self.cursor as isize + delta).clamp(0, len as isize - 1) as usize;
    }

    pub fn start_search(&mut self, repaint: egui::Context) {
        let keyword = self.search_query.trim().to_owned();
        if keyword.is_empty() || self.busy {
            return;
        }
        self.busy = true;
        self.status = format!("正在搜索「{keyword}」…");
        let api = self.api.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = api.search(&keyword).map_err(|error| error.to_string());
            let _ = tx.send(TaskResult::Search(keyword, result));
            repaint.request_repaint();
        });
    }

    pub fn start_playlist(&mut self, repaint: egui::Context) {
        let id = self.playlist_id.trim().to_owned();
        if self.busy {
            return;
        }
        if id.parse::<u64>().is_err() {
            self.status = "Invalid playlist ID.".to_owned();
            return;
        }
        self.busy = true;
        self.status = format!("正在载入歌单 {id}…");
        let api = self.api.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = api.playlist(&id).map_err(|error| error.to_string());
            let _ = tx.send(TaskResult::Playlist(result));
            repaint.request_repaint();
        });
    }

    pub fn prepare_selected(&mut self, repaint: egui::Context) {
        let Some(track) = self.selected().cloned() else {
            self.status = "No track selected.".to_owned();
            return;
        };
        self.prepare(track, repaint);
    }

    fn prepare(&mut self, track: Track, repaint: egui::Context) {
        if self.busy {
            return;
        }
        self.busy = true;
        self.status = format!("正在解析「{}」…", track.name);
        let api = self.api.clone();
        let tx = self.tx.clone();
        let quality = self.state.quality;
        thread::spawn(move || {
            let result = api
                .resolve_stream(&track.id, quality)
                .map(|stream| {
                    let lyrics = api.lyrics(&track.id).unwrap_or_default();
                    (stream, lyrics)
                })
                .map_err(|error| error.to_string());
            let _ = tx.send(TaskResult::Prepared(track, result));
            repaint.request_repaint();
        });
    }

    pub fn add_selected(&mut self) {
        let Some(track) = self.selected().cloned() else {
            return;
        };
        if self.state.queue.iter().any(|item| item.id == track.id) {
            self.status = "这首歌已经在播放队列中".to_owned();
        } else {
            self.status = format!("已加入播放队列 · {}", track.name);
            self.state.queue.push(track);
            let _ = self.state.save();
        }
    }

    pub fn remove_selected(&mut self) {
        if self.view == View::Queue && self.cursor < self.state.queue.len() {
            let track = self.state.queue.remove(self.cursor);
            self.cursor = self.cursor.min(self.state.queue.len().saturating_sub(1));
            self.flow_position = self.cursor as f32;
            self.status = format!("已移出播放队列 · {}", track.name);
            let _ = self.state.save();
        }
    }

    pub fn toggle_pause(&mut self) {
        if let Some(player) = &mut self.player
            && let Err(error) = player.toggle_pause()
        {
            self.status = format!("Pause failed: {error}");
        }
    }

    pub fn seek(&mut self, seconds: i64) {
        if let Some(player) = &mut self.player
            && let Err(error) = player.seek(seconds)
        {
            self.status = format!("Seek failed: {error}");
        }
    }

    pub fn change_volume(&mut self, volume: f64) {
        if let Some(player) = &mut self.player {
            let volume = volume.clamp(0.0, 100.0);
            match player.set_volume(volume) {
                Ok(()) => self.snapshot.volume = volume,
                Err(error) => self.status = format!("Volume failed: {error}"),
            }
        }
    }

    pub fn play_relative(&mut self, delta: isize, repaint: egui::Context) {
        if self.state.queue.is_empty() || self.busy {
            return;
        }
        let current = self.current.as_ref().and_then(|playing| {
            self.state
                .queue
                .iter()
                .position(|item| item.id == playing.id)
        });
        let index = match current {
            Some(index) => {
                (index as isize + delta).rem_euclid(self.state.queue.len() as isize) as usize
            }
            None if delta < 0 => self.state.queue.len() - 1,
            None => 0,
        };
        self.prepare(self.state.queue[index].clone(), repaint);
    }

    pub fn cycle_quality(&mut self) {
        self.state.quality = (self.state.quality + 1) % QUALITY_LEVELS.len();
        let (_, label) = QUALITY_LEVELS[self.state.quality];
        self.status = format!("音质设为 {label}，下一首生效");
        let _ = self.state.save();
    }

    pub fn quality_label(&self) -> &'static str {
        QUALITY_LEVELS
            .get(self.state.quality)
            .map(|(_, label)| *label)
            .unwrap_or("自动")
    }

    pub fn cover_texture(&self, url: &str) -> Option<&TextureHandle> {
        match self.covers.get(url) {
            Some(CoverState::Ready(texture)) => Some(texture),
            _ => None,
        }
    }

    pub fn ensure_cover(&mut self, track: &Track, repaint: egui::Context) {
        let url = track.cover_url.trim();
        if url.is_empty() || self.covers.contains_key(url) {
            return;
        }
        self.covers.insert(url.to_owned(), CoverState::Loading);
        let api = self.api.clone();
        let tx = self.tx.clone();
        let url = url.to_owned();
        thread::spawn(move || {
            let decoded = api
                .cover(&url)
                .and_then(|bytes| image::load_from_memory(&bytes).map_err(Into::into))
                .map(|image| {
                    let image = image.thumbnail(720, 720).to_rgba8();
                    DecodedCover {
                        size: [image.width() as usize, image.height() as usize],
                        rgba: image.into_raw(),
                    }
                })
                .map_err(|error| error.to_string());
            let _ = tx.send(TaskResult::Cover(url, decoded));
            repaint.request_repaint();
        });
    }

    fn consume_tasks(&mut self, ctx: &egui::Context) {
        while let Ok(message) = self.rx.try_recv() {
            match message {
                TaskResult::Search(keyword, Ok(tracks)) => {
                    self.busy = false;
                    self.results = tracks;
                    self.state.remember_search(keyword);
                    self.set_view(View::Search);
                    self.status = format!("找到 {} 首歌曲", self.results.len());
                    let _ = self.state.save();
                }
                TaskResult::Playlist(Ok(tracks)) => {
                    self.busy = false;
                    let count = tracks.len();
                    for track in tracks {
                        if !self.state.queue.iter().any(|item| item.id == track.id) {
                            self.state.queue.push(track);
                        }
                    }
                    self.set_view(View::Queue);
                    self.status = format!("歌单已载入，共 {count} 首");
                    let _ = self.state.save();
                }
                TaskResult::Prepared(track, Ok((stream, lyrics))) => {
                    self.busy = false;
                    self.lyrics = lyrics;
                    self.current_quality = format!("{} · {}", stream.label, stream.quality);
                    let play_result = self
                        .player
                        .as_mut()
                        .ok_or_else(|| "mpv not found".to_owned())
                        .and_then(|player| {
                            player.play(&stream.url).map_err(|error| error.to_string())
                        });
                    match play_result {
                        Ok(()) => {
                            self.current = Some(track.clone());
                            self.state.remember_play(track);
                            self.status = format!("正在播放 · {}", stream.label);
                            self.last_active = true;
                            let _ = self.state.save();
                        }
                        Err(error) => self.status = format!("Playback failed: {error}"),
                    }
                }
                TaskResult::Cover(url, Ok(decoded)) => {
                    let color_image =
                        egui::ColorImage::from_rgba_unmultiplied(decoded.size, &decoded.rgba);
                    let texture = ctx.load_texture(
                        format!("cover:{url}"),
                        color_image,
                        TextureOptions::LINEAR,
                    );
                    self.covers.insert(url, CoverState::Ready(texture));
                }
                TaskResult::Cover(url, Err(_)) => {
                    self.covers.insert(url, CoverState::Failed);
                }
                TaskResult::Search(_, Err(error)) => {
                    self.busy = false;
                    self.status = format!("Search failed: {error}");
                }
                TaskResult::Playlist(Err(error)) => {
                    self.busy = false;
                    self.status = format!("Playlist failed: {error}");
                }
                TaskResult::Prepared(_, Err(error)) => {
                    self.busy = false;
                    self.status = format!("Resolve failed: {error}");
                }
            }
        }
    }

    fn poll_player(&mut self, ctx: &egui::Context) {
        if self.last_tick.elapsed() < TICK_RATE {
            return;
        }
        self.last_tick = Instant::now();
        if let Some(player) = &mut self.player {
            let active = player.is_active();
            if active {
                self.snapshot = player.poll();
                ctx.request_repaint_after(TICK_RATE);
            } else if self.last_active {
                self.last_active = false;
                self.play_relative(1, ctx.clone());
            }
        }
    }

    fn animate_cover_flow(&mut self, ctx: &egui::Context) {
        let distance = self.cursor as f32 - self.flow_position;
        if distance.abs() > 0.002 {
            self.flow_position += distance * 0.18;
            ctx.request_repaint();
        } else {
            self.flow_position = self.cursor as f32;
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.wants_keyboard_input() {
            return;
        }
        if ctx.input(|input| input.key_pressed(egui::Key::ArrowLeft)) {
            self.move_selection(-1);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::ArrowRight)) {
            self.move_selection(1);
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Enter)) {
            self.prepare_selected(ctx.clone());
        }
        if ctx.input(|input| input.key_pressed(egui::Key::Space)) {
            self.toggle_pause();
        }
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.consume_tasks(ctx);
        self.poll_player(ctx);
        self.handle_shortcuts(ctx);
        self.animate_cover_flow(ctx);
        ui::draw(ctx, self);

        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        let _ = self.state.save();
    }
}

fn configure_fonts(ctx: &egui::Context) {
    let candidates = [
        "/System/Library/Fonts/PingFang.ttc",
        "/System/Library/Fonts/STHeiti Light.ttc",
        "/usr/share/fonts/opentype/noto/NotoSansCJK-Regular.ttc",
        "/usr/share/fonts/truetype/wqy/wqy-microhei.ttc",
        "C:/Windows/Fonts/msyh.ttc",
    ];
    let Some((_, data)) = candidates
        .iter()
        .find_map(|path| std::fs::read(path).ok().map(|data| (Path::new(path), data)))
    else {
        return;
    };

    let mut fonts = FontDefinitions::default();
    fonts
        .font_data
        .insert("system-cjk".to_owned(), FontData::from_owned(data).into());
    for family in [FontFamily::Proportional, FontFamily::Monospace] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, "system-cjk".to_owned());
    }
    ctx.set_fonts(fonts);
}
