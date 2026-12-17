-- Archived prompts still reserve their names. Project copies have their own scope.
INSERT INTO prompts(name,category,tags_json,body,author) VALUES
('Agent 使用效率分析','报告','["MCP","Token"]',
'分析 {{分析范围}}，找出哪些调用可以减少，同时保留需求变化、验收证据和人工确认。

只读使用已获授权的任务记录、客户端用量和已有测量结果。说明数据来源、覆盖范围和缺口。不要读取无关会话、披露凭据或启动持续采集。

- 按任务或场景列出可核实的工具调用、失败和重试。区分 Agent 调用、人工操作与自动刷新，来源不明的单列。写入审计只能证明记录到的写操作。
- 分开报告请求与响应字节、客户端提供的输入、缓存命中、输出及总 Token。缓存命中不要重复相加。会话总量不能直接归给单个工具。缺失数据标为未知，不用字节推算 Token 或费用。
- 检查重复读取、无变化续接和可合并的请求。仅对比条件相近的样本，核对退回原因、证据完整性和最终验收结果。

用简短的 Markdown 报告给出最值得改进的地方、证据出处和复测方法。证据不足时说明还需要什么。只给建议，不修改任务或代替人工验收。',
'Signoff Board')
ON CONFLICT(coalesce(project_id,0),name COLLATE NOCASE) DO NOTHING;
