"""Check release artifact sizes against the platform's recorded limits."""

from __future__ import annotations

import json
from typing import Any

from .. import paths


def load_limits() -> dict[str, Any]:
    return json.loads((paths.REPO / "data/size-limits.json").read_text())


def check_sizes(report: dict[str, Any], limits: dict[str, Any]) -> list[str]:
    """Return every breach in a release_build size report, excluding optional and debug files."""
    if limits.get("unmeasured"):
        print(f"Size limits unmeasured: {limits['unmeasured']['why']}")
        return []
    base = {
        name: item
        for name, item in report.items()
        if item["group"] == "base"
        and not name.endswith(".pdb")
        and not any(part.endswith(".dSYM") for part in name.split("/"))
    }
    breaches = []
    for limit in limits["limits"]:
        name = limit["name"]
        if name not in base:
            breaches.append(f"{name} is missing from the base size report.")
        elif base[name]["raw"] > limit["raw_bytes"]:
            breaches.append(
                f"{name} measured {base[name]['raw']} raw bytes; limit {limit['raw_bytes']} bytes."
            )
    total = sum(item["gzip"] for item in base.values())
    maximum = limits["nightly_base_gzip_bytes"]["max"]
    if total > maximum:
        breaches.append(
            f"Nightly base measured {total} gzip bytes; limit {maximum} bytes."
        )
    return breaches
