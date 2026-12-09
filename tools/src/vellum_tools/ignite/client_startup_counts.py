"""List and run the calibrated Callgrind count of the app's startup (`client/startup.py`): one
check, `client-startup-counts:startup`, on the same guest and calibration as the frame counts.
"""

from __future__ import annotations

import sys

from .. import calibration
from ..client import counts, frame_profiles, gate, startup
from . import Listed, Result, listed, report

CHECK = "client-startup-counts:startup"


def list_checks() -> list[Listed]:
    digest = ""
    try:
        digest = counts.live_profile().digest
    except calibration.SetupError as error:
        print(f"client-startup-counts setup: {error}", file=sys.stderr)
    return [Listed(CHECK, digest=digest)]


def run(checks: list[str]) -> list[Result]:
    if CHECK not in checks:
        return []
    try:
        profile = frame_profiles.registered("instructions")
        limits = startup.limits(gate.read_budgets(), profile)
        found = startup.collect(profile)
    except (OSError, ValueError, KeyError, calibration.SetupError) as error:
        return [Result(CHECK, "incomplete", str(error))]
    failures, _ = startup.judge(found, limits)
    if failures:
        return [Result(CHECK, "fail", "\n".join(failures))]
    return [Result(CHECK, "pass")]


def main(args: list[str]) -> int:
    match args:
        case ["list"]:
            listed(list_checks())
            return 0
        case ["run", *checks]:
            results = run(checks)
            report(results)
            return int(any(r.outcome == "fail" for r in results))
        case _:
            print("usage: client_startup_counts list | run <check>...", file=sys.stderr)
            return 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
