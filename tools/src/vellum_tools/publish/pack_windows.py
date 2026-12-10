"""Build the Windows self-installer and stage its version files by SHA-256."""

from __future__ import annotations

import hashlib
import json
import os
import shutil
import re
import struct
import tempfile
import zipfile
from dataclasses import dataclass
from collections.abc import Callable
from pathlib import Path
from urllib.parse import urlsplit

from .. import secrets, windows_cross
from ..client import packaging, release_build
from . import manifest
from .pack_macos import Runner, run_command

PLATFORM = "windows-x64"
INSTALLER_NAME = "VellumSetup.exe"
INSTALLED_HOST = "Vellum.exe"
TRAILER: struct.Struct = struct.Struct("<10sQQ")
TRAILER_MAGIC = b"VELLUMSEED"
SECRETS_KEYS = ("azure_endpoint", "azure_account", "azure_profile")


class PackError(Exception):
    """The release could not be packaged or verified."""


# A clean Windows 10 or 11 lacks these runtimes and the installer does not carry them, so the
# host and library link the C runtime statically (`crt-static` in `client/.cargo/config.toml`).
FORBIDDEN_IMPORT: re.Pattern[str] = re.compile(
    r"^(vcruntime|msvcp|msvcr|ucrtbase|api-ms-win-crt-)", re.IGNORECASE
)


def pe_imports(path: Path) -> list[str]:
    """DLL names in the import table of the PE file at `path`, read directly from its bytes
    (the same list `llvm-readobj --coff-imports` prints). Delay-load imports are not included.
    """
    data = path.read_bytes()
    try:
        if data[:2] != b"MZ":
            raise ValueError("no MZ header")
        pe = struct.unpack_from("<I", data, 0x3C)[0]
        if data[pe : pe + 4] != b"PE\0\0":
            raise ValueError("no PE signature")
        sections_count, _, _, _, optional_size = struct.unpack_from(
            "<HIIIH", data, pe + 6
        )
        optional = pe + 24
        magic = struct.unpack_from("<H", data, optional)[0]
        directories = optional + (112 if magic == 0x20B else 96)
        rva, _size = struct.unpack_from("<II", data, directories + 8)
        if rva == 0:
            return []
        sections = optional + optional_size
        table: list[tuple[int, ...]] = [
            struct.unpack_from("<IIII", data, sections + 40 * i + 8)
            for i in range(sections_count)
        ]

        def offset(address: int) -> int:
            for size, virtual, raw_size, raw in table:
                if virtual <= address < virtual + max(size, raw_size):
                    return address - virtual + raw
            raise ValueError(f"RVA {address:#x} is in no section")

        names: list[str] = []
        cursor = offset(rva)
        while True:
            name_rva = struct.unpack_from("<I", data, cursor + 12)[0]
            if name_rva == 0:
                break
            start = offset(name_rva)
            names.append(data[start : data.index(b"\0", start)].decode("ascii"))
            cursor += 20
        return names
    except (ValueError, struct.error) as error:
        raise PackError(f"cannot read imports of {path.name}: {error}") from error


def check_static_runtime(path: Path, imports: Callable[[Path], list[str]]) -> None:
    """Refuse a binary that imports a C runtime DLL."""
    bad = sorted({n for n in imports(path) if FORBIDDEN_IMPORT.match(n)})
    if bad:
        raise PackError(
            f"{path.name} imports the C runtime ({', '.join(bad)}); "
            "build with crt-static"
        )


@dataclass(frozen=True)
class Package:
    installer: Path
    files: tuple[str, ...]


class Signing:
    """Authenticode signer shared by library preparation and installer packaging."""

    def __init__(
        self,
        have: secrets.Secrets | None = None,
        *,
        runner: Runner = run_command,
        jar: Path | None = None,
    ) -> None:
        have = secrets.load() if have is None else have
        have.require(*SECRETS_KEYS)
        endpoint = str(have.get("azure_endpoint"))
        try:
            host = urlsplit(
                endpoint if "://" in endpoint else f"https://{endpoint}"
            ).hostname
        except ValueError:
            host = None
        if not host:
            raise PackError("azure_endpoint must specify a host")
        self.host: str = host
        self.alias: str = f"{have.get('azure_account')}/{have.get('azure_profile')}"
        self.jar: Path = windows_cross.jsign_jar() if jar is None else jar
        self.runner: Runner = runner
        if not self.jar.is_file():
            raise secrets.NotConfigured(("jsign (run just windows-setup)",))
        if runner is run_command:
            for tool in ("az", "osslsigncode", "java"):
                if shutil.which(tool) is None:
                    raise secrets.NotConfigured((tool,))

    def _run(self, command: list[str], failure: str) -> str:
        result = self.runner(command)
        if result.returncode == 127:
            raise secrets.NotConfigured((command[0],))
        if result.returncode:
            # Signer and token-provider diagnostics may contain credentials.
            raise PackError(f"{failure} (exit {result.returncode})")
        return result.stdout

    def verify(self, path: Path) -> None:
        self._run(
            ["osslsigncode", "verify", "-in", str(path)],
            f"signature verification failed for {path.name}",
        )

    def sign(self, path: Path) -> None:
        token = self._run(
            [
                "az",
                "account",
                "get-access-token",
                "--resource",
                "https://codesigning.azure.net",
                "--query",
                "accessToken",
                "-o",
                "tsv",
            ],
            "could not obtain Azure Artifact Signing token",
        ).strip()
        if not token:
            raise PackError("Azure CLI returned no Artifact Signing token")
        # jsign reads file: passwords directly. Keep the token out of argv as well as logs,
        # and close the file before Java opens it so this works on Windows.
        with tempfile.TemporaryDirectory(prefix="vellum-jsign-") as scratch:
            password = Path(scratch) / "token"
            with open(password, "x", encoding="utf-8", opener=_private_file) as stream:
                stream.write(token)
            self._run(
                [
                    "java",
                    "-jar",
                    str(self.jar),
                    "--storetype",
                    "TRUSTEDSIGNING",
                    "--keystore",
                    self.host,
                    "--storepass",
                    f"file:{password}",
                    "--alias",
                    self.alias,
                    "--alg",
                    "SHA-256",
                    "--tsaurl",
                    "http://timestamp.acs.microsoft.com",
                    "--tsmode",
                    "RFC3161",
                    str(path),
                ],
                f"jsign failed for {path.name}",
            )
        self.verify(path)

    def prepare_library(self, built: Path) -> None:
        """Sign the DLL before the caller hashes the release files and signs the manifest."""
        library = built / release_build.library_name("win32")
        with packaging.staging(library) as staged:
            shutil.copyfile(library, staged)
            self.sign(staged)


def _private_file(path: str, flags: int) -> int:
    return os.open(path, flags, 0o600)


def _sha256(path: Path) -> str:
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def _write_installer(image: Path, archive: Path, target: Path) -> None:
    length = archive.stat().st_size
    padding = -(image.stat().st_size + length + TRAILER.size) % 8
    with target.open("wb") as stream:
        with image.open("rb") as source:
            shutil.copyfileobj(source, stream)
        stream.write(bytes(padding))
        offset = stream.tell()
        with archive.open("rb") as source:
            shutil.copyfileobj(source, stream)
        stream.write(TRAILER.pack(TRAILER_MAGIC, offset, length))


def pack(
    commit: str,
    built: Path,
    manifest_bytes: bytes,
    signature: bytes,
    *,
    out_dir: Path | None = None,
    unsigned: bool = False,
    library_signed: bool = False,
    have: secrets.Secrets | None = None,
    runner: Runner = run_command,
    jar: Path | None = None,
    imports: Callable[[Path], list[str]] | None = None,
) -> Package:
    """Pack the exact supplied manifest and signature.

    Use Signing.prepare_library before hashing a signed release, then pass
    library_signed=True to preserve the bytes named by the manifest.
    """
    parsed = manifest.parse(manifest_bytes)
    if (parsed.sha, parsed.platform) != (commit, PLATFORM):
        raise PackError(
            "seed manifest does not match the requested commit and platform"
        )
    lib_name = release_build.library_name("win32")
    host = built / release_build.host_name("win32")
    if not host.is_file():
        raise PackError(f"missing host executable: {host}")
    if not any(e.path == lib_name and e.group == "base" for e in parsed.files):
        raise PackError(f"seed manifest must list {lib_name} in the base group")
    read_imports = pe_imports if imports is None else imports
    check_static_runtime(host, read_imports)
    if (built / lib_name).is_file():
        check_static_runtime(built / lib_name, read_imports)
    signing = None if unsigned else Signing(have, runner=runner, jar=jar)

    target = out_dir if out_dir is not None else built.parent / "package"
    target.mkdir(parents=True, exist_ok=True)
    installer = target / INSTALLER_NAME
    with tempfile.TemporaryDirectory(prefix=".vellum-windows-", dir=target) as scratch:
        work = Path(scratch)
        files = work / "files"
        files.mkdir()
        library = work / lib_name
        if not (built / lib_name).is_file():
            raise PackError(f"missing game library: {built / lib_name}")
        shutil.copyfile(built / lib_name, library)
        if signing is not None:
            if library_signed:
                signing.verify(library)
            else:
                signing.sign(library)
        installed = work / INSTALLED_HOST
        shutil.copyfile(host, installed)
        if signing is not None:
            signing.sign(installed)
        archive = work / "seed.zip"
        try:
            with zipfile.ZipFile(archive, "w", allowZip64=False) as seed:
                seed.comment = json.dumps({"host_sha256": _sha256(installed)}).encode(
                    "utf-8"
                )
                seed.write(installed, INSTALLED_HOST)
                seed.writestr("seed/manifest.json", manifest_bytes)
                seed.writestr("seed/manifest.sig", signature)
                for entry in parsed.files:
                    source = library if entry.path == lib_name else built / entry.path
                    _add_seed_file(seed, files, entry, source)
        except zipfile.LargeZipFile as error:
            raise PackError("seed archive exceeds ZIP32 limits") from error
        staged = work / installer.name
        _write_installer(host, archive, staged)
        if signing is not None:
            signing.sign(staged)
        target_files = target / "files"
        target_files.mkdir(exist_ok=True)
        for blob in files.iterdir():
            blob.replace(target_files / blob.name)
        staged.replace(installer)
    return Package(
        installer, tuple(sorted({f"files/{e.sha256}" for e in parsed.files}))
    )


def _add_seed_file(
    seed: zipfile.ZipFile, files: Path, entry: manifest.FileEntry, source: Path
) -> None:
    if not source.is_file():
        raise PackError(f"manifest file missing from build output: {source}")
    blob = files / entry.sha256
    if blob.exists():
        checked = source
    else:
        shutil.copyfile(source, blob)
        checked = blob
    if checked.stat().st_size != entry.size or _sha256(checked) != entry.sha256:
        raise PackError(f"{entry.path} does not match the seed manifest")
    if entry.group == "base":
        seed.write(blob, f"seed/{entry.path}")
