use signoff_board::{
    Store,
    markdown::{to_html, to_inline_html},
};

#[test]
fn formatting_keeps_list_nesting_code_and_links() {
    let html = to_html(
        "# Heading\n\n3. **Build**\n   - Run `cargo test`\n   - [Open the report](https://example.com/results)\n\n\x60\x60\x60sh\nprintf '<ok>\\n'\n\x60\x60\x60",
    );
    assert!(html.contains("<ol start=\"3\">"), "{html}");
    assert!(html.contains("<ul>") && html.contains("<li>"), "{html}");
    assert!(html.contains("<strong>Build</strong>"), "{html}");
    assert!(html.contains("<code>cargo test</code>"), "{html}");
    assert!(
        html.contains("href=\"https://example.com/results\""),
        "{html}"
    );
    assert!(html.contains("<pre><code class=\"language-sh\">"), "{html}");
    assert!(html.contains("&lt;ok&gt;"), "{html}");
    assert!(to_html("https://example.com/report").contains("<a href="));
}

#[test]
fn report_tables_render_formatted_cells_without_active_html() {
    let html = to_html(
        "| Check | Result |\n| --- | --- |\n| `build` | **OK** |\n| <script>alert(1)</script> | [x](javascript:bad) |",
    );
    assert!(
        html.contains("<table>") && html.contains("<th>Check</th>"),
        "{html}"
    );
    assert!(
        html.contains("<code>build</code>") && html.contains("<strong>OK</strong>"),
        "{html}"
    );
    assert!(
        !html.contains("<script") && !html.contains("href="),
        "{html}"
    );
}

#[test]
fn html_images_and_non_web_links_are_kept_as_inert_text() {
    let html = to_html(
        "<b>Literal HTML</b>\n\n[unsafe](javascript:void%280%29) [relative](README.md) [local](file:///tmp/test)\n\n![diagram](https://example.com/image.png)\n\n[unsafe again](java&#115;cript:void%280%29)",
    );
    assert!(html.contains("&lt;b&gt;Literal HTML&lt;/b&gt;"), "{html}");
    assert!(html.contains("unsafe"), "{html}");
    assert!(html.contains("relative"), "{html}");
    assert!(html.contains("diagram"), "{html}");
    assert!(!html.contains("href="), "{html}");
    assert!(!html.contains("<img"), "{html}");
}

#[test]
fn criteria_render_inline_markdown_without_turning_markers_into_blocks() {
    assert_eq!(
        to_inline_html(
            "__Build__ with `cargo test` and read [the report](https://example.com/results)"
        ),
        "<strong>Build</strong> with <code>cargo test</code> and read <a href=\"https://example.com/results\">the report</a>"
    );
    assert_eq!(
        to_inline_html("- [ ] Check **logs**\r\n# Read `status`\r> Confirm _retry_"),
        "- [ ] Check <strong>logs</strong><br />\n# Read <code>status</code><br />\n&gt; Confirm <em>retry</em>"
    );
    assert_eq!(
        to_inline_html(
            "<b>raw</b> [unsafe](javascript:void%280%29) ![diagram](https://example.com/img.png)"
        ),
        "&lt;b&gt;raw&lt;/b&gt; unsafe diagram"
    );
}

#[test]
fn storage_preserves_indented_code_and_line_breaks() {
    let directory = tempfile::tempdir().unwrap();
    let store = Store::open(directory.path().join("board.sqlite3")).unwrap();
    let description = "    echo hello\n    echo world\n";
    let task = store
        .create(" Use Markdown ", description, vec!["One check".into()])
        .unwrap();
    assert_eq!(task.title, "Use Markdown");
    let saved = store.detail(task.id, None).unwrap();
    assert_eq!(saved.task.description, description);
    assert!(to_html(&saved.task.description).contains("<pre><code>echo hello\necho world"));
    assert!(to_html("first\nsecond").contains("first<br />\nsecond"));
}
