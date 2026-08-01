use std::{
    sync::mpsc::{self, Receiver, Sender},
    thread,
    time::{Duration, Instant},
};

use anyhow::Result;
use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::{Terminal, backend::Backend};

use crate::{
    api::{MusicApi, QUALITY_LEVELS, Stream, Track},
    player::{Player, Snapshot},
    storage::State,
    ui,
};

const TICK_RATE: Duration = Duration::from_millis(200);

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
            Self::Search => "搜索",
            Self::Queue => "播放队列",
            Self::History => "最近播放",
            Self::Lyrics => "歌词",
        }
    }
}

#[derive(Clone, Debug)]
pub enum InputMode {
    Normal,
    Search(String),
    Playlist(String),
}

enum TaskResult {
    Search(String, Result<Vec<Track>, String>),
    Playlist(Result<Vec<Track>, String>),
    Prepared(Track, Result<(Stream, String), String>),
}

pub struct App {
    pub view: View,
    pub input: InputMode,
    pub results: Vec<Track>,
    pub state: State,
    pub cursor: usize,
    pub current: Option<Track>,
    pub current_quality: String,
    pub lyrics: String,
    pub snapshot: Snapshot,
    pub status: String,
    pub busy: bool,
    pub player_ready: bool,
    pub should_quit: bool,
    api: MusicApi,
    player: Option<Player>,
    tx: Sender<TaskResult>,
    rx: Receiver<TaskResult>,
    last_active: bool,
}

impl App {
    pub fn new() -> Result<Self> {
        let api = MusicApi::new()?;
        let state = State::load();
        let (tx, rx) = mpsc::channel();
        let player = Player::discover();
        let player_ready = player.is_ok();
        let status = if player_ready {
            "按 / 搜索音乐，Enter 播放".to_owned()
        } else {
            "未找到 mpv：搜索可用，播放前请安装 mpv".to_owned()
        };
        Ok(Self {
            view: View::Search,
            input: InputMode::Normal,
            results: Vec::new(),
            state,
            cursor: 0,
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
            should_quit: false,
            api,
            player: player.ok(),
            tx,
            rx,
            last_active: false,
        })
    }

    pub fn run<B: Backend>(&mut self, terminal: &mut Terminal<B>) -> Result<()> {
        let mut last_tick = Instant::now();
        while !self.should_quit {
            terminal.draw(|frame| ui::draw(frame, self))?;
            let timeout = TICK_RATE.saturating_sub(last_tick.elapsed());
            if event::poll(timeout)?
                && let Event::Key(key) = event::read()?
                && key.kind == KeyEventKind::Press
            {
                self.on_key(key);
            }
            if last_tick.elapsed() >= TICK_RATE {
                self.tick();
                last_tick = Instant::now();
            }
        }
        let _ = self.state.save();
        Ok(())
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

    fn on_key(&mut self, key: KeyEvent) {
        match &mut self.input {
            InputMode::Normal => self.on_normal_key(key),
            InputMode::Search(_) | InputMode::Playlist(_) => self.on_input_key(key),
        }
    }

    fn on_input_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Esc => self.input = InputMode::Normal,
            KeyCode::Backspace => match &mut self.input {
                InputMode::Search(value) | InputMode::Playlist(value) => {
                    value.pop();
                }
                InputMode::Normal => {}
            },
            KeyCode::Enter => {
                let mode = std::mem::replace(&mut self.input, InputMode::Normal);
                match mode {
                    InputMode::Search(value) if !value.trim().is_empty() => {
                        self.start_search(value.trim().to_owned());
                    }
                    InputMode::Playlist(value) if value.trim().parse::<u64>().is_ok() => {
                        self.start_playlist(value.trim().to_owned());
                    }
                    InputMode::Playlist(_) => self.status = "歌单 ID 必须是数字".to_owned(),
                    _ => {}
                }
            }
            KeyCode::Char(character)
                if !key.modifiers.contains(KeyModifiers::CONTROL)
                    && !key.modifiers.contains(KeyModifiers::ALT) =>
            {
                match &mut self.input {
                    InputMode::Search(value) | InputMode::Playlist(value) => value.push(character),
                    InputMode::Normal => {}
                }
            }
            _ => {}
        }
    }

    fn on_normal_key(&mut self, key: KeyEvent) {
        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                self.should_quit = true;
            }
            KeyCode::Char('/') => self.input = InputMode::Search(String::new()),
            KeyCode::Char('o') => self.input = InputMode::Playlist(String::new()),
            KeyCode::Tab => self.cycle_view(1),
            KeyCode::BackTab => self.cycle_view(-1),
            KeyCode::Char('1') => self.set_view(View::Search),
            KeyCode::Char('2') => self.set_view(View::Queue),
            KeyCode::Char('3') => self.set_view(View::History),
            KeyCode::Char('4') | KeyCode::Char('l') => self.set_view(View::Lyrics),
            KeyCode::Up | KeyCode::Char('k') => self.move_cursor(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_cursor(1),
            KeyCode::Enter => self.prepare_selected(),
            KeyCode::Char('a') => self.add_selected(),
            KeyCode::Delete | KeyCode::Char('x') if self.view == View::Queue => {
                self.remove_selected();
            }
            KeyCode::Char(' ') => self.toggle_pause(),
            KeyCode::Left | KeyCode::Char('h') => self.seek(-10),
            KeyCode::Right => self.seek(10),
            KeyCode::Char('+') | KeyCode::Char('=') => self.change_volume(5.0),
            KeyCode::Char('-') => self.change_volume(-5.0),
            KeyCode::Char('n') => self.play_relative(1),
            KeyCode::Char('p') => self.play_relative(-1),
            KeyCode::Char('v') => self.cycle_quality(),
            _ => {}
        }
    }

    fn tick(&mut self) {
        while let Ok(message) = self.rx.try_recv() {
            self.busy = false;
            match message {
                TaskResult::Search(keyword, Ok(tracks)) => {
                    self.results = tracks;
                    self.state.remember_search(keyword);
                    self.set_view(View::Search);
                    self.status = format!("找到 {} 首歌曲", self.results.len());
                    let _ = self.state.save();
                }
                TaskResult::Playlist(Ok(tracks)) => {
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
                    self.lyrics = lyrics;
                    self.current_quality = format!("{} ({})", stream.label, stream.quality);
                    let play_result = self
                        .player
                        .as_mut()
                        .ok_or_else(|| "未找到 mpv".to_owned())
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
                        Err(error) => self.status = format!("播放失败：{error}"),
                    }
                }
                TaskResult::Search(_, Err(error)) => self.status = format!("搜索失败：{error}"),
                TaskResult::Playlist(Err(error)) => self.status = format!("歌单加载失败：{error}"),
                TaskResult::Prepared(_, Err(error)) => self.status = format!("解析失败：{error}"),
            }
        }

        if let Some(player) = &mut self.player {
            let active = player.is_active();
            if active {
                self.snapshot = player.poll();
            } else if self.last_active {
                self.last_active = false;
                self.play_relative(1);
            }
        }
    }

    fn set_view(&mut self, view: View) {
        self.view = view;
        self.cursor = 0;
    }

    fn cycle_view(&mut self, delta: isize) {
        let current = View::ALL
            .iter()
            .position(|item| *item == self.view)
            .unwrap_or(0);
        let next = (current as isize + delta).rem_euclid(View::ALL.len() as isize) as usize;
        self.set_view(View::ALL[next]);
    }

    fn move_cursor(&mut self, delta: isize) {
        let len = self.visible_tracks().len();
        if len == 0 {
            self.cursor = 0;
            return;
        }
        self.cursor = (self.cursor as isize + delta).clamp(0, len as isize - 1) as usize;
    }

    fn start_search(&mut self, keyword: String) {
        if self.busy {
            self.status = "已有任务正在处理".to_owned();
            return;
        }
        self.busy = true;
        self.status = format!("正在搜索「{keyword}」…");
        let api = self.api.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = api.search(&keyword).map_err(|error| error.to_string());
            let _ = tx.send(TaskResult::Search(keyword, result));
        });
    }

    fn start_playlist(&mut self, id: String) {
        if self.busy {
            self.status = "已有任务正在处理".to_owned();
            return;
        }
        self.busy = true;
        self.status = format!("正在载入歌单 {id}…");
        let api = self.api.clone();
        let tx = self.tx.clone();
        thread::spawn(move || {
            let result = api.playlist(&id).map_err(|error| error.to_string());
            let _ = tx.send(TaskResult::Playlist(result));
        });
    }

    fn prepare_selected(&mut self) {
        let Some(track) = self.selected().cloned() else {
            self.status = "当前列表没有可播放的歌曲".to_owned();
            return;
        };
        self.prepare(track);
    }

    fn prepare(&mut self, track: Track) {
        if self.busy {
            self.status = "已有任务正在处理".to_owned();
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
        });
    }

    fn add_selected(&mut self) {
        let Some(track) = self.selected().cloned() else {
            return;
        };
        if self.state.queue.iter().any(|item| item.id == track.id) {
            self.status = "这首歌已在播放队列中".to_owned();
        } else {
            self.status = format!("已加入队列 · {}", track.name);
            self.state.queue.push(track);
            let _ = self.state.save();
        }
    }

    fn remove_selected(&mut self) {
        if self.cursor < self.state.queue.len() {
            let track = self.state.queue.remove(self.cursor);
            self.cursor = self.cursor.min(self.state.queue.len().saturating_sub(1));
            self.status = format!("已移出队列 · {}", track.name);
            let _ = self.state.save();
        }
    }

    fn toggle_pause(&mut self) {
        if let Some(player) = &mut self.player
            && let Err(error) = player.toggle_pause()
        {
            self.status = format!("暂停失败：{error}");
        }
    }

    fn seek(&mut self, seconds: i64) {
        if let Some(player) = &mut self.player
            && let Err(error) = player.seek(seconds)
        {
            self.status = format!("跳转失败：{error}");
        }
    }

    fn change_volume(&mut self, delta: f64) {
        if let Some(player) = &mut self.player {
            let volume = (self.snapshot.volume + delta).clamp(0.0, 100.0);
            if player.set_volume(volume).is_ok() {
                self.snapshot.volume = volume;
                self.status = format!("音量 {}%", volume.round());
            }
        }
    }

    fn play_relative(&mut self, delta: isize) {
        if self.state.queue.is_empty() {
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
        let track = self.state.queue[index].clone();
        self.prepare(track);
    }

    fn cycle_quality(&mut self) {
        self.state.quality = (self.state.quality + 1) % QUALITY_LEVELS.len();
        let (_, label) = QUALITY_LEVELS[self.state.quality];
        self.status = format!("音质设为 {label}，下次播放生效");
        let _ = self.state.save();
    }
}
