"""Uploads a release's debug files to Sentry so a crash from it can be symbolicated.

The release build splits debug information out of the shipped binaries (`.dSYM` on macOS, `.pdb`
on Windows). This module creates a Sentry release named by the 40-hex commit, uploads those files
with `sentry-cli debug-files upload` and finalizes the release. `sentry-cli` is an external
command on `PATH`, installed by the owner when Sentry is set up: the chunked upload is not
practical with the standard library alone.

The auth token reaches the child only through the environment variable `SENTRY_AUTH_TOKEN`. It
is never on a command line and never printed, including in the child's own output.

Sentry matches a crash frame to a debug file by the binary's debug id (the Mach-O `LC_UUID`, or
the PDB's GUID and age), which the crash event lists in its `debug_meta`. A game library whose
debug file is missing, or was built separately from it, leaves every frame of a panic in it
unsymbolicated, so `library_debug_file` refuses the publish before anything is uploaded.
"""

from __future__ import annotations

import os
import re
import shutil
import struct
import subprocess
from pathlib import Path
from typing import Callable, Mapping, Sequence

from .. import secrets

KEYS: tuple[str, ...] = ("sentry_org", "sentry_project", "sentry_token")
COMMIT_PATTERN: re.Pattern[str] = re.compile(r"[0-9a-f]{40}")
# What `sentry-cli releases new` says when a retry finds the release already made.
ALREADY_PATTERN: re.Pattern[str] = re.compile(
    r"already (exists|uploaded)", re.IGNORECASE
)


class SymbolsError(Exception):
    """The upload failed, so the release must not be published. Holds no secret."""


# The magic numbers of a 64-bit Mach-O file (as read little-endian) and of a universal file (as
# read big-endian), and the load command that holds a Mach-O file's UUID.
MH_MAGIC_64: int = 0xFEEDFACF
FAT_MAGIC: int = 0xCAFEBABE
LC_UUID: int = 0x1B


def macho_uuids(data: bytes) -> set[bytes]:
    """The `LC_UUID` of each 64-bit Mach-O image in `data`, a thin or universal binary. Empty when
    `data` is not one."""
    if len(data) >= 8 and struct.unpack_from(">I", data)[0] == FAT_MAGIC:
        (count,) = struct.unpack_from(">I", data, 4)
        found: set[bytes] = set()
        for index in range(count):
            at = 8 + 20 * index
            if at + 20 > len(data):
                break
            offset, size = struct.unpack_from(">II", data, at + 8)
            found |= macho_uuids(data[offset : offset + size])
        return found
    if len(data) < 32 or struct.unpack_from("<I", data)[0] != MH_MAGIC_64:
        return set()
    (commands,) = struct.unpack_from("<I", data, 16)
    # The 64-bit header is 32 bytes long; the load commands follow it.
    at = 32
    for _ in range(commands):
        if at + 8 > len(data):
            break
        command, size = struct.unpack_from("<II", data, at)
        if command == LC_UUID and at + 24 <= len(data):
            return {data[at + 8 : at + 24]}
        if size == 0:
            break
        at += size
    return set()


def library_debug_file(built: Path, library: str) -> Path:
    """The debug file of the game library `library` in the release build folder `built`: on
    macOS its `.dSYM`, whose DWARF file must carry the library's UUID, and on Windows its `.pdb`.
    Raises `SymbolsError` when it is missing or belongs to another build, and for a platform
    whose release build splits no debug file out (Linux)."""
    binary = built / library
    if library.endswith(".dylib"):
        debug = built / f"{library}.dSYM"
        wanted = macho_uuids(binary.read_bytes())
        if not wanted:
            raise SymbolsError(f"{library} is not a 64-bit Mach-O file with a UUID")
        dwarf = debug / "Contents" / "Resources" / "DWARF"
        have: set[bytes] = set()
        if dwarf.is_dir():
            for path in sorted(dwarf.iterdir()):
                if path.is_file():
                    have |= macho_uuids(path.read_bytes())
        if not have:
            raise SymbolsError(f"the release build has no debug file for {library}")
        if not wanted <= have:
            raise SymbolsError(
                f"{debug.name} does not match {library}: UUIDs {sorted(u.hex() for u in have)}"
                f" against {sorted(u.hex() for u in wanted)}"
            )
        return debug
    if library.endswith(".dll"):
        debug = binary.with_suffix(".pdb")
        if not debug.is_file():
            raise SymbolsError(f"the release build has no debug file for {library}")
        return debug
    raise SymbolsError(f"the release build splits no debug file out of {library}")


class Result:
    """What a finished command reports."""

    def __init__(self, returncode: int, output: str = "") -> None:
        self.returncode = returncode
        self.output = output


# Runs `command` with exactly `env` as its environment. Tests replace it with a fake.
Runner = Callable[[Sequence[str], Mapping[str, str]], Result]


def run_command(command: Sequence[str], env: Mapping[str, str]) -> Result:
    done = subprocess.run(
        list(command),
        env=dict(env),
        check=False,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        errors="replace",
    )
    return Result(done.returncode, done.stdout)


def missing_pieces(
    have: secrets.Secrets, which: Callable[[str], str | None]
) -> list[str]:
    """Names what `upload_symbols` needs and lacks: the `sentry-cli` command or a Sentry key."""
    missing = have.missing(KEYS)
    if which("sentry-cli") is None:
        missing.insert(0, "sentry-cli")
    return missing


def upload_symbols(
    commit: str | None,
    debug_paths: Sequence[Path],
    have: secrets.Secrets | None = None,
    runner: Runner = run_command,
    which: Callable[[str], str | None] = shutil.which,
    base_env: Mapping[str, str] | None = None,
) -> bool:
    """Creates the release `commit`, uploads `debug_paths` and finalizes the release. Returns
    False after printing `not configured` when `sentry-cli` or a Sentry key is absent, so the
    publish goes on, and True when the symbols are uploaded. Raises `SymbolsError` when any step
    fails: a release without symbols is not published. With no `commit`, only the debug files are
    uploaded, as `just crash-check` does for the build it crashes."""
    if commit is not None and not COMMIT_PATTERN.fullmatch(commit):
        raise SymbolsError(f"{commit!r} is not a 40-hex commit")
    have = secrets.load() if have is None else have
    absent = missing_pieces(have, which)
    if absent:
        print(f"not configured: {', '.join(absent)}")
        return False
    paths = [str(p) for p in debug_paths]
    if not paths:
        raise SymbolsError("no debug files to upload")
    token = str(have.get("sentry_token"))
    env = dict(os.environ if base_env is None else base_env)
    env["SENTRY_AUTH_TOKEN"] = token
    org, project = str(have.get("sentry_org")), str(have.get("sentry_project"))
    scope = ["--org", org, "--project", project]
    # `sentry-cli` 3 takes `--org` and `--project` only after the subcommand
    # (`debug-files upload --org ...`) and refuses them after `debug-files` alone.
    steps: list[tuple[str, list[str], bool]] = [
        ("upload debug files", ["debug-files", "upload", *scope, *paths], False),
    ]
    if commit is not None:
        steps = [
            ("create the release", ["releases", "new", *scope, commit], True),
            *steps,
            ("finalize the release", ["releases", "finalize", *scope, commit], False),
        ]
    for what, args, tolerate_existing in steps:
        result = runner(["sentry-cli", *args], env)
        if result.returncode == 0:
            continue
        output = result.output.replace(token, "***")
        if tolerate_existing and ALREADY_PATTERN.search(output):
            continue
        raise SymbolsError(
            f"sentry-cli failed to {what} (exit {result.returncode}): {output.strip()[-500:]}"
        )
    print(f"uploaded {len(paths)} debug path(s) for {(commit or 'this build')[:12]}")
    return True
