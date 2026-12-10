"""The installer writer must match the Windows host's stored ZIP and trailer format."""

from __future__ import annotations

import hashlib
import io
import json
import shutil
import struct
import subprocess
import sys
import zipfile
from pathlib import Path

import pytest

from vellum_tools import secrets, windows_cross
from vellum_tools.client import release_build
from vellum_tools.publish import manifest, pack_windows

COMMIT = "a" * 40
HOST: str = release_build.host_name("win32")
LIBRARY: str = release_build.library_name("win32")
SIGNATURE = b"manifest signature"
REAL_PE_IMPORTS = pack_windows.pe_imports


@pytest.fixture(autouse=True)
def _fake_imports(monkeypatch: pytest.MonkeyPatch) -> None:
    """The test host and library are not PE files; they import only `KERNEL32.dll`."""
    monkeypatch.setattr(pack_windows, "pe_imports", lambda _path: ["KERNEL32.dll"])


def _manifest(files: dict[str, bytes], groups: dict[str, str] | None = None) -> bytes:
    groups = {} if groups is None else groups
    return manifest.to_bytes(
        manifest.build(
            serial=1,
            sha=COMMIT,
            platform="windows-x64",
            built_at="2026-12-07T00:00:00Z",
            interface=(1, 0),
            save_format=1,
            bad=[],
            files=[
                manifest.FileEntry(
                    path,
                    hashlib.sha256(data).hexdigest(),
                    len(data),
                    groups.get(path, "base"),
                )
                for path, data in files.items()
            ],
        )
    )


def _build(tmp_path: Path) -> Path:
    built = tmp_path / "built"
    built.mkdir()
    shutil.copyfile(sys.executable, built / HOST)
    (built / LIBRARY).write_bytes(b"game library")
    (built / "audio").mkdir()
    (built / "audio" / "cast.wav").write_bytes(b"sound")
    (built / "fonts").mkdir()
    (built / "fonts" / "ja.ttf").write_bytes(b"japanese font")
    return built


def _archive(image: bytes, original_host: bytes) -> zipfile.ZipFile:
    assert len(image) % 8 == 0
    marker, offset, length = struct.unpack("<10sQQ", image[-26:])
    assert marker == b"VELLUMSEED"
    assert offset + length == len(image) - 26
    assert image[: len(original_host)] == original_host
    padding = offset - len(original_host)
    assert 0 <= padding < 8
    assert image[len(original_host) : offset] == bytes(padding)
    return zipfile.ZipFile(io.BytesIO(image[offset : offset + length]))


def test_unsigned_installer(tmp_path: Path) -> None:
    built = _build(tmp_path)
    host = (built / HOST).read_bytes()
    base_files = {LIBRARY: b"game library", "audio/cast.wav": b"sound"}
    optional_files = {"fonts/ja.ttf": b"japanese font"}
    all_files = base_files | optional_files
    body = _manifest(all_files, {"fonts/ja.ttf": "font-ja"})

    def unexpected(command: list[str]) -> subprocess.CompletedProcess[str]:
        pytest.fail(f"unsigned pack invoked {command[0]}")

    result = pack_windows.pack(
        COMMIT, built, body, SIGNATURE, unsigned=True, runner=unexpected
    )
    assert result.installer.name == "VellumSetup.exe"
    expected_blobs = tuple(
        sorted(
            {f"files/{hashlib.sha256(data).hexdigest()}" for data in all_files.values()}
        )
    )
    assert result.files == expected_blobs
    with _archive(result.installer.read_bytes(), host) as archive:
        assert set(archive.namelist()) == {
            "Vellum.exe",
            "seed/manifest.json",
            "seed/manifest.sig",
            "seed/vellum_game.dll",
            "seed/audio/cast.wav",
        }
        assert archive.testzip() is None
        assert all(
            entry.compress_type == zipfile.ZIP_STORED for entry in archive.infolist()
        )
        assert archive.read("Vellum.exe") == host
        assert json.loads(archive.comment) == {
            "host_sha256": hashlib.sha256(host).hexdigest()
        }
        assert archive.read("seed/manifest.json") == body
        assert archive.read("seed/manifest.sig") == SIGNATURE
        for filename, data in base_files.items():
            assert archive.read(f"seed/{filename}") == data
        for filename, data in all_files.items():
            assert (
                result.installer.parent / "files" / hashlib.sha256(data).hexdigest()
            ).read_bytes() == data


@pytest.mark.parametrize("fail", [False, True])
def test_signing_sequence(
    tmp_path: Path, capsys: pytest.CaptureFixture[str], fail: bool
) -> None:
    built = _build(tmp_path)
    host = (built / HOST).read_bytes()
    jar: Path = tmp_path / "jsign.jar"
    jar.touch()
    have = secrets.fake(
        {
            "azure_endpoint": "https://example.codesigning.azure.net",
            "azure_account": "account",
            "azure_profile": "profile",
        }
    )
    token: str = "fake-token-for-signing"
    commands: list[tuple[str, str]] = []
    password_paths: list[Path] = []

    def runner(command: list[str]) -> subprocess.CompletedProcess[str]:
        assert token not in " ".join(command)
        tool, target = command[0], command[-1]
        commands.append((tool, Path(target).name))
        if tool == "az":
            assert command[1:] == [
                "account",
                "get-access-token",
                "--resource",
                "https://codesigning.azure.net",
                "--query",
                "accessToken",
                "-o",
                "tsv",
            ]
            return subprocess.CompletedProcess[str](command, 0, token + "\n", "")
        if tool == "java":
            password = command[8]
            assert password.startswith("file:")
            password_path = Path(password.removeprefix("file:"))
            assert password_path.read_text() == token
            password_paths.append(password_path)
            assert command[1:-1] == [
                "-jar",
                str(jar),
                "--storetype",
                "TRUSTEDSIGNING",
                "--keystore",
                "example.codesigning.azure.net",
                "--storepass",
                password,
                "--alias",
                "account/profile",
                "--alg",
                "SHA-256",
                "--tsaurl",
                "http://timestamp.acs.microsoft.com",
                "--tsmode",
                "RFC3161",
            ]
            with Path(target).open("ab") as stream:
                stream.write(b"SIGNED!!")
        else:
            assert command[1:-1] == ["verify", "-in"]
            if fail:
                return subprocess.CompletedProcess[str](command, 1, "", token)
        return subprocess.CompletedProcess[str](command, 0, "", "")

    body = _manifest({LIBRARY: b"game librarySIGNED!!", "audio/cast.wav": b"sound"})
    if fail:
        with pytest.raises(
            pack_windows.PackError, match="signature verification failed"
        ) as error:
            pack_windows.pack(
                COMMIT, built, body, SIGNATURE, have=have, runner=runner, jar=jar
            )
        assert token not in str(error.value)
        assert commands == [("az", "tsv"), ("java", LIBRARY), ("osslsigncode", LIBRARY)]
        assert not (tmp_path / "package" / "VellumSetup.exe").exists()
    else:
        result = pack_windows.pack(
            COMMIT, built, body, SIGNATURE, have=have, runner=runner, jar=jar
        )
        assert commands == [
            ("az", "tsv"),
            ("java", LIBRARY),
            ("osslsigncode", LIBRARY),
            ("az", "tsv"),
            ("java", "Vellum.exe"),
            ("osslsigncode", "Vellum.exe"),
            ("az", "tsv"),
            ("java", "VellumSetup.exe"),
            ("osslsigncode", "VellumSetup.exe"),
        ]
        with _archive(result.installer.read_bytes()[:-8], host) as archive:
            assert archive.read(f"seed/{LIBRARY}") == b"game librarySIGNED!!"
            assert archive.read("Vellum.exe") == host + b"SIGNED!!"
            assert (
                json.loads(archive.comment)["host_sha256"]
                == hashlib.sha256(host + b"SIGNED!!").hexdigest()
            )
    assert not any(path.exists() for path in password_paths)
    assert token not in "".join(capsys.readouterr())


def test_setup_checks_jsign_download(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setenv("VELLUM_CACHE", str(tmp_path))
    jar = windows_cross.jsign_jar()
    expected: bytes = b"pinned jsign jar"
    monkeypatch.setattr(
        windows_cross, "JSIGN_SHA256", hashlib.sha256(expected).hexdigest()
    )
    downloads: list[str] = []

    def download(url: str, dest: Path) -> None:
        downloads.append(url)
        dest.write_bytes(b"bad" if len(downloads) == 1 else expected)

    monkeypatch.setattr(windows_cross.urllib.request, "urlretrieve", download)
    assert windows_cross.setup_jsign() == 1
    assert not jar.exists()
    assert windows_cross.setup_jsign() == 0
    assert jar.read_bytes() == expected
    assert windows_cross.setup_jsign() == 0
    assert (
        downloads
        == [f"{windows_cross.JSIGN_RELEASE}/{windows_cross.JSIGN_VERSION}/{jar.name}"]
        * 2
    )


def _pe(imports: list[str]) -> bytes:
    """A minimal PE32+ image whose one section holds an import table naming `imports`."""
    rva, raw = 0x1000, 0x200
    names = b"".join(n.encode() + b"\0" for n in imports)
    table = bytearray(20 * (len(imports) + 1))
    cursor = rva + len(table)
    for i, name in enumerate(imports):
        struct.pack_into("<I", table, 20 * i + 12, cursor)
        cursor += len(name) + 1
    body = bytes(table) + names
    optional = bytearray(112 + 16 * 8)
    struct.pack_into("<H", optional, 0, 0x20B)
    struct.pack_into("<II", optional, 112 + 8, rva, len(table))
    header = bytearray(0x40)
    header[:2] = b"MZ"
    struct.pack_into("<I", header, 0x3C, 0x40)
    coff = struct.pack("<HHIIIHH", 0x8664, 1, 0, 0, 0, len(optional), 0)
    section = struct.pack(
        "<8sIIIIIIHHI", b".idata", len(body), rva, len(body), raw, 0, 0, 0, 0, 0
    )
    image = bytes(header) + b"PE\0\0" + coff + bytes(optional) + section
    return image.ljust(raw, b"\0") + body


def test_pe_imports_reads_dll_names(tmp_path: Path) -> None:
    file = tmp_path / "x.exe"
    file.write_bytes(_pe(["KERNEL32.dll", "VCRUNTIME140.dll"]))
    assert REAL_PE_IMPORTS(file) == ["KERNEL32.dll", "VCRUNTIME140.dll"]


@pytest.mark.parametrize(
    "dll", ["VCRUNTIME140.dll", "MSVCP140.dll", "api-ms-win-crt-runtime-l1-1-0.dll"]
)
@pytest.mark.parametrize("which", [HOST, LIBRARY])
def test_pack_refuses_c_runtime_imports(tmp_path: Path, dll: str, which: str) -> None:
    built = _build(tmp_path)
    body = _manifest({LIBRARY: b"game library"})
    seen = {HOST: ["KERNEL32.dll"], LIBRARY: ["KERNEL32.dll"]}
    seen[which] = ["KERNEL32.dll", dll]
    with pytest.raises(pack_windows.PackError, match=dll):
        pack_windows.pack(
            COMMIT,
            built,
            body,
            SIGNATURE,
            unsigned=True,
            imports=lambda path: seen[path.name],
        )
