use std::time::Duration;

use anyhow::{Context, Result, bail};
use reqwest::blocking::Client;
use serde::{Deserialize, Serialize};
use serde_json::Value;

const API_BASE: &str = "https://api.chksz.top/api";

pub const QUALITY_LEVELS: [(&str, &str); 6] = [
    ("jymaster", "臻品母带"),
    ("hires", "Hi-Res"),
    ("lossless", "无损 FLAC"),
    ("exhigh", "极高 320k"),
    ("higher", "较高 192k"),
    ("standard", "标准 128k"),
];

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq)]
pub struct Track {
    #[serde(deserialize_with = "deserialize_id")]
    pub id: String,
    pub name: String,
    pub artist: String,
    pub album: String,
    #[serde(default, alias = "duration")]
    pub duration_ms: u64,
}

#[derive(Clone, Debug)]
pub struct Stream {
    pub url: String,
    pub quality: String,
    pub label: String,
}

#[derive(Clone)]
pub struct MusicApi {
    client: Client,
}

impl MusicApi {
    pub fn new() -> Result<Self> {
        let client = Client::builder()
            .user_agent("Rotune/0.1")
            .timeout(Duration::from_secs(15))
            .build()
            .context("无法初始化网络客户端")?;
        Ok(Self { client })
    }

    pub fn search(&self, keyword: &str) -> Result<Vec<Track>> {
        let data = self.get("/163_search", &[("keyword", keyword), ("limit", "50")])?;
        let songs = data
            .get("data")
            .and_then(|data| data.get("songs").or(Some(data)))
            .and_then(Value::as_array)
            .context("搜索接口没有返回歌曲列表")?;
        Ok(songs.iter().filter_map(normalize_track).collect())
    }

    pub fn playlist(&self, playlist_id: &str) -> Result<Vec<Track>> {
        let data = self.get("/163_playlist", &[("id", playlist_id)])?;
        let payload = data.get("data").context("歌单接口没有返回数据")?;
        let tracks = payload
            .get("tracks")
            .or_else(|| payload.as_array().map(|_| payload))
            .and_then(Value::as_array)
            .context("歌单接口没有返回歌曲列表")?;
        Ok(tracks.iter().filter_map(normalize_track).collect())
    }

    pub fn resolve_stream(&self, track_id: &str, preferred: usize) -> Result<Stream> {
        let order =
            (0..QUALITY_LEVELS.len()).map(|offset| (preferred + offset) % QUALITY_LEVELS.len());

        for index in order {
            let (quality, label) = QUALITY_LEVELS[index];
            let response = self.get("/163_music", &[("id", track_id), ("level", quality)]);
            let Ok(response) = response else { continue };
            let payload = response.get("data").and_then(|value| {
                value
                    .as_array()
                    .and_then(|items| items.first())
                    .or(Some(value))
            });
            if let Some(url) = payload
                .and_then(|value| value.get("url"))
                .and_then(Value::as_str)
                .filter(|url| !url.is_empty())
            {
                return Ok(Stream {
                    url: url.to_owned(),
                    quality: quality.to_owned(),
                    label: label.to_owned(),
                });
            }
        }
        bail!("这首歌没有可播放的音频地址")
    }

    pub fn lyrics(&self, track_id: &str) -> Result<String> {
        let response = self.get("/163_lyric", &[("id", track_id)])?;
        Ok(response
            .get("data")
            .and_then(|data| data.get("lrc"))
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned())
    }

    fn get(&self, path: &str, params: &[(&str, &str)]) -> Result<Value> {
        let response = self
            .client
            .get(format!("{API_BASE}{path}"))
            .query(params)
            .send()
            .with_context(|| format!("请求 {path} 失败"))?
            .error_for_status()
            .with_context(|| format!("接口 {path} 返回错误状态"))?;
        let body: Value = response.json().context("接口返回的 JSON 无法解析")?;
        if let Some(code) = body.get("code").and_then(Value::as_i64)
            && code != 200
        {
            let message = body
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("接口请求失败");
            bail!("{message}（code {code}）");
        }
        Ok(body)
    }
}

fn normalize_track(value: &Value) -> Option<Track> {
    let id = string_value(value.get("id")?)?;
    let name = value.get("name")?.as_str()?.to_owned();
    let artists = value
        .get("ar")
        .or_else(|| value.get("artists"))
        .or_else(|| value.get("artist"));
    let artist = artist_names(artists);
    let album_value = value.get("al").or_else(|| value.get("album"));
    let album = album_value
        .and_then(|album| album.get("name").or(Some(album)))
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned();
    let duration_ms = value
        .get("duration")
        .or_else(|| value.get("dt"))
        .and_then(Value::as_u64)
        .unwrap_or_default();
    Some(Track {
        id,
        name,
        artist,
        album,
        duration_ms,
    })
}

fn artist_names(value: Option<&Value>) -> String {
    match value {
        Some(Value::Array(items)) => items
            .iter()
            .filter_map(|artist| {
                artist
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| artist.as_str())
            })
            .collect::<Vec<_>>()
            .join(" / "),
        Some(Value::Object(map)) => map
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        Some(Value::String(name)) => name.clone(),
        _ => String::new(),
    }
}

fn string_value(value: &Value) -> Option<String> {
    match value {
        Value::String(value) => Some(value.clone()),
        Value::Number(value) => Some(value.to_string()),
        _ => None,
    }
}

fn deserialize_id<'de, D>(deserializer: D) -> std::result::Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    string_value(&value).ok_or_else(|| serde::de::Error::custom("歌曲 ID 必须是字符串或数字"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn normalizes_both_track_shapes() {
        let modern = json!({
            "id": 42,
            "name": "Song",
            "ar": [{"name": "A"}, {"name": "B"}],
            "al": {"name": "Album"},
            "dt": 123_000
        });
        let track = normalize_track(&modern).unwrap();
        assert_eq!(track.id, "42");
        assert_eq!(track.artist, "A / B");
        assert_eq!(track.duration_ms, 123_000);
    }

    #[test]
    fn reads_legacy_numeric_track_id() {
        let track: Track = serde_json::from_value(json!({
            "id": 42,
            "name": "Song",
            "artist": "Artist",
            "album": "Album",
            "duration": 123_000
        }))
        .unwrap();
        assert_eq!(track.id, "42");
        assert_eq!(track.duration_ms, 123_000);
    }
}
