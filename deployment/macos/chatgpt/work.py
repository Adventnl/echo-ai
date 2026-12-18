"""Route explicit voice commands to the local work queue."""

from contextlib import closing
import os
from pathlib import Path
import re
import sqlite3


DATABASE_ENV = "ECHO_AI_WORK_DATABASE"
MAX_ACTIVE = 4
KEEP_FINISHED = 30
WORK_MODE = re.compile(r"(?:in\s+)?work\s+mode\b[\s,:;.!?–—-]*(.*)", re.I | re.S)
WORK_STATUS = re.compile(r"work\s+status(?:\s+([0-9]{1,12}))?[.!?]?", re.I)


def connect(path):
    database = sqlite3.connect(path, timeout=1)
    try:
        database.execute("""
            CREATE TABLE IF NOT EXISTS jobs (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                prompt TEXT NOT NULL,
                state TEXT NOT NULL CHECK (state IN ('queued', 'running', 'done', 'failed')),
                reply TEXT NOT NULL DEFAULT ''
            )
        """)
    except sqlite3.Error:
        database.close()
        raise
    return database


def enqueue(database, prompt):
    with database:
        database.execute("BEGIN IMMEDIATE")
        (active,) = database.execute(
            "SELECT count(*) FROM jobs WHERE state IN ('queued', 'running')"
        ).fetchone()
        if active >= MAX_ACTIVE:
            return "The work queue is full. Say work status to check it."
        job = database.execute("INSERT INTO jobs (prompt, state) VALUES (?, 'queued')", (prompt,))
    return f"Queued work job {job.lastrowid}. Say work status to check it."


def status(database, job_id):
    if job_id is None:
        job = database.execute("SELECT id, state, reply FROM jobs ORDER BY id DESC LIMIT 1").fetchone()
    else:
        job = database.execute("SELECT id, state, reply FROM jobs WHERE id = ?", (job_id,)).fetchone()
    if job is None:
        return "I couldn't find that work job." if job_id else "There are no work jobs yet."
    number, state, reply = job
    if state == "queued":
        return f"Work job {number} is queued."
    if state == "running":
        return f"Codex is working on job {number}."
    return f"Work job {number} finished. {reply}" if state == "done" else f"Job {number}. {reply}"


def work_command(transcript):
    check = WORK_STATUS.fullmatch(transcript)
    task = WORK_MODE.fullmatch(transcript)
    if not (check or task):
        return None
    if not (path := os.environ.get(DATABASE_ENV)):
        return "Work mode is off. Start Echo with a work repository."
    try:
        with closing(connect(Path(path))) as database:
            if check:
                return status(database, check[1])
            if not (prompt := task[1].strip()):
                return "Say work mode, then tell me what to investigate."
            return enqueue(database, prompt)
    except sqlite3.Error:
        return "I couldn't reach the work queue. Check Echo and try again."


def claim(database):
    with database:
        return database.execute("""
            UPDATE jobs SET state = 'running' WHERE id = (
                SELECT id FROM jobs WHERE state = 'queued' ORDER BY id LIMIT 1
            ) RETURNING id, prompt
        """).fetchone()


def finish(database, job_id, state, reply):
    with database:
        database.execute("UPDATE jobs SET state = ?, reply = ?, prompt = '' WHERE id = ?",
                         (state, reply, job_id))
        database.execute("""
            DELETE FROM jobs WHERE id IN (
                SELECT id FROM jobs WHERE state IN ('done', 'failed')
                ORDER BY id DESC LIMIT -1 OFFSET ?
            )
        """, (KEEP_FINISHED,))


def interrupt_running(database):
    with database:
        database.execute("""
            UPDATE jobs SET state = 'failed', prompt = '',
                reply = 'Work stopped. Say work mode to submit the task again.'
            WHERE state = 'running'
        """)
