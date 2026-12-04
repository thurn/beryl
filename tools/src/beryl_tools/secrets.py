"""The credentials the publishing tools use, read from one TOML file outside the repository.

The file is at `$BERYL_SECRETS`. When that variable is unset (a command started by the system's
scheduler does not inherit a shell's variables) it is `~/.config/beryl/secrets.toml` on macOS and
`%APPDATA%\\beryl\\secrets.toml` on Windows. A missing file or key is the normal state until the
owner has created the accounts, so it is reported as `NotConfigured` naming the keys, and the
calling command prints that and exits 0. A file that group or others can read is refused. No value
ever appears in an exception message or in a `repr`.
"""

from __future__ import annotations

import json
import os
import re
import stat
import sys
import tomllib
from pathlib import Path
from typing import Any, Mapping

# Every key any publishing tool reads, so that `check-secrets` is complete from the start. An
# unknown key in the file is tolerated.
KNOWN_KEYS: tuple[str, ...] = (
    "r2_account_id",
    "r2_bucket",
    "r2_access_key_id",
    "r2_secret_access_key",
    "r2_reports_bucket",
    "r2_reports_access_key_id",
    "r2_reports_secret_access_key",
    "cloudflare_api_token",
    "worker_salt",
    "owner_install_ids",
    "manifest_key_path",
    "apple_identity",
    "apple_notary_profile",
    "azure_endpoint",
    "azure_account",
    "azure_profile",
    "azure_metadata_path",
    "azure_dlib_path",
    "sentry_org",
    "sentry_project",
    "sentry_token",
    "posthog_host",
    "posthog_app_host",
    "posthog_project",
    "posthog_key",
    "public_host",
)


class NotConfigured(Exception):
    """One or more keys are absent (or the file is). Names the keys, never a value."""

    def __init__(self, keys: tuple[str, ...]) -> None:
        super().__init__(f"not configured: {', '.join(keys)}")
        self.keys = keys


class SecretsError(Exception):
    """The secrets file is unusable (readable by others, or not valid TOML)."""


def default_path(
    env: Mapping[str, str] | None = None,
    platform: str | None = None,
    home: Path | None = None,
) -> Path:
    """The secrets file's path: `$BERYL_SECRETS`, else the user's configuration folder."""
    env = os.environ if env is None else env
    platform = sys.platform if platform is None else platform
    explicit = env.get("BERYL_SECRETS")
    if explicit:
        return Path(explicit)
    if platform == "win32":
        appdata = env.get("APPDATA") or str(
            (home or Path.home()) / "AppData" / "Roaming"
        )
        return Path(appdata) / "beryl" / "secrets.toml"
    return (home or Path.home()) / ".config" / "beryl" / "secrets.toml"


class Secrets:
    """Values by key. Its `repr` and `str` list no value."""

    def __init__(self, values: Mapping[str, Any], source: str = "") -> None:
        self._values: dict[str, Any] = dict(values)
        self.source = source

    def __repr__(self) -> str:
        return f"Secrets(keys={sorted(self._values)})"

    def __str__(self) -> str:
        return repr(self)

    def has(self, key: str) -> bool:
        return self._values.get(key) not in (None, "", [])

    def present(self) -> list[str]:
        return [k for k in KNOWN_KEYS if self.has(k)]

    def missing(self, keys: tuple[str, ...] | list[str] = KNOWN_KEYS) -> list[str]:
        return [k for k in keys if not self.has(k)]

    def require(self, *keys: str) -> None:
        """Raises `NotConfigured` naming every one of `keys` that is absent."""
        absent = tuple(self.missing(keys))
        if absent:
            raise NotConfigured(absent)

    def get(self, key: str) -> Any:
        self.require(key)
        return self._values[key]

    def strings(self, key: str) -> list[str]:
        """The list of strings at `key`, such as `owner_install_ids`, empty when the key is
        absent. Raises `SecretsError` when the value is not a list of strings."""
        value = self._values.get(key, [])
        if not isinstance(value, list) or not all(isinstance(v, str) for v in value):
            raise SecretsError(f"{key} in {self.source} is not a list of strings")
        return list(value)


def fake(values: Mapping[str, Any]) -> Secrets:
    """A stand-in for tests: no file is read."""
    return Secrets(values, source="fake")


def load(path: Path | None = None, platform: str | None = None) -> Secrets:
    """Reads the file. A missing file gives no keys. Raises `SecretsError` for a file that group
    or others can read, or that is not TOML; its message holds the path and never a value.
    """
    platform = sys.platform if platform is None else platform
    path = default_path(platform=platform) if path is None else path
    try:
        info = path.stat()
    except FileNotFoundError:
        return Secrets({}, source=str(path))
    # On Windows the mode bits say nothing about who can read a file (they only reflect the
    # read-only attribute), and a user's folder under %APPDATA% is private by its ACL, so the
    # check is skipped there.
    if platform != "win32" and info.st_mode & (stat.S_IRWXG | stat.S_IRWXO):
        raise SecretsError(
            f"{path} is readable by group or others "
            f"(mode {stat.S_IMODE(info.st_mode):04o}): run chmod 600 on it"
        )
    try:
        data = tomllib.loads(path.read_text(encoding="utf-8"))
    except tomllib.TOMLDecodeError as e:
        # The decode error's text can quote the offending line, which may hold a value.
        raise SecretsError(f"{path} is not valid TOML ({type(e).__name__})") from None
    return Secrets(data, source=str(path))


def add_to_list(path: Path, key: str, value: str) -> bool:
    """Adds `value` to the list of strings at top-level `key` in the file at `path`, creating
    the file (mode 600) or the key as needed, and keeping the rest of the file as it is.
    Returns False when the value is there already. Raises `SecretsError` as `load` does, and
    for a value that is not a list of strings."""
    current = load(path).strings(key)
    if value in current:
        return False
    try:
        text = path.read_text(encoding="utf-8")
    except FileNotFoundError:
        text = ""
    line = f"{key} = [{', '.join(json.dumps(v) for v in [*current, value])}]"
    # A TOML array may span lines, but holds no `]` inside the strings this writes.
    existing = re.compile(rf"^{re.escape(key)}\s*=\s*\[[^\]]*\]", re.MULTILINE)
    if existing.search(text):
        text = existing.sub(lambda _: line, text, count=1)
    else:
        # At the start, so that the key is not inside a table.
        text = f"{line}\n{text}"
    try:
        tomllib.loads(text)
    except tomllib.TOMLDecodeError:
        raise SecretsError(f"{path}: could not add {key} as valid TOML") from None
    path.parent.mkdir(parents=True, exist_ok=True)
    partial = path.with_name(path.name + ".part")
    fd = os.open(partial, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w", encoding="utf-8") as out:
        out.write(text)
    os.replace(partial, path)
    return True
