mod snapshot;
#[cfg(test)]
mod tests;

use crate::{Error, Result, Store};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tempfile::NamedTempFile;
use uuid::Uuid;

const DAY_MS: u64 = 86_400_000;
const KEEP: usize = 7;
const PAGE_SIZE: usize = 6;
const SESSION_TTL: Duration = Duration::from_secs(600);
const INVALID: Error = Error::Conflict("The backup is missing or damaged.");
const EXPIRED: Error = Error::Conflict("Preview the backup again before restoring.");

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum BackupAction {
    List {
        page: Option<usize>,
    },
    Automatic {
        enabled: bool,
    },
    Create,
    Export {
        id: Option<String>,
    },
    Import {
        token: Option<String>,
        offset: u64,
        data: String,
        last: bool,
        checksum: Option<String>,
    },
    Preview {
        id: String,
    },
    Restore {
        token: String,
    },
}

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum BackupReply {
    List {
        items: Vec<BackupInfo>,
        page: usize,
        more: bool,
        automatic: bool,
        error: Option<String>,
    },
    Saved {
        id: String,
    },
    Exported {
        name: String,
    },
    Chunk {
        token: String,
    },
    Preview {
        token: String,
        counts: snapshot::Counts,
    },
    Restored {
        safety: String,
    },
}

#[derive(Debug, Serialize)]
pub struct BackupInfo {
    id: String,
    kind: String,
    timestamp: u64,
    bytes: u64,
    fingerprint: String,
}

fn parse_id(id: &str) -> Option<(&str, u64, &str)> {
    let (kind, tail) = id.strip_suffix(".sqlite3")?.split_once('-')?;
    let (stamp, hash) = tail.split_once('-')?;
    if !matches!(kind, "auto" | "manual" | "import" | "safety")
        || stamp.len() != 13
        || !stamp.bytes().all(|b| b.is_ascii_digit())
        || hash.len() != 64
        || !hash.bytes().all(|b| b.is_ascii_hexdigit())
    {
        return None;
    }
    Some((kind, stamp.parse().ok()?, hash))
}

fn now() -> Result<u64> {
    Ok(SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| Error::Conflict("Check your system clock."))?
        .as_millis() as u64)
}

fn checksum(path: &Path) -> Result<String> {
    let mut input = File::open(path)?;
    let mut digest = Sha256::new();
    let mut buffer = [0; 65536];
    loop {
        let n = input.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        digest.update(&buffer[..n]);
    }
    use std::fmt::Write as _;
    let mut hash = String::with_capacity(64);
    for byte in digest.finalize().iter() {
        write!(hash, "{byte:02x}").expect("formatting a string is infallible");
    }
    Ok(hash)
}

fn publish(
    dir: &Path,
    file: NamedTempFile,
    kind: &str,
    timestamp: u64,
    expected: Option<&str>,
) -> Result<String> {
    let hash = checksum(file.path())?;
    if expected.is_some_and(|value| value != hash) {
        return Err(INVALID);
    }
    let id = format!("{kind}-{timestamp}-{hash}.sqlite3");
    let path = dir.join(&id);
    file.as_file().sync_all()?;
    file.persist_noclobber(path).map_err(|e| e.error)?;
    Ok(id)
}

struct Pending {
    token: String,
    id: String,
    created: Instant,
    db: rusqlite::Connection,
    revision: i64,
}

struct Upload {
    token: String,
    file: NamedTempFile,
    updated: Instant,
}

#[derive(Default)]
struct Session {
    preview: Option<Pending>,
    upload: Option<Upload>,
    automatic_error: Option<String>,
}

impl Session {
    fn append_chunk(
        &mut self,
        dir: &Path,
        token: Option<String>,
        offset: u64,
        data: String,
    ) -> Result<Upload> {
        let mut upload = match token {
            None if offset == 0 => {
                self.upload = None;
                Upload {
                    updated: Instant::now(),
                    token: Uuid::new_v4().to_string(),
                    file: NamedTempFile::new_in(dir)?,
                }
            }
            Some(token)
                if self
                    .upload
                    .as_ref()
                    .is_some_and(|u| u.token == token && u.updated.elapsed() < SESSION_TTL) =>
            {
                self.upload.take().ok_or(INVALID)?
            }
            _ => return Err(INVALID),
        };
        if data.is_empty()
            || data.len() > 512 * 1024
            || upload.file.as_file().metadata()?.len() != offset
        {
            return Err(INVALID);
        }
        upload
            .file
            .write_all(&STANDARD.decode(data).map_err(|_| INVALID)?)?;
        Ok(upload)
    }
}

pub struct Backups {
    store: Store,
    dir: PathBuf,
    session: Mutex<Session>,
}

impl Backups {
    fn new(store: Store) -> Self {
        Self {
            dir: store.path.with_added_extension("backups"),
            store,
            session: Mutex::default(),
        }
    }

    pub fn start(store: Store) -> Result<Arc<Self>> {
        let service = Arc::new(Self::new(store));
        let weak = Arc::downgrade(&service);
        std::thread::Builder::new()
            .name("board-backups".into())
            .spawn(move || {
                while let Some(service) = weak.upgrade() {
                    let result = now().and_then(|time| service.tick(time));
                    if let Err(error) = &result {
                        eprintln!("Automatic backup failed: {error}");
                    }
                    if let Ok(mut state) = service.session.lock() {
                        if state
                            .upload
                            .as_ref()
                            .is_some_and(|u| u.updated.elapsed() >= SESSION_TTL)
                        {
                            state.upload = None;
                        }
                        if state
                            .preview
                            .as_ref()
                            .is_some_and(|p| p.created.elapsed() >= SESSION_TTL)
                        {
                            state.preview = None;
                        }
                        state.automatic_error = result.err().map(|error| error.to_string());
                    }
                    drop(service);
                    std::thread::sleep(Duration::from_secs(3600));
                }
            })?;
        Ok(service)
    }

    #[cfg(any(feature = "desktop", feature = "mcp"))]
    pub async fn execute(self: Arc<Self>, action: BackupAction) -> Result<BackupReply> {
        tokio::task::spawn_blocking(move || self.run(action))
            .await
            .map_err(|error| Error::Invalid(error.to_string()))?
    }

    // The desktop, sidebar and individual MCP sessions may share a database.
    fn lock(&self) -> Result<File> {
        fs::create_dir_all(&self.dir)?;
        if !self.dir.symlink_metadata()?.is_dir() {
            return Err(INVALID);
        }
        let file = File::options()
            .create(true)
            .truncate(false)
            .write(true)
            .open(self.dir.join(".lock"))?;
        file.lock()?;
        Ok(file)
    }

    fn items(&self) -> Result<Vec<BackupInfo>> {
        let mut items = vec![];
        for entry in fs::read_dir(&self.dir)? {
            let entry = entry?;
            let Ok(id) = entry.file_name().into_string() else {
                continue;
            };
            let Some((kind, timestamp, hash)) = parse_id(&id) else {
                continue;
            };
            if entry.file_type()?.is_file() {
                items.push(BackupInfo {
                    kind: kind.to_owned(),
                    fingerprint: hash[..8].to_owned(),
                    timestamp,
                    id,
                    bytes: entry.metadata()?.len(),
                });
            }
        }
        items.sort_by(|a, b| b.timestamp.cmp(&a.timestamp).then_with(|| a.id.cmp(&b.id)));
        Ok(items)
    }

    fn checked(&self, id: &str) -> Result<PathBuf> {
        let (_, _, hash) = parse_id(id).ok_or(INVALID)?;
        let path = self.dir.join(id);
        if !path.symlink_metadata()?.is_file() || checksum(&path)? != hash {
            return Err(INVALID);
        }
        Ok(path)
    }

    fn create(&self, kind: &str, time: u64) -> Result<String> {
        self.save_in(&self.dir, kind, time)
    }

    fn save_in(&self, dir: &Path, kind: &str, time: u64) -> Result<String> {
        // Some SQLite releases require the destination not to exist yet.
        #[cfg(unix)]
        let staging = tempfile::Builder::new()
            .permissions(std::os::unix::fs::PermissionsExt::from_mode(0o700))
            .tempdir_in(dir)?;
        #[cfg(not(unix))]
        let staging = tempfile::tempdir_in(dir)?;
        let path = staging.path().join("board.sqlite3");
        snapshot::save(&self.store, &path)?;
        #[cfg(unix)]
        fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))?;
        let file = NamedTempFile::from_parts(
            File::options().read(true).write(true).open(&path)?,
            tempfile::TempPath::try_from_path(path)?,
        );
        publish(dir, file, kind, time, None)
    }

    fn tick(&self, time: u64) -> Result<()> {
        let _lock = self.lock()?;
        if self.dir.join(".disabled").try_exists()? {
            return Ok(());
        }
        let items = self.items()?;
        let mut automatic = items.iter().filter(|item| item.kind == "auto").peekable();
        if automatic
            .peek()
            .is_none_or(|item| time.saturating_sub(item.timestamp) >= DAY_MS)
        {
            self.create("auto", time)?;
            for item in automatic.skip(KEEP - 1) {
                fs::remove_file(self.dir.join(&item.id))?;
            }
        }
        Ok(())
    }

    fn run(&self, action: BackupAction) -> Result<BackupReply> {
        let _lock = self.lock()?;
        let mut state = self
            .session
            .lock()
            .map_err(|_| Error::Conflict("Restart the board to manage backups."))?;
        let disabled = self.dir.join(".disabled");
        match action {
            BackupAction::List { .. } | BackupAction::Automatic { .. } => {
                if let BackupAction::Automatic { enabled } = action {
                    if enabled && disabled.try_exists()? {
                        fs::remove_file(&disabled)?;
                    }
                    if !enabled && !disabled.try_exists()? {
                        File::create_new(&disabled)?;
                    }
                    state.automatic_error = None;
                }
                let all = self.items()?;
                let requested = if let BackupAction::List { page } = action {
                    page.unwrap_or(1)
                } else {
                    1
                };
                let total_pages = all.len().div_ceil(PAGE_SIZE).max(1);
                let page = requested.clamp(1, total_pages);
                let items = all
                    .into_iter()
                    .skip((page - 1) * PAGE_SIZE)
                    .take(PAGE_SIZE)
                    .collect();
                Ok(BackupReply::List {
                    items,
                    page,
                    more: page < total_pages,
                    automatic: !disabled.try_exists()?,
                    error: state.automatic_error.clone(),
                })
            }
            BackupAction::Create => Ok(BackupReply::Saved {
                id: self.create("manual", now()?)?,
            }),
            BackupAction::Export { id } => {
                let downloads =
                    dirs::download_dir().ok_or(Error::Conflict("Downloads folder unavailable."))?;
                let name = if let Some(id) = &id {
                    let mut file = NamedTempFile::new_in(&downloads)?;
                    std::io::copy(&mut File::open(self.checked(id)?)?, &mut file)?;
                    publish(
                        &downloads,
                        file,
                        "Signoff-Board",
                        now()?,
                        Some(parse_id(id).ok_or(INVALID)?.2),
                    )?
                } else {
                    self.save_in(&downloads, "Signoff-Board", now()?)?
                };
                Ok(BackupReply::Exported { name })
            }
            BackupAction::Import {
                token,
                offset,
                data,
                last,
                checksum,
            } => {
                let mut upload = state.append_chunk(&self.dir, token, offset, data)?;
                if !last {
                    let token = upload.token.clone();
                    upload.updated = Instant::now();
                    state.upload = Some(upload);
                    return Ok(BackupReply::Chunk { token });
                }
                snapshot::inspect_import(&self.store, upload.file.path())?;
                Ok(BackupReply::Saved {
                    id: publish(
                        &self.dir,
                        upload.file,
                        "import",
                        now()?,
                        checksum.as_deref(),
                    )?,
                })
            }
            BackupAction::Preview { id } => {
                state.preview = None;
                let counts = snapshot::inspect(&self.store, &self.checked(&id)?)?;
                // data_version is meaningful only on the same connection.
                let db = self.store.connect()?;
                let revision = snapshot::revision(&db)?;
                let token = Uuid::new_v4().to_string();
                state.preview = Some(Pending {
                    id,
                    db,
                    revision,
                    token: token.clone(),
                    created: Instant::now(),
                });
                Ok(BackupReply::Preview { token, counts })
            }
            BackupAction::Restore { token } => {
                let mut pending = state
                    .preview
                    .take()
                    .filter(|p| p.token == token && p.created.elapsed() < SESSION_TTL)
                    .ok_or(EXPIRED)?;
                let path = self.checked(&pending.id)?;
                let safety = snapshot::restore(&mut pending.db, &path, pending.revision, || {
                    self.create("safety", now()?)
                })?;
                Ok(BackupReply::Restored { safety })
            }
        }
    }
}
