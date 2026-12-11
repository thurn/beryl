"""Profile inputs that determine the result of an individual interface replay."""

from __future__ import annotations

import hashlib
import json
import struct
from pathlib import Path

PROFILE_FILES = ("landscape", "phone", "desktop")
WINDOW = struct.Struct("<3f")


def canonical_json(value: object) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":")).encode("utf-8")


def window_key(width: float, height: float, scale: float) -> bytes:
    # Match the inspector's f32 dimensions and its omission of scales within f32::EPSILON
    # of 1. Comparing the numbers also handles the inspector's shortest decimal spelling.
    key = WINDOW.pack(width, height, scale)
    native_scale = WINDOW.unpack(key)[2]
    if abs(native_scale - 1.0) <= 2**-23:
        return WINDOW.pack(width, height, 1.0)
    return key


class ProfileDigests:
    def __init__(self, directory: Path) -> None:
        profiles: dict[str, dict[str, object]] = {}
        conditions: list[list[object]] = []
        names_by_window: dict[bytes, str] = {}
        insets_by_window: dict[bytes, list[float]] = {}
        for file in PROFILE_FILES:
            profile = json.loads((directory / f"{file}.json").read_text())
            name: str = profile["name"]
            # A window is `[width, height, scale]`, or an object with that as its `window` and
            # its own `safe_area`. The size and scale name the window in a check, and its own
            # safe area is part of only that window's digests.
            entries = profile["test_matrix"].pop("windows")
            windows: list[list[float]] = [
                entry["window"] if isinstance(entry, dict) else entry
                for entry in entries
            ]
            for entry in entries:
                if isinstance(entry, dict):
                    insets_by_window[window_key(*entry["window"])] = entry["safe_area"]
            touch = profile.get("touch", False)
            conditions.append(
                [
                    name,
                    profile.get("shorter_side_below"),
                    profile.get("orientation"),
                    touch,
                    windows if touch else None,
                ]
            )
            profiles[name] = profile
            for width, height, scale in windows:
                names_by_window[window_key(width, height, scale)] = name

        # Encode the shared part once per profile. Each check hashes the canonical JSON
        # array of its allowance followed by this profile's name, data and selection rules.
        self.suffixes: dict[str, bytes] = {
            name: canonical_json([name, profile, conditions])[1:]
            for name, profile in profiles.items()
        }
        self.names_by_window: dict[bytes, str] = names_by_window
        self.insets_by_window: dict[bytes, list[float]] = insets_by_window
        self.names_by_label: dict[str, tuple[str, bytes]] = {}

    def digest(self, window: str, allowance: object) -> str:
        known = self.names_by_label.get(window)
        if known is None:
            size, _, scale = window.partition("@")
            width, height = size.split("x")
            key = window_key(float(width), float(height), float(scale or "1"))
            inset = self.insets_by_window.get(key)
            # A window with a safe area of its own hashes it first, so that changing it runs
            # that window's checks again, and no other window's digest changes.
            prefix = b"" if inset is None else canonical_json(inset)
            known = (self.names_by_window[key], prefix)
            self.names_by_label[window] = known
        name, prefix = known
        return hashlib.sha256(
            prefix + b"[" + canonical_json(allowance) + b"," + self.suffixes[name]
        ).hexdigest()
