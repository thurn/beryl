import argparse
import subprocess
import sys
from pathlib import Path

import pytest

from vellum_tools import video, video_cloud


def parse(*argv: str) -> argparse.Namespace:
    parser = argparse.ArgumentParser()
    video.register(parser.add_subparsers(dest="command"))
    return parser.parse_args(["video", *argv])


def test_fetch_prints_a_file_under_the_index_folder_only(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.delenv(video_cloud.CLOUD_DIR_ENV, raising=False)
    monkeypatch.setattr(video_cloud, "CLOUD_DIR", tmp_path / "no-session")
    (tmp_path / "arena" / "abc").mkdir(parents=True)
    (tmp_path / "arena" / "abc" / "timeline.txt").write_text("0:01 turn\n")
    (tmp_path / "secret.txt").write_text("x")
    monkeypatch.setenv(video.ARENA_ENV, str(tmp_path / "arena"))
    args = parse("fetch", "abc/timeline.txt")
    assert args.func(args) == 0
    printed = Path(capsys.readouterr().out.strip())
    assert printed == (tmp_path / "arena" / "abc" / "timeline.txt").resolve()
    for outside in ["../secret.txt", "abc/missing.txt"]:
        args = parse("fetch", outside)
        assert args.func(args) == 1


def test_in_a_cloud_session_every_verb_but_index_runs_on_a_fleet_machine(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    (tmp_path / "session.json").write_text("{}")
    monkeypatch.setenv(video_cloud.CLOUD_DIR_ENV, str(tmp_path))
    ran: list[list[str]] = []

    def fake_run(argv: list[str]) -> subprocess.CompletedProcess[str]:
        ran.append(argv)
        return subprocess.CompletedProcess(argv, 3)

    monkeypatch.setattr(video_cloud.subprocess, "run", fake_run)
    argv = ["vl", "video", "film", "abc", "33:28", "--span", "12"]
    monkeypatch.setattr(sys, "argv", argv)
    args = parse(*argv[2:])
    assert args.func(args) == 3
    assert ran == [
        ["ignite", "delegate", "video", "film", "abc", "33:28", "--span", "12"]
    ]

    monkeypatch.setattr(sys, "argv", ["vl", "video", "index", "abc"])
    args = parse("index", "abc")
    assert args.func(args) == 1
    assert len(ran) == 1, "index never leaves the container"
