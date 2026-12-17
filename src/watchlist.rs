//! Personal follow-up state only. Adding an item never contacts the remote host.
use crate::{
    Error, Priority, Result, Store, optional, read_enum, required,
    source::{SourceLink, codeup_mr_url, github_item_url},
    title_search,
};
use rusqlite::{Connection, Row, named_params, params};
use serde::{Deserialize, Serialize};

mod checks;
mod contributions;
#[cfg(any(feature = "desktop", feature = "mcp", test))]
pub(crate) use checks::validate_watch_snapshots;
pub use contributions::{ArchiveEntry, Contributions, WatchFocus};
mod links;
pub use links::{LinkChange, LinkOwner, LinkQuery, LinkResult, WatchLinks};
mod snapshots;
pub use snapshots::{
    HistoryEntry, HistoryQuery, Snapshot, WatchCheck, WatchSummary, ui_watch_history,
};
#[cfg(feature = "mcp")]
mod sync;
#[cfg(feature = "mcp")]
pub use sync::{AgentQuery, AgentWatchItem, SyncBatch, SyncResult};

#[derive(Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Provider {
    Github,
    Codeup,
}

impl Provider {
    fn key(self) -> &'static str {
        match self {
            Self::Github => "github",
            Self::Codeup => "codeup",
        }
    }

    fn url(self, repository: &str, number: u64, is_pr: bool) -> String {
        match self {
            Self::Github => github_item_url(repository, number, is_pr),
            Self::Codeup => codeup_mr_url(repository, number),
        }
    }
}

struct WatchKey {
    provider: Provider,
    repository: String,
    number: u64,
    is_pr: bool,
}

impl WatchKey {
    fn parse(url: &str) -> Result<Self> {
        let (provider, repository, number, is_pr) = match SourceLink::parse(url) {
            Ok(SourceLink::Github {
                owner,
                repo,
                number,
                pull_request,
            }) => (
                Provider::Github,
                format!("{owner}/{repo}"),
                number,
                pull_request,
            ),
            Ok(SourceLink::Codeup { repository, number }) => {
                (Provider::Codeup, repository, number, true)
            }
            _ => {
                return Err(Error::Invalid(
                    "Enter a GitHub issue or PR, or Codeup MR URL.".into(),
                ));
            }
        };
        if number > 9_007_199_254_740_991 {
            return Err(Error::Invalid("Invalid watch item number.".into()));
        }
        Ok(Self {
            provider,
            repository,
            number,
            is_pr,
        })
    }

    fn insert(&self, db: &Connection, fields: &WatchFields) -> Result<i64> {
        if db.execute(
            "INSERT INTO watch_items(repository,number,is_pr,title,stage,relation,priority,reason,provider)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9) ON CONFLICT(provider,repository,number) DO NOTHING",
            params![
                self.repository,
                self.number,
                self.is_pr,
                fields.title,
                fields.stage.key(),
                fields.relation.key(),
                fields.priority as i64,
                fields.reason,
                self.provider.key(),
            ],
        )? == 0
        {
            return Err(Error::Conflict(
                "Already on your watchlist. Check archived items too.",
            ));
        }
        Ok(db.last_insert_rowid())
    }
}

const PER_PAGE: u32 = 24;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Stage {
    Watching,
    Planned,
    Working,
    Waiting,
    Review,
    Action,
    Done,
}

impl Stage {
    fn key(self) -> &'static str {
        match self {
            Self::Watching => "watching",
            Self::Planned => "planned",
            Self::Working => "working",
            Self::Waiting => "waiting",
            Self::Review => "review",
            Self::Action => "action",
            Self::Done => "done",
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(rename_all = "snake_case")]
pub enum Relation {
    Following,
    Author,
    Participant,
    Dependency,
}

impl Relation {
    fn key(self) -> &'static str {
        match self {
            Self::Following => "following",
            Self::Author => "author",
            Self::Participant => "participant",
            Self::Dependency => "dependency",
        }
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct WatchQuery {
    pub query: Option<String>,
    pub repository: Option<String>,
    pub is_pr: Option<bool>,
    pub stage: Option<Stage>,
    pub relation: Option<Relation>,
    pub archived: bool,
    pub favorites_only: bool,
    pub focus: Option<WatchFocus>,
    #[serde(default)]
    pub include_contributions: bool,
    pub page: u32,
}

#[derive(Serialize, Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(deny_unknown_fields)]
pub struct WatchFields {
    pub title: String,
    pub stage: Stage,
    pub relation: Relation,
    pub priority: Priority,
    pub reason: String,
}

impl WatchFields {
    fn validated(mut self) -> Result<Self> {
        self.title = required(self.title.trim(), "Title", 300)?;
        self.reason = optional(self.reason.trim(), "Watch note", 4000)?;
        Ok(self)
    }
}

#[derive(Deserialize)]
#[cfg_attr(feature = "mcp", derive(schemars::JsonSchema))]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum WatchAction {
    Add {
        url: String,
        fields: WatchFields,
    },
    Edit {
        id: i64,
        revision: String,
        fields: WatchFields,
    },
    ArchivePage {
        items: Vec<ArchiveEntry>,
    },
    Acknowledge {
        id: i64,
        revision: String,
        snapshot_id: i64,
        decision_id: i64,
    },
    Favorite {
        id: i64,
        revision: String,
        favorite: bool,
    },
    Archive {
        id: i64,
        revision: String,
        archived: bool,
    },
}

#[derive(Serialize)]
pub struct WatchItem {
    pub id: i64,
    pub revision: String,
    pub url: String,
    pub provider: Provider,
    pub repository: String,
    pub number: u64,
    pub is_pr: bool,
    pub fields: WatchFields,
    pub reason_html: String,
    pub summary_preview: String,
    pub latest: Option<WatchCheck>,
    pub link_count: u32,
    pub favorite: bool,
    pub archived: bool,
}

#[derive(Serialize)]
pub struct WatchPage {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub contributions: Option<Contributions>,
    pub items: Vec<WatchItem>,
    pub total: u32,
    pub page: u32,
    pub pages: u32,
}

fn read_item(row: &Row<'_>) -> rusqlite::Result<WatchItem> {
    let repository: String = row.get(2)?;
    let number = row.get(3)?;
    let is_pr = row.get(4)?;
    let provider = read_enum::<Provider>(row, 12)?;
    let reason: String = row.get(9)?;
    Ok(WatchItem {
        reason_html: crate::markdown::to_html(&reason),
        summary_preview: crate::markdown::excerpt(&row.get::<_, String>("summary")?, 160),
        id: row.get(0)?,
        revision: row.get(1)?,
        provider,
        url: provider.url(&repository, number, is_pr),
        repository,
        number,
        is_pr,
        fields: WatchFields {
            title: row.get(5)?,
            stage: read_enum(row, 6)?,
            relation: read_enum(row, 7)?,
            priority: Priority::read(row, 8)?,
            reason,
        },
        favorite: row.get(10)?,
        archived: row.get(11)?,
        latest: WatchCheck::read(row, 13)?,
        link_count: row.get(17)?,
    })
}

impl Store {
    pub fn list_watch_items(&self, query: WatchQuery) -> Result<WatchPage> {
        let (search, number) = title_search(query.query.as_deref(), "Search")?;
        let repository = crate::context_field(query.repository, "Repository", 2000)?;
        let mut db = self.connect()?;
        let tx = db.transaction()?;
        let contributions = query
            .include_contributions
            .then(|| contributions::totals(&tx, repository.as_deref()))
            .transpose()?;
        let latest = snapshots::LATEST;
        let (count_join, scope) = match query.focus {
            None => ("", "w.archived=:archived".to_owned()),
            Some(focus) => (latest, format!(":archived=0 AND {}", focus.condition())),
        };
        let filter = format!(
            "WHERE {scope} AND (:favorites=0 OR w.favorite=1)
            AND (:repo IS NULL OR w.repository=:repo)
            AND (:pr IS NULL OR w.is_pr=:pr)
            AND (:stage IS NULL OR w.stage=:stage)
            AND (:relation IS NULL OR w.relation=:relation)
            AND (:search IS NULL OR w.number=:number OR instr(lower(w.title),lower(:search))>0
                 OR instr(lower(w.repository),lower(:search))>0)"
        );
        let stage = query.stage.map(Stage::key);
        let relation = query.relation.map(Relation::key);
        let args = named_params! {
            ":archived": query.archived, ":favorites": query.favorites_only,
            ":repo": repository, ":pr": query.is_pr, ":stage": stage,
            ":relation": relation, ":search": search, ":number": number
        };
        let total: u32 = tx.query_row(
            &format!("SELECT count(*) FROM watch_items w {count_join} {filter}"),
            args,
            |row| row.get(0),
        )?;
        let pages = total.div_ceil(PER_PAGE).max(1);
        let page = query.page.clamp(1, pages);
        let offset = (page - 1) * PER_PAGE;
        let mut stmt = tx.prepare(&format!(
            "SELECT w.id,w.revision,w.repository,w.number,w.is_pr,w.title,w.stage,w.relation,
                    w.priority,w.reason,w.favorite,w.archived,w.provider,s.id,s.state,s.checked_at,s.checks,
                    (SELECT count(*) FROM watch_links WHERE watch_id=w.id),s.decision_id,d.question,d.acknowledged_at,
                    coalesce(s.summary,'') AS summary
             FROM watch_items w {latest} {filter}
             ORDER BY w.favorite DESC, w.priority DESC, w.id DESC LIMIT {PER_PAGE} OFFSET {offset}"
        ))?;
        let items = stmt
            .query_map(args, read_item)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(WatchPage {
            contributions,
            items,
            total,
            page,
            pages,
        })
    }

    pub fn update_watchlist(&self, action: WatchAction) -> Result<()> {
        let mut db = self.connect()?;
        let changed = match action {
            WatchAction::ArchivePage { items } => {
                return contributions::archive_page(&mut db, &items);
            }
            WatchAction::Add { url, fields } => {
                let key = WatchKey::parse(&url)?;
                let fields = fields.validated()?;
                key.insert(&db, &fields)?;
                return Ok(());
            }
            WatchAction::Edit {
                id,
                revision,
                fields,
            } => {
                let fields = fields.validated()?;
                db.execute(
                    "UPDATE watch_items SET title=?3,stage=?4,relation=?5,priority=?6,reason=?7,
                     revision=lower(hex(randomblob(16))) WHERE id=?1 AND revision=?2 AND archived=0",
                    params![
                        id,
                        revision,
                        fields.title,
                        fields.stage.key(),
                        fields.relation.key(),
                        fields.priority as i64,
                        fields.reason,
                    ],
                )?
            }
            WatchAction::Acknowledge {
                id,
                revision,
                snapshot_id,
                decision_id,
            } => db.execute(
                &format!(
                    "UPDATE watch_decisions SET acknowledged_at={}
                    WHERE id=?4 AND acknowledged_at IS NULL AND EXISTS (
                        SELECT 1 FROM pending_watch_decisions WHERE watch_id=?1 AND revision=?2
                          AND snapshot_id=?3 AND decision_id=?4)",
                    crate::NOW
                ),
                params![id, revision, snapshot_id, decision_id],
            )?,
            WatchAction::Favorite {
                id,
                revision,
                favorite,
            } => db.execute(
                "UPDATE watch_items SET favorite=?3,revision=lower(hex(randomblob(16)))
                 WHERE id=?1 AND revision=?2 AND archived=0",
                params![id, revision, favorite],
            )?,
            WatchAction::Archive {
                id,
                revision,
                archived,
            } => db.execute(
                "UPDATE watch_items SET archived=?3,revision=lower(hex(randomblob(16)))
                 WHERE id=?1 AND revision=?2 AND archived<>?3",
                params![id, revision, archived],
            )?,
        };
        if changed == 0 {
            return Err(Error::Conflict(
                "Watch item changed. Refresh and try again.",
            ));
        }
        Ok(())
    }
}
