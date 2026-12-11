import gzip
import json
import subprocess
import threading
from collections.abc import Callable, Sequence
from datetime import datetime, timedelta, timezone
from pathlib import Path
from types import SimpleNamespace
from typing import Any
from zipfile import ZipFile

import pytest

from vellum_tools import bug_bundles, bugs, cli

REPORT = """---
id: 20261108-143012-arrow-jumps
title: "Arrow jumps: on block"
status: open
ticket:
created: 2026-11-08T14:30:12.000Z
commit: abc123
url: "http://localhost/#/game"
session: 2
seed: 77
turn: 5
step: declareBlockers
decision: 40
---

# Arrow jumps: on block

The arrow
jumps.

![What the player saw](screenshot.png)

## Reproduce
"""


def report(root: Path, name: str = "20261108-143012-arrow-jumps") -> Path:
    folder = root / name
    folder.mkdir(parents=True)
    (folder / "report.md").write_text(
        REPORT.replace("20261108-143012-arrow-jumps", name)
    )
    return folder


def test_lists_games_per_day_without_reports(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(bugs, "app_data_dir", lambda: tmp_path)
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path / "bugs"))
    now = datetime(2026, 11, 11, tzinfo=timezone.utc)
    monkeypatch.setattr(bugs, "datetime", SimpleNamespace(now=lambda _zone: now))
    today = now.date()
    first = today - timedelta(days=13)
    outside = first - timedelta(days=1)
    (tmp_path / "games.jsonl").write_text(
        "\n".join(
            [
                json.dumps({"date": today.isoformat()}),
                json.dumps({"date": today.isoformat()}),
                json.dumps({"date": first.isoformat()}),
                json.dumps({"date": outside.isoformat()}),
                "interrupted write",
            ]
        ),
        encoding="utf-8",
    )
    assert cli.main(["bugs"]) == 0
    lines = capsys.readouterr().out.splitlines()
    assert lines[0] == "Finished human games (UTC)"
    assert lines[1].split() == [str(first), "1"]
    assert lines[13].split() == [str(today - timedelta(days=1)), "0"]
    assert lines[14].split() == [str(today), "2"]
    assert "no reports" in lines[15]


class Ignite:
    """A stand-in for the `ignite` command: lists `issues`, creates epics and tickets through
    batches (the same request key gives the same ticket), and records each created ticket's
    title, labels, allocation, status, metadata, parent, body and the files attached to it. Each verb in `fail`
    fails once, the first time it is run."""

    def __init__(self, issues: Sequence[dict[str, Any]], created: str) -> None:
        self.issues: list[dict[str, Any]] = list(issues)
        self.created = created
        self.tickets: list[dict[str, Any]] = []
        self.keys: dict[str, str] = {}
        self.commands: list[list[str]] = []
        self.attached: dict[str, list[str]] = {}
        self.attach_commands: list[list[str]] = []
        self.fail: list[str] = []
        self.lock = threading.Lock()

    def run(
        self, argv: list[str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        with self.lock:
            return self.answer(argv)

    def answer(self, argv: list[str]) -> subprocess.CompletedProcess[str]:
        self.commands.append(argv)
        assert argv[:3] == ["ignite", "--json", "ticket"]
        verb, rest = argv[3], argv[4:]
        if verb in self.fail:
            self.fail.remove(verb)
            return subprocess.CompletedProcess[str](argv, 1, "", "hub unreachable")
        if verb == "list":
            assert rest[-2] == "--label"
            out: object = [
                issue for issue in self.issues if rest[-1] in issue["labels"]
            ]
        elif verb == "batch":
            batch = json.loads(Path(rest[0]).read_text())
            [operation] = batch["ops"]
            assert operation["op"] == "create"
            key = operation["request_key"]
            if key not in self.keys:
                self.keys[key] = self.create(operation, batch.get("independent"))
            out = {"results": [{"id": self.keys[key]}]}
        elif verb == "attachment":
            assert rest[0] == "list"
            out = {
                "attachments": [
                    {"name": name, "removed_at": None}
                    for name in self.attached.get(rest[1], [])
                ]
            }
        else:
            assert verb == "attach"
            files = [a for a in rest[1:] if a != "--no-comment"]
            self.attached.setdefault(rest[0], []).extend(Path(f).name for f in files)
            self.attach_commands.append(rest)
            for ticket in self.tickets:
                if ticket["id"] == rest[0]:
                    ticket["attach"].extend(files)
            out = {"id": rest[0]}
        return subprocess.CompletedProcess(argv, 0, json.dumps(out), "")

    def create(self, operation: dict[str, Any], independent: object) -> str:
        fields = operation["fields"]
        if fields["type"] == "epic":
            assert operation["request_key"] == fields["labels"][0]
            epics = sum(1 for issue in self.issues if issue.get("type") == "epic")
            fields["id"] = f"E{epics + 1}"
            self.issues.append(fields)
            return str(fields["id"])
        assert operation["request_key"] == fields["labels"][1]
        assert independent is True
        ticket = {
            "id": self.created if not self.tickets else f"by-x{len(self.tickets) + 1}",
            "title": fields["title"],
            "type": fields["type"],
            "allocation": fields.get("allocation"),
            "status": fields.get("status", "open"),
            "metadata": fields.get("metadata", {}),
            "labels": fields["labels"],
            "body": fields["body"],
            "parent": operation.get("parent"),
            "attach": [],
        }
        self.tickets.append(ticket)
        self.issues.append({"id": ticket["id"], "labels": ticket["labels"]})
        return str(ticket["id"])


def fake_ignite(
    monkeypatch: pytest.MonkeyPatch,
    issues: Sequence[dict[str, Any]] = (),
    created: str = "by-x1",
) -> Ignite:
    ignite = Ignite(issues, created)
    monkeypatch.setattr(bugs.subprocess, "run", ignite.run)
    return ignite


@pytest.mark.parametrize(
    "viewport",
    ["portrait, 393×852 points at 3× scale", "landscape, 852×393 points at 2× scale"],
)
def test_a_filed_native_report_includes_the_captured_viewport(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, viewport: str
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    md = folder / "report.md"
    md.write_text(
        md.read_text(encoding="utf-8").replace(
            "status: open\n", f"status: open\nviewport: {viewport}\n"
        ),
        encoding="utf-8",
    )
    ignite = fake_ignite(monkeypatch)
    assert cli.main(["bugs", "file"]) == 0
    assert f"- Viewport: {viewport}\n" in ignite.tickets[0]["body"]


def test_file_and_done(tmp_path: Path, monkeypatch: pytest.MonkeyPatch) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    ignite = fake_ignite(monkeypatch)
    r = bugs.load(folder)
    assert r is not None and r.title == "Arrow jumps: on block"

    assert cli.main(["bugs", "file"]) == 0
    calls = ignite.tickets
    body = calls[0]["body"]
    assert "The arrow\njumps." in body and "seed 77, turn 5" in body
    assert calls[0]["title"] == "Arrow jumps: on block"
    assert calls[0]["type"] == "bug"
    assert calls[0]["labels"] == [
        "bug-report",
        f"bug-report:{folder.name}",
        "needs:arena",
    ]
    # A root ticket in the inbox, which the owner triages and opens with `bugfix`.
    assert calls[0]["status"] == "pending_approval"
    assert calls[0]["allocation"] is None and calls[0]["parent"] is None
    assert calls[0]["metadata"]["bug_report"]["written"].endswith(" PT")
    filed = bugs.load(folder)
    assert filed is not None and filed.status == "filed" and filed.ticket == "by-x1"
    # Filed once only.
    assert cli.main(["bugs", "file"]) == 0 and len(calls) == 1

    assert (
        cli.main(
            [
                "bugs",
                "done",
                "by-x1",
                "--commit",
                "deadbeef",
                "--evidence",
                "before/after at decision 40",
            ]
        )
        == 0
    )
    moved = bugs.load(tmp_path / "done" / folder.name)
    assert moved is not None and moved.status == "done"
    assert moved.fields["fix"] == "deadbeef"
    assert moved.fields["evidence"] == "before/after at decision 40"
    assert bugs.reports(tmp_path) == []
    assert len(bugs.reports(tmp_path, done=True)) == 1


def test_done_requires_commit_and_evidence(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    for argv in (
        ["bugs", "done", folder.name],
        ["bugs", "done", folder.name, "--commit", "deadbeef"],
        ["bugs", "done", folder.name, "--evidence", "before/after"],
        ["bugs", "done", folder.name, "--commit", "deadbeef", "--evidence", "   "],
    ):
        assert cli.main(argv) == 1
        assert "requires --commit and --evidence" in capsys.readouterr().err
        saved = bugs.load(folder)
        assert saved is not None and saved.status == "open"
        assert not (tmp_path / "done" / folder.name).exists()


def test_client_reports_from_a_run_are_each_a_root_ticket_in_the_inbox(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    ignite = fake_ignite(monkeypatch)

    for index, run in enumerate(("a" * 32, "a" * 32, "b" * 32)):
        folder = report(tmp_path, f"20261108-14301{index}-report")
        saved = bugs.load(folder)
        assert saved is not None
        bugs.update(saved, client_run=run)
        assert cli.main(["bugs", "file", folder.name]) == 0

    assert not [i for i in ignite.issues if i.get("type") == "epic"]
    assert [ticket["parent"] for ticket in ignite.tickets] == [None, None, None]
    assert all(ticket["status"] == "pending_approval" for ticket in ignite.tickets)
    assert all(ticket["allocation"] is None for ticket in ignite.tickets)


def test_file_attaches_and_embeds_the_images(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    (folder / "screenshot.png").write_bytes(b"png")
    ignite = fake_ignite(monkeypatch)
    assert cli.main(["bugs", "file"]) == 0
    ticket = ignite.tickets[0]
    # No window.png in the folder, so only the screenshot is attached and shown, then the
    # capture files that exist.
    assert ticket["attach"] == [
        str(folder / "screenshot.png"),
        str(folder / "report.md"),
    ]
    assert "![Screenshot](attachment:screenshot.png)" in ticket["body"]
    assert "window.png" not in ticket["body"]
    assert str(folder) in ticket["body"], "the local folder line stays"

    (folder / "window.png").write_bytes(b"png")
    other = report(tmp_path, "20261108-143013-other")
    (other / "window.png").write_bytes(b"png")
    assert cli.main(["bugs", "file", other.name]) == 0
    assert ignite.tickets[1]["attach"] == [
        str(other / "window.png"),
        str(other / "report.md"),
    ]
    assert "![Window](attachment:window.png)" in ignite.tickets[1]["body"]


def test_file_attaches_the_capture_and_the_end_of_the_frame_log(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    for name in ("replay.json", "tree.txt", "journal.jsonl"):
        (folder / name).write_text("{}")
    (folder / "view.json").write_bytes(b"x" * (bugs.MAX_ATTACHMENT_BYTES + 1))
    lines = [
        {"run": {"pid": 1}},
        {"tier": {"tier": "enhanced"}},
        {"first_shown_ms": 5.0},
        {"input": {"at_ms": 1000.0}},
        {"late": {"at_ms": 100_000.0}},
        {"summary": {"frames": 1}},
        {"input": {"at_ms": 200_000.0}},
        {"summary": {"frames": 2}},
    ]
    (folder / "frames.jsonl").write_text("".join(json.dumps(x) + "\n" for x in lines))
    ignite = fake_ignite(monkeypatch)
    sent: dict[str, bytes] = {}
    run: Callable[..., subprocess.CompletedProcess[str]] = ignite.run

    def record(argv: list[str], **kwargs: object) -> subprocess.CompletedProcess[str]:
        # The gzip lives in a scratch folder that is gone once filing ends.
        for arg in argv:
            if arg.endswith(".gz"):
                sent["frames"] = gzip.decompress(Path(arg).read_bytes())
        return run(argv, **kwargs)

    monkeypatch.setattr(bugs.subprocess, "run", record)
    assert cli.main(["bugs", "file"]) == 0
    names = [Path(p).name for p in ignite.tickets[0]["attach"]]
    assert names == [
        "report.md",
        "replay.json",
        "tree.txt",
        "journal.jsonl",
        "frames.jsonl.gz",
    ]
    assert "over 20 MiB" in capsys.readouterr().err
    # The header lines stay; of the rest only the last two minutes (and the summary after
    # the first line kept) remain.
    kept = [json.loads(x) for x in sent["frames"].splitlines()]
    assert kept == [
        lines[0],
        lines[1],
        lines[2],
        lines[4],
        lines[5],
        lines[6],
        lines[7],
    ]


def test_attach_adds_what_filed_tickets_lack(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    first, second = report(tmp_path), report(tmp_path, "20261108-143013-other")
    for folder in (first, second):
        (folder / "screenshot.png").write_bytes(b"png")
        (folder / "replay.json").write_text("{}")
    ignite = fake_ignite(
        monkeypatch,
        [
            {"id": "by-a", "labels": ["bug-report", f"bug-report:{first.name}"]},
            {"id": "by-b", "labels": ["bug-report", f"bug-report:{second.name}"]},
        ],
    )
    # by-b has its screenshot already, so it gets only the capture, and without a comment.
    ignite.attached["by-b"] = ["screenshot.png"]
    assert cli.main(["bugs", "attach", "--open"]) == 0
    assert ignite.attached == {
        "by-a": ["screenshot.png", "report.md", "replay.json"],
        "by-b": ["screenshot.png", "report.md", "replay.json"],
    }
    assert ignite.attach_commands[0][0] == "by-a"
    assert "--no-comment" not in ignite.attach_commands[0]
    assert "--no-comment" in ignite.attach_commands[1]
    assert "--no-comment" in ignite.attach_commands[2]
    # Run again: everything is attached, so nothing more is sent.
    count = len(ignite.attach_commands)
    assert cli.main(["bugs", "attach"]) == 0
    assert len(ignite.attach_commands) == count


def test_attach_finds_a_public_ticket_by_its_folder_label(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    """A public report's ticket names its local folder only by the random id inside the
    folder's name, in a `bug-report:folder:<id>` label."""
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    ident = "0123456789abcdef0123456789abcdef"
    folder = report(tmp_path, f"20261108-143012-{ident}-words")
    (folder / "replay.json").write_text("{}")
    ignite = fake_ignite(
        monkeypatch,
        [{"id": "pub", "labels": ["bug-report", f"bug-report:folder:{ident}"]}],
    )
    assert cli.main(["bugs", "attach", "--open"]) == 0
    assert ignite.attached == {"pub": ["report.md", "replay.json"]}


def test_an_ai_report_files_an_incident_ticket(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    md = folder / "report.md"
    md.write_text(md.read_text().replace("status: open", "kind: ai\nstatus: open"))
    ignite = fake_ignite(monkeypatch, created="by-ai1")
    assert cli.main(["bugs", "file"]) == 0
    assert "docs/incidents/" in ignite.tickets[0]["body"]
    assert ignite.tickets[0]["labels"] == [
        "bug-report",
        f"bug-report:{folder.name}",
        "needs:arena",
        "ai-play",
    ]


def test_spec_viewer_report_files_reproduction_context(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    md = folder / "report.md"
    page: str = "/specs/oust#review-0-theirs"
    md.write_text(
        REPORT.replace('url: "http://localhost/#/game"', f'url: "{page}"').replace(
            "status: open",
            "kind: spec-viewer\nspec: oust/review-0/theirs\n"
            "viewport: 1280×800 CSS px at 2× scale\nstatus: open",
        )
    )

    ignite = fake_ignite(monkeypatch, created="by-viewer")
    assert cli.main(["bugs", "file"]) == 0
    body = ignite.tickets[0]["body"]
    assert "bug in the spec viewer" in body
    assert page in body and "oust/review-0/theirs" in body
    assert "1280×800 CSS px at 2× scale" in body
    assert ignite.tickets[0]["labels"] == [
        "bug-report",
        f"bug-report:{folder.name}",
        "needs:arena",
        "spec-viewer",
    ]
    saved = bugs.load(folder)
    assert saved is not None and saved.ticket == "by-viewer"


def test_playground_report_names_its_card_and_variant(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder = report(tmp_path)
    md = folder / "report.md"
    md.write_text(
        md.read_text().replace(
            "status: open",
            "playground: counterspell/playground-counter-a-spell-0\nstatus: open",
        )
    )

    ignite = fake_ignite(monkeypatch, created="by-playground")
    assert cli.main(["bugs", "file"]) == 0
    body = ignite.tickets[0]["body"]
    assert (
        "Playground example: card `counterspell`, variant "
        "`playground-counter-a-spell-0`" in body
    )


def test_retry_recovers_existing_ticket(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_BUGS", str(tmp_path))
    folder: Path = report(tmp_path)

    ignite = fake_ignite(
        monkeypatch,
        [{"id": "by-recovered", "labels": ["bug-report", f"bug-report:{folder.name}"]}],
    )
    assert cli.main(["bugs", "file", "--", folder.name]) == 0
    assert ignite.tickets == []
    saved = bugs.load(folder)
    assert (
        saved is not None and saved.status == "filed" and saved.ticket == "by-recovered"
    )


def test_import_resets_sender_status_and_preserves_evidence(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / "bugs"
    monkeypatch.setenv("VELLUM_BUGS", str(root))
    fake_ignite(monkeypatch)
    key = "20261108-143012-arrow-jumps"
    bundle = tmp_path / "reports.zip"
    with ZipFile(bundle, "w") as archive:
        archive.writestr(
            "manifest.json",
            json.dumps(
                {"format": "vellum-bug-reports", "version": 1, "reports": [key]}
            ),
        )
        archive.writestr(
            f"reports/{key}/report.md",
            # A report written before `bead:` was renamed `ticket:`.
            REPORT.replace("status: open\nticket:", "status: filed\nbead: by-sender"),
        )
        archive.writestr(f"reports/{key}/replay.json", "{}")

    assert cli.main(["bugs", "import", str(bundle)]) == 0
    folder = root / key
    saved = bugs.load(folder)
    assert saved is not None and saved.status == "open" and not saved.ticket
    assert "bead:" not in (folder / "report.md").read_text()
    assert (folder / "replay.json").read_text() == "{}"
    assert (
        cli.main(
            ["bugs", "done", key, "--commit", "deadbeef", "--evidence", "verified"]
        )
        == 0
    )
    assert cli.main(["bugs", "import", str(bundle)]) == 0
    assert not folder.exists()

    with ZipFile(bundle, "a") as archive:
        archive.writestr(f"reports/{key}/../../unexpected", "unexpected")
    assert cli.main(["bugs", "import", str(bundle)]) == 1
    assert not (root / "unexpected").exists()


def test_import_keeps_a_ticket_this_tracker_has(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / "bugs"
    monkeypatch.setenv("VELLUM_BUGS", str(root))
    synced: str = "20261108-143012-arrow-jumps"
    unsynced = "20261108-150000-other-report"
    bundle = tmp_path / "reports.zip"
    with ZipFile(bundle, "w") as archive:
        archive.writestr(
            "manifest.json",
            json.dumps(
                {
                    "format": "vellum-bug-reports",
                    "version": 1,
                    "reports": [synced, unsynced],
                }
            ),
        )
        for key, ticket in ((synced, "by-sender"), (unsynced, "by-missing")):
            archive.writestr(
                f"reports/{key}/report.md",
                REPORT.replace("20261108-143012-arrow-jumps", key).replace(
                    "status: open\nticket:", f"status: filed\nticket: {ticket}"
                ),
            )

    fake_ignite(
        monkeypatch,
        [
            {"id": "by-local", "labels": ["bug-report", f"bug-report:{synced}"]},
            {"id": "by-unrelated", "labels": ["bug-report"]},
        ],
    )
    assert cli.main(["bugs", "import", str(bundle)]) == 0
    kept = bugs.load(root / synced)
    reset = bugs.load(root / unsynced)
    assert kept is not None and kept.status == "filed" and kept.ticket == "by-local"
    assert reset is not None and reset.status == "open" and not reset.ticket


def test_import_with_unavailable_tracker_imports_as_open(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    root = tmp_path / "bugs"
    monkeypatch.setenv("VELLUM_BUGS", str(root))
    key = "20261108-143012-arrow-jumps"
    bundle = tmp_path / "reports.zip"
    with ZipFile(bundle, "w") as archive:
        archive.writestr(
            "manifest.json",
            json.dumps(
                {"format": "vellum-bug-reports", "version": 1, "reports": [key]}
            ),
        )
        archive.writestr(f"reports/{key}/report.md", REPORT)

    def unavailable(*_args: object, **_kwargs: object) -> object:
        raise FileNotFoundError("ignite")

    monkeypatch.setattr(bugs.subprocess, "run", unavailable)
    assert cli.main(["bugs", "import", str(bundle)]) == 0
    saved = bugs.load(root / key)
    assert saved is not None and saved.status == "open" and not saved.ticket


def bundle(path: Path, version: int, files: dict[str, str]) -> Path:
    """A bundle of the one report `REPORT` describes, holding `files` beside its report.md."""
    key = "20261108-143012-arrow-jumps"
    with ZipFile(path, "w") as archive:
        archive.writestr(
            "manifest.json",
            json.dumps(
                {"format": "vellum-bug-reports", "version": version, "reports": [key]}
            ),
        )
        archive.writestr(f"reports/{key}/report.md", REPORT)
        for name, text in files.items():
            archive.writestr(f"reports/{key}/{name}", text)
    return path


@pytest.mark.parametrize("version", [1, 2])
def test_stage_bundle_reads_both_versions(tmp_path: Path, version: int) -> None:
    staged = tmp_path / "staged"
    staged.mkdir()
    with ZipFile(bundle(tmp_path / "b.zip", version, {"replay.json": "{}"})) as archive:
        assert bug_bundles.stage_bundle(archive, staged) == [
            "20261108-143012-arrow-jumps"
        ]
    assert (staged / "20261108-143012-arrow-jumps" / "replay.json").is_file()


def test_stage_bundle_keeps_the_client_files_of_version_2_only(tmp_path: Path) -> None:
    files = {"tree.txt": "tree", "frames.jsonl": "{}\n"}
    staged = tmp_path / "v2"
    staged.mkdir()
    with ZipFile(bundle(tmp_path / "v2.zip", 2, files)) as archive:
        bug_bundles.stage_bundle(archive, staged)
    folder = staged / "20261108-143012-arrow-jumps"
    assert (folder / "tree.txt").read_text() == "tree"
    assert (folder / "frames.jsonl").read_text() == "{}\n"

    staged = tmp_path / "v1"
    staged.mkdir()
    with ZipFile(bundle(tmp_path / "v1.zip", 1, files)) as archive:
        with pytest.raises(ValueError, match="unexpected report file"):
            bug_bundles.stage_bundle(archive, staged)


def test_a_report_named_bead_reads_and_rewrites_as_ticket(tmp_path: Path) -> None:
    folder = report(tmp_path)
    md = folder / "report.md"
    md.write_text(md.read_text().replace("ticket:", "bead: by-old"))
    saved = bugs.load(folder)
    assert saved is not None and saved.ticket == "by-old"
    bugs.update(saved, ticket="by-new")
    text = md.read_text()
    assert "ticket: by-new" in text and "bead" not in text
    again = bugs.load(folder)
    assert again is not None and again.ticket == "by-new"
