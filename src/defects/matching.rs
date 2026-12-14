use super::{DefectSummary, Result, SUMMARY_COLUMNS, read_summary};
use rusqlite::{Connection, params};
use serde::Serialize;
use std::collections::BTreeSet;

#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum MatchReason {
    Title,
    Description,
    Path,
    Frame,
}

#[derive(Serialize)]
pub struct DuplicateCandidate {
    #[serde(flatten)]
    pub summary: DefectSummary,
    pub match_reasons: Vec<MatchReason>,
}

// Sample distinct character trigrams in a stable order, independent of word
// boundaries or offsets. A short insertion should not shift the whole sample.
fn grams(text: &str, min_chars: usize) -> Vec<String> {
    let chars: Vec<_> = text.chars().filter(|c| c.is_alphanumeric()).collect();
    if chars.len() < min_chars {
        return vec![];
    }
    let mut sample = BTreeSet::new();
    for window in chars.windows(3) {
        // Pack three Unicode scalars, then permute the keys so common prefixes
        // do not crowd out the rest of a long description.
        let key = window
            .iter()
            .fold(0_u64, |key, c| (key << 21) | u64::from(u32::from(*c)));
        sample.insert((key.wrapping_mul(0x9e3779b97f4a7c15), window));
        if sample.len() > 32 {
            sample.pop_last();
        }
    }
    sample
        .into_iter()
        .map(|(_, gram)| gram.iter().collect())
        .collect()
}

fn file_path(token: &str) -> Option<String> {
    let token = token.trim_matches(['\'', '"', '`', '.', ',', ';']);
    let path = token.split_once("://").map_or(token, |(_, rest)| rest);
    let path = path.split(['?', '#']).next()?;
    let (dir, file) = path.rsplit_once('/')?;
    let file = file.split(':').next()?;
    let (stem, extension) = file.rsplit_once('.')?;
    let parent = dir.rsplit('/').next()?;
    if parent.is_empty()
        || stem.is_empty()
        || extension.is_empty()
        || extension.len() > 10
        || !extension.chars().all(|c| c.is_ascii_alphanumeric())
    {
        return None;
    }
    Some(format!("{parent}/{file}"))
}

fn stack_frame(line: &str) -> Option<&str> {
    let line = line.trim_start_matches([' ', '\t', '`', '>']);
    let symbol = if let Some(rest) = line.strip_prefix("at ") {
        // Avoid treating English prose beginning with "at" as a stack trace.
        let name = rest.strip_prefix("async ").unwrap_or(rest);
        name.split_once('(')?.0.trim_end()
    } else if line.starts_with("file ") {
        line.rsplit_once(", in ")?.1
    } else if let Some((index, symbol)) = line.split_once(": ") {
        if index.parse::<u32>().is_err() || !symbol.contains("::") {
            return None;
        }
        symbol
    } else {
        return None;
    };
    let symbol = symbol
        .rsplit_once("::h")
        .filter(|(_, hash)| hash.len() == 16 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
        .map_or(symbol, |(name, _)| name)
        .trim();
    (symbol.len() >= 4
        && symbol.len() <= 256
        && !symbol.contains(['/', '\\', ' ', '<'])
        && !matches!(
            symbol,
            "main" | "anonymous" | "object" | "process.processticksandrejections"
        ))
    .then_some(symbol)
}

pub(super) fn index(db: &Connection, id: i64, title: &str, description: &str) -> Result<()> {
    let title = title.to_lowercase().replace('\\', "/");
    let description = description.to_lowercase().replace('\\', "/");
    let text = format!("{title}\n{description}");
    let separator = |c: char| c.is_whitespace() || "()[]{}\"'`，。：".contains(c);
    let paths: BTreeSet<_> = text
        .split(separator)
        .filter_map(file_path)
        .take(16)
        .collect();
    // A shared file location already contributes a path signal. Only compare
    // the surrounding prose when scoring the description.
    let prose: String = description
        .split(separator)
        .filter(|token| file_path(token).is_none())
        .collect();
    let frames: BTreeSet<_> = text
        .lines()
        .filter_map(stack_frame)
        .take(16)
        .map(str::to_owned)
        .collect();
    db.execute("DELETE FROM defect_terms WHERE defect_id=?1", [id])?;
    let mut insert = db.prepare(
        "INSERT INTO defect_terms(defect_id,kind,term,term_count)
         SELECT ?1, ?2, value, json_array_length(?3) FROM json_each(?3)",
    )?;
    for (kind, terms) in [
        ("title", grams(&title, 4)),
        ("description", grams(&prose, 8)),
        ("path", paths.into_iter().collect()),
        ("frame", frames.into_iter().collect()),
    ] {
        if !terms.is_empty() {
            insert.execute(params![id, kind, serde_json::to_string(&terms)?])?;
        }
    }
    Ok(())
}

pub(crate) fn index_existing(db: &Connection) -> Result<()> {
    let mut statement = db.prepare("SELECT id,title,description FROM defects")?;
    let mut rows = statement.query([])?;
    while let Some(row) = rows.next()? {
        index(
            db,
            row.get(0)?,
            &row.get::<_, String>(1)?,
            &row.get::<_, String>(2)?,
        )?;
    }
    Ok(())
}

// CROSS JOIN keeps the bounded source sample first in SQLite’s join order.
// Compare only intersecting term sets. Dice similarity is 2 * intersection
// over the combined sizes. Keep title containment for short reports as well.
pub(super) fn candidates(
    db: &Connection,
    source: &DefectSummary,
) -> Result<Vec<DuplicateCandidate>> {
    let mut query = db.prepare(&format!(
        "WITH overlap AS (
            SELECT b.defect_id, a.kind,
                   200 * count(*) / (max(a.term_count) + max(b.term_count)) AS similarity
            FROM defect_terms a CROSS JOIN defect_terms b USING(kind,term)
            CROSS JOIN defects d ON d.id=b.defect_id
            WHERE a.defect_id=?1 AND b.defect_id<>?1 AND d.project_id IS ?2 AND d.duplicate_of IS NULL
            GROUP BY b.defect_id,a.kind
        ), signals AS (
            SELECT defect_id,kind,similarity FROM overlap
            UNION ALL
            SELECT id,'title',CASE WHEN lower(title)=lower(?3) THEN 100 ELSE 75 END
            FROM defects WHERE project_id IS ?2 AND id<>?1 AND duplicate_of IS NULL
              AND (instr(lower(title),lower(?3)) OR instr(lower(?3),lower(title)))
        ), ranked AS (
            SELECT defect_id,
              max(CASE WHEN kind='title' AND similarity>=55 THEN similarity ELSE 0 END) AS title_score,
              max(CASE WHEN kind='description' AND similarity>=55 THEN similarity ELSE 0 END) AS body_score,
              max(kind='path') AS path_match, max(kind='frame') AS frame_match
            FROM signals GROUP BY defect_id
        )
        SELECT {SUMMARY_COLUMNS}, title_score, body_score, path_match, frame_match
        FROM ranked JOIN defect_overview ON id=defect_id
        WHERE title_score OR body_score OR path_match OR frame_match
        ORDER BY title_score + body_score + 45*path_match + 65*frame_match DESC, id DESC LIMIT 5"
    ))?;
    let rows = query.query_map(params![source.id, source.project_id, source.title], |row| {
        let mut match_reasons = Vec::new();
        for (column, reason) in [
            (9, MatchReason::Title),
            (10, MatchReason::Description),
            (11, MatchReason::Path),
            (12, MatchReason::Frame),
        ] {
            if row.get::<_, i64>(column)? > 0 {
                match_reasons.push(reason);
            }
        }
        Ok(DuplicateCandidate {
            summary: read_summary(row)?,
            match_reasons,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_stack_symbols_across_languages_without_locations() {
        assert_eq!(
            stack_frame("  at async api.save (/src/save.ts:1:2)"),
            Some("api.save")
        );
        assert_eq!(
            stack_frame("at app.service.run(Service.java:77)"),
            Some("app.service.run")
        );
        assert_eq!(
            stack_frame(r#"file "api.py", line 5, in save_session"#),
            Some("save_session")
        );
        assert_eq!(
            stack_frame("  1: api::save::h1234567890abcdef"),
            Some("api::save")
        );
        assert_eq!(stack_frame("at src/save.ts:1:2"), None);
        assert_eq!(stack_frame("at midnight the app stops"), None);
        assert_eq!(stack_frame("at main (app.js:3)"), None);
    }

    #[test]
    fn text_sampling_is_bounded_and_ignores_punctuation() {
        assert_eq!(grams("导出失败！", 4), grams("导出 失 败", 4));
        assert!(grams("保存", 4).is_empty());
        let sample = grams("abcdefghijklmnopqrstuvwxyz0123456789", 8);
        assert_eq!(sample.len(), 32);
        assert_eq!(sample, grams("abcde-fghijklmnopqrstuvwxyz0123456789", 8));
    }
}
