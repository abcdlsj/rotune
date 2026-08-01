use std::{fs, path::PathBuf};

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

use crate::api::Track;

const MAX_SEARCH_HISTORY: usize = 30;
const MAX_PLAY_HISTORY: usize = 50;

#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct State {
    #[serde(default, alias = "search")]
    pub search_history: Vec<String>,
    #[serde(default, alias = "play")]
    pub play_history: Vec<Track>,
    #[serde(default)]
    pub queue: Vec<Track>,
    #[serde(default)]
    pub quality: usize,
}

impl State {
    pub fn load() -> Self {
        let path = state_path();
        let current = read_state(&path);
        if current.is_some() {
            return current.unwrap_or_default();
        }

        // 只在首次运行时读取旧版 Kazam 历史，避免改名后丢失用户数据。
        let legacy = home::home_dir()
            .map(|home| home.join(".config/kazam/history.json"))
            .and_then(|path| read_state(&path));
        legacy.unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = state_path();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).context("无法创建 Rotune 配置目录")?;
        }
        let payload = serde_json::to_string_pretty(self).context("无法序列化播放器状态")?;
        fs::write(&path, payload).with_context(|| format!("无法写入 {}", path.display()))
    }

    pub fn remember_search(&mut self, keyword: String) {
        self.search_history.retain(|item| item != &keyword);
        self.search_history.insert(0, keyword);
        self.search_history.truncate(MAX_SEARCH_HISTORY);
    }

    pub fn remember_play(&mut self, track: Track) {
        self.play_history.retain(|item| item.id != track.id);
        self.play_history.insert(0, track);
        self.play_history.truncate(MAX_PLAY_HISTORY);
    }
}

pub fn state_path() -> PathBuf {
    home::home_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join(".config/rotune/state.json")
}

fn read_state(path: &PathBuf) -> Option<State> {
    fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_is_unique_and_recent_first() {
        let mut state = State::default();
        state.remember_search("one".into());
        state.remember_search("two".into());
        state.remember_search("one".into());
        assert_eq!(state.search_history, ["one", "two"]);
    }
}
