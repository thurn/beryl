"""Tests for `pack_macos`: layout, Info.plist keys, signing/notarization/stapling/verification
order with a fake runner, rejection handling without leaking credentials, and a real ad-hoc
package verified by `codesign --verify --deep --strict` on macOS."""

from __future__ import annotations

import hashlib
import json
import plistlib
import shutil
import subprocess
import sys
import zipfile
from datetime import datetime, timezone
from pathlib import Path

import pytest

from vellum_tools import secrets
from vellum_tools.client import release_build
from vellum_tools.publish import manifest, minisign, nightly, pack_macos
from vellum_tools.publish.manifest import FileEntry
from vellum_tools.publish.store import MemoryStore
from vellum_tools.publish.versions import Signer

COMMIT = "a" * 40
NOW = datetime(2026, 12, 3, 2, 5, tzinfo=timezone.utc)
IDENTITY = "Developer ID Application: Test Secret Identity (TEAM123456)"
PROFILE = "vellum-secret-notary-profile"
SIGNATURE = b"untrusted comment: test\nRWtest\ntrusted comment: test\nRWsig\n"


def _make_built(
    tmp_path: Path,
    *,
    host_bytes: bytes = b"host-binary",
    lib_bytes: bytes = b"lib-binary",
) -> tuple[Path, bytes, Path]:
    built = tmp_path / "built"
    built.mkdir()
    host = built / release_build.host_name("darwin")
    lib = built / release_build.library_name("darwin")
    cards = built / "data" / "card-store.tsv"
    audio_file = built / "data" / "audio" / "a.m4a"
    cards.parent.mkdir(parents=True, exist_ok=True)
    audio_file.parent.mkdir(parents=True, exist_ok=True)
    host.write_bytes(host_bytes)
    lib.write_bytes(lib_bytes)
    cards.write_bytes(b"cards-data")
    audio_file.write_bytes(b"audio-data")

    entries = []
    for rel, content in (
        (release_build.library_name("darwin"), lib_bytes),
        ("data/audio/a.m4a", b"audio-data"),
        ("data/card-store.tsv", b"cards-data"),
    ):
        entries.append(
            FileEntry(rel, hashlib.sha256(content).hexdigest(), len(content))
        )
    m = manifest.build(
        serial=7,
        sha=COMMIT,
        built_at="2026-12-03T02:05:00Z",
        platform="macos-arm64",
        interface=(3, 1),
        save_format=16,
        files=entries,
        bad=[],
    )
    icon = tmp_path / "icon.icns"
    icon.write_bytes(b"icns-bytes")
    return built, manifest.to_bytes(m), icon


def _done(
    command: list[str], code: int, out: str = "", err: str = ""
) -> subprocess.CompletedProcess[str]:
    return subprocess.CompletedProcess(command, code, out, err)


class FakeRunner:
    """Records every command and lets a test fail a matching command or reject notarization."""

    def __init__(
        self,
        *,
        fail_when: tuple[str, ...] | None = None,
        reject_notary: bool = False,
    ) -> None:
        self.commands: list[list[str]] = []
        self.zip_members: list[dict[str, bytes]] = []
        self.fail_when = fail_when
        self.reject_notary = reject_notary

    def __call__(self, command: list[str]) -> subprocess.CompletedProcess[str]:
        self.commands.append(list(command))
        if command[0] == "/usr/bin/codesign" and "--sign" in command:
            target = Path(command[-1])
            if target.name == "libvellum_game.dylib":
                target.write_bytes(target.read_bytes() + b"-signed")
        if command[:2] == ["/usr/bin/hdiutil", "create"]:
            Path(command[-1]).write_bytes(b"fake-dmg")
        if command[:3] == ["/usr/bin/xcrun", "notarytool", "submit"]:
            artifact = Path(command[3])
            if artifact.suffix == ".zip" and artifact.is_file():
                with zipfile.ZipFile(artifact) as zf:
                    self.zip_members.append(
                        {name: zf.read(name) for name in zf.namelist()}
                    )
            if self.reject_notary:
                payload = json.dumps({"id": "sub-1234", "status": "Invalid"})
                return subprocess.CompletedProcess(command, 0, payload, "")
            payload = json.dumps({"id": "sub-ok", "status": "Accepted"})
            return subprocess.CompletedProcess(command, 0, payload, "")
        if command[:3] == ["/usr/bin/xcrun", "notarytool", "log"]:
            return subprocess.CompletedProcess(
                command,
                0,
                json.dumps(
                    {
                        "status": "Invalid",
                        "issues": [
                            {"message": f"hardened runtime missing (profile {PROFILE})"}
                        ],
                    }
                ),
                "",
            )
        if self.fail_when and all(part in command for part in self.fail_when):
            return _done(command, 1, "", "verification failed")
        return _done(command, 0)


def _command_summary(cmd: list[str]) -> str:
    tool = Path(cmd[0]).name
    if tool == "codesign":
        action = "verify" if "--verify" in cmd else "sign"
        return f"codesign:{action}:{Path(cmd[-1]).name}"
    if tool == "hdiutil":
        return f"hdiutil:create:{Path(cmd[-1]).name}"
    if tool == "xcrun":
        sub = cmd[1]
        verb = cmd[2]
        target = Path(cmd[3]).name
        return f"{sub}:{verb}:{target}"
    if tool == "spctl":
        kind = cmd[cmd.index("--type") + 1]
        return f"spctl:{kind}:{Path(cmd[-1]).name}"
    return tool


def test_real_mode_layout_plist_and_command_order(tmp_path: Path) -> None:
    built, body, icon = _make_built(tmp_path)
    runner = FakeRunner()
    have = secrets.fake({"apple_identity": IDENTITY, "apple_notary_profile": PROFILE})

    pkg = pack_macos.pack(
        COMMIT,
        built,
        body,
        SIGNATURE,
        out_dir=tmp_path / "pkg",
        have=have,
        runner=runner,
        icon=icon,
        clock=lambda: NOW,
    )

    assert pkg.installer == tmp_path / "pkg" / f"Vellum-{COMMIT[:12]}.dmg"
    assert pkg.app == tmp_path / "pkg" / "Vellum.app"
    assert (pkg.app / "Contents" / "MacOS" / "Vellum").read_bytes() == b"host-binary"
    assert (
        pkg.app / "Contents" / "Frameworks" / "libvellum_game.dylib"
    ).read_bytes() == b"lib-binary-signed"
    assert (built / "libvellum_game.dylib").read_bytes() == b"lib-binary"
    assert (
        pkg.app / "Contents" / "Resources" / "icon.icns"
    ).read_bytes() == b"icns-bytes"
    seed = pkg.app / "Contents" / "Resources" / "seed"
    assert (seed / "manifest.json").read_bytes() == body
    assert (seed / "manifest.sig").read_bytes() == SIGNATURE
    assert (seed / "data" / "card-store.tsv").read_bytes() == b"cards-data"
    assert (seed / "data" / "audio" / "a.m4a").read_bytes() == b"audio-data"
    assert not (seed / "libvellum_game.dylib").exists()
    assert "Contents/Frameworks/libvellum_game.dylib" in pkg.files
    assert "Contents/Resources/seed/manifest.json" in pkg.files

    plist = plistlib.loads((pkg.app / "Contents" / "Info.plist").read_bytes())
    assert plist["CFBundleIdentifier"] == "com.playvellum"
    assert plist["CFBundleExecutable"] == "Vellum"
    assert plist["CFBundleName"] == "Vellum"
    assert plist["CFBundleVersion"] == "26.1203.0205"
    assert plist["CFBundleShortVersionString"] == "26.1203.0205"
    assert plist["VellumCommit"] == COMMIT
    assert plist["LSMinimumSystemVersion"] == "13.0"
    assert plist["LSApplicationCategoryType"] == "public.app-category.card-games"
    assert plist["LSSupportsGameMode"] is True
    assert plist["NSHighResolutionCapable"] is True

    dmg_name = f"Vellum-{COMMIT[:12]}.dmg"
    image_command = next(c for c in runner.commands if c[0] == "/usr/bin/hdiutil")
    assert image_command[image_command.index("-size") + 1] == "65m"
    assert [_command_summary(c) for c in runner.commands] == [
        "codesign:sign:libvellum_game.dylib",
        "codesign:verify:libvellum_game.dylib",
        "codesign:sign:Vellum",
        "codesign:verify:Vellum",
        "codesign:sign:Vellum.app",
        "codesign:verify:Vellum.app",
        f"hdiutil:create:{dmg_name}",
        f"codesign:sign:{dmg_name}",
        f"codesign:verify:{dmg_name}",
        f"notarytool:submit:{dmg_name}",
        "stapler:staple:Vellum.app",
        "stapler:validate:Vellum.app",
        f"stapler:staple:{dmg_name}",
        f"stapler:validate:{dmg_name}",
        "spctl:execute:Vellum.app",
        f"spctl:open:{dmg_name}",
        "notarytool:submit:libvellum_game.dylib.zip",
    ]
    # Library, host and app are signed with hardened runtime and timestamp.
    for sign_cmd in (runner.commands[0], runner.commands[2], runner.commands[4]):
        assert "--options" in sign_cmd and "runtime" in sign_cmd
        assert "--timestamp" in sign_cmd
        assert IDENTITY in sign_cmd
    # The nightly library zip submitted to notarytool holds the signed dylib.
    assert runner.zip_members == [{"libvellum_game.dylib": b"lib-binary-signed"}]


def test_failed_library_verification_preserves_build_output(tmp_path: Path) -> None:
    built, _, _ = _make_built(tmp_path)
    runner = FakeRunner(fail_when=("--verify",))

    with pytest.raises(pack_macos.PackError, match="verification failed"):
        pack_macos.prepare_library(built, identity=IDENTITY, runner=runner)

    assert [_command_summary(c) for c in runner.commands] == [
        "codesign:sign:libvellum_game.dylib",
        "codesign:verify:libvellum_game.dylib",
    ]
    assert (built / "libvellum_game.dylib").read_bytes() == b"lib-binary"


def test_adhoc_mode_uses_timestamp_none_and_skips_notarization_and_spctl(
    tmp_path: Path,
) -> None:
    built, body, icon = _make_built(tmp_path)
    runner = FakeRunner()
    pkg = pack_macos.pack(
        COMMIT,
        built,
        body,
        SIGNATURE,
        out_dir=tmp_path / "pkg",
        identity="-",
        runner=runner,
        icon=icon,
        clock=lambda: NOW,
    )
    assert pkg.installer.is_file()
    sign_commands = [
        c for c in runner.commands if Path(c[0]).name == "codesign" and "--sign" in c
    ]
    assert len(sign_commands) == 4
    for cmd in sign_commands:
        assert "--timestamp=none" in cmd
        assert "--timestamp" not in cmd
        # Library validation would refuse the ad-hoc library in the ad-hoc host.
        assert "runtime" not in cmd
    tools = {Path(c[0]).name for c in runner.commands}
    assert "xcrun" not in tools
    assert "spctl" not in tools


@pytest.mark.parametrize(
    "fail_when",
    [
        ("--verify", "--deep", "--strict"),
        ("spctl",),
        ("--type", "execute"),
        ("--type", "open", "--context", "context:primary-signature"),
        ("stapler", "validate"),
    ],
)
def test_failed_verification_fails_the_publish(
    tmp_path: Path, fail_when: tuple[str, ...]
) -> None:
    built, body, icon = _make_built(tmp_path)
    # Match full executable path when `fail_when` names `spctl`.
    matcher = ("/usr/sbin/spctl",) if fail_when == ("spctl",) else fail_when
    runner = FakeRunner(fail_when=matcher)
    have = secrets.fake({"apple_identity": IDENTITY, "apple_notary_profile": PROFILE})
    with pytest.raises(pack_macos.PackError):
        pack_macos.pack(
            COMMIT,
            built,
            body,
            SIGNATURE,
            out_dir=tmp_path / "pkg",
            have=have,
            runner=runner,
            icon=icon,
            clock=lambda: NOW,
        )


def test_notarization_rejection_prints_log_and_scrubs_credentials(
    tmp_path: Path,
) -> None:
    built, body, icon = _make_built(tmp_path)
    runner = FakeRunner(reject_notary=True)
    printed: list[str] = []
    have = secrets.fake({"apple_identity": IDENTITY, "apple_notary_profile": PROFILE})
    with pytest.raises(pack_macos.PackError) as exc_info:
        pack_macos.pack(
            COMMIT,
            built,
            body,
            SIGNATURE,
            out_dir=tmp_path / "pkg",
            have=have,
            runner=runner,
            icon=icon,
            clock=lambda: NOW,
            out=printed.append,
        )
    assert any(
        c[:4] == ["/usr/bin/xcrun", "notarytool", "log", "sub-1234"]
        for c in runner.commands
    )
    combined = "\n".join(printed) + "\n" + str(exc_info.value)
    assert "hardened runtime missing" in combined
    assert PROFILE not in combined
    assert IDENTITY not in combined


def test_missing_secrets_raises_not_configured(tmp_path: Path) -> None:
    built, body, icon = _make_built(tmp_path)
    with pytest.raises(secrets.NotConfigured, match="apple_identity"):
        pack_macos.pack(
            COMMIT,
            built,
            body,
            SIGNATURE,
            out_dir=tmp_path / "pkg",
            have=secrets.fake({}),
            runner=FakeRunner(),
            icon=icon,
        )


def test_nightly_refuses_adhoc_identity_without_dry_run(tmp_path: Path) -> None:
    built, _, _ = _make_built(tmp_path)

    class StubRunner:
        def __call__(
            self, command: list[str], cwd: Path
        ) -> subprocess.CompletedProcess[str]:
            out = COMMIT if command[:2] == ["git", "rev-parse"] else ""
            return _done(command, 0, out)

    def stub_build(
        commit: str, tree: Path, out: Path, source: Path = built
    ) -> dict[str, dict[str, int | str]]:
        shutil.copytree(source, out)
        return {
            name: {"raw": 10, "gzip": 10, "group": "base"}
            for name in ("libvellum_game.dylib", "vellum_desktop")
        }

    n = nightly.Nightly(
        "macos-arm64",
        tmp_path / "cache",
        runner=StubRunner(),
        build=stub_build,
        facts=lambda _: ((3, 1), 16),
        clock=lambda: NOW,
        repo=tmp_path,
        out=lambda _: None,
    )
    have = secrets.fake({"apple_identity": "-", "apple_notary_profile": PROFILE})
    key = minisign.SecretKey(b"\x01" * 8, b"\x02" * 32)
    with pytest.raises(nightly.Stop, match="ad-hoc"):
        nightly.publish(n, MemoryStore(), Signer(key), have, COMMIT, False)


NOT_MACOS: bool = sys.platform != "darwin"


@pytest.mark.skipif(NOT_MACOS, reason="macOS only")
def test_adhoc_package_passes_real_codesign_verify_on_macos(tmp_path: Path) -> None:
    true_bytes = Path("/usr/bin/true").read_bytes()
    built, body, _ = _make_built(tmp_path, host_bytes=true_bytes, lib_bytes=true_bytes)
    # Copy executable permission bits so Mach-O binaries are executable.
    (built / release_build.host_name("darwin")).chmod(0o755)
    (built / release_build.library_name("darwin")).chmod(0o755)

    pkg = pack_macos.pack(
        COMMIT,
        built,
        body,
        SIGNATURE,
        out_dir=tmp_path / "pkg",
        identity="-",
        clock=lambda: NOW,
    )

    assert pkg.app.is_dir()
    assert pkg.installer.is_file()
    verify_app = subprocess.run(
        ["/usr/bin/codesign", "--verify", "--deep", "--strict", str(pkg.app)],
        check=False,
        capture_output=True,
        text=True,
    )
    assert verify_app.returncode == 0, verify_app.stderr
    verify_dmg = subprocess.run(
        ["/usr/bin/codesign", "--verify", "--deep", "--strict", str(pkg.installer)],
        check=False,
        capture_output=True,
        text=True,
    )
    assert verify_dmg.returncode == 0, verify_dmg.stderr


def test_seed_carries_base_only_when_optional_groups_are_in_manifest(
    tmp_path: Path,
) -> None:
    built, _, icon = _make_built(tmp_path)
    ja_table = built / "data" / "cards-ja.bin"
    ja_font = built / "data" / "fonts" / "ja" / "NotoSansJP-VF.ttf"
    ja_font.parent.mkdir(parents=True, exist_ok=True)
    ja_table.write_bytes(b"ja-table")
    ja_font.write_bytes(b"ja-font")

    entries = [
        FileEntry(
            release_build.library_name("darwin"),
            hashlib.sha256(b"lib-binary").hexdigest(),
            len(b"lib-binary"),
            group="base",
        ),
        FileEntry(
            "data/audio/a.m4a",
            hashlib.sha256(b"audio-data").hexdigest(),
            len(b"audio-data"),
            group="base",
        ),
        FileEntry(
            "data/card-store.tsv",
            hashlib.sha256(b"cards-data").hexdigest(),
            len(b"cards-data"),
            group="base",
        ),
        FileEntry(
            "data/cards-ja.bin",
            hashlib.sha256(b"ja-table").hexdigest(),
            len(b"ja-table"),
            group="cards-ja",
        ),
        FileEntry(
            "data/fonts/ja/NotoSansJP-VF.ttf",
            hashlib.sha256(b"ja-font").hexdigest(),
            len(b"ja-font"),
            group="font-ja",
        ),
    ]
    body = manifest.to_bytes(
        manifest.build(
            serial=7,
            sha=COMMIT,
            built_at="2026-12-03T02:05:00Z",
            platform="macos-arm64",
            interface=(3, 1),
            save_format=16,
            files=entries,
            bad=[],
        )
    )
    pkg = pack_macos.pack(
        COMMIT,
        built,
        body,
        SIGNATURE,
        out_dir=tmp_path / "pkg",
        have=secrets.fake(
            {"apple_identity": IDENTITY, "apple_notary_profile": PROFILE}
        ),
        runner=FakeRunner(),
        icon=icon,
        clock=lambda: NOW,
    )
    seed = pkg.app / "Contents" / "Resources" / "seed"
    assert (seed / "manifest.json").read_bytes() == body
    assert (seed / "data" / "card-store.tsv").is_file()
    assert (seed / "data" / "audio" / "a.m4a").is_file()
    assert not (seed / "data" / "cards-ja.bin").exists()
    assert not (seed / "data" / "fonts" / "ja" / "NotoSansJP-VF.ttf").exists()
