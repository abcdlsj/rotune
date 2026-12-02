use std::{
    env, fs,
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail};
use serde_json::{Value, json};

#[derive(Clone, Copy, Debug, Default)]
pub struct Snapshot {
    pub elapsed: f64,
    pub duration: f64,
    pub volume: f64,
    pub paused: bool,
}

pub struct Player {
    executable: PathBuf,
    socket: PathBuf,
    child: Option<Child>,
    snapshot: Snapshot,
}

impl Player {
    pub fn discover() -> Result<Self> {
        let executable = find_mpv().context("mpv not found. Install it or set CODA_MPV")?;
        let socket = env::temp_dir().join(format!("coda-{}.sock", std::process::id()));
        Ok(Self {
            executable,
            socket,
            child: None,
            snapshot: Snapshot {
                volume: 80.0,
                ..Snapshot::default()
            },
        })
    }

    pub fn play(&mut self, url: &str) -> Result<()> {
        self.stop();
        let _ = fs::remove_file(&self.socket);
        let child = Command::new(&self.executable)
            .arg("--no-video")
            .arg("--audio-display=no")
            .arg("--really-quiet")
            .arg("--force-window=no")
            .arg(format!("--input-ipc-server={}", self.socket.display()))
            .arg(format!("--volume={}", self.snapshot.volume.round()))
            .arg(url)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .context("Could not start mpv")?;
        self.child = Some(child);

        let deadline = Instant::now() + Duration::from_secs(2);
        while !self.socket.exists() && Instant::now() < deadline {
            if self.has_ended() {
                bail!("mpv exited")
            }
            thread::sleep(Duration::from_millis(20));
        }
        if !self.socket.exists() {
            self.stop();
            bail!("mpv IPC timed out")
        }
        self.snapshot.elapsed = 0.0;
        self.snapshot.paused = false;
        Ok(())
    }

    pub fn toggle_pause(&mut self) -> Result<()> {
        self.command(json!(["cycle", "pause"]))?;
        self.snapshot.paused = !self.snapshot.paused;
        Ok(())
    }

    pub fn seek(&mut self, seconds: i64) -> Result<()> {
        self.command(json!(["seek", seconds, "relative+exact"]))?;
        Ok(())
    }

    pub fn set_volume(&mut self, volume: f64) -> Result<()> {
        let volume = volume.clamp(0.0, 100.0);
        self.command(json!(["set_property", "volume", volume]))?;
        self.snapshot.volume = volume;
        Ok(())
    }

    pub fn poll(&mut self) -> Snapshot {
        if self.child.is_none() || self.has_ended() {
            return self.snapshot;
        }
        for (property, target) in [
            ("time-pos", 0_u8),
            ("duration", 1),
            ("volume", 2),
            ("pause", 3),
        ] {
            if let Ok(value) = self.property(property) {
                match target {
                    0 => self.snapshot.elapsed = value.as_f64().unwrap_or(self.snapshot.elapsed),
                    1 => self.snapshot.duration = value.as_f64().unwrap_or(self.snapshot.duration),
                    2 => self.snapshot.volume = value.as_f64().unwrap_or(self.snapshot.volume),
                    3 => self.snapshot.paused = value.as_bool().unwrap_or(self.snapshot.paused),
                    _ => {}
                }
            }
        }
        self.snapshot
    }

    pub fn has_ended(&mut self) -> bool {
        self.child
            .as_mut()
            .and_then(|child| child.try_wait().ok())
            .flatten()
            .is_some()
    }

    pub fn is_active(&mut self) -> bool {
        self.child.is_some() && !self.has_ended()
    }

    pub fn stop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = fs::remove_file(&self.socket);
    }

    fn property(&self, name: &str) -> Result<Value> {
        self.command(json!(["get_property", name]))
    }

    fn command(&self, command: Value) -> Result<Value> {
        let mut stream = UnixStream::connect(&self.socket).context("mpv IPC unavailable")?;
        stream.set_read_timeout(Some(Duration::from_millis(250)))?;
        writeln!(stream, "{}", json!({ "command": command }))?;
        let mut response = String::new();
        BufReader::new(stream).read_line(&mut response)?;
        let response: Value = serde_json::from_str(&response).context("Invalid mpv response")?;
        if response.get("error").and_then(Value::as_str) != Some("success") {
            bail!(
                "mpv error: {}",
                response
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("unknown")
            );
        }
        Ok(response.get("data").cloned().unwrap_or(Value::Null))
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

fn find_mpv() -> Option<PathBuf> {
    let configured = env::var_os("CODA_MPV").map(PathBuf::from);
    let candidates = [
        configured,
        path_command("mpv"),
        home::home_dir().map(|home| home.join("Applications/mpv.app/Contents/MacOS/mpv")),
        Some(PathBuf::from("/Applications/mpv.app/Contents/MacOS/mpv")),
        Some(PathBuf::from("/opt/homebrew/bin/mpv")),
        Some(PathBuf::from("/usr/local/bin/mpv")),
    ];
    candidates.into_iter().flatten().find(|path| path.is_file())
}

fn path_command(name: &str) -> Option<PathBuf> {
    let paths = env::var_os("PATH")?;
    env::split_paths(&paths)
        .map(|directory| directory.join(name))
        .find(|path| is_executable(path))
}

fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .map(|metadata| metadata.is_file() && metadata.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}
