//! Local stdio connections. Tracking activity outside SQLite keeps board revisions
//! and automatic backups independent of which clients have the board open.
use crate::Store;
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, ErrorKind, Read},
    path::PathBuf,
    time::{SystemTime, UNIX_EPOCH},
};
use tempfile::{NamedTempFile, TempPath};
use uuid::Uuid;

#[derive(Deserialize, Serialize)]
struct Client {
    name: String,
    version: String,
    server_version: String,
    pid: u32,
    connected_ms: u64,
}

#[derive(Serialize)]
struct Connection {
    client: Client,
    active_ms: u64,
}

#[derive(Serialize)]
pub struct Diagnostics {
    desktop_version: &'static str,
    connections: Vec<Connection>,
}

pub struct Session(NamedTempFile);

fn millis(time: SystemTime) -> io::Result<u64> {
    Ok(time
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?
        .as_millis() as u64)
}

impl Store {
    fn session_directory(&self) -> io::Result<PathBuf> {
        let mut path = self.path.canonicalize()?;
        path.add_extension("mcp-sessions");
        Ok(path)
    }

    pub fn track_mcp(&self, name: &str, version: &str) -> io::Result<Session> {
        let directory = self.session_directory()?;
        fs::create_dir_all(&directory)?;
        let file = NamedTempFile::new_in(&directory)?;
        let client = Client {
            name: name.chars().take(128).collect(),
            version: version.chars().take(64).collect(),
            server_version: env!("CARGO_PKG_VERSION").into(),
            pid: std::process::id(),
            connected_ms: millis(SystemTime::now())?,
        };
        serde_json::to_writer(file.as_file(), &client)?;
        // Publish only after locking. The OS releases the lock even on a crash.
        file.as_file().lock_shared()?;
        let path = directory.join(format!("signoff-{}.json", Uuid::new_v4()));
        let file = file.persist_noclobber(&path).map_err(|e| e.error)?;
        Ok(Session(NamedTempFile::from_parts(
            file,
            TempPath::try_from_path(path)?,
        )))
    }

    pub fn mcp_diagnostics(&self) -> io::Result<Diagnostics> {
        let mut result = Diagnostics {
            desktop_version: env!("CARGO_PKG_VERSION"),
            connections: Vec::new(),
        };
        let entries = match fs::read_dir(self.session_directory()?) {
            Ok(entries) => entries,
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(result),
            Err(e) => return Err(e),
        };
        for entry in entries {
            match read_session(entry?) {
                Ok(Some(connection)) => result.connections.push(connection),
                // A helper may have stopped between listing and opening its file.
                Ok(None) => (),
                Err(e) if e.kind() == ErrorKind::NotFound => (),
                Err(e) => return Err(e),
            }
        }
        result
            .connections
            .sort_by_key(|c| (c.client.connected_ms, c.client.pid));
        Ok(result)
    }
}

fn read_session(entry: fs::DirEntry) -> io::Result<Option<Connection>> {
    let path = entry.path();
    if !entry.file_type()?.is_file()
        || path.extension().is_none_or(|ext| ext != "json")
        || path
            .file_stem()
            .and_then(|s| s.to_str())
            .and_then(|s| s.strip_prefix("signoff-"))
            .is_none_or(|s| Uuid::parse_str(s).is_err())
    {
        return Ok(None);
    }
    let file = File::open(&path)?;
    match file.try_lock() {
        Ok(()) => {
            fs::remove_file(path)?;
            Ok(None)
        }
        Err(fs::TryLockError::WouldBlock) => {
            let active_ms = millis(file.metadata()?.modified()?)?;
            let client = serde_json::from_reader(file.take(4096))?;
            Ok(Some(Connection { client, active_ms }))
        }
        Err(fs::TryLockError::Error(e)) => Err(e),
    }
}

impl Session {
    pub fn record_activity(&self) {
        if let Err(error) = self.0.as_file().set_modified(SystemTime::now()) {
            eprintln!("Could not record MCP activity: {error}");
        }
    }
}
