"""The signed manifest the game's updater reads: building, validating, writing, parsing.

The Rust reader and the fixture in `client/crates/vellum_update/tests/fixtures/` are the source of
truth for the layout. The bytes are what is signed, so they are canonical: keys in a fixed order,
two-space indent, scalar lists on one line, one file object per block, and a final newline.
"""

from __future__ import annotations

import ctypes
import json
import re
import struct
from dataclasses import dataclass, field
from datetime import datetime, timezone
from pathlib import Path
from typing import Any, Callable

from .state import ATTEMPTS, ChannelState, PublishLease, Refused as Refused
from .store import MUST_NOT_EXIST, PreconditionFailed, Store

FORMAT: int = 1
PLATFORMS: tuple[str, ...] = ("macos-arm64", "linux-x64", "windows-x64")
LIBRARY_NAMES: dict[str, str] = {
    "macos-arm64": "libvellum_game.dylib",
    "linux-x64": "libvellum_game.so",
    "windows-x64": "vellum_game.dll",
}
# The manifest is fetched on every poll, so clients may cache it for five minutes.
CACHE_CONTROL: str = "max-age=300"
# The byte record exported by vellum_client::ffi::exports, including its format marker.
_FACTS_MARKER: bytes = b"VELLUM-FACTS-1:\0"
_FACTS_VALUES: struct.Struct = struct.Struct("<II")

_HEX40: re.Pattern[str] = re.compile(r"[0-9a-f]{40}")
_HEX64: re.Pattern[str] = re.compile(r"[0-9a-f]{64}")
_TOP_KEYS: tuple[str, ...] = (
    "format",
    "serial",
    "sha",
    "built_at",
    "platform",
    "interface",
    "save_format",
    "files",
    "bad",
)
_FILE_KEYS: tuple[str, ...] = ("path", "sha256", "size", "group")


class ManifestError(ValueError):
    """The manifest is not valid; the message says which field."""


@dataclass(frozen=True)
class FileEntry:
    path: str
    sha256: str
    size: int
    group: str = "base"


@dataclass(frozen=True)
class Manifest:
    serial: int
    sha: str
    built_at: str
    platform: str
    interface: tuple[int, int]
    save_format: int
    files: tuple[FileEntry, ...] = field(default_factory=tuple)
    bad: tuple[str, ...] = field(default_factory=tuple)
    format: int = FORMAT


def _is_int(x: object) -> bool:
    return isinstance(x, int) and not isinstance(x, bool)


_FORBIDDEN_PATH_CHARS: frozenset[str] = frozenset('<>:"\\|?*')
_WINDOWS_DEVICES: frozenset[str] = frozenset(
    {"con", "prn", "aux", "nul"}
    | {f"com{n}" for n in range(10)}
    | {f"lpt{n}" for n in range(10)}
)


def _is_safe_path(path: str) -> bool:
    if not path:
        return False
    for ch in path:
        code = ord(ch)
        if code < 0x20 or code > 0x7E or ch in _FORBIDDEN_PATH_CHARS:
            return False
    for part in path.split("/"):
        if not part or len(part) > 255 or part in (".", ".."):
            return False
        if part.endswith((" ", ".")):
            return False
        stem = part.split(".", 1)[0].rstrip(" ").lower()
        if stem in _WINDOWS_DEVICES:
            return False
    return True


def _validate_paths(paths: list[str]) -> None:
    files: set[str] = {"manifest.json", "manifest.sig"}
    dirs: set[str] = set()
    for path in paths:
        if not _is_safe_path(path):
            raise ManifestError(f"unsafe file path {path!r}")
        normalized = path.lower()
        if normalized in files or normalized in dirs:
            raise ManifestError(f"conflicting or reserved file path {path!r}")
        parts = normalized.split("/")
        for depth in range(1, len(parts)):
            prefix = "/".join(parts[:depth])
            if prefix in files:
                raise ManifestError(f"file/directory conflict at {path!r}")
            dirs.add(prefix)
        files.add(normalized)


def validate(m: Manifest) -> None:
    """Raises `ManifestError` for a manifest the updater would refuse."""
    if m.format != FORMAT:
        raise ManifestError(f"format {m.format} is not {FORMAT}")
    if not _is_int(m.serial) or m.serial < 1:
        raise ManifestError("serial must be a positive integer")
    if not _HEX40.fullmatch(m.sha):
        raise ManifestError("sha must be 40 lowercase hex digits")
    if not re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", m.built_at):
        raise ManifestError("built_at must look like 2026-12-02T10:00:00Z")
    if m.platform not in PLATFORMS:
        raise ManifestError(f"unknown platform {m.platform!r}")
    if len(m.interface) != 2 or not all(_is_int(x) and x >= 0 for x in m.interface):
        raise ManifestError("interface must be [major, minor]")
    if not _is_int(m.save_format) or m.save_format < 0:
        raise ManifestError("save_format must be a non-negative integer")
    # The Rust fixture lists its base library before `cards/ja.table`, so a reader must not
    # require an order; `build` is what sorts, so every published manifest is stable.
    _validate_paths([f.path for f in m.files])
    for f in m.files:
        if not f.path or not f.group:
            raise ManifestError("a file needs a path and a group")
        if not _HEX64.fullmatch(f.sha256):
            raise ManifestError(f"sha256 of {f.path} must be 64 lowercase hex digits")
        if not _is_int(f.size) or f.size < 0:
            raise ManifestError(f"size of {f.path} must be a non-negative integer")
    for sha in m.bad:
        if not _HEX40.fullmatch(sha):
            raise ManifestError("each bad commit must be 40 lowercase hex digits")


def build(
    serial: int,
    sha: str,
    built_at: str,
    platform: str,
    interface: tuple[int, int],
    save_format: int,
    files: list[FileEntry],
    bad: list[str],
) -> Manifest:
    """A validated manifest with its files sorted by path and `bad` sorted, so two builds of the
    same inputs give the same bytes."""
    m = Manifest(
        serial=serial,
        sha=sha,
        built_at=built_at,
        platform=platform,
        interface=interface,
        save_format=save_format,
        files=tuple(sorted(files, key=lambda f: f.path)),
        bad=tuple(sorted(set(bad))),
    )
    validate(m)
    return m


def _scalar(value: Any) -> str:
    return json.dumps(value, ensure_ascii=False)


def to_bytes(m: Manifest) -> bytes:
    """The canonical bytes of `m`, which are the bytes that get signed."""
    validate(m)
    lines = ["{"]
    top: dict[str, str] = {
        "format": _scalar(m.format),
        "serial": _scalar(m.serial),
        "sha": _scalar(m.sha),
        "built_at": _scalar(m.built_at),
        "platform": _scalar(m.platform),
        "interface": "[" + ", ".join(_scalar(x) for x in m.interface) + "]",
        "save_format": _scalar(m.save_format),
    }
    if m.files:
        blocks = []
        for f in m.files:
            values = {
                "path": f.path,
                "sha256": f.sha256,
                "size": f.size,
                "group": f.group,
            }
            body = ",\n".join(
                f"      {_scalar(k)}: {_scalar(values[k])}" for k in _FILE_KEYS
            )
            blocks.append("    {\n" + body + "\n    }")
        top["files"] = "[\n" + ",\n".join(blocks) + "\n  ]"
    else:
        top["files"] = "[]"
    top["bad"] = "[" + ", ".join(_scalar(x) for x in m.bad) + "]"
    entries = [f"  {_scalar(k)}: {top[k]}" for k in _TOP_KEYS]
    lines.append(",\n".join(entries))
    lines.append("}")
    return ("\n".join(lines) + "\n").encode()


def parse(data: bytes) -> Manifest:
    """The manifest in `data`, validated. Raises `ManifestError`."""
    try:
        raw = json.loads(data)
    except (ValueError, UnicodeDecodeError) as e:
        raise ManifestError(f"not JSON: {e}") from None
    if not isinstance(raw, dict):
        raise ManifestError("a manifest is a JSON object")
    if tuple(raw) != _TOP_KEYS:
        raise ManifestError(
            f"keys must be exactly {', '.join(_TOP_KEYS)}, in that order"
        )
    files = raw["files"]
    interface = raw["interface"]
    if not isinstance(files, list) or not isinstance(raw["bad"], list):
        raise ManifestError("files and bad must be lists")
    if not isinstance(interface, list):
        raise ManifestError("interface must be [major, minor]")
    entries = []
    for f in files:
        if not isinstance(f, dict) or tuple(f) != _FILE_KEYS:
            raise ManifestError(f"a file's keys must be {', '.join(_FILE_KEYS)}")
        entries.append(FileEntry(f["path"], f["sha256"], f["size"], f["group"]))
    m = Manifest(
        serial=raw["serial"],
        sha=raw["sha"],
        built_at=raw["built_at"],
        platform=raw["platform"],
        interface=tuple(interface),
        save_format=raw["save_format"],
        files=tuple(entries),
        bad=tuple(raw["bad"]),
        format=raw["format"],
    )
    validate(m)
    return m


def read_library_facts(
    path: str, loader: Callable[[str], Any] = ctypes.CDLL
) -> tuple[tuple[int, int], int]:
    """Loads the built library and returns `(interface, save_format)`.

    `vellum_interface_version` returns `(major << 16) | minor`, and `vellum_build_info` a static
    JSON object that holds `save_format`. Neither needs `vellum_client_new` first.
    """
    lib = loader(path)
    lib.vellum_interface_version.restype = ctypes.c_uint32
    lib.vellum_interface_version.argtypes = []
    lib.vellum_build_info.restype = ctypes.c_char_p
    lib.vellum_build_info.argtypes = []
    version = int(lib.vellum_interface_version())
    info = lib.vellum_build_info()
    try:
        facts = json.loads(info)
        save_format = facts["save_format"]
    except (ValueError, KeyError, TypeError):
        raise ManifestError(
            "vellum_build_info is not a JSON object with save_format"
        ) from None
    if not _is_int(save_format):
        raise ManifestError("vellum_build_info's save_format is not a number")
    return (version >> 16, version & 0xFFFF), save_format


def read_embedded_library_facts(path: str) -> tuple[tuple[int, int], int]:
    """Read the same release facts from the linked image without loading the library."""
    image = Path(path).read_bytes()
    marker = image.find(_FACTS_MARKER)
    values = marker + len(_FACTS_MARKER)
    if (
        marker < 0
        or len(image) < values + _FACTS_VALUES.size
        or image.find(_FACTS_MARKER, values) >= 0
    ):
        raise ManifestError(f"{Path(path).name} has no unique, complete release facts")
    version, save_format = _FACTS_VALUES.unpack_from(image, values)
    return (version >> 16, version & 0xFFFF), save_format


def channel_key(channel: str, platform: str, suffix: str = ".json") -> str:
    return f"channel/{channel}/{platform}{suffix}"


def publish_to_channel(
    store: Store,
    state: ChannelState,
    channel: str,
    platform: str,
    manifest_bytes: bytes,
    signature: bytes,
    published_at: str | None = None,
    *,
    now: datetime | None = None,
) -> None:
    """Publishes a signed version to a channel that has no download pointer."""
    with state.publishing(
        channel, platform, now or datetime.now(timezone.utc)
    ) as lease:
        m = write_channel(
            store, state, lease, channel, platform, manifest_bytes, signature
        )
        state.record_publish(
            channel,
            platform,
            m.serial,
            m.sha,
            published_at or m.built_at,
            m.save_format,
            lease=lease,
        )


def write_channel(
    store: Store,
    state: ChannelState,
    lease: PublishLease,
    channel: str,
    platform: str,
    body: bytes,
    signature: bytes,
) -> Manifest:
    """Writes the pair under the lease. Only an unfinished, identical body may reuse its serial."""
    m = parse(body)
    if m.platform != platform:
        raise ManifestError(f"manifest is for {m.platform}, not {platform}")
    key = channel_key(channel, platform)
    found = store.get(key)
    history = state.read()["history"].get(channel, {}).get(platform, [])
    if history and m.serial <= history[-1]["serial"]:
        raise Refused(f"{key} already completed serial {history[-1]['serial']}")
    if found is not None:
        current = parse(found[0])
        if m.serial < current.serial or (
            m.serial == current.serial and body != found[0]
        ):
            raise Refused(
                f"{key} already holds serial {current.serial}; serial {m.serial} is not newer"
            )
        if m.save_format < current.save_format:
            raise Refused(
                f"{key} holds save format {current.save_format}; {m.sha[:12]} has "
                f"{m.save_format} and could not read its saves"
            )
    lease.check()
    if found is None or body != found[0]:
        tag = MUST_NOT_EXIST if found is None else found[1]
        try:
            store.put(key, body, "application/json", CACHE_CONTROL, if_match=tag)
        except PreconditionFailed:
            raise Refused(f"{key} changed during this publish; run it again") from None

    # Read the etag before checking ownership so a replacement's write fences this one.
    signature_key = key + ".sig"
    for _ in range(ATTEMPTS):
        previous = store.get(signature_key)
        lease.check()
        if previous is not None and previous[0] == signature:
            return m
        tag = MUST_NOT_EXIST if previous is None else previous[1]
        try:
            store.put(
                signature_key, signature, "text/plain", CACHE_CONTROL, if_match=tag
            )
        except PreconditionFailed:
            continue
        return m
    raise Refused(f"{signature_key} kept changing during this publish")
