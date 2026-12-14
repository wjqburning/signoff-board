use super::{DefectStatus, Result, Status, Store, column_error, title_search};
use rusqlite::named_params;
use serde::Serialize;

const SEARCH_PAGE_SIZE: usize = 20;

#[derive(Debug, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SearchHit {
    Task {
        id: i64,
        title: String,
        project: Option<String>,
        status: Status,
        archived: bool,
        in_inbox: bool,
    },
    Defect {
        id: i64,
        title: String,
        project: Option<String>,
        status: DefectStatus,
    },
    Project {
        id: i64,
        title: String,
        repository: Option<String>,
    },
}

#[derive(Serialize)]
pub struct SearchResults {
    pub items: Vec<SearchHit>,
    pub has_more: bool,
}

impl Store {
    pub fn global_search(&self, query: &str, page: u32) -> Result<SearchResults> {
        let (text, number) = title_search(Some(query), "Search")?;
        let Some(text) = text else {
            return Ok(SearchResults {
                items: Vec::new(),
                has_more: false,
            });
        };
        // Rank only identifiers before loading display fields. No descriptions or file data leave the store.
        let connection = self.connect()?;
        let mut statement = connection.prepare(
            "WITH entries(kind, id, title, body) AS (
                SELECT 'task', id, title, description FROM tasks
                UNION ALL SELECT 'defect', id, title, description FROM defects
                UNION ALL SELECT 'project', id, name, coalesce(repository, '') || char(10) || notes FROM projects
             ), matches AS (
                SELECT kind, id,
                    CASE WHEN id = :number THEN 0
                         WHEN lower(title) = lower(:query) THEN 1
                         WHEN instr(lower(title), lower(:query)) = 1 THEN 2
                         WHEN instr(lower(title), lower(:query)) > 0 THEN 3
                         ELSE 4 END AS rank
                FROM entries
                WHERE id = :number OR instr(lower(title), lower(:query)) > 0
                     OR instr(lower(body), lower(:query)) > 0
                ORDER BY rank, id DESC, kind LIMIT :limit OFFSET :offset
             )
             SELECT m.kind, m.id, coalesce(t.title, d.title, p.name), p.name,
                    CASE WHEN m.kind = 'defect' THEN (SELECT status FROM defect_overview WHERE id = m.id)
                         ELSE t.status END, t.archived_at IS NOT NULL, p.repository,
                    t.id IN (SELECT task_id FROM task_inbox)
             FROM matches m
             LEFT JOIN tasks t ON m.kind = 'task' AND t.id = m.id
             LEFT JOIN defects d ON m.kind = 'defect' AND d.id = m.id
             LEFT JOIN projects p ON p.id = CASE WHEN m.kind = 'project' THEN m.id ELSE coalesce(t.project_id, d.project_id) END
             ORDER BY m.rank, m.id DESC, m.kind"
        )?;
        let mut items = statement
            .query_map(
                named_params! {
                    ":query": text, ":number": number,
                    ":limit": (SEARCH_PAGE_SIZE + 1) as i64,
                    ":offset": i64::from(page.saturating_sub(1)) * SEARCH_PAGE_SIZE as i64,
                },
                |row| {
                    let id = row.get(1)?;
                    let title = row.get(2)?;
                    match row.get::<_, String>(0)?.as_str() {
                        "task" => Ok(SearchHit::Task {
                            id,
                            title,
                            project: row.get(3)?,
                            status: row
                                .get::<_, String>(4)?
                                .parse()
                                .map_err(|e| column_error(4, e))?,
                            archived: row.get(5)?,
                            in_inbox: row.get(7)?,
                        }),
                        "defect" => Ok(SearchHit::Defect {
                            id,
                            title,
                            project: row.get(3)?,
                            status: DefectStatus::read(row, 4)?,
                        }),
                        "project" => Ok(SearchHit::Project {
                            id,
                            title,
                            repository: row.get(6)?,
                        }),
                        _ => Err(rusqlite::Error::InvalidQuery),
                    }
                },
            )?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        let has_more = items.len() > SEARCH_PAGE_SIZE;
        items.truncate(SEARCH_PAGE_SIZE);
        Ok(SearchResults { items, has_more })
    }
}
