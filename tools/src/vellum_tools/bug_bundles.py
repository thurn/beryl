"""Bug report bundles: a ZIP of `manifest.json` and `reports/<id>/<file>` for each report, as
`vellum_session::bugs::archive` writes them. The desktop's export writes one for `vl bugs
import`, and a phone uploads one per report to `vl bugs serve` (`bug_receiver`).

Version 2 adds the client's `tree.txt` and `frames.jsonl` and the manual table's `table.jsonl`
to the files of version 1. Every writer writes version 2. A version 1 bundle may hold only the
version 1 files.
"""

from __future__ import annotations

import argparse
import json
import stat
import sys
import tempfile
import zipfile
from dataclasses import dataclass
from pathlib import Path

from . import bugs, system

FORMAT: str = "vellum-bug-reports"
# The files each version of the format allows in a report's folder.
VERSION_FILES: dict[int, frozenset[str]] = {
    1: frozenset(
        (
            bugs.REPORT,
            "screenshot.png",
            "window.png",
            "replay.json",
            "searches.json",
            "view.json",
            "fixture.json",
            "ui.json",
            "journal.jsonl",
        )
    ),
}
VERSION_FILES[2] = VERSION_FILES[1] | {"tree.txt", "frames.jsonl", "table.jsonl"}
# The files a report may hold when it reaches this machine by any path, as `vl bugs pull`
# copies them from a phone.
BUNDLE_FILES: frozenset[str] = VERSION_FILES[2]


@dataclass(frozen=True)
class Limits:
    """How much a bundle may hold."""

    # The most reports its manifest may name.
    reports: int
    # The most bytes its files may expand to, counted as they are extracted.
    expanded: int


# A bundle the person exported and imports by hand.
IMPORT: Limits = Limits(reports=10_000, expanded=1024**3)
# A bundle a phone uploads, which holds the one report it was made for.
UPLOAD: Limits = Limits(reports=1, expanded=512 * 1024**2)


def regular_file(entry: zipfile.ZipInfo) -> bool:
    """Whether `entry` is a plain file: not a directory, and not a symlink or other special
    file by the Unix mode in its external attributes (zero when the writer recorded none).
    """
    mode = entry.external_attr >> 16
    return not entry.is_dir() and (stat.S_IFMT(mode) in (0, stat.S_IFREG))


def stage_bundle(
    archive: zipfile.ZipFile, staging: Path, limits: Limits = IMPORT
) -> list[str]:
    """Validates the manifest and stages only recognized, bounded report files in `staging`,
    one folder per report. Returns the report IDs, in the manifest's order. Raises
    `ValueError` with a one-line reason for a bundle it rejects."""
    entries = archive.infolist()
    names = {entry.filename for entry in entries}
    if (
        len(entries) != len(names)
        or len(entries) > 10_000
        or sum(entry.file_size for entry in entries) > limits.expanded
        or "manifest.json" not in names
        or archive.getinfo("manifest.json").file_size > 1024**2
    ):
        raise ValueError("invalid or oversized report bundle")
    if not all(regular_file(entry) for entry in entries):
        raise ValueError("a bundle entry is not a regular file")
    manifest = json.loads(archive.read("manifest.json"))
    version = manifest.get("version") if isinstance(manifest, dict) else None
    if (
        not isinstance(manifest, dict)
        or manifest.get("format") != FORMAT
        or not isinstance(version, int)
        or version not in VERSION_FILES
    ):
        raise ValueError("unsupported report bundle format")
    allowed = VERSION_FILES[version]
    ids = manifest.get("reports")
    if not isinstance(ids, list) or not all(
        isinstance(key, str) and bugs.REPORT_ID.fullmatch(key) for key in ids
    ):
        raise ValueError("invalid report IDs")
    keys = set(ids)
    if len(keys) != len(ids):
        raise ValueError("duplicate report IDs")
    if len(ids) > limits.reports:
        raise ValueError(f"more than {limits.reports} reports in one bundle")

    left = limits.expanded
    for name in sorted(names - {"manifest.json"}):
        parts = name.split("/")
        if (
            len(parts) != 3
            or parts[0] != "reports"
            or parts[1] not in keys
            or parts[2] not in allowed
        ):
            raise ValueError(f"unexpected report file {name!r}")
        _, key, filename = parts
        folder = staging / key
        folder.mkdir(exist_ok=True)
        # The declared sizes were checked above, but a ZIP can lie about them: count the
        # bytes as they come out.
        with archive.open(name) as source, (folder / filename).open("wb") as target:
            while chunk := source.read(1024**2):
                left -= len(chunk)
                if left < 0:
                    raise ValueError("report bundle expands past its limit")
                target.write(chunk)
    for key in ids:
        report = bugs.load(staging / key)
        if report is None or report.fields.get("id") != key:
            raise ValueError(f"missing or invalid report {key}")
        # Sender-side filing state has no authority in this tracker; `import_cmd`
        # restores `filed` only for a report this tracker has a ticket for. Setting `ticket`
        # also drops its old name, `bead`.
        bugs.update(report, status="open", ticket="", fixed="", fix="")
    return ids


def adopt_report(staged: Path, root: Path) -> bool:
    """Moves a validated staged report into local triage, unless it is already known."""
    key = staged.name
    if not bugs.REPORT_ID.fullmatch(key):
        raise ValueError(f"invalid report ID {key!r}")
    report = bugs.load(staged)
    if report is None or report.fields.get("id") != key:
        raise ValueError(f"missing or invalid report {key}")
    root.mkdir(parents=True, exist_ok=True)
    with system.file_lock(root / ".triage.lock"):
        if (root / key).exists() or (root / bugs.DONE / key).exists():
            return False
        staged.rename(root / key)
    return True


def import_cmd(args: argparse.Namespace) -> int:
    root = bugs.bugs_dir()
    root.mkdir(parents=True, exist_ok=True)
    try:
        with tempfile.TemporaryDirectory(dir=root, prefix=".import-") as temp:
            staging = Path(temp)
            with zipfile.ZipFile(args.bundle) as archive:
                keys = stage_bundle(archive, staging)
            try:
                tickets = bugs.filed_tickets()
            except (OSError, bugs.TicketError) as error:
                print(
                    f"bugs: can't list filed reports, importing as open: {error}",
                    file=sys.stderr,
                )
                tickets = {}
            for key in keys:
                # The sender's `ticket:` field isn't trusted, but a ticket in this tracker
                # labeled with the report's ID is: the report was filed already.
                ticket = tickets.get(key, "")
                if ticket:
                    report = bugs.load(staging / key)
                    if report is not None:
                        bugs.update(report, status="filed", ticket=ticket)
                filed = f" (filed as {ticket})" if ticket else ""
                if adopt_report(staging / key, root):
                    print(f"imported {key}{filed}")
                else:
                    print(f"already saved {key}")
    except (OSError, ValueError, RuntimeError, zipfile.BadZipFile) as error:
        print(f"bugs: {error}", file=sys.stderr)
        return 1
    return 0
