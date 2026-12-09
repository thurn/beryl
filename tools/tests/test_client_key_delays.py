from __future__ import annotations

from typing import Any

from vellum_tools.client import key_delays


def key(
    code: str, phase: str, at_ms: float, os_ms: float | None = None
) -> dict[str, Any]:
    line: dict[str, Any] = {
        "key": {"code": code, "phase": phase, "modifiers": []},
        "at_ms": at_ms,
    }
    if os_ms is not None:
        line["os_ms"] = os_ms
    return line


def test_keys_taken_in_a_burst_and_late_stamps_are_counted() -> None:
    inputs = [
        key("H", "Down", 100.0, 99.0),
        {"text": {"length": 1}, "at_ms": 100.1},  # not a key event
        key("H", "Up", 200.0, 198.0),
        # Three events held back by the system and handed over together.
        key("O", "Down", 400.0, 260.0),
        key("O", "Up", 400.2, 330.0),
        key("W", "Down", 400.4, 380.0),
        {"pointer": {"phase": "Move"}, "at_ms": 401.0},
    ]
    keys = key_delays.measure(inputs)
    assert keys.events == 5
    assert keys.in_bursts == 2
    assert key_delays.describe(keys) == [
        "key events: 5; 2 (40%) came within 1 ms of the one before, in bursts",
        "  from the system's stamp to the client: median 20 ms, longest 140 ms,"
        " 2 of 5 over 50 ms",
    ]


def test_a_log_without_keys_says_nothing() -> None:
    assert (
        key_delays.describe(key_delays.measure([{"pointer": {}, "at_ms": 1.0}])) == []
    )
