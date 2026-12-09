"""Packages and verifies the Linux release tarball (`vellum-<commit>-linux-x64.tar.gz`).

The archive holds a top-level `vellum/` directory with executable `vellum_desktop` and `seed/`
containing `libvellum_game.so`, the base version files, `manifest.json`, and `manifest.sig`,
matching `vellum_desktop::library::seed_anchor`.
"""

from __future__ import annotations

import gzip
import io
import os
import re
import tarfile
import tempfile
from dataclasses import dataclass
from pathlib import Path

from ..client import release_build
from . import manifest

PLATFORM: str = "linux-x64"
TOP_DIR: str = "vellum"
_HEX40: re.Pattern[str] = re.compile(r"[0-9a-f]{40}")


class PackError(Exception):
    """Packaging or archive layout validation failed."""


@dataclass(frozen=True)
class Package:
    """The Linux release tarball and the archive member paths it holds."""

    installer: Path
    files: tuple[str, ...]


def _add_dir(tar: tarfile.TarFile, arcname: str) -> None:
    info = tarfile.TarInfo(name=arcname)
    info.type = tarfile.DIRTYPE
    info.mode = 0o755
    info.uid = 0
    info.gid = 0
    info.uname = ""
    info.gname = ""
    info.mtime = 0
    tar.addfile(info)


def _add_bytes(tar: tarfile.TarFile, arcname: str, data: bytes, mode: int) -> None:
    info = tarfile.TarInfo(name=arcname)
    info.type = tarfile.REGTYPE
    info.size = len(data)
    info.mode = mode
    info.uid = 0
    info.gid = 0
    info.uname = ""
    info.gname = ""
    info.mtime = 0
    tar.addfile(info, io.BytesIO(data))


def _collect_entries(
    commit: str,
    built: Path,
    manifest_bytes: bytes,
    signature: bytes,
) -> list[tuple[str, bytes, int]]:
    """Collects `(archive_path, content, mode)` for every regular file in the tarball."""
    parsed = manifest.parse(manifest_bytes)
    if parsed.sha != commit:
        raise PackError(
            f"manifest commit {parsed.sha} does not match requested commit {commit}"
        )
    if parsed.platform != PLATFORM:
        raise PackError(
            f"manifest platform {parsed.platform!r} does not match {PLATFORM!r}"
        )

    host_name = release_build.host_name("linux")
    lib_name = release_build.library_name("linux")
    host_src = built / host_name
    lib_src = built / lib_name
    for label, path in (("host executable", host_src), ("game library", lib_src)):
        if not path.is_file():
            raise PackError(f"missing {label}: {path}")

    entries: dict[str, tuple[bytes, int]] = {
        f"{TOP_DIR}/{host_name}": (host_src.read_bytes(), 0o755),
        f"{TOP_DIR}/seed/{lib_name}": (lib_src.read_bytes(), 0o755),
        f"{TOP_DIR}/seed/manifest.json": (manifest_bytes, 0o644),
        f"{TOP_DIR}/seed/manifest.sig": (signature, 0o644),
    }

    for entry in parsed.files:
        if entry.path == lib_name or entry.group != "base":
            continue
        source = built / entry.path
        if not source.is_file():
            raise PackError(f"manifest file missing from build output: {source}")
        entries[f"{TOP_DIR}/seed/{entry.path}"] = (source.read_bytes(), 0o644)

    return [(path, *entries[path]) for path in sorted(entries)]


def _parent_dirs(file_paths: list[str]) -> list[str]:
    """Every unique directory path needed for `file_paths`, sorted shallowest first."""
    dirs: set[str] = set()
    for path in file_paths:
        parts = path.split("/")
        for i in range(1, len(parts)):
            dirs.add("/".join(parts[:i]))
    return sorted(dirs)


def validate_archive(archive: Path, expected_files: set[str]) -> None:
    """Verifies that `archive` is a valid `vellum/` tarball matching `expected_files`."""
    host_member = f"{TOP_DIR}/{release_build.host_name('linux')}"
    found_files: set[str] = set()
    saw_executable_host = False

    try:
        with tarfile.open(archive, "r:gz") as tar:
            for member in tar.getmembers():
                parts = member.name.split("/")
                if member.name.startswith("/") or ".." in parts or parts[0] != TOP_DIR:
                    raise PackError(f"unexpected archive path: {member.name}")
                if member.issym() or member.islnk():
                    raise PackError(f"archive must not contain links: {member.name}")
                if member.isfile():
                    found_files.add(member.name)
                    if member.name == host_member:
                        if member.mode & 0o111 == 0:
                            raise PackError(
                                f"host executable is not executable: {member.name}"
                            )
                        saw_executable_host = True
    except (tarfile.TarError, OSError) as error:
        raise PackError(f"invalid archive {archive}: {error}") from error

    if not saw_executable_host:
        raise PackError(f"missing host executable in archive: {host_member}")
    if found_files != expected_files:
        missing = sorted(expected_files - found_files)
        extra = sorted(found_files - expected_files)
        raise PackError(f"archive layout mismatch (missing={missing}, extra={extra})")


def pack(
    commit: str,
    built: Path,
    manifest_bytes: bytes,
    signature: bytes,
    *,
    out_dir: Path | None = None,
) -> Package:
    """Writes a deterministic `vellum-<commit>-linux-x64.tar.gz` and validates its layout."""
    if not _HEX40.fullmatch(commit):
        raise PackError(f"{commit!r} is not a 40-character lowercase hex commit")

    file_entries = _collect_entries(commit, built, manifest_bytes, signature)
    file_paths = [path for path, _, _ in file_entries]
    dirs = _parent_dirs(file_paths)

    target_dir = out_dir or (built.parent / "package")
    target_dir.mkdir(parents=True, exist_ok=True)
    tar_path = target_dir / f"vellum-{commit}-{PLATFORM}.tar.gz"

    with tempfile.NamedTemporaryFile(
        prefix=".vellum-linux-", suffix=".tar.gz", dir=target_dir, delete=False
    ) as tmp:
        tmp_path = Path(tmp.name)

    try:
        with tmp_path.open("wb") as raw_out:
            with gzip.GzipFile(
                filename="", mode="wb", fileobj=raw_out, mtime=0
            ) as gz_out:
                with tarfile.open(
                    fileobj=gz_out, mode="w", format=tarfile.PAX_FORMAT
                ) as tar:
                    for directory in dirs:
                        _add_dir(tar, directory)
                    for path, data, mode in file_entries:
                        _add_bytes(tar, path, data, mode)
        validate_archive(tmp_path, set(file_paths))
        os.replace(tmp_path, tar_path)
    finally:
        if tmp_path.exists():
            tmp_path.unlink()

    return Package(installer=tar_path, files=tuple(file_paths))
