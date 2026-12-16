-- Summaries are immutable comments. No second copy of the Markdown or claim UUID.
ALTER TABLE task_comments ADD COLUMN handoff_revision INTEGER
    CHECK(handoff_revision IS NULL OR (agent IS NOT NULL AND handoff_revision >= 0));
CREATE INDEX latest_handoff ON task_comments(task_id, id DESC) WHERE handoff_revision IS NOT NULL;

-- Only untouched global starters. The existing version trigger retains the original.
UPDATE prompts
SET body = '**目标与边界**' || char(10) || body || char(10) || char(10) ||
    CASE category
        WHEN '任务管理' THEN '以可独立验证的结果为准。共用负责人和验收的步骤留在 Markdown 清单中。需要独立领取、依赖或验收时，才提议子任务。'
        WHEN '开发' THEN '按约定行为核对成功和失败场景，给出可复查的证据与未验证项。'
        WHEN '质量' THEN '按条件说明实际结果、证据出处和遗漏。同一证据可对应多项条件，验证结果不替代人工验收。'
        WHEN '交付' THEN '对照目标分支和实际记录，区分已证实、待核实和未执行的操作。记录交付不授予远端写入权限。'
        WHEN '关注' THEN '按来源链接去重，区分已核实变化和未知项，列出需要人判断的问题。'
        WHEN '报告' THEN '每项结论应能追溯到原始记录。标记资料缺口，不能从缺失的证据推断完成。'
        WHEN '运维' THEN '用只读证据核实当前状态、影响和未解决的问题。保留原始记录，不在摘要中写入凭证。'
    END || char(10) ||
    '用简洁的 Markdown 自选结构。范围、风险或权限需要人决定时，说明影响并等待确认。' ||
    CASE WHEN name IN ('执行任务','异常任务接管') THEN char(10) ||
        '需要交接时，当前领取者用 add_task_comment 的 handoff 参数追加已核实事实、证据出处和未决问题。' ELSE '' END,
    version = version + 1, revision = lower(hex(randomblob(16))),
    updated_at = strftime('%Y-%m-%dT%H:%M:%fZ','now')
WHERE project_id IS NULL AND author='Signoff Board' AND version=1 AND archived=0
  AND category IN ('任务管理','开发','质量','交付','关注','报告','运维');
