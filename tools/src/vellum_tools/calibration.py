"""Select a measurement profile by Ignite verifier and check its live environment.

A profile belongs to one verifier, but it may also list sharers: environments that count
exactly what that verifier counts, so they judge against its limits. A sharer must run the same
tools, observed by the guest's runtime probe, except for `backend`, which says only how the
guest is reached. It must also have exactly the distribution packages the profile names for it,
which the probe reports as `dpkg:<package>`. Those are the package versions with which the
sharer was shown to give the verifier's count, because an Ubuntu security update can change
`libc6` without changing the version string the runtime records.
"""

from __future__ import annotations

import hashlib
import json
import os
import platform
import re
import sys
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path


class SetupError(ValueError):
    """The measurement has no compatible calibration and cannot yield a verdict."""


# The verifier name of every Claude Code cloud container. A container is new in every session,
# so it has no registration of its own: Ignite names its pseudo-machine `cloud-<session>`, and a
# command run by hand sees only `CLAUDE_CODE_REMOTE=true`.
CLOUD = "cloud"
PACKAGE_PREFIX = "dpkg:"


def verifier() -> str:
    """The daemon's registered ID, also available from its registration for manual runs, or
    [`CLOUD`] in a cloud container."""
    machine = os.environ.get("IGNITE_MACHINE")
    if machine and machine.startswith(f"{CLOUD}-"):
        return CLOUD
    if not machine and os.environ.get("CLAUDE_CODE_REMOTE") == "true":
        return CLOUD
    if not machine:
        home = os.environ.get("IGNITE_HOME")
        directory = Path(home) if home else Path.home() / ".config" / "ignite"
        try:
            machine = json.loads((directory / "machine.json").read_text())["machine"]
        except (OSError, ValueError, KeyError, TypeError):
            raise SetupError(
                "no registered Ignite verifier for this measurement"
            ) from None
    if not isinstance(machine, str) or not re.fullmatch(r"[a-zA-Z0-9_-]+", machine):
        raise SetupError("invalid Ignite verifier ID")
    return machine


@dataclass(frozen=True)
class Profile:
    verifier: str
    revision: str
    fixture: str
    runtime: dict[str, str]
    limits: dict[str, object]
    # Set when the measuring machine shares `verifier`'s profile: its name and the exact
    # package versions it must have.
    sharer: str | None = None
    packages: dict[str, str] | None = None
    sharer_runtime: dict[str, str] | None = None

    @property
    def digest(self) -> str:
        """Use as a machine-relative listing digest and to partition measurement history."""
        data = (self.verifier, self.revision, self.fixture, self.runtime, self.limits)
        return hashlib.sha256(json.dumps(data, sort_keys=True).encode()).hexdigest()


def select(
    profiles: Mapping[str, object],
    fixture: str,
    observe: Callable[[], dict[str, str]],
) -> Profile:
    """Read the exact verifier's profile from a TOML or JSON mapping.

    Callers identify their fixture, observe their runtime and validate their own limits.
    """
    profile = registered(profiles, fixture)
    require_runtime(profile, observe())
    return profile


def _linux_guest() -> str | None:
    if not sys.platform.startswith("linux"):
        return None
    try:
        release = platform.freedesktop_os_release()
    except OSError:
        return None
    return f"{release['ID']} {release.get('VERSION_ID', '')}".strip()


def registered(profiles: Mapping[str, object], fixture: str) -> Profile:
    """Get the expected profile for a listing that cannot start a measurement."""
    machine = verifier()
    owner, entry, packages, sharer_runtime = machine, profiles.get(machine), None, None
    if entry is None:
        guest = _linux_guest()
        candidates = [f"{machine}:{guest}", machine] if guest else [machine]
        shared = []
        for candidate in candidates:
            shared = [
                (name, found, found["sharers"][candidate])
                for name, found in profiles.items()
                if isinstance(found, dict)
                and isinstance(found.get("sharers"), dict)
                and candidate in found["sharers"]
            ]
            if shared:
                break
        if len(shared) > 1:
            names = ", ".join(name for name, _, _ in shared)
            raise SetupError(
                f"verifier {machine} shares more than one profile: {names}"
            )
        if not shared:
            raise SetupError(
                f"no calibration for verifier {machine} and fixture {fixture}"
            )
        owner, entry, packages = shared[0]
        if not isinstance(packages, dict) or not packages:
            raise SetupError(f"invalid packages for {machine} in {owner}'s calibration")
        raw = dict(packages)
        sharer_runtime = raw.pop("runtime", None)
        if sharer_runtime is not None and (
            not isinstance(sharer_runtime, dict)
            or not sharer_runtime
            or not all(
                isinstance(k, str) and isinstance(v, str) and v
                for k, v in sharer_runtime.items()
            )
        ):
            raise SetupError(f"invalid runtime for {machine} in {owner}'s calibration")
        packages = raw
        if not packages or not all(
            isinstance(k, str) and isinstance(v, str) and v for k, v in packages.items()
        ):
            raise SetupError(f"invalid packages for {machine} in {owner}'s calibration")
    if not isinstance(entry, dict):
        raise SetupError(f"invalid calibration for verifier {machine}")
    revision, runtime, limits = (
        entry.get("revision"),
        entry.get("runtime"),
        # A profile may record no limits until its verifier has measured them.
        entry.get("limits", {}),
    )
    if (
        not isinstance(revision, str)
        or not re.fullmatch(r"[0-9a-f]{40}", revision)
        or not isinstance(runtime, dict)
        or not runtime
        or not all(
            isinstance(k, str) and isinstance(v, str) and v for k, v in runtime.items()
        )
        or not isinstance(limits, dict)
    ):
        raise SetupError(f"invalid calibration for verifier {owner}")
    if entry.get("fixture") != fixture:
        raise SetupError(
            f"calibration for verifier {owner} does not cover fixture {fixture}"
        )
    if packages is None:
        return Profile(owner, revision, fixture, runtime, limits)
    return Profile(
        owner, revision, fixture, runtime, limits, machine, packages, sharer_runtime
    )


def require_runtime(profile: Profile, live: dict[str, str]) -> None:
    """Reject a measurement when the running tools differ from its registered profile. The
    owner's runtime must match exactly, leaving out the `dpkg:` packages, which its profile does
    not record. A sharer's must match leaving out `backend`, and its packages must be exactly
    the ones its entry names."""
    tools = {k: v for k, v in live.items() if not k.startswith(PACKAGE_PREFIX)}
    expected = dict(profile.runtime)
    if profile.sharer_runtime:
        expected.update(profile.sharer_runtime)
    if profile.packages is not None:
        tools.pop("backend", None)
        expected.pop("backend", None)
        expected |= {f"{PACKAGE_PREFIX}{k}": v for k, v in profile.packages.items()}
        tools |= {k: v for k, v in live.items() if k in expected}
    if expected != tools:
        changed = ", ".join(
            k
            for k in sorted(expected.keys() | tools.keys())
            if expected.get(k) != tools.get(k)
        )
        who = profile.verifier
        if profile.sharer is not None:
            who = f"{profile.sharer} (sharing {profile.verifier}'s)"
        raise SetupError(
            f"incompatible calibration for verifier {who}: {changed}; "
            f"recalibrate {profile.fixture}"
        )
