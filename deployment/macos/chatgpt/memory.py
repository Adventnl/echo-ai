"""Recent turns and explicitly saved facts for one signed-in account."""

from contextlib import closing
from hashlib import sha256
import os
from pathlib import Path
import re
import sqlite3
import time

from account import DIRECTORY


RECENT_TURNS = 6
RECENT_SECONDS = 3600
FACT_LIMIT = 24
FACT_CHARS = 300
CONTEXT_BYTES = 6000


def connect(subject):
    identity = sha256(subject.encode()).hexdigest()
    database = sqlite3.connect(DIRECTORY / f"voice-memory-{identity}.sqlite3", timeout=2)
    try:
        database.executescript("""
            CREATE TABLE IF NOT EXISTS turns (
                id INTEGER PRIMARY KEY, created INTEGER, prompt TEXT, answer TEXT
            );
            CREATE TABLE IF NOT EXISTS facts (
                id INTEGER PRIMARY KEY, fact TEXT UNIQUE COLLATE NOCASE
            );
        """)
    except sqlite3.Error:
        database.close()
        raise
    return database


def history(subject):
    with closing(connect(subject)) as database, database:
        database.execute("DELETE FROM turns WHERE created < ?", (int(time.time()) - RECENT_SECONDS,))
        return database.execute("SELECT prompt, answer FROM turns ORDER BY id").fetchall()


def record_turn(subject, prompt, answer):
    with closing(connect(subject)) as database, database:
        database.execute("INSERT INTO turns (created, prompt, answer) VALUES (?, ?, ?)",
                         (int(time.time()), prompt, answer))
        database.execute("""
            DELETE FROM turns WHERE id IN (SELECT id FROM turns ORDER BY id DESC LIMIT -1 OFFSET ?)
        """, (RECENT_TURNS,))


def memory_command(subject, prompt):
    match = re.fullmatch(r"(remember|forget)[, ]+that[,: ]+(.+)", prompt, re.IGNORECASE)
    if not match:
        return None
    action, fact = match.groups()
    fact = fact.strip().rstrip(".!?").strip()
    if not 0 < len(fact) <= FACT_CHARS:
        return "Say one short fact at a time."
    with closing(connect(subject)) as database, database:
        database.execute("BEGIN IMMEDIATE")
        if action.lower() == "forget":
            removed = database.execute("DELETE FROM facts WHERE fact = ?", (fact,)).rowcount
            return "I forgot that." if removed else "I couldn't find that saved fact."
        if database.execute("SELECT 1 FROM facts WHERE fact = ?", (fact,)).fetchone():
            return "I already remember that."
        count, = database.execute("SELECT COUNT(*) FROM facts").fetchone()
        if count >= FACT_LIMIT:
            return "My saved facts are full. Ask me to forget one first."
        database.execute("INSERT INTO facts (fact) VALUES (?)", (fact,))
    return "I'll remember that."


def reference(subject):
    with closing(connect(subject)) as database:
        facts = [fact for (fact,) in database.execute("SELECT fact FROM facts ORDER BY id")]
    context = ""
    path = Path(os.environ.get("ECHO_AI_PROJECT_CONTEXT", DIRECTORY / "voice-projects.md")).expanduser()
    if path.is_file():
        with path.open("rb") as file:
            context = file.read(CONTEXT_BYTES).decode("utf-8", errors="ignore").strip()
    return {"saved_facts": facts, "project_notes": context}
