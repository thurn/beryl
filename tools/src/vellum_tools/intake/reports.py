"""`vl intake reports`: files a ticket for each bug report that players sent to the intake
Worker, which stores each one in the reports bucket as `bug-reports/<UTC date>/<id>.zip` with
the build's commit, the platform and the install id as the object's custom metadata.

The Worker names each upload with a new random id, so one report sent twice is two objects.
The ticket also carries a `bug-report:folder:<id>` label with the random id in the report's
folder name, and an object whose report folder already has a ticket, open or closed, is marked
filed without a new one.

Every report is filed as a public report: a `pending_approval` ticket, which the pool is never
offered, under a standing epic at allocation 0, with a body that quotes the player's words as
untrusted data (`body`). The owner approves it from its page on the dashboard.

What has been handled is kept in `$VELLUM_CACHE/intake/`: `reports.cursor` holds the date from
which the next run lists the bucket, `filed/<id>` marks an object whose ticket is complete,
`reports/<id>.zip` is the downloaded bundle and `rejected/<id>.zip` one that failed validation.
"""

from __future__ import annotations

import json
import re
import sys
import tempfile
import zipfile
import zlib
from dataclasses import dataclass
from datetime import date, datetime, timedelta, timezone
from pathlib import Path
from typing import Any, Protocol

from .. import bug_bundles, bugs, paths, secrets
from ..publish.r2 import R2Error, R2Store
from . import body

PREFIX = "bug-reports/"
KEY: re.Pattern[str] = re.compile(
    r"bug-reports/([0-9]{4}-[0-9]{2}-[0-9]{2})/([0-9a-f]{32})\.zip"
)
PUBLIC_LABEL = f"{bugs.LABEL}:public"
# The random id in a report folder's name, `<UTC date>-<UTC time>-<id>-<words of the title>`.
# Older folders have none, and are told apart only by their upload's id.
FOLDER_ID: re.Pattern[str] = re.compile(r"[0-9]{8}-[0-9]{6}-([0-9a-f]{32})(?:-.*)?")
EPIC_LABEL = "intake:public-reports"
# The secrets a run needs.
NEEDED: tuple[str, ...] = (
    "r2_account_id",
    "r2_reports_bucket",
    "r2_reports_access_key_id",
    "r2_reports_secret_access_key",
)
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
# What a malformed ZIP can raise while it is read, beside `stage_bundle`'s `ValueError`.
BAD_BUNDLE: tuple[type[Exception], ...] = (
    ValueError,
    zipfile.BadZipFile,
    zipfile.LargeZipFile,
    NotImplementedError,
    EOFError,
    zlib.error,
)


class Bucket(Protocol):
    """The reports bucket, as `R2Store` and `MemoryStore` serve it."""

    def list(self, prefix: str) -> list[str]: ...

    def get(self, key: str) -> tuple[bytes, str] | None: ...

    def head_meta(self, key: str) -> dict[str, str] | None: ...


def log(message: str) -> None:
    print(f"intake: {message}", file=sys.stderr)


def public_epic(scratch: Path) -> str:
    """The standing epic of public reports, found by its label or created at allocation 0.
    Its allocation is never raised here: activating it would open its pending children.
    """
    epics = bugs.ignite_ticket("list", "--all", "--label", EPIC_LABEL)
    if epics:
        return str(epics[0]["id"])
    batch = scratch / "epic.json"
    # Two runs can race to create it; the request key makes both get the same epic.
    batch.write_text(
        json.dumps(
            {
                "ops": [
                    {
                        "op": "create",
                        "request_key": EPIC_LABEL,
                        "fields": {
                            "title": "Public bug reports",
                            "type": "epic",
                            "labels": [EPIC_LABEL],
                            "allocation": 0,
                            "body": "Bug reports sent from the app by players other than "
                            "the owner, each pending until the owner approves it. Keep this "
                            "epic at allocation 0: activating it opens every pending child.",
                        },
                    }
                ]
            }
        ),
        encoding="utf-8",
    )
    created = bugs.ignite_ticket("batch", str(batch))
    return str(created["results"][0]["id"])


def checked_images(folder: Path, target: Path) -> list[str]:
    """Copies the report's images that the hub takes (PNG files within the attachment limit)
    from `folder` into `target`, and returns a line for each one it leaves out."""
    refused: list[str] = []
    for name, _ in bugs.IMAGES:
        source = folder / name
        if not source.is_file():
            continue
        size = source.stat().st_size
        with source.open("rb") as file:
            signature = file.read(len(PNG_SIGNATURE))
        if signature != PNG_SIGNATURE:
            refused.append(f"`{name}` was not attached: it is not a PNG image.")
        elif size > bugs.MAX_ATTACHMENT_BYTES:
            refused.append(f"`{name}` was not attached: it is over 20 MiB.")
        else:
            (target / name).write_bytes(source.read_bytes())
    return refused


@dataclass
class Intake:
    bucket: Bucket
    # `$VELLUM_CACHE/intake`.
    root: Path
    today: date

    @property
    def cursor_file(self) -> Path:
        return self.root / "reports.cursor"

    def cursor(self) -> date | None:
        try:
            return date.fromisoformat(self.cursor_file.read_text().strip())
        except (FileNotFoundError, ValueError):
            return None

    def keys(self, start: date | None) -> dict[date, list[tuple[str, str]]]:
        """The bucket's report objects as (key, id) by date, from `start` on (all of them
        without one). A key of another form is logged and left alone."""
        if start is None:
            listed = self.bucket.list(PREFIX)
        else:
            listed = []
            day = start
            while day <= self.today:
                listed += self.bucket.list(f"{PREFIX}{day.isoformat()}/")
                day += timedelta(days=1)
        found: dict[date, list[tuple[str, str]]] = {}
        for key in listed:
            match = KEY.fullmatch(key)
            if match is None:
                log(
                    f"skipping an object with an unexpected name ({len(key)} characters)"
                )
                continue
            found.setdefault(date.fromisoformat(match[1]), []).append((key, match[2]))
        return found

    def run(self) -> int:
        """Handles every report from the cursor on and moves the cursor. Returns 1 when a
        report could not be handled (it is tried again on the next run), else 0."""
        for folder in ("filed", "reports", "rejected"):
            (self.root / folder).mkdir(parents=True, exist_ok=True)
        old = self.cursor()
        found = self.keys(old)
        filed = bugs.filed_tickets()
        failed: date | None = None
        for day in sorted(found):
            for key, ident in sorted(found[day]):
                try:
                    self.handle(key, ident, filed)
                except (OSError, bugs.TicketError, R2Error) as error:
                    log(f"{ident}: not filed, tried again next run: {error}")
                    failed = day if failed is None else min(failed, day)
        newest = self.today if failed is None else failed - timedelta(days=1)
        cursor = newest - timedelta(days=1)
        if old is None or cursor > old:
            self.cursor_file.write_text(cursor.isoformat() + "\n")
        return 0 if failed is None else 1

    def handle(self, key: str, ident: str, filed: dict[str, str]) -> None:
        marker = self.root / "filed" / ident
        rejected = self.root / "rejected" / f"{ident}.zip"
        if marker.exists() or rejected.exists():
            return
        meta = self.bucket.head_meta(key)
        cached = self.root / "reports" / f"{ident}.zip"
        if not cached.exists():
            got = self.bucket.get(key)
            if got is None or meta is None:
                log(f"{ident}: the object is gone")
                return
            partial = cached.with_suffix(".part")
            partial.write_bytes(got[0])
            partial.replace(cached)
        with tempfile.TemporaryDirectory(dir=self.root, prefix=".stage-") as temp:
            staging = Path(temp)
            try:
                with zipfile.ZipFile(cached) as archive:
                    [report_id] = bug_bundles.stage_bundle(
                        archive, staging, bug_bundles.UPLOAD
                    )
            except BAD_BUNDLE as error:
                cached.replace(rejected)
                reason = body.clean(str(error))[:200].replace("\n", " ")
                log(f"{ident}: rejected, not filed: {reason}")
                return
            report = bugs.load(staging / report_id)
            assert report is not None, "stage_bundle checked the report"
            ticket = self.file_public(
                report, ident, meta or {}, body.Where(key, str(cached)), filed
            )
        marker.write_text(ticket + "\n")
        log(f"{ident}: filed as {ticket}")

    def file_public(
        self,
        report: bugs.Report,
        ident: str,
        meta: dict[str, str],
        where: body.Where,
        filed: dict[str, str],
    ) -> str:
        """Files the pending ticket of a public report, or finds the one filed already, and
        attaches its images and capture files. The title and labels hold nothing the player wrote.
        """
        label = f"{bugs.LABEL}:{ident}"
        folder_match = FOLDER_ID.fullmatch(report.id)
        same = f"folder:{folder_match[1]}" if folder_match else None
        with tempfile.TemporaryDirectory(prefix="vellum-intake-") as folder:
            scratch = Path(folder)
            images = scratch / "images"
            images.mkdir()
            refused = checked_images(report.folder, images)
            text = body.players_words(report.title, bugs.description(report))
            ticket = filed.get(ident)
            if ticket is None and same is not None and same in filed:
                log(f"{ident}: the same report as {filed[same]}, not filed again")
                filed[ident] = filed[same]
                return filed[same]
            if ticket is None:
                fields: dict[str, Any] = {
                    "title": f"Public bug report {ident[:8]}",
                    "type": "bug",
                    "status": "pending_approval",
                    "labels": [bugs.LABEL, label, PUBLIC_LABEL]
                    + ([f"{bugs.LABEL}:{same}"] if same else []),
                    "body": body.ticket_body(report.fields, meta, text, where, refused),
                }
                create = {
                    "op": "create",
                    "request_key": label,
                    "parent": public_epic(scratch),
                    "fields": fields,
                }
                batch = scratch / "ticket.json"
                batch.write_text(
                    json.dumps({"ops": [create], "independent": True}), encoding="utf-8"
                )
                created = bugs.ignite_ticket("batch", str(batch))
                ticket = str(created["results"][0]["id"])
                filed[ident] = ticket
                if same is not None:
                    filed[same] = ticket
            # A report whose folder holds only the accepted images, so that `attach_missing`
            # attaches them and none of the capture files.
            shown = bugs.Report(images, report.fields, "")
            try:
                bugs.attach_missing(shown, ticket)
                # The capture files are untrusted, so only the names `bugs.CAPTURE_FILES`
                # lists are taken, each within the size limit. They are attached as data
                # for `just client bug`, which a cloud worker can then run, and nothing
                # renders them. A refusal here is tried again on the next run.
                bugs.attach_capture(report, ticket)
            except bugs.TicketError:
                names = [p.name for p, _ in bugs.images(shown)]
                refused += [
                    f"`{name}` was not attached: the hub refused it." for name in names
                ]
                rewritten = scratch / "body.md"
                rewritten.write_text(
                    body.ticket_body(report.fields, meta, text, where, refused),
                    encoding="utf-8",
                )
                bugs.ignite_ticket("update", ticket, "--body-file", str(rewritten))
        return ticket


def reports_bucket(have: secrets.Secrets) -> R2Store:
    """The reports bucket, from the `NEEDED` secrets, which the caller has checked."""
    return R2Store(
        have.get("r2_account_id"),
        have.get("r2_reports_bucket"),
        have.get("r2_reports_access_key_id"),
        have.get("r2_reports_secret_access_key"),
    )


def reports_cmd(_args: object) -> int:
    try:
        have = secrets.load()
    except secrets.SecretsError as error:
        log(str(error))
        return 1
    missing = have.missing(NEEDED)
    if missing:
        # Ignite runs this every 15 minutes and files a ticket for a failing run, so the
        # normal state before the owner has made the bucket is a success.
        print("not configured: " + ", ".join(missing))
        return 0
    intake = Intake(
        reports_bucket(have),
        paths.cache_root() / "intake",
        datetime.now(timezone.utc).date(),
    )
    try:
        return intake.run()
    except (OSError, bugs.TicketError, R2Error) as error:
        log(str(error))
        return 1
