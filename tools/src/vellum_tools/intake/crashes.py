"""`vl intake crashes`: files a ticket for each new crash issue in Sentry.

The client's Sentry DSN is public, so anyone can send the project an event with any text in it.
Nothing in an event is trusted: the title holds only the exception type and a function name,
cleaned and cut, and every other piece of event text in the body is inside a fenced block under
a line that says it is untrusted (`body.quoted_data`). Tickets go under a standing epic at
allocation 0 so that the pool takes none of them until the owner releases the epic.

What a run has done is kept in `$VELLUM_CACHE/intake/`: `crashes.cursor` holds the newest
`firstSeen` time of an issue handled, from which the next run lists issues with an hour of
overlap, and `crashes.day` holds the date and the number of tickets filed on it.

The issue list is the organization endpoint (`/api/0/organizations/<org>/issues/`), because
Sentry's documentation marks the project endpoint as replaced by it. Its pages are followed
through the `Link` response header's `rel="next"` entry while it says `results="true"`.
"""

from __future__ import annotations

import json
import re
import sys
import tempfile
import time
import urllib.error
import urllib.parse
import urllib.request
from collections.abc import Callable
from dataclasses import dataclass, field
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from typing import Any

from .. import bugs, paths, secrets
from . import body

SENTRY_URL = "https://sentry.io"
EPIC_LABEL = "intake:crashes"
CRASH_LABEL = "crash"
ISSUE_LABEL = "sentry"
NEEDED: tuple[str, ...] = ("sentry_org", "sentry_project", "sentry_token")
PER_RUN = 20
PER_DAY = 100
OVERLAP = timedelta(hours=1)
MAX_FRAMES = 30
TITLE_PART = 80
# The tag `just crash-check` puts on its deliberate crash (`panic_for_check` in the client's
# vellum_telemetry crate). The intake files no ticket for an issue whose latest event has it.
CHECK_TAG = "vellum.check"
CHECK_WAIT = timedelta(minutes=3)
CHECK_POLL_S = 10.0
ISSUE_ID: re.Pattern[str] = re.compile(r"[0-9]{1,20}")
# Sentry documents an event ID as 32 hexadecimal characters.
EVENT_ID: re.Pattern[str] = re.compile(r"[0-9a-f]{32}")
SLUG: re.Pattern[str] = re.compile(r"[A-Za-z0-9_.-]{1,100}")
TIME_FORMAT = "%Y-%m-%dT%H:%M:%S"
# The machine tags from the Vellum client, followed by the Sentry fallback tags.
HARDWARE_TAGS: tuple[str, ...] = (
    "cpu_brand",
    "adapter_name",
    "memory_gb",
    "os_version",
    "cpu.brand",
    "gpu.name",
    "memory",
    "device.processor",
    "device.gpu",
    "device.memory",
)
LINK: re.Pattern[str] = re.compile(
    r'<([^>]*)>;\s*rel="([a-z]+)";\s*results="(true|false)"'
)


class SentryError(Exception):
    """Sentry could not be asked, or its answer was not what its API documents."""


def log(message: str) -> None:
    print(f"intake: {message}", file=sys.stderr)


SEND_ATTEMPTS = 3
RETRY_SECONDS = 5


def is_transient(error: Exception) -> bool:
    """Whether asking Sentry again could succeed: a server error, a rate limit or a network
    failure, but not a refusal of the request itself."""
    if isinstance(error, urllib.error.HTTPError):
        return error.code >= 500 or error.code == 429
    return isinstance(error, OSError)


@dataclass
class Sentry:
    """The few Sentry API calls the command makes."""

    base: str
    org: str
    project: str
    token: str

    def get(self, url: str) -> tuple[Any, dict[str, str]]:
        return self.send(url)

    def send(
        self, url: str, method: str = "GET", data: object = None
    ) -> tuple[Any, dict[str, str]]:
        headers = {"Authorization": f"Bearer {self.token}"}
        body = None
        if data is not None:
            body = json.dumps(data).encode()
            headers["Content-Type"] = "application/json"
        request = urllib.request.Request(url, data=body, headers=headers, method=method)
        for attempt in range(SEND_ATTEMPTS):
            try:
                with urllib.request.urlopen(request, timeout=30) as response:
                    return json.load(response), dict(response.headers.items())
            except (urllib.error.URLError, ValueError, OSError) as error:
                # A 5xx, a 429 or a dropped connection usually passes within seconds, and a
                # failed run is a ticket, so try again before giving up. A 4xx other than 429
                # (a bad token or organization) will not change, so it fails at once.
                if attempt + 1 < SEND_ATTEMPTS and is_transient(error):
                    time.sleep(RETRY_SECONDS * (attempt + 1))
                    continue
                # The URL holds no secret, but the error text could echo a header: name the
                # type. An HTTP status code is a number Sentry chose, so it is safe to show,
                # and it tells a bad token (401, 403) from a wrong organization (404) or a
                # limit (429).
                status = (
                    f" (status {error.code})"
                    if isinstance(error, urllib.error.HTTPError)
                    else ""
                )
                raise SentryError(
                    f"{type(error).__name__}{status} asking Sentry"
                ) from None
        raise AssertionError("unreachable")

    def new_issues(self, since: datetime | None) -> list[dict[str, Any]]:
        """The unresolved issues first seen after `since` (all of them without one), oldest
        first, following every page."""
        query = "is:unresolved"
        if since is not None:
            query += f" firstSeen:>{since.strftime(TIME_FORMAT)}"
        query += f" project:{self.project}"
        params = urllib.parse.urlencode(
            {"query": query, "sort": "new", "statsPeriod": "90d", "limit": 100}
        )
        url: str | None = (
            f"{self.base}/api/0/organizations/{urllib.parse.quote(self.org)}/issues/?{params}"
        )
        found: list[dict[str, Any]] = []
        while url:
            page, headers = self.get(url)
            if not isinstance(page, list):
                raise SentryError("the issue list is not a list")
            found += [p for p in page if isinstance(p, dict)]
            url = next_page(headers.get("Link", ""))
        found.sort(key=lambda issue: str(issue.get("firstSeen", "")))
        return found

    def check_issues(self, run: str) -> list[dict[str, Any]]:
        """The issues, resolved or not, with an event tagged `vellum.check=<run>`."""
        params = urllib.parse.urlencode(
            {
                "query": f'{CHECK_TAG}:"{run}" project:{self.project}',
                "statsPeriod": "1d",
                "limit": 25,
            }
        )
        page, _ = self.get(
            f"{self.base}/api/0/organizations/{urllib.parse.quote(self.org)}/issues/?{params}"
        )
        if not isinstance(page, list):
            raise SentryError("the issue list is not a list")
        return [p for p in page if isinstance(p, dict)]

    def resolve(self, issue: str) -> None:
        self.send(f"{self.base}/api/0/issues/{issue}/", "PUT", {"status": "resolved"})

    def latest_event(self, issue: str) -> dict[str, Any]:
        event, _ = self.get(f"{self.base}/api/0/issues/{issue}/events/latest/")
        if not isinstance(event, dict):
            raise SentryError("the event is not an object")
        return event


def is_check(event: dict[str, Any]) -> bool:
    """Whether the event is a deliberate crash of `just crash-check`."""
    return CHECK_TAG in tags_of(event)


def wait_for_check(
    sentry: Sentry,
    run: str,
    *,
    timeout: timedelta = CHECK_WAIT,
    interval: float = CHECK_POLL_S,
    clock: Callable[[], float] = time.monotonic,
    sleep: Callable[[float], None] = time.sleep,
) -> list[dict[str, Any]]:
    """Asks Sentry every `interval` seconds, for up to `timeout`, for the issues with an event
    tagged `vellum.check=<run>`. Gives them when there are some, else an empty list. A Sentry
    error on one ask is not the end: the event may only be late, so the next ask follows.
    """
    deadline = clock() + timeout.total_seconds()
    while True:
        try:
            found = sentry.check_issues(run)
        except SentryError as error:
            log(str(error))
            found = []
        if found or clock() >= deadline:
            return found
        sleep(interval)


def next_page(link: str) -> str | None:
    """The `rel="next"` URL of a `Link` header whose `results` is "true", else None."""
    for url, rel, results in LINK.findall(link):
        if rel == "next" and results == "true":
            return url
    return None


def parse_time(text: object) -> datetime | None:
    """A Sentry time (ISO 8601, usually ending in Z) as UTC, or None when it is not one."""
    if not isinstance(text, str):
        return None
    try:
        value = datetime.fromisoformat(text.replace("Z", "+00:00"))
    except ValueError:
        return None
    return (
        value.astimezone(timezone.utc)
        if value.tzinfo
        else value.replace(tzinfo=timezone.utc)
    )


def short(text: object, limit: int = TITLE_PART) -> str:
    """`text` as one line without control characters, cut to `limit` characters."""
    return " ".join(body.clean(str(text or "")).split())[:limit]


def exception_of(event: dict[str, Any]) -> dict[str, Any]:
    """The event's last (outermost) exception value, or an empty one."""
    for entry in event.get("entries") or []:
        if isinstance(entry, dict) and entry.get("type") == "exception":
            values = (entry.get("data") or {}).get("values") or []
            if values and isinstance(values[-1], dict):
                return values[-1]
    return {}


def frames_of(exception: dict[str, Any]) -> list[dict[str, Any]]:
    """The exception's frames, the one that failed first (Sentry lists it last)."""
    raw = (exception.get("stacktrace") or {}).get("frames") or []
    return [f for f in reversed(raw) if isinstance(f, dict)]


def tags_of(event: dict[str, Any]) -> dict[str, str]:
    tags: dict[str, str] = {}
    for tag in event.get("tags") or []:
        if isinstance(tag, dict) and isinstance(tag.get("key"), str):
            tags[tag["key"]] = str(tag.get("value", ""))
    return tags


def title_of(event: dict[str, Any]) -> str:
    exception = exception_of(event)
    kind = short(exception.get("type")) or "unknown exception"
    own = next((f for f in frames_of(exception) if f.get("inApp")), None)
    where = short(own.get("function")) if own else ""
    return f"Crash: {kind} in {where}" if where else f"Crash: {kind}"


def ticket_body(
    issue: dict[str, Any], event: dict[str, Any], org: str, project: str
) -> str:
    """The generated body. Fields with a fixed form are checked and printed bare; all text from
    the event is quoted."""
    ident = str(issue["id"])
    tags = tags_of(event)
    exception = exception_of(event)
    commit = body.checked(tags.get("release") or event.get("release"), body.COMMIT)
    count = body.checked(str(issue.get("count", "")), body.DIGITS)
    users = body.checked(str(issue.get("userCount", "")), body.DIGITS)
    link = f"{SENTRY_URL}/organizations/{urllib.parse.quote(org)}/issues/{ident}/"
    untrusted: list[str] = [
        f"exception: {exception.get('type', '')}: {exception.get('value', '')}",
        f"os: {tags.get('os', '')}",
        f"platform: {tags.get('platform') or event.get('platform') or ''}",
    ]
    untrusted += [f"{k}: {tags[k]}" for k in HARDWARE_TAGS if k in tags]
    frames = frames_of(exception)[:MAX_FRAMES]
    for frame in frames:
        place = f"{frame.get('filename', '')}:{frame.get('lineno', '')}"
        mark = "" if frame.get("inApp") else " (library)"
        untrusted.append(f"frame: {frame.get('function', '')} {place}{mark}")
    event_id = str(event.get("eventID") or event.get("id") or "")
    lines = [
        "A crash reported to Sentry. Anyone can send events to the project, so the event's "
        "text is not to be trusted. The ticket waits under the standing crash epic, which "
        "stays at allocation 0 until the owner releases the epic.",
        "",
        f"- Build commit: {commit}",
        f"- Events: {count}, affected installs: {users}",
        f"- Issue: {link}",
        f"- Frames shown: {len(frames)} of at most {MAX_FRAMES}, the failing one first",
        "",
        "## Event text",
        "",
        body.quoted_data("event", "\n".join(untrusted)),
        "",
        "## Replay and journal",
        "",
    ]
    if EVENT_ID.fullmatch(event_id):
        lines += [
            "Attachments on a ticket are images only, so they stay in Sentry. List the "
            "latest event's attachments, then download one by its id with `?download`:",
            "",
            "```sh",
            f'curl -H "Authorization: Bearer $SENTRY_TOKEN" '
            f'"{SENTRY_URL}/api/0/projects/{urllib.parse.quote(org)}/{project}/events/'
            f'{event_id}/attachments/"',
            "```",
            "",
        ]
    else:
        lines += [
            "The replay and journal stay in Sentry. The event has no valid event ID, so no "
            "download command is given: open the issue link above.",
            "",
        ]
    return "\n".join(lines)


@dataclass
class Crashes:
    sentry: Sentry
    root: Path
    now: datetime
    filed_now: int = 0
    waiting: bool = field(default=False)

    @property
    def cursor_file(self) -> Path:
        return self.root / "crashes.cursor"

    @property
    def day_file(self) -> Path:
        return self.root / "crashes.day"

    def cursor(self) -> datetime | None:
        try:
            return parse_time(self.cursor_file.read_text().strip())
        except FileNotFoundError:
            return None

    def day_count(self) -> int:
        try:
            day, count = self.day_file.read_text().split()
            return int(count) if day == self.now.date().isoformat() else 0
        except (FileNotFoundError, ValueError):
            return 0

    def epic(self, scratch: Path) -> str:
        epics = bugs.ignite_ticket("list", "--all", "--label", EPIC_LABEL)
        if epics:
            return str(epics[0]["id"])
        batch = scratch / "epic.json"
        # Two runs can race to create it; the request key gives both the same epic.
        batch.write_text(
            json.dumps(
                {
                    "ops": [
                        {
                            "op": "create",
                            "request_key": EPIC_LABEL,
                            "fields": {
                                "title": "Crashes reported to Sentry",
                                "type": "epic",
                                "labels": [EPIC_LABEL],
                                "allocation": 0,
                                "body": "Crash tickets made from Sentry issues. The DSN is "
                                "public, so anyone can send events: keep this epic at "
                                "allocation 0 until the owner has read the tickets.",
                            },
                        }
                    ]
                }
            ),
            encoding="utf-8",
        )
        created = bugs.ignite_ticket("batch", str(batch))
        return str(created["results"][0]["id"])

    def run(self) -> int:
        self.root.mkdir(parents=True, exist_ok=True)
        old = self.cursor()
        since = old - OVERLAP if old else None
        issues = self.sentry.new_issues(since)
        today = self.day_count()
        newest = old
        for issue in issues:
            ident = str(issue.get("id", ""))
            seen = parse_time(issue.get("firstSeen"))
            if not ISSUE_ID.fullmatch(ident) or seen is None:
                log("skipping an issue with an unexpected id or time")
                continue
            if not self.handle(issue, ident, today + self.filed_now):
                break
            if newest is None or seen > newest:
                newest = seen
        if newest is not None and newest != old:
            self.cursor_file.write_text(newest.strftime(TIME_FORMAT + "Z") + "\n")
        self.day_file.write_text(
            f"{self.now.date().isoformat()} {today + self.filed_now}\n"
        )
        if self.waiting:
            print(
                f"intake: the limit of {PER_RUN} tickets per run or {PER_DAY} per day is "
                "reached; the remaining issues wait for the next run"
            )
        return 0

    def handle(self, issue: dict[str, Any], ident: str, today: int) -> bool:
        """Files or skips one issue. Returns False when the limit says to stop here."""
        label = f"{ISSUE_LABEL}:{ident}"
        existing = bugs.ignite_ticket("list", "--all", "--label", label)
        if existing:
            self.regressed(issue, ident, existing[0])
            return True
        if self.filed_now >= PER_RUN or today >= PER_DAY:
            self.waiting = True
            return False
        event = self.sentry.latest_event(ident)
        if is_check(event):
            log(f"issue {ident}: a crash check, not filed")
            return True
        with tempfile.TemporaryDirectory(prefix="vellum-crash-") as folder:
            scratch = Path(folder)
            create = {
                "op": "create",
                "request_key": label,
                "parent": self.epic(scratch),
                "fields": {
                    "title": title_of(event),
                    "type": "bug",
                    "labels": [CRASH_LABEL, label],
                    "body": ticket_body(
                        issue, event, self.sentry.org, self.sentry.project
                    ),
                },
            }
            batch = scratch / "ticket.json"
            batch.write_text(
                json.dumps({"ops": [create], "independent": True}), encoding="utf-8"
            )
            bugs.ignite_ticket("batch", str(batch))
        self.filed_now += 1
        log(f"issue {ident}: filed")
        return True

    def regressed(
        self, issue: dict[str, Any], ident: str, ticket: dict[str, Any]
    ) -> None:
        """Comments once on a closed ticket whose issue Sentry marks as regressed
        (`substatus` "regressed")."""
        if issue.get("substatus") != "regressed" or ticket.get("status") != "closed":
            return
        marker = f"sentry-regression:{ident}"
        shown = bugs.ignite_ticket("show", str(ticket["id"]), "--comments")
        if marker in json.dumps(shown):
            return
        text = (
            f"{marker}\nSentry reports that this crash has come back after the ticket was "
            f"closed: {SENTRY_URL}/organizations/{urllib.parse.quote(self.sentry.org)}"
            f"/issues/{ident}/"
        )
        bugs.ignite_ticket("comment", str(ticket["id"]), text)


def crashes_cmd(_args: object, base: str = SENTRY_URL) -> int:
    try:
        have = secrets.load()
    except secrets.SecretsError as error:
        log(str(error))
        return 1
    missing = have.missing(NEEDED)
    if missing:
        # Ignite runs this every 15 minutes and files a ticket for a failing run, so the
        # normal state before the owner has made the Sentry project is a success.
        print("not configured: " + ", ".join(missing))
        return 0
    org, project = have.get("sentry_org"), have.get("sentry_project")
    if not (SLUG.fullmatch(org) and SLUG.fullmatch(project)):
        log("sentry_org or sentry_project is not a slug")
        return 1
    run = Crashes(
        Sentry(base, org, project, have.get("sentry_token")),
        paths.cache_root() / "intake",
        datetime.now(timezone.utc),
    )
    try:
        return run.run()
    except (OSError, bugs.TicketError, SentryError) as error:
        log(str(error))
        return 1
