#!/usr/bin/env python3
"""Verify the installed WebView, desktop IPC and SQLite using a scratch board."""
from contextlib import closing
import os
from pathlib import Path
import sqlite3
import subprocess
import sys
import tempfile
import time


def check_desktop(binary, database):
    env = {**os.environ, "SIGNOFF_BOARD_DB": str(database)}
    env.pop("SIGNOFF_BOARD_UI_SOURCE", None)
    with subprocess.Popen([binary], env=env) as app:
        try:
            deadline = time.monotonic() + 90
            task_id = None
            while time.monotonic() < deadline:
                time.sleep(0.5)
                if app.poll() is not None:
                    raise RuntimeError(f"Desktop exited during startup ({app.returncode})")
                if not database.is_file():
                    continue
                with closing(sqlite3.connect(database)) as db:
                    if task_id is None:
                        if not db.execute("SELECT 1 FROM sqlite_schema WHERE name='recurrences'").fetchone():
                            continue
                        # Only a UI revision request generates the scheduled copy. A running
                        # process with a blank WebView must not pass the launch check.
                        with db:
                            task_id = db.execute("""
                                INSERT INTO tasks (title, description, criteria_json, status, created_at, updated_at)
                                VALUES ('Desktop launch', '', '[]', 'planned', datetime('now'), datetime('now'))
                            """).lastrowid
                            db.execute("""
                                INSERT INTO recurrences (task_id, cadence, next_on, anchor_day)
                                VALUES (?, 'daily', date('now','localtime'), 1)
                            """, (task_id,))
                    elif db.execute("""
                        SELECT 1 FROM tasks WHERE id <> ? AND title = 'Desktop launch'
                        AND status = 'planned' AND planned_date = date('now','localtime')
                    """, (task_id,)).fetchone():
                        print(f"Desktop launch and UI refresh passed: {binary}")
                        return
            raise TimeoutError(f"Desktop did not refresh the test board (seed task: {task_id})")
        finally:
            if app.poll() is None:
                app.terminate()
                try:
                    app.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    app.kill()
                    raise


if __name__ == "__main__":
    with tempfile.TemporaryDirectory(prefix="signoff-desktop-") as directory:
        check_desktop(Path(sys.argv[1]).resolve(strict=True), Path(directory) / "board.sqlite3")
