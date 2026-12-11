"""`just client bug`: what it prints for report folders built by hand, from a replayed recording,
from a live game and from the web interface."""

import gzip
import json
import subprocess
from pathlib import Path

import pytest

from vellum_tools import bugs
from vellum_tools.client import bug, bug_moment
from vellum_tools.publish.store import MemoryStore

from .test_intake_reports import REPORT_ID, bundle


def report_folder(root: Path, log: object, replay: bool = False) -> Path:
    folder = root / "20261116-120000-abc-the-pay-bar"
    folder.mkdir(parents=True)
    (folder / "report.md").write_text(
        "---\nid: 20261116-120000-abc-the-pay-bar\nstatus: open\ncommit: 0309dfe\n---\n\n"
        "# the pay bar\n\nthe pay bar never filled\n\n![What the player saw](screenshot.png)\n"
    )
    (folder / "ui.json").write_text(json.dumps({"page": {}, "log": log}))
    (folder / "tree.txt").write_text(
        "\n".join(f"line {n}" for n in range(bug.TREE_LINES + 5))
    )
    if replay:
        (folder / "replay.json").write_text("{}")
    return folder


def printed(folder: Path) -> str:
    opened = bug.open_report(str(folder), folder.parent)
    assert opened is not None
    return bug.text(opened)


def test_a_replayed_report_prints_the_recordings_moment(tmp_path: Path) -> None:
    folder = report_folder(
        tmp_path,
        {"client": "Vellum", "recording": "pay-default", "seat": "you", "at": 1000},
    )
    out = printed(folder)
    assert "the pay bar never filled" in out
    assert "built from 0309dfe" in out
    assert "just client tree pay-default --seat you --at 1000ms" in out
    assert "just client png pay-default --seat you --at 1000ms" in out
    assert f"line {bug.TREE_LINES - 1}\n" in out
    assert f"line {bug.TREE_LINES}\n" not in out


def test_a_report_saved_after_the_replay_ended_prints_its_end(tmp_path: Path) -> None:
    log = {"client": "Vellum", "recording": "pay-default", "seat": "opponent"}
    folder = report_folder(tmp_path, {**log, "at": 1783, "ended": True})
    assert "just client tree pay-default --seat opponent --at end" in printed(folder)


def test_a_live_report_prints_the_resume_command(tmp_path: Path) -> None:
    folder = report_folder(tmp_path, {"client": "Vellum"}, replay=True)
    out = printed(folder)
    assert (
        f"just client app --replay {folder / 'replay.json'} --window none --for 120s"
        in out
    )
    assert "just client live tree" in out


def test_a_report_from_before_the_rename_is_the_clients(tmp_path: Path) -> None:
    folder = report_folder(tmp_path, {"client": "Vellum 3D"}, replay=True)
    out = printed(folder)
    assert "a web report" not in out
    assert "just client app --replay" in out


def test_a_web_report_says_so(tmp_path: Path) -> None:
    folder = report_folder(tmp_path, [{"kind": "route"}], replay=True)
    out = printed(folder)
    assert "a web report" in out
    assert "bugfix" in out
    assert "just client" not in out


def test_a_short_description_is_the_title(tmp_path: Path) -> None:
    folder = report_folder(tmp_path, {"client": "Vellum"})
    (folder / "report.md").write_text(
        '---\ntitle: "pay bar check"\n---\n\n# pay bar check\n\n\n\n![What](screenshot.png)\n'
    )
    assert "\npay bar check\n" in printed(folder)


def test_a_report_is_found_by_its_id_prefix(tmp_path: Path) -> None:
    report_folder(tmp_path, {"client": "Vellum"})
    opened = bug.open_report("20261116-120000", tmp_path)
    assert opened is not None
    assert opened.report.id == "20261116-120000-abc-the-pay-bar"


def test_a_report_window_gives_size_scale_and_the_selected_box() -> None:
    page = {"url": "client", "width": 1728.0, "height": 1117.0, "scale": 2.0}
    whole = {"x": 0.0, "y": 0.0, "width": 1728.0, "height": 1117.0}
    assert bug_moment.window(page, whole) == bug_moment.Window("1728x1117", "2", None)
    part = {"x": 600.5, "y": 120.0, "width": 576.0, "height": 603.0}
    shape = bug_moment.window(page, part)
    assert shape is not None and shape.region == "600.5,120,576,603"
    assert bug_moment.window({}, None) is None


def test_a_live_report_is_drawn_from_its_fixture_and_a_replayed_one_from_its_moment(
    tmp_path: Path,
) -> None:
    folder = report_folder(tmp_path, {"client": "Vellum"})
    opened = bug.open_report(str(folder), tmp_path)
    assert opened is not None
    assert "neither" in str(bug_moment.capture(opened, None, tmp_path / "scratch"))
    (folder / "fixture.json").write_text("{}")
    found = bug_moment.capture(opened, None, tmp_path / "scratch")
    assert found == bug_moment.Capture(str(folder / "fixture.json"), "you", None)
    log = {
        "client": "Vellum",
        "recording": "pay-default",
        "seat": "opponent",
        "at": 900,
    }
    replayed = bug.Opened(opened.report, log)
    assert bug_moment.capture(replayed, None, tmp_path) == bug_moment.Capture(
        "pay-default", "opponent", "900ms"
    )


def test_trimming_keeps_the_last_views_and_every_answer(tmp_path: Path) -> None:
    def view(n: int) -> dict[str, object]:
        return {"kind": "event", "event": "game-update", "payload": {"n": n}}

    answer = {"kind": "response", "command": "choose", "value": None}
    fixture = tmp_path / "fixture.json"
    fixture.write_text(json.dumps({"messages": [answer, view(1), view(2), view(3)]}))
    out = bug_moment.trimmed(fixture, 2, tmp_path / "out" / "last.json")
    kept = json.loads(out.read_text())["messages"]
    assert kept == [answer, view(2), view(3)]


def test_a_story_from_a_report_names_itself_not_the_reporting_machines_folder() -> None:
    written = (
        "story table 1728x1117 desktop\n"
        "capture /Users/someone/Application Support/bugs/x/fixture.json 1200000000 you 2 catch-up\n"
        "action still\n"
    )
    text = bug_moment.story_text(written, "sickness-badge", "the badge shows\nmore")
    assert text.splitlines() == [
        "story table 1728x1117 desktop",
        "// A bug report's moment. The player said: the badge shows",
        "capture sickness-badge 1200000000 you 2 catch-up",
        "action still",
    ]


def test_a_report_absent_from_this_machine_is_downloaded_from_its_ticket(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    filed = report_folder(
        tmp_path / "filing", {"client": "Vellum", "recording": "r", "at": 5}
    )
    run = {
        "window": "fullscreen",
        "display_hz": 120.0,
        "adapter": "Metal",
        "load": [1.0, 1.0, 1.0],
        "fixture": None,
    }
    frames_log = json.dumps({"run": run}) + "\n"
    (filed / "frames.jsonl").write_text(frames_log)
    files: dict[str, bytes] = {
        path.name: path.read_bytes()
        for path in filed.iterdir()
        if path.name in bugs.CAPTURE_FILES
    }
    files[bugs.FRAMES_GZ] = gzip.compress((filed / "frames.jsonl").read_bytes())
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path / "cache"))
    downloads: list[str] = []

    def ignite(argv: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        assert argv[:3] == ["ignite", "--json", "ticket"]
        verb, rest = argv[3], argv[4:]
        assert verb == "attachment"
        if rest[0] == "list":
            out: object = {
                "attachments": [
                    {"name": name, "sha256": f"sha-{name}", "removed_at": None}
                    for name in files
                ]
            }
        else:
            assert rest[:2] == ["get", "by-abcd"]
            downloads.append(rest[2])
            Path(rest[4]).write_bytes(files[rest[2]])
            out = {"path": rest[4]}
        return subprocess.CompletedProcess(argv, 0, json.dumps(out), "")

    monkeypatch.setattr(bugs.subprocess, "run", ignite)
    elsewhere = tmp_path / "empty-bugs"
    opened = bug.open_report("by-abcd", elsewhere)
    assert opened is not None
    assert bug.text(opened) == printed(filed).replace(
        str(filed), str(opened.report.folder)
    )
    assert (opened.report.folder / "frames.jsonl").read_text() == frames_log
    # A second read finds every file cached by its hash.
    count = len(downloads)
    assert bug.open_report("by-abcd", elsewhere) is not None
    assert len(downloads) == count


PUBLIC_OBJECT = "0123456789abcdef0123456789abcdef"
PUBLIC_KEY = f"bug-reports/2026-12-01/{PUBLIC_OBJECT}.zip"


def public_ticket(
    monkeypatch: pytest.MonkeyPatch, labels: list[str], body: str
) -> list[list[str]]:
    """Stands in for `ignite` as the hub answers for a public report's ticket, which carries
    only its images; returns the commands it was asked."""
    asked: list[list[str]] = []

    def ignite(argv: list[str], **_kwargs: object) -> subprocess.CompletedProcess[str]:
        rest = argv[3:]
        asked.append(rest)
        if rest[:2] == ["attachment", "list"]:
            out: object = {
                "attachments": [
                    {"name": "screenshot.png", "sha256": "s", "removed_at": None}
                ]
            }
        else:
            assert rest == ["show", "pub-1"]
            out = {"id": "pub-1", "labels": labels, "body": body}
        return subprocess.CompletedProcess(argv, 0, json.dumps(out), "")

    monkeypatch.setattr(bugs.subprocess, "run", ignite)
    return asked


def test_a_public_report_is_unpacked_from_the_bundle_its_ticket_names(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path / "cache"))
    public_ticket(
        monkeypatch,
        [bugs.LABEL, f"{bugs.LABEL}:{PUBLIC_OBJECT}", f"{bugs.LABEL}:public"],
        f"- Bundle: `{PUBLIC_KEY}` in the reports bucket",
    )
    store = MemoryStore()
    store.put(PUBLIC_KEY, bundle(**{"tree.txt": b"game\n"}), "application/zip", "")
    folder = bug.public_report("pub-1", store)
    assert folder is not None
    assert folder == tmp_path / "cache" / "bug-reports" / "pub-1"
    report = bugs.load(folder)
    assert report is not None and report.fields["id"] == REPORT_ID
    assert (folder / "tree.txt").read_text() == "game\n"
    # A second read uses the unpacked folder and asks the bucket nothing.
    store.objects.clear()
    assert bug.public_report("pub-1", store) == folder


def test_a_public_ticket_whose_body_names_another_upload_is_not_read(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path / "cache"))
    public_ticket(
        monkeypatch,
        [bugs.LABEL, f"{bugs.LABEL}:{'f' * 32}"],
        f"- Bundle: `{PUBLIC_KEY}` in the reports bucket",
    )
    store = MemoryStore()
    store.put(PUBLIC_KEY, bundle(), "application/zip", "")
    assert bug.public_report("pub-1", store) is None


def test_a_public_report_filed_on_this_machine_is_opened_from_intakes_copy(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path / "cache"))
    kept = tmp_path / "cache" / "intake" / "reports" / f"{PUBLIC_OBJECT}.zip"
    kept.parent.mkdir(parents=True)
    kept.write_bytes(bundle())
    public_ticket(
        monkeypatch,
        [bugs.LABEL, f"{bugs.LABEL}:{PUBLIC_OBJECT}"],
        f"- Bundle: `{PUBLIC_KEY}` in the reports bucket",
    )
    opened = bug.open_report("pub-1", tmp_path / "empty-bugs")
    assert opened is not None
    assert opened.report.fields["id"] == REPORT_ID
