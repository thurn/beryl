"""The Claude Code sources: transcripts and the desktop app's session records
(docs/efficiency-dashboard.md, "Sources").

A transcript is `~/.claude/projects/<project>/<id>.jsonl`, where `<project>` is the working
directory with every character that is not a letter or digit replaced by `-`; a subagent's is
`<id>/subagents/agent-<n>.jsonl` beside it. Lines that matter:

- `"type": "assistant"` lines carry `timestamp` and `message` with `id`, `model`, `usage` and
  `content` blocks, of which `tool_use` blocks are tool calls. A message with several content
  blocks is written once per block, each line with the same `id` and `usage`, so a request is
  keyed by its message id and counted once.
- `"type": "user"` lines whose `content` holds `tool_result` blocks end those tool calls at
  their `timestamp`.

Only commands, file paths and sizes are kept: no message text and no tool output.
"""

from __future__ import annotations

import json
import re
from collections.abc import Callable
from datetime import datetime, timezone
from pathlib import Path

from . import kinds, paths, ticket_ids, timing, tokens, windows
from .ingest import FileSource, LineSource, Row

PROVIDER = "claude"
# How many characters of a command the store keeps.
COMMAND_CHARACTERS = 300
# An Enact command at the start of a shell command or after `&&`, `;`, `|` or `(`, maybe after
# `eval`, `timeout <n>` or `NAME=value`, run through the `enact` alias, `python enact.py` or a
# shell variable holding either (sessions often write `E='python3 enact.py'; eval $E start`).
# A command that only mentions one, such as `grep 'enact start'`, does not match.
ENACT: re.Pattern[str] = re.compile(
    r"(?:^|[;&|(\n])\s*(?:(?:eval|timeout\s+\S+|[A-Za-z_]+=\S*)\s+)*"
    r"(?:\"?\S*python[0-9.]*\"?\s+)?"
    r"(?:\"?(?:\S*/)?enact(?:\.py)?\"?|\"?\$\{?[A-Za-z_]+\}?\"?)\s+"
    r"(?:(?P<verb>start|claim|close)\s+(?P<bead>" + ticket_ids.ID + r")(?=$|[\s;&|])"
    r"|worktree\s+create\s+(?P<name>[\w.-]+))"
)
# `ignite start <ticket>` at the start of a shell command or after `&&`, `;`, `|` or `(`. It
# claims the ticket and opens its window, as `enact start` did. Ignite's other verbs name no
# ticket (they use the session's tree), so a window ends at the next `start` or the
# transcript's end.
IGNITE: re.Pattern[str] = re.compile(
    r"(?:^|[;&|(\n])\s*(?:(?:eval|timeout\s+\S+|[A-Za-z_]+=\S*)\s+)*"
    r"\"?(?:\S*/)?ignite(?:\.exe)?\"?\s+start\s+(?P<bead>"
    + ticket_ids.ID
    + r")(?=$|[\s;&|])"
)
# The ticket `enact close --continue` claimed, in its printed result: the first `"id"` key in
# its `"next"` object, which may follow other keys. A quote inside a JSON string is escaped,
# so text in a description cannot match.
NEXT: re.Pattern[str] = re.compile(
    r'"next":\s*\{.*?"id":\s*"(' + ticket_ids.ID + r')"', re.DOTALL
)
# Cargo's line when a build ends, `Finished `test` profile [...] target(s) in 1m 02s` (or
# `in 42.10s`): the minutes and seconds the build took.
FINISHED: re.Pattern[str] = re.compile(
    r"Finished\b[^\n]*? in (?:(\d+)m )?(\d+(?:\.\d+)?)s\b"
)
# The fast check's lines for work it left to slow CI (tools/src/vellum_tools/checks.py,
# `run_all`, and rust_fit.py, `deferred_line`): a step cut at the hard limit,
# `deferred: <lane> <step>`, and the Rust tests that did not fit the time left,
# `rust-tests: <n> tests deferred to slow CI`.
DEFERRED_STEP: re.Pattern[str] = re.compile(r"^deferred: (\S+) (.+?)\s*$", re.MULTILINE)
DEFERRED_TESTS: re.Pattern[str] = re.compile(
    r"^(\S+): (\d+) tests deferred to slow CI\b", re.MULTILINE
)
# The tool call a task notification reports on.
NOTIFIED: re.Pattern[str] = re.compile(r"<tool-use-id>([^<\s]+)</tool-use-id>")
# Lines without one of these are neither requests, tool results nor prompts, and are not
# parsed.
WANTED: tuple[bytes, ...] = (
    b'"usage"',
    b'"tool_result"',
    b'"user"',
    b"<task-notification>",
)


def project_name(path: Path) -> str:
    """The transcript folder Claude Code uses for the working directory `path`."""
    return paths.project_name(str(path))


def transcript_of(path: Path) -> tuple[str, str | None]:
    """A transcript file's id and, for a subagent, the id of the transcript that started it.
    A subagent's id is `<parent>/<file stem>`, since its file name alone is not unique.
    """
    if path.parent.name == "subagents":
        parent = path.parent.parent.name
        return f"{parent}/{path.stem}", parent
    return path.stem, None


def enact_commands(command: str) -> list[tuple[str, str]]:
    """The `(verb, bead)` of each Enact command, and each `ignite start`, in a shell command,
    with `open` for start and claim, `worktree` with the worktree's name for `enact worktree create`, and `continue`
    beside the `close` of an `enact close --continue`."""
    found: list[tuple[str, str]] = []
    for match in ENACT.finditer(command):
        name = match.group("name")
        if name:
            found.append(("worktree", name))
            continue
        verb, bead = match.group("verb"), match.group("bead")
        found.append(("close" if verb == "close" else "open", bead))
        rest = re.split(r"[;&|\n]", command[match.end() :], maxsplit=1)[0]
        if verb == "close" and "--continue" in rest.split():
            found.append(("continue", bead))
    found += [("open", m.group("bead")) for m in IGNITE.finditer(command)]
    return found


def size(value: object) -> int:
    """The size in bytes of a tool's output: the shell's stdout and stderr, else the result as
    the model read it."""
    if isinstance(value, str):
        return len(value.encode())
    if isinstance(value, dict) and ("stdout" in value or "stderr" in value):
        return sum(size(value.get(k) or "") for k in ("stdout", "stderr"))
    if isinstance(value, list):
        return sum(
            size(b.get("text") or "") if isinstance(b, dict) else size(b) for b in value
        )
    return len(json.dumps(value).encode())


def compile_seconds(output: object) -> float | None:
    """The seconds cargo spent building in a shell command's output, from each `Finished`
    line it printed, added together; None when it printed none."""
    if not isinstance(output, dict):
        return None
    total: float | None = None
    for key in ("stdout", "stderr"):
        value = output.get(key)
        for found in FINISHED.finditer(value if isinstance(value, str) else ""):
            total = (total or 0.0) + 60 * int(found[1] or 0) + float(found[2])
    return total


def deferred(output: object) -> str | None:
    """The fast-check work a shell command's output says was left to slow CI, as the JSON
    list `tool_results.deferred` stores; None when it says none."""
    if not isinstance(output, dict):
        return None
    found: list[str] = []
    for key in ("stdout", "stderr"):
        value = output.get(key)
        text = value if isinstance(value, str) else ""
        found += [f"{m[1]} {m[2]}" for m in DEFERRED_STEP.finditer(text)]
        found += [f"{m[1]}: {m[2]} tests" for m in DEFERRED_TESTS.finditer(text)]
    return json.dumps(sorted(found)) if found else None


def message_text(content: object) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "".join(str(b.get("text") or "") for b in content if isinstance(b, dict))
    return ""


def prompt_kind(record: dict[str, object], text: str) -> tuple[str, str | None] | None:
    """What a message that is not a tool result means for the time split: `person` with no
    detail (or `interrupt` when it stopped the model), `background` with the tool call it
    reports on (or `session` for a message from another session), or `idle`. None for a
    line that only adds to a prompt just made, such as an image or a skill's text. Newer transcripts say where a prompt came from in
    `origin` and `turnOrigin`; older ones are told apart by how the text starts."""
    origin = record.get("origin")
    source = str(origin.get("kind") or "") if isinstance(origin, dict) else ""
    subkind = str(origin.get("subkind") or "") if isinstance(origin, dict) else ""
    turn = str(record.get("turnOrigin") or "")
    start = text.lstrip()
    if record.get("isMeta") and source != "peer":
        return None
    if start.startswith("[Request interrupted"):
        return "person", "interrupt"
    if source == "human" or turn == "human":
        return "person", None
    if (
        source == "peer"
        or turn == "peer"
        or start.startswith(("<cross-session-message", "Another Claude session"))
    ):
        return "background", "session"
    if subkind == "scheduled-trigger" or turn == "scheduled":
        return "idle", None
    if source == "task-notification" or start.startswith("<task-notification"):
        found = NOTIFIED.search(text)
        return "background", found[1] if found else None
    if source or turn or start.startswith(("<system-reminder", "<scheduled")):
        return "idle", None
    return "person", None


def number(usage: dict[str, object], key: str) -> int:
    value = usage.get(key) or 0
    if not isinstance(value, int):
        raise TypeError(f"{key} is not a number")
    return value


def text_field(record: dict[str, object], key: str) -> str:
    value = record[key]
    if not isinstance(value, str):
        raise TypeError(f"{key} is not text")
    return value


def target(tool: str, given: object) -> str | None:
    """What a tool call acted on, as the store keeps it: a shell command's first characters,
    or the path or pattern another tool was given. Never message text or file contents.
    """
    if not isinstance(given, dict):
        return None
    for key in ("command", "file_path", "notebook_path", "path", "pattern", "url"):
        value = given.get(key)
        if isinstance(value, str) and (key != "command" or tool == "Bash"):
            if key == "command":
                value = kinds.without_heredocs(value)
            return value[:COMMAND_CHARACTERS]
    return None


class Transcripts(LineSource):
    """Every Claude Code transcript whose working directory is the main checkout or below it,
    such as a worktree."""

    name = "claude"

    def __init__(self, root: Path, checkout: Path, host: str) -> None:
        self.root = root
        self.project: str = project_name(checkout)
        self.host = host

    def folders(self) -> list[Path]:
        try:
            return sorted(
                p
                for p in self.root.iterdir()
                if p.name == self.project or p.name.startswith(self.project + "-")
            )
        except OSError:
            return []

    def files(self) -> list[Path]:
        found: list[Path] = []
        for folder in self.folders():
            found += sorted(folder.glob("*.jsonl"))
            found += sorted(folder.glob("*/subagents/*.jsonl"))
        return found

    def queued(self, path: Path, record: dict[str, object]) -> list[Row]:
        """A notice queued while the session was busy that a background command finished:
        a `notifications` row with the command's tool call and when the notice came."""
        content = record.get("content")
        if record.get("operation") != "enqueue" or not isinstance(content, str):
            return []
        if not content.lstrip().startswith("<task-notification"):
            return []
        found = NOTIFIED.search(content)
        if not found:
            return []
        return [
            (
                "notifications",
                {
                    "host": self.host,
                    "provider": PROVIDER,
                    "transcript": transcript_of(path)[0],
                    "call": found[1],
                    "time": text_field(record, "timestamp"),
                },
            )
        ]

    def parse(self, path: Path, line: bytes) -> list[Row]:
        if not any(w in line for w in WANTED):
            return []
        record = json.loads(line)
        if not isinstance(record, dict):
            raise TypeError("not an object")
        kind = record.get("type")
        if kind == "queue-operation":
            return self.queued(path, record)
        if kind not in ("assistant", "user"):
            return []
        message = record["message"]
        if not isinstance(message, dict):
            raise TypeError("message is not an object")
        content = message.get("content")
        blocks = (
            [b for b in content if isinstance(b, dict)]
            if isinstance(content, list)
            else []
        )
        key: dict[str, object] = {
            "host": self.host,
            "provider": PROVIDER,
            "transcript": transcript_of(path)[0],
        }
        time = text_field(record, "timestamp")
        if kind == "assistant":
            return self.assistant(key, time, message, blocks)
        output = record.get("toolUseResult")
        rows: list[Row] = []
        if not any(b.get("type") == "tool_result" for b in blocks):
            found_kind = prompt_kind(record, message_text(content))
            if found_kind is None:
                return []
            return [
                (
                    "prompts",
                    {
                        **key,
                        "time": time,
                        "kind": found_kind[0],
                        "detail": found_kind[1],
                    },
                )
            ]
        for block in blocks:
            if block.get("type") != "tool_result":
                continue
            call = text_field(block, "tool_use_id")
            rows.append(
                (
                    "tool_results",
                    {
                        **key,
                        "call": call,
                        "end": time,
                        "result_bytes": size(
                            output if output is not None else block.get("content")
                        ),
                        "compile_seconds": compile_seconds(output),
                        "deferred": deferred(output),
                    },
                )
            )
            stdout = output.get("stdout") if isinstance(output, dict) else None
            found = NEXT.search(stdout) if isinstance(stdout, str) else None
            if found:
                rows.append(
                    (
                        "enact_events",
                        {
                            **key,
                            "call": call,
                            "verb": "next",
                            "bead": found[1],
                            "time": time,
                        },
                    )
                )
        return rows

    def assistant(
        self,
        key: dict[str, object],
        time: str,
        message: dict[str, object],
        blocks: list[dict[str, object]],
    ) -> list[Row]:
        usage = message["usage"]
        if not isinstance(usage, dict):
            raise TypeError("usage is not an object")
        tokens = {
            "input_tokens": number(usage, "input_tokens"),
            "cache_write_tokens": number(usage, "cache_creation_input_tokens"),
            "cache_read_tokens": number(usage, "cache_read_input_tokens"),
            "output_tokens": number(usage, "output_tokens"),
        }
        written = usage.get("cache_creation")
        hour = (
            number(written, "ephemeral_1h_input_tokens")
            if isinstance(written, dict)
            else 0
        )
        model = message.get("model")
        rows: list[Row] = [
            (
                "requests",
                {
                    **key,
                    "message": text_field(message, "id"),
                    "time": time,
                    "model": model if isinstance(model, str) else None,
                    "stop_reason": (
                        stop
                        if isinstance(stop := message.get("stop_reason"), str)
                        else None
                    ),
                    **tokens,
                    "cache_write_1h_tokens": hour,
                    "context_tokens": tokens["input_tokens"]
                    + tokens["cache_write_tokens"]
                    + tokens["cache_read_tokens"],
                },
            )
        ]
        for block in blocks:
            if block.get("type") != "tool_use":
                continue
            call = text_field(block, "id")
            tool = str(block.get("name") or "")
            given = block.get("input")
            rows.append(
                (
                    "tool_calls",
                    {
                        **key,
                        "call": call,
                        "start": time,
                        "tool": tool,
                        "command": target(tool, given),
                    },
                )
            )
            command = given.get("command") if isinstance(given, dict) else None
            if tool == "Bash" and isinstance(command, str):
                rows += [
                    (
                        "enact_events",
                        {**key, "call": call, "verb": verb, "bead": bead, "time": time},
                    )
                    for verb, bead in enact_commands(command)
                ]
        return rows

    def repair_commands(self, db: windows.Connection) -> None:
        """Once per host, reads again the shell commands that the store cut at
        `COMMAND_CHARACTERS` with their here-document bodies still in, and stores them without
        the bodies, so that a command after a long commit message is classified by what it
        ran. The transcripts that providers have deleted keep their rows as they were.
        """
        setting = f"commands_without_heredocs:{self.host}"
        if db.execute("SELECT 1 FROM settings WHERE key = ?", (setting,)).fetchone():
            return
        cut = {
            str(r[0])
            for r in db.execute(
                "SELECT DISTINCT transcript FROM tool_calls WHERE host = ? AND provider = ? "
                "AND length(command) = ?",
                (self.host, PROVIDER, COMMAND_CHARACTERS),
            )
        }
        for path in self.files():
            transcript = transcript_of(path)[0]
            if transcript not in cut:
                continue
            try:
                with path.open("rb") as file:
                    for line in file:
                        if b'"tool_use"' not in line or b'"Bash"' not in line:
                            continue
                        self.repair_line(db, transcript, line)
            except OSError:
                continue
        db.execute(
            "INSERT OR REPLACE INTO settings (key, value) VALUES (?, ?)", (setting, "1")
        )

    def repair_line(self, db: windows.Connection, transcript: str, line: bytes) -> None:
        try:
            record = json.loads(line)
        except ValueError:
            return
        message = record.get("message") if isinstance(record, dict) else None
        content = message.get("content") if isinstance(message, dict) else None
        for block in content if isinstance(content, list) else []:
            if not isinstance(block, dict) or block.get("type") != "tool_use":
                continue
            command = target(str(block.get("name") or ""), block.get("input"))
            if command is None:
                continue
            db.execute(
                "UPDATE tool_calls SET command = ? WHERE host = ? AND provider = ? "
                "AND transcript = ? AND call = ? AND length(command) = ?",
                (
                    command,
                    self.host,
                    PROVIDER,
                    transcript,
                    str(block.get("id")),
                    COMMAND_CHARACTERS,
                ),
            )

    def finish(self, db: windows.Connection, changed: list[Path]) -> int:
        self.repair_commands(db)
        found = [transcript_of(p) for p in changed]
        written = windows.derive(db, self.host, PROVIDER, found)
        tops = sorted({parent or transcript for transcript, parent in found})
        written += timing.refresh(db, self.host, PROVIDER, tops)
        return written + tokens.refresh(db, self.host, PROVIDER, tops)


class CloudTranscripts(Transcripts):
    """The transcripts that cloud sessions posted to the hub (`PUT /cloud/v1/transcript`),
    read on the machine that runs the hub: `<directory>/<session>.jsonl`, redacted. Each
    session is its own host, `cloud-<session>`, so its requests, dollars and windows are kept
    apart from the machines' and reach the ticket page through the same `spend` export.
    """

    name = "claude-cloud"

    def __init__(self, directory: Path) -> None:
        super().__init__(directory, Path(), "")
        self.directory = directory

    def folders(self) -> list[Path]:
        return [self.directory]

    def files(self) -> list[Path]:
        try:
            return sorted(self.directory.glob("*.jsonl"))
        except OSError:
            return []

    @staticmethod
    def host_of(path: Path) -> str:
        return f"cloud-{path.stem}"

    def parse(self, path: Path, line: bytes) -> list[Row]:
        self.host = self.host_of(path)
        return super().parse(path, line)

    def finish(self, db: windows.Connection, changed: list[Path]) -> int:
        written = 0
        for path in changed:
            self.host = self.host_of(path)
            found = [transcript_of(path)]
            written += windows.derive(db, self.host, PROVIDER, found)
            tops = [found[0][0]]
            written += timing.refresh(db, self.host, PROVIDER, tops)
            written += tokens.refresh(db, self.host, PROVIDER, tops)
        return written


def iso_from_milliseconds(value: object) -> str | None:
    if not isinstance(value, (int, float)):
        return None
    moment = datetime.fromtimestamp(value / 1000, timezone.utc)
    return moment.isoformat(timespec="milliseconds").replace("+00:00", "Z")


class Sessions(FileSource):
    """The desktop app's session records whose working directory is the main checkout or
    below it. Each maps a session id (`local_<uuid>`, what Enact records on a ticket as
    `enact_session`) to its current transcript (`cliSessionId`) and its earlier ones."""

    name = "claude-sessions"

    def __init__(
        self,
        root: Path,
        checkout: Path,
        host: str,
        files: Callable[[], list[Path]] | None = None,
    ) -> None:
        self.root = root
        self.checkout = str(checkout)
        self.host = host
        self._files = files

    def files(self) -> list[Path]:
        if self._files is not None:
            return self._files()
        try:
            return sorted(self.root.glob("*/*/local_*.json"))
        except OSError:
            return []

    def parse(self, path: Path, data: bytes) -> list[Row]:
        record = json.loads(data)
        if not isinstance(record, dict):
            raise TypeError("not an object")
        cwd = str(record.get("originCwd") or record.get("cwd") or "")
        if not paths.inside(cwd, self.checkout):
            return []
        session = text_field(record, "sessionId")
        title = record.get("title")
        model = record.get("model")
        spawned = record.get("spawnedFrom")
        parent = spawned.get("sessionId") if isinstance(spawned, dict) else None
        common: dict[str, object] = {
            "host": self.host,
            "provider": PROVIDER,
            "session": session,
            "title": title if isinstance(title, str) else None,
            "model": model if isinstance(model, str) else None,
            "spawned_from": parent if isinstance(parent, str) else None,
        }
        rows: list[Row] = []
        current = record.get("cliSessionId")
        if isinstance(current, str) and current:
            rows.append(
                ("sessions", {**common, "transcript": current, "left_at": None})
            )
        prior = record.get("priorCliSessionIds")
        left = record.get("priorCliSessionLeftAt")
        left_at = left if isinstance(left, dict) else {}
        for transcript in prior if isinstance(prior, list) else []:
            if isinstance(transcript, str) and transcript:
                rows.append(
                    (
                        "sessions",
                        {
                            **common,
                            "transcript": transcript,
                            "left_at": iso_from_milliseconds(left_at.get(transcript)),
                        },
                    )
                )
        return rows
