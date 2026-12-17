"""Prompt library checks for the isolated MCP management suite."""
import json


def check_prompts(call, tools):
    for tool in ("ui_manage_prompt", "ui_open_prompt_draft"):
        assert tools[tool]["_meta"]["ui"]["visibility"] == ["app"]
    for tool in ("list_prompts", "get_prompt", "render_prompt", "list_prompt_versions"):
        assert tools[tool]["_meta"]["ui"]["visibility"] == ["model", "app"]
    starters = call("list_prompts", {})["items"]
    assert len(starters) == 20 and len({row["category"] for row in starters}) == 7
    analysis, = (row for row in starters if row["name"] == "Agent 使用效率分析")
    assert analysis["category"] == "报告" and analysis["project_id"] is None
    prompt = {"prompt_id": analysis["id"], "revision": analysis["revision"]}
    assert call("render_prompt", prompt)["missing"] == ["分析范围"]
    scope = "任务 #18 的两轮验收"
    report = call("render_prompt", {**prompt, "values": {"分析范围": scope}})
    assert not report["missing"] and scope in report["text"]
    assert "未知" in report["text"] and "Markdown" in report["text"]
    project = call("ui_create_project", {"name": "Prompt QA"})
    other = call("ui_create_project", {"name": "Other QA"})
    task = call("ui_create_task", {"project_id": project["id"], "title": "Review {{module}}",
                                   "description": "", "criteria": ["Check results"]})
    draft = {"project_id": None, "name": "Scoped review", "tags": ["CI", "ci"], "category": "Quality",
             "body": "{{project.name}} #{{task.id}} {{task.title}} / {{module}}"}
    def save(kind, *, error=False, **fields):
        return call("manage_prompt", {"action": {"kind": kind, **fields}}, error=error)

    def key(row):
        return {"prompt_id": row["id"], "revision": row["revision"]}

    global_row = save("create", draft=draft)
    assert global_row["tags"] == ["CI"] and global_row["author"] == "Agent"
    audit = call("list_mcp_audit", {})["items"][0]
    assert audit["resource"] == "prompt" and audit["tool"] == "manage_prompt"
    assert "module" not in json.dumps(audit)
    save("create", draft=draft, error=True)
    save("create", draft={**draft, "name": "Broken", "body": "{{unclosed"}, error=True)
    scoped = save("create", draft={**draft, "project_id": project["id"]})
    for scope, count in [(0, 1), (project["id"], 2), (other["id"], 1)]:
        assert len(call("list_prompts", {"project_id": scope, "tag": "ci", "query": "Scoped review"})["items"]) == count
    target = {"prompt_id": scoped["id"]}
    render = {**key(scoped), "task_id": task["id"]}
    missing = call("render_prompt", render)
    assert missing["text"] is None and missing["missing"] == ["module"]
    call("render_prompt", {**render, "project_id": other["id"]}, error=True)
    call("render_prompt", {**render, "values": {"task.title": "override"}}, error=True)
    filled = call("render_prompt", {**render, "values": {"module": "{{task.id}}"}})
    assert filled["text"] == f"Prompt QA #{task['id']} Review {{{{module}}}} / {{{{task.id}}}}"
    edited = save("edit", **key(scoped), draft={**draft, "name": "Revised", "body": "Revised"})
    assert edited["version"] == 2 and edited["project_id"] is None
    save("edit", **key(scoped), draft=draft, error=True)
    save("restore", **key(edited), version=1, error=True)  # Name already in global scope
    save("edit", **key(global_row), draft={**draft, "name": "Moved"})
    restored = save("restore", **key(edited), version=1)
    assert restored["project_id"] is None and restored["version"] == 3
    assert call("get_prompt", {**target, "version": 2})["body"] == "Revised"
    assert call("get_prompt", target)["body"] == draft["body"]
    fav = save("favorite", **key(restored), favorite=True)
    archived = save("archive", **key(fav), archived=True)
    call("render_prompt", key(archived), error=True)
    assert call("list_prompts", {"favorites_only": True})["items"] == []
    assert call("list_prompts", {"archived": True})["items"] == [archived]
    save("archive", **key(archived), archived=False)
    assert [row["version"] for row in call("list_prompt_versions", target)["items"]] == [3, 2, 1]
