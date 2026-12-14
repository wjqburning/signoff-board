use super::{Error, MAX_FILE_BYTES, Result, Store, checked_name};
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use regex::Regex;
use rusqlite::{OptionalExtension, params};
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::{io::Cursor, sync::LazyLock};

const TEXT_LIMIT: usize = 64 * 1024;
const PNG_LIMIT: usize = 4 * 1024 * 1024;

#[derive(Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct EvidenceRequest {
    pub task_id: i64,
    /// UUID v4 of the current In Progress claim. Never pass a file path.
    pub claim_id: String,
    /// Use an exact attachment ID from get_task or list_task_comments.
    pub attachment_id: i64,
    /// Required only for a file on this specific task comment.
    pub comment_id: Option<i64>,
    /// Text only. UTF-8 byte offset, starting at 0. Continue with next_offset.
    pub offset: Option<usize>,
    /// Text only. Number of bytes needed, at most 65536.
    pub max_bytes: Option<usize>,
}

#[derive(Serialize, PartialEq)]
#[serde(rename_all = "snake_case")]
enum Source {
    Task(i64),
    Defect(i64),
    Comment(i64),
}

#[derive(PartialEq)]
struct File {
    task_revision: i64,
    agent: String,
    source: Source,
    name: String,
    bytes: Vec<u8>,
}

#[derive(Serialize)]
pub struct Evidence {
    task_id: i64,
    attachment_id: i64,
    source: Source,
    name: String,
    size: usize,
    #[serde(flatten)]
    body: Body,
}

#[derive(Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Body {
    Text {
        offset: usize,
        text: String,
        next_offset: Option<usize>,
    },
    Image {
        width: u32,
        height: u32,
        #[serde(skip)]
        png: Vec<u8>,
    },
}

impl Evidence {
    pub fn png(&self) -> Option<&[u8]> {
        match &self.body {
            Body::Image { png, .. } => Some(png),
            Body::Text { .. } => None,
        }
    }
}

impl EvidenceRequest {
    fn file(&self, store: &Store) -> Result<File> {
        let mut db = store.connect()?;
        let tx = db.transaction()?;
        let (task_revision, agent) = tx
            .query_row(
                "SELECT edit_revision, agent FROM tasks
             WHERE id=?1 AND status='in_progress' AND claim_id=?2 AND archived_at IS NULL",
                params![self.task_id, self.claim_id],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .ok_or(Error::Conflict(
                "Reading evidence requires this task's current In Progress claim.",
            ))?;

        // Comment files also carry task_id for cascading deletion. Require the actual comment
        // to belong to this task. A canceled repair's historical defect link grants no access.
        let (defect, name, bytes): (Option<i64>, String, Vec<u8>) = tx.query_row(
            "SELECT a.defect_id, a.name, a.content FROM attachments a
             WHERE a.id=?1 AND a.comment_id IS ?2 AND (
                (a.task_id=?3 AND (a.comment_id IS NULL OR EXISTS (
                   SELECT 1 FROM task_comments c WHERE c.id=a.comment_id AND c.task_id=?3)))
                OR (a.comment_id IS NULL AND EXISTS (
                   SELECT 1 FROM defects d WHERE d.id=a.defect_id AND d.task_id=?3))
             )",
            params![self.attachment_id, self.comment_id, self.task_id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        ).optional()?.ok_or(Error::Conflict("Attachment unavailable. Check the task, linked defect and exact comment_id for comment files."))?;
        checked_name(&name)?;
        if bytes.is_empty() || bytes.len() > MAX_FILE_BYTES {
            return Err(Error::Conflict(
                "Evidence must be non-empty and at most 10 MiB.",
            ));
        }
        let source = match (defect, self.comment_id) {
            (Some(id), _) => Source::Defect(id),
            (_, Some(id)) => Source::Comment(id),
            _ => Source::Task(self.task_id),
        };
        Ok(File {
            task_revision,
            agent,
            source,
            name,
            bytes,
        })
    }

    fn body(&self, file: &File) -> Result<Body> {
        let name = file.name.to_ascii_lowercase();
        let extension = name.rsplit_once('.').map(|(_, ext)| ext);
        match extension {
            Some("png" | "jpg" | "jpeg" | "webp") => {
                if self.offset.is_some() || self.max_bytes.is_some() {
                    return Err(Error::Conflict("Image evidence cannot use a text range."));
                }
                let format = ImageFormat::from_path(&name)
                    .map_err(|_| Error::Conflict("Invalid image extension."))?;
                image_body(&file.bytes, format)
            }
            Some(
                "log" | "txt" | "md" | "json" | "jsonl" | "csv" | "xml" | "yaml" | "yml" | "toml"
                | "diff" | "patch" | "out" | "trace",
            ) => {
                if name.starts_with(".env.")
                    || matches!(
                        name.as_str(),
                        "credentials.json" | "credentials.toml" | "auth.json"
                    )
                {
                    return Err(SENSITIVE);
                }
                text_body(
                    &file.bytes,
                    self.offset.unwrap_or(0),
                    self.max_bytes.unwrap_or(TEXT_LIMIT),
                )
            }
            _ => Err(Error::Conflict(
                "Unsupported evidence type. Use a PNG, JPEG, WebP or a UTF-8 text or log attachment.",
            )),
        }
    }

    fn prompt(&self, file: &File, body: &Body) -> String {
        let source = match file.source {
            Source::Task(_) => "Task / 任务".into(),
            Source::Defect(id) => format!("Linked defect / 关联缺陷 #{id}"),
            Source::Comment(id) => format!("Comment / 评论 #{id}"),
        };
        let range = match body {
            Body::Text { offset, text, .. } => {
                format!("Text / 文本 · offset {offset} · {} bytes", text.len())
            }
            Body::Image { width, height, .. } => {
                format!("Still image / 静态图片 · {width} × {height}")
            }
        };
        format!(
            "Share this evidence with the agent once? / 仅本次将证据发给 Agent？\nTask / 任务 #{} · Agent {:?}\n{source} · Attachment / 附件 #{} {:?} ({} bytes)\n{range}\nCheck for private data first. Decline if unsure.\n请先在看板核对是否含敏感信息，不确定时请拒绝。",
            self.task_id,
            file.agent,
            self.attachment_id,
            file.name,
            file.bytes.len()
        )
    }
}

impl Store {
    pub async fn read_evidence<F>(
        &self,
        mut request: EvidenceRequest,
        confirm: impl FnOnce(String) -> F,
    ) -> Result<Evidence>
    where
        F: Future<Output = Result<()>>,
    {
        request.claim_id = crate::identifier(&request.claim_id)?;
        // Decoding screenshots and scanning long logs must not block the MCP transport.
        let store = self.clone();
        let (request, file, body) = tokio::task::spawn_blocking(move || -> Result<_> {
            let file = request.file(&store)?;
            let body = request.body(&file)?;
            Ok((request, file, body))
        })
        .await
        .map_err(|_| Error::Conflict("Evidence processing failed. No data shared."))??;
        confirm(request.prompt(&file, &body)).await?;
        // No database lock while waiting. A restore may reuse an attachment ID.
        if request.file(self)? != file {
            return Err(Error::Conflict(
                "Task or evidence changed. Refresh and request permission again.",
            ));
        }
        Ok(Evidence {
            task_id: request.task_id,
            attachment_id: request.attachment_id,
            source: file.source,
            name: file.name,
            size: file.bytes.len(),
            body,
        })
    }
}

const SENSITIVE: Error =
    Error::Conflict("Possible credentials detected. Attach a redacted excerpt instead.");

fn text_body(bytes: &[u8], offset: usize, limit: usize) -> Result<Body> {
    static SECRET: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(concat!(
            r"(?i)-----BEGIN [A-Z ]*PRIVATE KEY-----|\bbearer\s+\S+",
            r#"|\b(?:password|passwd|api[_-]?key|(?:access|refresh)[_-]?token|token|client[_-]?secret|authorization|cookie)"#,
            r#"["']?\s*[:=]\s*["']?[^\s"'*]+"#,
            r"|\b(?:gh[pousr]_|github_pat_|sk-|AKIA)[a-z0-9_-]{16,}",
        )).unwrap()
    });
    let text = std::str::from_utf8(bytes)
        .map_err(|_| Error::Conflict("Text evidence must be valid UTF-8."))?;
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\t' | '\r' | '\n'))
    {
        return Err(Error::Conflict(
            "Binary or control data cannot be shared as text.",
        ));
    }
    // A range must not bypass detection by starting after a credential's label.
    if SECRET.is_match(text) {
        return Err(SENSITIVE);
    }
    if !(1..=TEXT_LIMIT).contains(&limit) || offset >= text.len() || !text.is_char_boundary(offset)
    {
        return Err(Error::Conflict(
            "Use a UTF-8 boundary within the file and max_bytes between 1 and 65536.",
        ));
    }
    let end = text.floor_char_boundary(offset + limit);
    if end == offset {
        return Err(Error::Conflict(
            "Increase max_bytes to include a complete UTF-8 character.",
        ));
    }
    Ok(Body::Text {
        offset,
        text: text[offset..end].into(),
        next_offset: (end < text.len()).then_some(end),
    })
}

fn image_body(bytes: &[u8], format: ImageFormat) -> Result<Body> {
    let invalid = |_| Error::Conflict("Invalid, unsupported or oversized image evidence.");
    if image::guess_format(bytes).map_err(invalid)? != format {
        return Err(Error::Conflict(
            "Image content does not match its extension.",
        ));
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(96 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(invalid)?;
    let (width, height) = decoder.dimensions();
    if u64::from(width) * u64::from(height) > 16_000_000 || decoder.total_bytes() > 64 * 1024 * 1024
    {
        return Err(Error::Conflict(
            "Image too large. Attach a cropped screenshot.",
        ));
    }
    let orientation = decoder.orientation().map_err(invalid)?;
    let mut image = DynamicImage::from_decoder(decoder).map_err(invalid)?;
    image.apply_orientation(orientation);
    // Re-encode pixels only so EXIF, embedded text and trailing bytes stay local.
    let mut png = Cursor::new(vec![0u8; PNG_LIMIT].into_boxed_slice());
    image.write_to(&mut png, ImageFormat::Png).map_err(|_| {
        Error::Conflict("Cannot encode evidence within 4 MiB. Attach a cropped screenshot.")
    })?;
    let length = png.position() as usize;
    let mut data = png.into_inner().into_vec();
    data.truncate(length);
    data.shrink_to_fit();
    Ok(Body::Image {
        width: image.width(),
        height: image.height(),
        png: data,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn images_are_decoded_and_only_clean_pixels_leave_the_store() {
        for format in [ImageFormat::Png, ImageFormat::Jpeg, ImageFormat::WebP] {
            let mut input = Cursor::new(Vec::new());
            DynamicImage::new_rgb8(21, 32)
                .write_to(&mut input, format)
                .unwrap();
            let mut bytes = input.into_inner();
            bytes.extend_from_slice(b"not for sharing");
            let Body::Image { png, width, height } = image_body(&bytes, format).unwrap() else {
                panic!()
            };
            assert_eq!((width, height), (21, 32));
            assert_eq!(image::guess_format(&png).unwrap(), ImageFormat::Png);
            assert!(!png.windows(15).any(|s| s == b"not for sharing"));
            assert!(image_body(&bytes[..16], format).is_err());
        }
        let mut wide = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(8193, 1)
            .write_to(&mut wide, ImageFormat::Png)
            .unwrap();
        assert!(image_body(wide.get_ref(), ImageFormat::Png).is_err());
    }

    #[test]
    fn excerpts_check_the_entire_file_and_never_split_a_character() {
        for secret in [
            "Authorization: Bearer SAMPLE",
            "-----BEGIN OPENSSH PRIVATE KEY-----",
            r#"{"api_key": "test"}"#,
            "PASSWORD=example",
        ] {
            assert!(matches!(
                text_body(format!("ok\n{secret}").as_bytes(), 0, 2),
                Err(Error::Conflict(
                    "Possible credentials detected. Attach a redacted excerpt instead."
                ))
            ));
        }
        let log = "x".repeat(TEXT_LIMIT - 1) + "测";
        let Body::Text {
            text, next_offset, ..
        } = text_body(log.as_bytes(), 0, TEXT_LIMIT).unwrap()
        else {
            panic!()
        };
        assert_eq!(next_offset, Some(TEXT_LIMIT - 1));
        assert_eq!(text.len(), TEXT_LIMIT - 1);
        assert!(text_body(&[0xff], 0, 1).is_err());
        assert!(text_body(b"abc", usize::MAX, 3).is_err());
    }

    #[tokio::test]
    async fn release_while_waiting_revokes_access() -> Result<()> {
        let dir = tempfile::tempdir()?;
        let store = Store::open(dir.path().join("files.sqlite3"))?;
        let task = store.create("Proof", "", vec!["Check".into()])?;
        let task = store.patch_task(
            task.id,
            task.edit_revision,
            Default::default(),
            crate::AttachmentChanges {
                add: vec![crate::Upload {
                    name: "file.log".into(),
                    data: "YWJj".into(),
                }],
                remove: vec![],
            },
            crate::Editor::Human,
        )?;
        let claim_id = uuid::Uuid::new_v4().to_string();
        store.claim(task.id, "Reader", &claim_id)?;
        let detail = store.detail(task.id, None)?;
        let request = EvidenceRequest {
            task_id: task.id,
            claim_id,
            attachment_id: detail.attachments[0].id,
            comment_id: None,
            offset: None,
            max_bytes: None,
        };
        let result = store
            .read_evidence(request, |_| async {
                store.release_claim(task.id, detail.active_claim_event_id.unwrap(), "Pause")?;
                Ok(())
            })
            .await;
        assert!(matches!(result, Err(Error::Conflict(_))));
        Ok(())
    }
}
