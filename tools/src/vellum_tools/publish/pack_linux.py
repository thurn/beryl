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
import struct
import tarfile
import tempfile
from dataclasses import dataclass
from pathlib import Path

from .. import linux_cross
from ..client import release_build
from . import manifest

PLATFORM: str = "linux-x64"
TOP_DIR: str = "vellum"
_HEX40: re.Pattern[str] = re.compile(r"[0-9a-f]{40}")


class PackError(Exception):
    """Packaging or archive layout validation failed."""


_GLIBC_VERSION: re.Pattern[bytes] = re.compile(rb"GLIBC_(\d+)\.(\d+)(?:\.(\d+))?")
_SHT_GNU_VERNEED = 0x6FFFFFFE


def max_glibc_version(data: bytes) -> tuple[int, ...] | None:
    """The highest `GLIBC_x.y` symbol version that the little-endian 64-bit ELF file `data`
    requires, read from its `.gnu.version_r` (`SHT_GNU_verneed`) section, or `None` when it needs
    none. Raises `PackError` for anything that is not such a file.

    The section is a chain of `Elf64_Verneed` records (one per needed library), each with a chain
    of `Elf64_Vernaux` records (one per needed version), whose `vna_name` indexes the string table
    that the section's `sh_link` names. See `elf(5)` and the "Symbol Versioning" chapter of the
    Linux Standard Base Core Specification.
    """
    if data[:4] != b"\x7fELF" or len(data) < 64:
        raise PackError("not an ELF file")
    if data[4] != 2 or data[5] != 1:
        raise PackError("only little-endian 64-bit ELF files are supported")
    try:
        shoff: int = struct.unpack_from("<Q", data, 0x28)[0]
        shentsize: int = struct.unpack_from("<H", data, 0x3A)[0]
        shnum: int = struct.unpack_from("<H", data, 0x3C)[0]

        def section(index: int) -> tuple[int, int, int, int]:
            # `sh_type`, `sh_offset`, `sh_size`, `sh_link` of section header `index`.
            base = shoff + index * shentsize
            kind = struct.unpack_from("<I", data, base + 4)[0]
            offset, size = struct.unpack_from("<QQ", data, base + 0x18)
            link = struct.unpack_from("<I", data, base + 0x28)[0]
            return kind, offset, size, link

        newest: tuple[int, ...] | None = None
        for index in range(shnum):
            kind, offset, size, link = section(index)
            if kind != _SHT_GNU_VERNEED:
                continue
            strings = section(link)[1]
            entry = offset
            while True:
                _, count, _, aux, following = struct.unpack_from("<HHIII", data, entry)
                aux_at = entry + aux
                for _ in range(count):
                    name, next_aux = struct.unpack_from("<II", data, aux_at + 8)
                    end = data.index(b"\0", strings + name)
                    found = _GLIBC_VERSION.fullmatch(data[strings + name : end])
                    if found:
                        version = tuple(int(g) for g in found.groups() if g)
                        newest = version if newest is None else max(newest, version)
                    aux_at += next_aux
                if following == 0:
                    break
                entry += following
        return newest
    except (struct.error, ValueError) as error:
        raise PackError(f"malformed ELF file: {error}") from error


def check_glibc(label: str, data: bytes) -> None:
    """Refuses a binary that needs a newer glibc than `linux_cross.GLIBC`, which an installed host
    cannot be rebuilt to fix."""
    try:
        needed = max_glibc_version(data)
    except PackError as error:
        raise PackError(f"{label}: {error}") from error
    if needed is not None and needed > linux_cross.GLIBC:
        raise PackError(
            f"{label} needs GLIBC_{'.'.join(map(str, needed))}, newer than"
            f" GLIBC_{linux_cross.GLIBC_TEXT}: build it with `release_build`, which links"
            " against the older glibc (`just linux-setup` installs its tools)"
        )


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

    host_bytes = host_src.read_bytes()
    lib_bytes = lib_src.read_bytes()
    check_glibc("host executable", host_bytes)
    check_glibc("game library", lib_bytes)

    entries: dict[str, tuple[bytes, int]] = {
        f"{TOP_DIR}/{host_name}": (host_bytes, 0o755),
        f"{TOP_DIR}/seed/{lib_name}": (lib_bytes, 0o755),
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
