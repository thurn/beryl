"""`upload_symbols` with a fake runner: the token travels only in the environment. And
`library_debug_file`: a publish finds the game library's own debug file or is refused.
"""

from __future__ import annotations

import struct
from pathlib import Path
from typing import Mapping, Sequence

import pytest

from vellum_tools import secrets
from vellum_tools.publish import symbols

COMMIT: str = "a" * 40
TOKEN: str = "tok-SECRET-123"
HAVE: secrets.Secrets = secrets.fake(
    {"sentry_org": "acme", "sentry_project": "vellum", "sentry_token": TOKEN}
)


class Fake:
    def __init__(self, replies: dict[str, symbols.Result] | None = None) -> None:
        self.calls: list[tuple[list[str], dict[str, str]]] = []
        self.replies: dict[str, symbols.Result] = replies or {}

    def __call__(
        self, command: Sequence[str], env: Mapping[str, str]
    ) -> symbols.Result:
        self.calls.append((list(command), dict(env)))
        for word, reply in self.replies.items():
            if word in command:
                return reply
        return symbols.Result(0)


def go(fake: Fake, have: secrets.Secrets = HAVE, cli: bool = True) -> bool:
    return symbols.upload_symbols(
        COMMIT,
        [Path("a.dSYM")],
        have,
        fake,
        lambda name: "/bin/sentry-cli" if cli else None,
        {"PATH": "/bin"},
    )


def test_token_only_in_environment() -> None:
    fake = Fake()
    assert go(fake)
    # `sentry-cli` 3 refuses `--org` before the subcommand, so it must follow the verb.
    assert [c[0][1:4] for c in fake.calls] == [
        ["releases", "new", "--org"],
        ["debug-files", "upload", "--org"],
        ["releases", "finalize", "--org"],
    ]
    for command, env in fake.calls:
        assert env["SENTRY_AUTH_TOKEN"] == TOKEN
        assert not any(TOKEN in word for word in command)
    assert "finalize" in fake.calls[-1][0] and COMMIT in fake.calls[-1][0]


def test_failure_raises_without_the_token() -> None:
    fake = Fake({"upload": symbols.Result(1, f"denied {TOKEN}")})
    with pytest.raises(symbols.SymbolsError) as e:
        go(fake)
    assert TOKEN not in str(e.value)
    assert len(fake.calls) == 2


def test_already_existing_release_passes() -> None:
    fake = Fake({"new": symbols.Result(1, "error: release already exists")})
    assert go(fake)
    assert len(fake.calls) == 3


def test_not_configured_skips(capsys: pytest.CaptureFixture[str]) -> None:
    fake = Fake()
    assert not go(fake, secrets.fake({"sentry_org": "acme"}), cli=False)
    out = capsys.readouterr().out
    assert "sentry-cli" in out and "sentry_token" in out and TOKEN not in out
    assert fake.calls == []


def test_bad_commit() -> None:
    with pytest.raises(symbols.SymbolsError):
        symbols.upload_symbols("abc", [Path("x")], HAVE, Fake())


def macho(uuid: bytes) -> bytes:
    """A 64-bit Mach-O header with one `LC_UUID` load command."""
    header = struct.pack("<IiiIIIII", symbols.MH_MAGIC_64, 0, 0, 6, 1, 24, 0, 0)
    return header + struct.pack("<II", symbols.LC_UUID, 24) + uuid


def universal(*slices: bytes) -> bytes:
    """A universal binary holding `slices`."""
    head = struct.pack(">II", symbols.FAT_MAGIC, len(slices))
    offset = len(head) + 20 * len(slices)
    table, body = b"", b""
    for data in slices:
        table += struct.pack(">iiIII", 0, 0, offset + len(body), len(data), 0)
        body += data
    return head + table + body


def test_uuids_of_thin_and_universal_binaries() -> None:
    one, two = b"\x01" * 16, b"\x02" * 16
    assert symbols.macho_uuids(macho(one)) == {one}
    assert symbols.macho_uuids(universal(macho(one), macho(two))) == {one, two}
    assert symbols.macho_uuids(b"not a binary") == set()


def write_dylib(built: Path, uuid: bytes, dsym: bytes | None) -> None:
    (built / "libvellum_game.dylib").write_bytes(macho(uuid))
    if dsym is not None:
        dwarf = built / "libvellum_game.dylib.dSYM" / "Contents" / "Resources" / "DWARF"
        dwarf.mkdir(parents=True)
        # The DWARF file keeps the name the linker gave the library.
        (dwarf / "libvellum_client.dylib").write_bytes(dsym)


def test_the_dylibs_matching_dsym_is_its_debug_file(tmp_path: Path) -> None:
    uuid = b"\x07" * 16
    write_dylib(tmp_path, uuid, macho(uuid))
    found = symbols.library_debug_file(tmp_path, "libvellum_game.dylib")
    assert found == tmp_path / "libvellum_game.dylib.dSYM"


@pytest.mark.parametrize(
    ("dsym", "words"),
    [(None, "no debug file"), (macho(b"\x08" * 16), "does not match")],
)
def test_a_missing_or_stale_dsym_is_refused(
    tmp_path: Path, dsym: bytes | None, words: str
) -> None:
    write_dylib(tmp_path, b"\x07" * 16, dsym)
    with pytest.raises(symbols.SymbolsError, match=words):
        symbols.library_debug_file(tmp_path, "libvellum_game.dylib")


def test_the_dlls_pdb_is_its_debug_file(tmp_path: Path) -> None:
    (tmp_path / "vellum_game.dll").write_bytes(b"dll")
    with pytest.raises(symbols.SymbolsError):
        symbols.library_debug_file(tmp_path, "vellum_game.dll")
    (tmp_path / "vellum_game.pdb").write_bytes(b"pdb")
    found = symbols.library_debug_file(tmp_path, "vellum_game.dll")
    assert found == tmp_path / "vellum_game.pdb"


def test_a_library_with_no_split_debug_file_is_refused(tmp_path: Path) -> None:
    (tmp_path / "libvellum_game.so").write_bytes(b"elf")
    with pytest.raises(symbols.SymbolsError):
        symbols.library_debug_file(tmp_path, "libvellum_game.so")


def test_without_a_commit_only_the_debug_files_are_uploaded() -> None:
    fake = Fake()
    assert symbols.upload_symbols(
        None, [Path("vellum")], HAVE, fake, lambda _: "/bin/sentry-cli", {}
    )
    assert [c[0][1:3] for c in fake.calls] == [["debug-files", "upload"]]
