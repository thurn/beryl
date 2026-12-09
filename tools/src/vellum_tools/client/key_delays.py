"""How key presses reached the client, from a frame log's input lines.

Typing lags when macOS hands the app its key events late, even while every frame is drawn on
time: the late frames do not show it. Two signs show it in the log. Key events the client took
within a millisecond of the one before came over in a burst, since nobody types that fast. And
where the host knows when the operating system stamped each key event (`os_ms`, on macOS), the
delay from that stamp to the client is the lag itself.
"""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Any

# Key events the client took within this long of the one before came over in one burst.
BURST_MS = 1.0
# A key event that reached the client this long after the system stamped it is a lag the
# player can feel: six frames at 120 Hz.
LATE_MS = 50.0


@dataclass
class Keys:
    """What a log's key events add up to."""

    events: int = 0
    in_bursts: int = 0
    # From the operating system's stamp to the time the client took the event.
    delays: list[float] = field(default_factory=list)


def measure(inputs: list[dict[str, Any]]) -> Keys:
    """The key events in `inputs`, the frame log's input lines (`{"key": {...}, "at_ms": ...}`)
    in order. Lines without `at_ms`, from logs before it was written, are skipped."""
    keys = Keys()
    previous: float | None = None
    for line in inputs:
        at = line.get("at_ms")
        if "key" not in line or at is None:
            continue
        keys.events += 1
        if previous is not None and at - previous < BURST_MS:
            keys.in_bursts += 1
        previous = at
        os_ms = line.get("os_ms")
        if os_ms is not None:
            keys.delays.append(at - os_ms)
    return keys


def describe(keys: Keys) -> list[str]:
    """The report's lines for `keys`, none when no key was pressed."""
    if keys.events == 0:
        return []
    share = 100 * keys.in_bursts / keys.events
    out = [
        f"key events: {keys.events}; {keys.in_bursts} ({share:.0f}%) came within"
        f" {BURST_MS:g} ms of the one before, in bursts"
    ]
    if keys.delays:
        ordered = sorted(keys.delays)
        median = ordered[len(ordered) // 2]
        late = sum(delay > LATE_MS for delay in ordered)
        out.append(
            f"  from the system's stamp to the client: median {median:.0f} ms,"
            f" longest {ordered[-1]:.0f} ms, {late} of {len(ordered)} over {LATE_MS:.0f} ms"
        )
    return out
