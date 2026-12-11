"""`just crash-check`'s pure parts: which debug files it uploads for the build it crashes, and
which Sentry event frame proves that the crash was symbolicated."""

from __future__ import annotations

from pathlib import Path
from typing import Any

from vellum_tools.client import crash_check


def event(*frames: dict[str, Any]) -> dict[str, Any]:
    """A Sentry API event whose exception has `frames`, outermost first."""
    return {
        "entries": [
            {
                "type": "exception",
                "data": {"values": [{"stacktrace": {"frames": list(frames)}}]},
            }
        ]
    }


def test_a_symbolicated_panic_frame_is_found() -> None:
    panic = {
        "function": "vellum_telemetry::crash::panic_for_check",
        "symbolicatorStatus": "symbolicated",
    }
    found = crash_check.symbolicated_frame(
        event({"function": "main", "symbolicatorStatus": "symbolicated"}, panic)
    )
    assert found == panic


def test_frames_named_on_the_players_machine_alone_do_not_pass() -> None:
    # What every panic looked like before its events listed their debug images: the nearest
    # exported symbol, which Sentry could not match to any uploaded file.
    local = {
        "function": "panic_for_check",
        "symbolicatorStatus": "unknown_image",
    }
    assert crash_check.symbolicated_frame(event(local)) is None
    assert crash_check.symbolicated_frame({"entries": []}) is None


def test_the_debug_files_of_each_platform(tmp_path: Path) -> None:
    binary = tmp_path / "vellum.exe"
    assert crash_check.debug_files(binary, tmp_path, "win32") == [
        tmp_path / "vellum.pdb"
    ]
    assert crash_check.debug_files(binary, tmp_path, "linux") == [binary]
