use super::{Format, MAX_BYTES, MAX_ROWS, PortableTask, TOO_LARGE};
use crate::{Error, Result, Status};
use serde_json::{Map, Value};
use std::collections::HashSet;

const FIELDS: [&str; 11] = [
    "title",
    "description",
    "criteria",
    "tags",
    "priority",
    "planned_date",
    "due_date",
    "project",
    "status",
    "archived",
    "in_inbox",
];

pub(super) fn parse(format: Format, input: &str) -> Result<Vec<PortableTask>> {
    if input.len() > MAX_BYTES {
        return Err(Error::Conflict(TOO_LARGE));
    }
    let text = input.strip_prefix('\u{feff}').unwrap_or(input);
    let rows = match format {
        Format::Json => parse_json(text)?,
        Format::Csv => parse_csv(text)?,
        Format::Markdown => parse_markdown(text)?,
    };
    if rows.is_empty() {
        return Err(Error::Conflict("No tasks found in the file."));
    }
    Ok(rows)
}

pub(super) fn encode(format: Format, tasks: &[PortableTask]) -> Result<Vec<u8>> {
    match format {
        Format::Json => Ok(serde_json::to_vec_pretty(tasks)?),
        Format::Csv => csv_bytes(tasks),
        Format::Markdown => markdown(tasks).map(String::into_bytes),
    }
}

// A small JSON file can still contain millions of empty objects. Stop before
// allocating the entire array, just as the CSV and Markdown readers do.
fn parse_json(text: &str) -> Result<Vec<PortableTask>> {
    use serde::{
        Deserializer,
        de::{SeqAccess, Visitor},
    };
    struct Tasks;
    impl<'de> Visitor<'de> for Tasks {
        type Value = Vec<PortableTask>;
        fn expecting(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            f.write_str("an array of tasks")
        }
        fn visit_seq<A: SeqAccess<'de>>(
            self,
            mut input: A,
        ) -> std::result::Result<Self::Value, A::Error> {
            let mut rows = Vec::new();
            while let Some(row) = input.next_element()? {
                if rows.len() == MAX_ROWS {
                    return Err(serde::de::Error::custom(TOO_LARGE));
                }
                rows.push(row);
            }
            Ok(rows)
        }
    }
    let mut decoder = serde_json::Deserializer::from_str(text);
    let tasks = decoder.deserialize_seq(Tasks)?;
    decoder.end()?;
    Ok(tasks)
}

// The same field names and scalar types are used in all three formats.
fn field(name: &str, value: &str) -> Result<Value> {
    match name {
        "archived" | "in_inbox" => match value {
            "true" => Ok(Value::Bool(true)),
            "false" => Ok(Value::Bool(false)),
            _ => Err(Error::Invalid(format!(
                "Expected true or false for {name}."
            ))),
        },
        "criteria" | "tags" => {
            if value.trim_start().starts_with('[') {
                return Ok(serde_json::from_str(value)?);
            }
            let separator = if name == "criteria" { '\n' } else { ',' };
            Ok(Value::Array(
                value
                    .split(separator)
                    .map(|s| Value::from(s.trim()))
                    .collect(),
            ))
        }
        _ => Ok(Value::from(value)),
    }
}

fn cells(task: &PortableTask) -> Result<Vec<(&'static str, String)>> {
    let row = serde_json::to_value(task)?;
    Ok(FIELDS
        .into_iter()
        .map(|name| {
            (
                name,
                match &row[name] {
                    Value::Null => String::new(),
                    Value::String(s) => s.clone(),
                    other => other.to_string(),
                },
            )
        })
        .collect())
}

fn csv_error(error: csv::Error) -> Error {
    Error::Invalid(error.to_string())
}

// Spreadsheet applications evaluate formula prefixes even inside quoted CSV cells.
// Escape literal leading apostrophes too, so exporting/importing is reversible.
fn escape_cell(value: &str) -> bool {
    value.starts_with('\'')
        || value
            .trim_start()
            .starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠'])
        || value.starts_with(['\t', '\r', '\n'])
}

fn csv_bytes(tasks: &[PortableTask]) -> Result<Vec<u8>> {
    let mut output = vec![0xef, 0xbb, 0xbf];
    let mut writer = csv::WriterBuilder::new()
        .terminator(csv::Terminator::CRLF)
        .from_writer(&mut output);
    writer.write_record(FIELDS).map_err(csv_error)?;
    for task in tasks {
        writer
            .write_record(cells(task)?.into_iter().map(|(_, mut text)| {
                if escape_cell(&text) {
                    text.insert(0, '\'');
                }
                text
            }))
            .map_err(csv_error)?;
    }
    writer.flush()?;
    drop(writer);
    Ok(output)
}

fn parse_csv(text: &str) -> Result<Vec<PortableTask>> {
    let mut reader = csv::Reader::from_reader(text.as_bytes());
    let headers = reader.headers().map_err(csv_error)?.clone();
    let mut seen = HashSet::new();
    for key in headers.iter() {
        if !FIELDS.contains(&key) || !seen.insert(key) {
            return Err(Error::Invalid(format!(
                "Invalid or repeated CSV column: {key}"
            )));
        }
    }
    if !seen.contains("title") {
        return Err(Error::Conflict("CSV requires a title column."));
    }
    let mut rows = Vec::new();
    for record in reader.records() {
        if rows.len() == MAX_ROWS {
            return Err(Error::Conflict(TOO_LARGE));
        }
        let record = record.map_err(csv_error)?;
        let mut row = Map::new();
        for (key, raw) in headers.iter().zip(record.iter()) {
            if raw.is_empty() {
                continue;
            }
            let value = raw
                .strip_prefix('\'')
                .filter(|s| escape_cell(s))
                .unwrap_or(raw);
            row.insert(key.to_owned(), field(key, value)?);
        }
        rows.push(serde_json::from_value(Value::Object(row))?);
    }
    Ok(rows)
}

fn markdown(tasks: &[PortableTask]) -> Result<String> {
    use std::fmt::Write;
    let mut out = String::from("# Signoff Board\n");
    for task in tasks {
        let check = if task.status == Some(Status::Done) {
            "x"
        } else {
            " "
        };
        writeln!(out, "\n- [{check}] {}", task.title.replace('\n', "\n    ")).unwrap();
        for (key, value) in cells(task)? {
            if key == "title" || value.is_empty() {
                continue;
            }
            match key {
                "criteria" => {
                    for criterion in &task.criteria {
                        writeln!(out, "  - criterion: {}", criterion.replace('\n', "\n    "))
                            .unwrap();
                    }
                }
                "tags" => {
                    if !task.tags.is_empty() {
                        let list = task.tags.join(", ");
                        writeln!(
                            out,
                            "  - tags: {}",
                            if list.starts_with('[') { value } else { list }
                        )
                        .unwrap();
                    }
                }
                "archived" | "in_inbox" if value == "false" => (),
                _ => writeln!(out, "  - {key}: {}", value.replace('\n', "\n    ")).unwrap(),
            }
        }
    }
    Ok(out)
}

fn parse_markdown(text: &str) -> Result<Vec<PortableTask>> {
    let mut rows = Vec::new();
    let mut fields = Vec::<(&str, String)>::new();
    for (index, line) in text.lines().enumerate() {
        let invalid = || Error::Invalid(format!("Invalid Markdown task on line {}.", index + 1));
        if let Some(rest) = line.strip_prefix("    ") {
            let (_, value) = fields.last_mut().ok_or_else(invalid)?;
            value.push('\n');
            value.push_str(rest);
        } else if line.trim().is_empty() || line.starts_with("# ") || line.starts_with("## ") {
            continue;
        } else if let Some(meta) = line.strip_prefix("  - ") {
            if fields.is_empty() {
                return Err(invalid());
            }
            let (name, value) = meta.split_once(": ").ok_or_else(invalid)?;
            if !FIELDS.contains(&name) && name != "criterion" {
                return Err(invalid());
            }
            fields.push((name, value.to_owned()));
        } else {
            let bullet = line
                .strip_prefix("- ")
                .or_else(|| line.strip_prefix("* "))
                .ok_or_else(invalid)?;
            let title = ["[ ] ", "[x] ", "[X] "]
                .iter()
                .find_map(|prefix| bullet.strip_prefix(prefix))
                .unwrap_or(bullet);
            if !fields.is_empty() {
                rows.push(markdown_row(&mut fields)?);
            }
            if rows.len() == MAX_ROWS {
                return Err(Error::Conflict(TOO_LARGE));
            }
            fields.push(("title", title.to_owned()));
        }
    }
    if !fields.is_empty() {
        rows.push(markdown_row(&mut fields)?);
    }
    Ok(rows)
}

fn markdown_row(fields: &mut Vec<(&str, String)>) -> Result<PortableTask> {
    let mut row = Map::new();
    let mut criteria = Vec::new();
    for (key, value) in fields.drain(..) {
        if key == "criterion" {
            criteria.push(value);
            continue;
        }
        if row.insert(key.to_owned(), field(key, &value)?).is_some() {
            return Err(Error::Invalid(format!("Repeated Markdown field: {key}")));
        }
    }
    if !criteria.is_empty()
        && row
            .insert("criteria".into(), serde_json::to_value(criteria)?)
            .is_some()
    {
        return Err(Error::Conflict("Repeated Markdown field: criteria"));
    }
    Ok(serde_json::from_value(Value::Object(row))?)
}
