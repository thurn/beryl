"""A Claude Code hook that reports a cloud session's transcript to the Ignite hub.

A session in a cloud container has no daemon watching its output, so the hub learns nothing
about what it does or what it costs. This hook runs before and after every tool call and at
every turn end (`.claude/settings.json`, `PreToolUse`, `PostToolUse` and `Stop`). Running before
a call puts the call and the text the session wrote before it on the dashboard while the call
runs, as a CLI worker's digest does, rather than only once a long command has finished. It reads
the session's own transcript,
`~/.claude/projects/*/<session>.jsonl`, and posts to the hub's cloud listener with the report
token:

- new digest lines, in the shape `ignite_core::cli::digest::claude` produces, to
  `POST /cloud/v1/digest`;
- the token use of each model request not posted before, to `POST /cloud/v1/usage`;
- on the `Stop` after the session ran `ignite land`, `ignite release` or `ignite close`, the
  whole transcript, once, to `PUT /cloud/v1/transcript`.

The report token, the hub's cloud listener and the hub's name for the session are in
`/run/ignite-cloud/session.json`, which `ignite start --cloud-code` writes as
`ignite_core::protocol::cloud::CloudSessionFile`: `{"listener": ..., "tokens": {"session": ...,
"report_token": ..., ...}}`. `IGNITE_CLOUD_DIR` names another directory, and
`IGNITE_CLOUD_TOKEN` and `IGNITE_CLOUD_HUB` override the file. The transcript is the
`transcript_path` of the hook's input, or else found by the session ID. With no report token the hook exits at once without
reading the transcript or the state file, so it costs a repository checkout outside the cloud
nothing.

How much has been posted is kept in a state file under `/tmp`, written only after the hub
accepted a post. A post that fails changes nothing, so the next call retries from the same
place. A digest line is posted only when whole, and a model request's usage only once a later
event shows the request is over (or at the `Stop`), because a request's usage grows while it
streams. The hook keeps to `DEADLINE_SECONDS` in total and exits 0 whatever happens, so it
never blocks or fails a turn.

It uses only the standard library and imports nothing from `vellum_tools`, so it runs as a
plain script with the system `python3`, without starting `uv`.
"""

from __future__ import annotations

import json
import os
import re
import sys
import tempfile
import time
import urllib.error
import urllib.request
from collections.abc import Mapping
from datetime import datetime, timezone
from pathlib import Path

CLOUD_DIR: str = "/run/ignite-cloud"
# Mirrors `SESSION_FILE` in `ignite_core::protocol::cloud`.
SESSION_FILE: str = "session.json"
CLOUD_PREFIX: str = "/cloud/v1"

# The hook's timeout in `.claude/settings.json` is 5 s; stay under it.
DEADLINE_SECONDS: float = 4.0

# Mirrors `DIGEST_LINE_CHARS` and `TOOL_RESULT_CHARS` in `ignite_core::protocol::cli`.
DIGEST_LINE_CHARS: int = 2000
TOOL_RESULT_CHARS: int = 400

# The most transcript lines in one digest post and usage requests in one usage post, so that a
# long backlog stays within the listener's body limit.
LINES_PER_SLICE: int = 100
MAX_USAGE_PER_POST: int = 200

ENDING_COMMAND: re.Pattern[str] = re.compile(r"\bignite\s+(?:land|release|close)\b")

INPUT_KEYS: tuple[str, ...] = (
    "command",
    "file_path",
    "path",
    "pattern",
    "url",
    "query",
    "description",
    "prompt",
)


class Deadline:
    """The time left for the whole hook run."""

    def __init__(self, seconds: float) -> None:
        self.end: float = time.monotonic() + seconds

    def left(self) -> float:
        remaining = self.end - time.monotonic()
        if remaining <= 0.2:
            raise TimeoutError("the hook's time is up")
        return remaining


class Settings:
    """Where to post and as whom, from the cloud directory."""

    def __init__(self, hub: str, token: str, session: str) -> None:
        self.hub: str = hub
        self.token: str = token
        self.session: str = session


def read_file(path: Path) -> str:
    try:
        return path.read_text(encoding="utf-8").strip()
    except OSError:
        return ""


def session_file(directory: Path) -> dict[str, object]:
    """The session file `ignite start --cloud-code` wrote, or an empty one."""
    try:
        found = json.loads(read_file(directory / SESSION_FILE) or "{}")
    except json.JSONDecodeError:
        return {}
    return found if isinstance(found, dict) else {}


def text(value: object) -> str:
    return value if isinstance(value, str) else ""


def settings(env: Mapping[str, str], claude_session: str = "") -> Settings | None:
    """The report token's settings, or None when this is not a cloud session with one."""
    directory = Path(env.get("IGNITE_CLOUD_DIR") or CLOUD_DIR)
    saved = session_file(directory)
    tokens = saved.get("tokens")
    tokens = tokens if isinstance(tokens, dict) else {}
    token = env.get("IGNITE_CLOUD_TOKEN") or text(tokens.get("report_token"))
    if not token:
        return None
    hub = env.get("IGNITE_CLOUD_HUB") or text(saved.get("listener"))
    claude_session = claude_session or env.get("CLAUDE_CODE_SESSION_ID", "")
    session = text(tokens.get("session")) or claude_session
    if not hub or not session:
        return None
    if "://" not in hub:
        hub = f"https://{hub}"
    return Settings(hub.rstrip("/"), token, session)


def find_transcript(session: str, home: Path) -> Path | None:
    """The session's transcript file, `<home>/.claude/projects/*/<session>.jsonl`."""
    if not session or "/" in session or "\\" in session:
        return None
    for path in sorted((home / ".claude" / "projects").glob(f"*/{session}.jsonl")):
        if path.is_file():
            return path
    return None


def state_path(session: str, state_dir: Path) -> Path:
    safe = re.sub(r"[^A-Za-z0-9_.-]", "_", session)
    return state_dir / f"ignite-cloud-report-{safe}.json"


def load_state(path: Path) -> dict[str, object]:
    fresh: dict[str, object] = {
        "lines": 0,
        "entries": 0,
        "calls": {},
        "usage": [],
        "transcript": False,
    }
    try:
        saved = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, json.JSONDecodeError):
        return fresh
    if isinstance(saved, dict):
        fresh.update(saved)
    return fresh


def save_state(path: Path, state: dict[str, object]) -> None:
    temp = path.with_suffix(".tmp")
    temp.write_text(json.dumps(state), encoding="utf-8")
    temp.replace(path)


def whole_lines(path: Path) -> list[str]:
    """The transcript's complete lines; a last line still being written is left for later."""
    text = path.read_bytes().decode("utf-8", errors="replace")
    lines = text.split("\n")
    lines.pop()  # what follows the last newline: empty, or a partial line
    return lines


def cut(text: str, limit: int) -> str:
    if len(text) <= limit:
        return text
    return text[: limit - 1] + "…"


def input_line(tool_input: object) -> str:
    """The part of a tool call's input a reader wants, as `digest::input_line` picks it."""
    if isinstance(tool_input, dict):
        for key in INPUT_KEYS:
            value = tool_input.get(key)
            if isinstance(value, str):
                return value
        if tool_input:
            return json.dumps(tool_input, ensure_ascii=False, separators=(",", ":"))
    return ""


def tool_line(name: str, text: str) -> str:
    stripped = text.strip()
    first = stripped.splitlines()[0].strip() if stripped else ""
    return f"{name}: {first}" if first else name


def result_text(content: object) -> str:
    if isinstance(content, str):
        return content
    if isinstance(content, list):
        return "\n".join(
            block["text"]
            for block in content
            if isinstance(block, dict) and isinstance(block.get("text"), str)
        )
    return ""


def rfc3339(stamp: object) -> str | None:
    """A transcript timestamp as the hub's `Timestamp`, UTC to the millisecond."""
    if not isinstance(stamp, str):
        return None
    try:
        moment = datetime.fromisoformat(stamp.replace("Z", "+00:00"))
    except ValueError:
        return None
    if moment.tzinfo is None:
        moment = moment.replace(tzinfo=timezone.utc)
    moment = moment.astimezone(timezone.utc)
    return moment.strftime("%Y-%m-%dT%H:%M:%S.") + f"{moment.microsecond // 1000:03d}Z"


def parse(line: str) -> dict[str, object] | None:
    try:
        event = json.loads(line)
    except json.JSONDecodeError:
        return None
    return event if isinstance(event, dict) else None


def is_subagent(event: dict[str, object]) -> bool:
    """A subagent's messages, as `digest::claude` skips them."""
    return bool(event.get("isSidechain")) or event.get("parent_tool_use_id") is not None


def blocks_of(event: dict[str, object]) -> list[dict[str, object]]:
    message = event.get("message")
    content = message.get("content") if isinstance(message, dict) else None
    if not isinstance(content, list):
        return []
    return [block for block in content if isinstance(block, dict)]


def digest(
    lines: list[str], first_entry: int, calls: dict[str, int]
) -> tuple[list[dict[str, object]], str | None]:
    """The digest entries of `lines`, numbered from `first_entry`, and the last model named.

    `calls` maps a tool call's id to its entry's place and is added to, so that a result in a
    later call names a call from an earlier one.
    """
    entries: list[dict[str, object]] = []
    model: str | None = None

    def add(kind: str, text: str, at: str | None, call: int | None = None) -> None:
        entry: dict[str, object] = {
            "kind": kind,
            "text": text,
            "index": first_entry + len(entries),
            "at": at,
        }
        if call is not None:
            entry["call"] = call
        entries.append(entry)

    for line in lines:
        event = parse(line)
        if event is None or is_subagent(event):
            continue
        at = rfc3339(event.get("timestamp"))
        if event.get("type") == "assistant":
            message = event.get("message")
            named = message.get("model") if isinstance(message, dict) else None
            if isinstance(named, str) and named and not named.startswith("<"):
                model = named
            for block in blocks_of(event):
                if block.get("type") == "text":
                    text = block.get("text")
                    if isinstance(text, str) and text.strip():
                        add("assistant", cut(text, DIGEST_LINE_CHARS), at)
                elif block.get("type") == "tool_use":
                    name = block.get("name")
                    name = name if isinstance(name, str) else "tool"
                    identifier = block.get("id")
                    if isinstance(identifier, str):
                        calls[identifier] = first_entry + len(entries)
                    text = tool_line(name, input_line(block.get("input")))
                    add("tool", cut(text, DIGEST_LINE_CHARS), at)
        elif event.get("type") == "user":
            for block in blocks_of(event):
                if block.get("type") != "tool_result":
                    continue
                identifier = block.get("tool_use_id")
                if not isinstance(identifier, str) or identifier not in calls:
                    continue
                text = result_text(block.get("content")).strip()
                if text:
                    add(
                        "tool_result",
                        cut(text, TOOL_RESULT_CHARS),
                        at,
                        calls[identifier],
                    )
    return entries, model


def usage_of(lines: list[str]) -> tuple[list[dict[str, object]], str | None]:
    """The token use of each model request in `lines`, oldest first, and the id of the last.

    A request is written once per content block, each time with the usage so far, so the last
    one wins and the request counts once.
    """
    requests: dict[str, dict[str, object]] = {}
    last: str | None = None
    for line in lines:
        event = parse(line)
        if event is None or event.get("type") != "assistant":
            continue
        message = event.get("message")
        if not isinstance(message, dict) or not isinstance(message.get("usage"), dict):
            continue
        identifier = event.get("requestId") or message.get("id")
        at = rfc3339(event.get("timestamp"))
        model = message.get("model")
        if not isinstance(identifier, str) or at is None or not isinstance(model, str):
            continue
        used = message["usage"]

        def count(key: str, used: dict[str, object] = used) -> int:
            value = used.get(key)
            return value if isinstance(value, int) and value >= 0 else 0

        requests.pop(identifier, None)
        requests[identifier] = {
            "request": identifier,
            "model": model,
            "at": at,
            "input_tokens": count("input_tokens"),
            "output_tokens": count("output_tokens"),
            "cache_creation_input_tokens": count("cache_creation_input_tokens"),
            "cache_read_input_tokens": count("cache_read_input_tokens"),
        }
        last = identifier
    return list(requests.values()), last


def session_ended(lines: list[str]) -> bool:
    """Whether the session ran `ignite land`, `ignite release` or `ignite close` and got a
    result that was not an error."""
    ending: set[str] = set()
    for line in lines:
        event = parse(line)
        if event is None or is_subagent(event):
            continue
        for block in blocks_of(event):
            if block.get("type") == "tool_use" and block.get("name") == "Bash":
                tool_input = block.get("input")
                command = (
                    tool_input.get("command") if isinstance(tool_input, dict) else None
                )
                identifier = block.get("id")
                if (
                    isinstance(command, str)
                    and isinstance(identifier, str)
                    and ENDING_COMMAND.search(command)
                ):
                    ending.add(identifier)
            elif (
                block.get("type") == "tool_result"
                and block.get("tool_use_id") in ending
                and not block.get("is_error")
            ):
                return True
    return False


def send(
    settings_: Settings,
    deadline: Deadline,
    method: str,
    route: str,
    body: bytes,
    content_type: str,
) -> int:
    """One request to the hub; its status, or 0 when the hub could not be reached."""
    request = urllib.request.Request(
        f"{settings_.hub}{CLOUD_PREFIX}{route}",
        data=body,
        method=method,
        headers={
            "Authorization": f"Bearer {settings_.token}",
            "Content-Type": content_type,
        },
    )
    try:
        with urllib.request.urlopen(
            request, timeout=min(deadline.left(), 3.0)
        ) as reply:
            reply.read()
            return int(reply.status)
    except urllib.error.HTTPError as error:
        return int(error.code)
    except (urllib.error.URLError, OSError, ValueError):
        return 0


def post_json(
    settings_: Settings, deadline: Deadline, route: str, payload: dict[str, object]
) -> bool:
    body = json.dumps(payload, ensure_ascii=False).encode("utf-8")
    return send(settings_, deadline, "POST", route, body, "application/json") == 200


def report(
    settings_: Settings,
    event_name: str,
    transcript: Path,
    state: dict[str, object],
    save: object,
    deadline: Deadline,
) -> None:
    """Posts what is new in `transcript`, saving `state` after each post the hub accepted."""
    assert callable(save)
    lines = whole_lines(transcript)
    done = int(state["lines"])  # type: ignore[call-overload]
    calls = dict(state["calls"])  # type: ignore[call-overload]
    first_entry = int(state["entries"])  # type: ignore[call-overload]
    fresh = lines[done:]
    ending = event_name == "Stop"

    # A backlog goes in slices of transcript lines, each saved once the hub has it.
    for start in range(0, len(fresh), LINES_PER_SLICE):
        piece = fresh[start : start + LINES_PER_SLICE]
        entries, model = digest(piece, first_entry, calls)
        if entries or model:
            payload: dict[str, object] = {
                "lines": [
                    {
                        "session": settings_.session,
                        "turn": 0,
                        "index": entry["index"],
                        "kind": entry["kind"],
                        "text": entry["text"],
                        "at": entry["at"],
                        **({"call": entry["call"]} if "call" in entry else {}),
                    }
                    for entry in entries
                ]
            }
            if model:
                payload["model"] = model
            if not post_json(settings_, deadline, "/digest", payload):
                return
        first_entry += len(entries)
        done += len(piece)
        state["lines"] = done
        state["entries"] = first_entry
        state["calls"] = calls
        save()

    requests, last = usage_of(lines)
    posted = set(state["usage"])  # type: ignore[call-overload]
    # The last request may still be streaming, unless the turn is over.
    ready = [
        request
        for request in requests
        if request["request"] not in posted and (ending or request["request"] != last)
    ][:MAX_USAGE_PER_POST]
    if ready:
        if not post_json(settings_, deadline, "/usage", {"requests": ready}):
            return
        state["usage"] = sorted(posted | {str(request["request"]) for request in ready})
        save()

    if ending and not state["transcript"] and session_ended(lines):
        with transcript.open("rb") as body:
            status = send(
                settings_,
                deadline,
                "PUT",
                "/transcript",
                body.read(),
                "application/x-ndjson",
            )
        # 409 means the hub has the transcript already.
        if status in (200, 409):
            state["transcript"] = True
            save()


def run(
    event: Mapping[str, object],
    env: Mapping[str, str],
    home: Path,
    state_dir: Path,
) -> int:
    """The hook: report what is new for this event. Always 0."""
    claude_session = text(event.get("session_id")) or env.get(
        "CLAUDE_CODE_SESSION_ID", ""
    )
    found = settings(env, claude_session)
    if found is None:
        return 0
    given = Path(text(event.get("transcript_path")))
    transcript = given if given.name and given.is_file() else None
    transcript = transcript or find_transcript(claude_session, home)
    if transcript is None:
        return 0
    deadline = Deadline(DEADLINE_SECONDS)
    path = state_path(found.session, state_dir)
    state = load_state(path)
    name = event.get("hook_event_name")
    try:
        report(
            found,
            name if isinstance(name, str) else "",
            transcript,
            state,
            lambda: save_state(path, state),
            deadline,
        )
    except (TimeoutError, OSError, ValueError, KeyError, TypeError):
        pass
    return 0


def main() -> int:
    """Read the hook event from stdin and report. Never fails the turn."""
    try:
        event = json.load(sys.stdin)
    except (json.JSONDecodeError, OSError):
        event = {}
    try:
        return run(
            event if isinstance(event, dict) else {},
            os.environ,
            Path.home(),
            Path(tempfile.gettempdir()) if os.name == "nt" else Path("/tmp"),
        )
    except Exception:  # noqa: BLE001 - a hook must never fail the session's turn
        return 0


if __name__ == "__main__":
    sys.exit(main())
