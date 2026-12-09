"""The Windows cross-build's packaging and its missing-tools message."""

from __future__ import annotations

import json
import shutil
import subprocess
import tomllib
import zipfile
from pathlib import Path

import pytest

from vellum_tools import windows_cross
from vellum_tools.client import pack, packaging
from vellum_tools.ignite import client as client_adapter
from vellum_tools.ignite import client_windows


def test_the_zip_holds_the_binary_and_audio(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    audio = tmp_path / "audio-out"
    audio.mkdir()
    (audio / "click.ogg").write_bytes(b"x")
    monkeypatch.setattr(packaging.audio, "OUTPUT", audio)
    binary = tmp_path / "vellum.exe"
    binary.write_bytes(b"MZ")
    folder = tmp_path / "out" / "Vellum"
    folder.parent.mkdir()

    packaging.package_windows(folder, binary)

    assert (folder / "vellum.exe").is_file()
    with zipfile.ZipFile(folder.with_name("Vellum.zip")) as archive:
        assert {"Vellum/vellum.exe", "Vellum/audio/click.ogg"} <= set(
            archive.namelist()
        )


def test_missing_tools_name_the_setup_command(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(windows_cross, "have_target", lambda: True)
    monkeypatch.setattr(windows_cross, "have_xwin", lambda: False)
    monkeypatch.setattr(windows_cross, "llvm_bin", lambda: None)

    message = windows_cross.missing()

    assert message is not None and "just windows-setup" in message
    assert "cargo-xwin" in message


@pytest.mark.parametrize(
    "extra_flags",
    [pytest.param([], id="msvc"), pytest.param(["-U_MSC_VER"], id="enum-with-avx2")],
)
def test_shim_compiles_avx2_shuffle(
    extra_flags: list[str], tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    clang = shutil.which("clang")
    if clang is None:
        pytest.skip("Clang is needed to compile the Windows shim probe")

    # Without _MSC_VER, Clang 18 exposes the enum even with AVX2, as Clang 20 does.
    monkeypatch.setattr(windows_cross, "tools_dir", lambda: tmp_path / "bin")
    shim = windows_cross.write_shim()
    source = tmp_path / "shuffle.cpp"
    source.write_text(
        "#include <immintrin.h>\n"
        "__m256i shuffle(__m256i value) {\n"
        "    return _mm256_shuffle_epi32(value, (_MM_PERM_ENUM)_MM_SHUFFLE(3, 2, 0, 3));\n"
        "}\n"
    )
    result = subprocess.run(
        [
            clang,
            "--driver-mode=cl",
            f"--target={windows_cross.TARGET}",
            "/arch:AVX2",
            "/std:c++20",
            "/clang:-ffreestanding",
            "-Xclang",
            "-fno-cxx-modules",
            f"/FI{shim}",
            "/Zs",
            *extra_flags,
            str(source),
        ],
        capture_output=True,
        text=True,
        check=False,
    )
    assert result.returncode == 0, result.stderr


def test_versioned_only_tools_are_linked_under_plain_names(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    system_bin = tmp_path / "bin"
    system_bin.mkdir()
    for name in ("clang", "lld-link-18", "llvm-lib-18"):
        tool = system_bin / name
        tool.write_text("")
        tool.chmod(0o755)
    monkeypatch.setenv("PATH", str(system_bin))
    monkeypatch.setattr(windows_cross, "tools_dir", lambda: tmp_path / "links")

    assert windows_cross.link_system_tools()

    links = tmp_path / "links"
    assert (links / "clang-cl").resolve() == (system_bin / "clang").resolve()
    assert (links / "lld-link").resolve() == (system_bin / "lld-link-18").resolve()


def test_check_build_disables_debuginfo_and_opt_without_affecting_release() -> None:
    check_cmd = windows_cross.build_command(
        release=False,
        target_dir=Path("target/windows-build"),
        config=windows_cross.CHECK_PROFILE_CONFIG,
    )
    assert "profile.dev.debug=0" in check_cmd
    assert 'profile.dev.package."*".opt-level=0' in check_cmd
    assert "profile.dev.package.ctt-astcenc.opt-level=0" in check_cmd
    assert "profile.dev.package.vellum_card_store.opt-level=1" in check_cmd

    release_cmd = windows_cross.build_command(release=True)
    assert "--release" in release_cmd
    assert "--config" not in release_cmd


def test_client_windows_build_uses_dedicated_product_and_narrow_inputs(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    manifest_path = Path(__file__).resolve().parents[2] / "ignite/checks/client.toml"
    loaded = tomllib.loads(manifest_path.read_text())

    product = loaded["product"]["client-windows-build"]
    assert product["compiles"] is True
    assert product["dir"] == "client"
    assert product["outputs"] == ["client/target/windows-build"]
    assert str(product["build"]).endswith("client_windows client-windows-build build")
    product_inputs = product["inputs"]
    assert isinstance(product_inputs, list)
    assert "crate-lib:vellum_client" in product_inputs
    assert "engine/crates/**" not in product_inputs
    assert "engine/cards/**" not in product_inputs
    assert "tools/src/vellum_tools/ignite/client.py" not in product_inputs

    family = loaded["family"]["client-windows-build"]
    assert family["needs"] == ["python-env", "client-windows-build"]
    assert family["list_needs"] == ["python-env"]
    family_inputs = family["inputs"]
    assert isinstance(family_inputs, list)
    assert "crate-lib:vellum_client" in family_inputs
    assert "engine/crates/**" not in family_inputs
    assert "engine/cards/**" not in family_inputs
    assert "tools/src/vellum_tools/card.py" not in family_inputs

    test_family = loaded["family"]["client-windows-test"]
    test_inputs = test_family["inputs"]
    assert isinstance(test_inputs, list)
    assert "engine/Cargo.lock" not in test_inputs
    assert "data/card-store.tsv" not in test_inputs
    assert "tools/src/vellum_tools/card.py" not in test_inputs
    assert "data/card-store.tsv" in test_family["digest_inputs"]
    assert "client/crates/**" in test_family["digest_inputs"]
    assert "client/Cargo.lock" in test_family["digest_inputs"]

    seen: list[tuple[list[str], object]] = []

    def fake_run(
        command: list[str], **options: object
    ) -> subprocess.CompletedProcess[str]:
        seen.append((command, options.get("cwd")))
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(windows_cross, "missing", lambda: None)
    monkeypatch.setattr(windows_cross, "environment", lambda: {})
    monkeypatch.setattr(subprocess, "run", fake_run)
    assert client_windows.main(["client-windows-build", "build"]) == 0
    assert seen == [
        (client_windows.command(client_adapter.WORKSPACE), client_adapter.WORKSPACE)
    ]


@pytest.mark.parametrize(
    ("version", "compatible"),
    [
        ("wine-10.0", False),
        ("wine-11.15 (Staging)", False),
        ("wine-11.16 (Staging)", True),
        ("wine-11.23 (Staging)", True),
    ],
)
def test_system_wine_must_support_windows_unix_sockets(
    version: str, compatible: bool, monkeypatch: pytest.MonkeyPatch
) -> None:
    wine: str = "/usr/bin/wine"
    monkeypatch.setattr(windows_cross.shutil, "which", lambda _: wine)

    def fake_run(
        command: list[str], **_options: object
    ) -> subprocess.CompletedProcess[str]:
        assert command == [wine, "--version"]
        return subprocess.CompletedProcess(command, 0, version)

    monkeypatch.setattr(subprocess, "run", fake_run)
    assert windows_cross.system_wine() == (Path(wine) if compatible else None)


def test_macos_wine_is_a_pinned_staging_build_that_supports_unix_sockets() -> None:
    version = tuple(int(part) for part in windows_cross.WINE_VERSION.split("."))
    assert version >= (11, 16)
    assert windows_cross.WINE_MACOS_ARCHIVE == (
        f"wine-staging-{windows_cross.WINE_VERSION}-macos-x64.tar.xz"
    )
    assert len(windows_cross.WINE_MACOS_SHA256) == 64


def test_macos_setup_downloads_the_pinned_wine_into_the_app_bundle(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(windows_cross.sys, "platform", "darwin")
    monkeypatch.setattr(windows_cross.platform, "machine", lambda: "arm64")
    monkeypatch.setattr(windows_cross, "have_rosetta", lambda: True)
    monkeypatch.setattr(windows_cross.paths, "cache_root", lambda: tmp_path)
    assert windows_cross.wine_home() == (
        tmp_path
        / "wine"
        / windows_cross.WINE_VERSION
        / "Contents"
        / "Resources"
        / "wine"
    )
    assert windows_cross.wine_download() == (
        f"{windows_cross.WINE_MACOS_RELEASE}/{windows_cross.WINE_VERSION}/"
        f"{windows_cross.WINE_MACOS_ARCHIVE}",
        windows_cross.WINE_MACOS_SHA256,
    )


def test_macos_setup_without_rosetta_prints_the_install_command(
    monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(windows_cross.sys, "platform", "darwin")
    monkeypatch.setattr(windows_cross, "have_rosetta", lambda: False)
    assert windows_cross.wine_download() is None
    assert windows_cross.ROSETTA_COMMAND in capsys.readouterr().err


def test_linux_wine_download_is_the_kron4ek_build(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    monkeypatch.setattr(windows_cross.sys, "platform", "linux")
    monkeypatch.setattr(windows_cross.platform, "machine", lambda: "x86_64")
    download = windows_cross.wine_download()
    assert download is not None
    assert download[1] == windows_cross.WINE_SHA256
    assert "Kron4ek" in download[0]


def test_windows_test_runs_the_requested_crates_under_wine(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    prefix: Path = tmp_path / "prefix"
    prefix.mkdir()
    (prefix / "system.reg").touch()
    wine: Path = tmp_path / "bin" / "wine"
    monkeypatch.setattr(windows_cross, "missing", lambda: None)
    monkeypatch.setattr(windows_cross, "environment", lambda: {"PATH": "tools"})
    monkeypatch.setattr(windows_cross, "wine_executable", lambda: wine)
    monkeypatch.setattr(windows_cross, "wine_prefix", lambda: prefix)
    monkeypatch.delenv("IGNITE_RESULTS", raising=False)
    assert client_windows.main(["client-windows-test", "list"]) == 0
    listed_checks = [json.loads(line) for line in capsys.readouterr().out.splitlines()]
    assert {item["check"] for item in listed_checks} == {
        f"client-windows-test:{crate}" for crate in client_windows.TEST_CRATES
    }
    assert all(
        item["digest"] == item["check"].split(":", 1)[1] for item in listed_checks
    )
    by_check = {item["check"]: item["inputs"] for item in listed_checks}
    assert "engine/Cargo.lock" in by_check["client-windows-test:vellum_net"]
    assert "data/card-store.tsv" not in by_check["client-windows-test:vellum_net"]
    assert "data/card-store.tsv" not in by_check["client-windows-test:vellum_desktop"]
    for crate in ("vellum_client", "vellum_host", "vellum_telemetry"):
        assert "data/card-store.tsv" in by_check[f"client-windows-test:{crate}"]
    assert (
        "data/client/profiles/**"
        not in by_check["client-windows-test:vellum_telemetry"]
    )
    assert "client/test_data.rs" in by_check["client-windows-test:vellum_client"]
    assert "client/test_profiles.rs" in by_check["client-windows-test:vellum_host"]
    assert "client/test_scans.rs" in by_check["client-windows-test:vellum_host"]
    assert (
        "client/crates/vellum_client/include/vellum_client.h"
        in by_check["client-windows-test:vellum_desktop"]
    )

    assert "crate-lib:vellum_record" in by_check["client-windows-test:vellum_client"]

    workspace: Path = client_adapter.WORKSPACE
    seen: list[tuple[str, object]] = []
    recorded: Path = tmp_path / "recordings.bin"
    windows_path: str = r"Z:\tmp\recordings.bin"

    def fake_record(binary: Path) -> Path:
        assert binary == workspace / "target" / "debug" / "record"
        return recorded

    monkeypatch.setattr(pack, "record", fake_record)

    def fake_run(
        command: list[str], *, env: dict[str, str], **options: object
    ) -> subprocess.CompletedProcess[str]:
        if command[0] == str(wine):
            assert command == [str(wine), "winepath", "-w", str(recorded)]
            return subprocess.CompletedProcess(command, 0, f"{windows_path}\n")
        assert command[:3] == ["cargo", "xwin", "test"]
        assert command[command.index("--target") + 1] == windows_cross.TARGET
        assert command[command.index("--target-dir") + 1] == str(
            workspace / "target" / "windows-build"
        )
        assert env[windows_cross.WINE_RUNNER] == str(wine)
        assert env["WINEPREFIX"] == str(prefix)
        assert env["WINEDEBUG"] == "-all"
        crate = command[command.index("-p") + 1]
        if crate == "vellum_client":
            assert env[pack.PACK_ENV] == windows_path
        seen.append((crate, options["cwd"]))
        return subprocess.CompletedProcess[str](
            command, 1 if crate == "vellum_net" else 0, "test output\n"
        )

    monkeypatch.setattr(subprocess, "run", fake_run)
    checks = [
        "client-windows-test:vellum_net",
        "client-windows-test:vellum_telemetry",
        "client-windows-test:vellum_client",
    ]
    assert client_windows.main(["client-windows-test", "run", *checks]) == 1
    assert seen == [
        ("vellum_net", workspace.parent / "engine"),
        ("vellum_telemetry", workspace),
        ("vellum_client", workspace),
    ]
    assert [json.loads(line) for line in capsys.readouterr().out.splitlines()] == [
        {"check": checks[0], "outcome": "fail", "message": "test output"},
        {"check": checks[1], "outcome": "pass"},
        {"check": checks[2], "outcome": "pass"},
    ]


def test_windows_smoke_runs_under_wine_and_converts_socket_path(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    import argparse
    import io
    import os

    from vellum_tools.client import app, live

    parser = argparse.ArgumentParser()
    app.smoke_arguments(parser)
    assert parser.parse_args(["--target", "windows"]).target == "windows"
    assert parser.parse_args([]).target is None

    wine: Path = tmp_path / "wine" / "bin" / "wine"
    prefix: Path = tmp_path / "prefix"
    prefix.mkdir()
    (prefix / "system.reg").write_text("")
    profile_dir: Path = tmp_path / "profiles" / f"client-smoke-{os.getpid()}"
    profile_dir.mkdir(parents=True)
    unix_socket: Path = tmp_path / "vellum-client-32.sock"
    win_socket: str = r"C:\users\test\AppData\Local\Temp\vellum-client-32.sock"
    win_data: str = (
        rf"C:\users\test\AppData\Roaming\com.playvellum\profiles\{profile_dir.name}"
    )

    monkeypatch.setattr(windows_cross, "wine_executable", lambda: wine)
    monkeypatch.setattr(windows_cross, "wine_prefix", lambda: prefix)

    class FakeProcess:
        def __init__(self, command: list[str], env: dict[str, str]) -> None:
            self.command = command
            self.env = env
            self.stdout = io.StringIO(
                "\n".join(
                    [
                        "images: nowhere",
                        f"vellum: live socket {win_socket}",
                        f"vellum: data in {win_data}",
                        "vellum: first frame shown at 10.0 ms",
                        "",
                    ]
                )
            )
            self.exited = False

        def poll(self) -> int | None:
            return 0 if self.exited else None

        def wait(self, timeout: float | None = None) -> int:
            self.exited = True
            return 0

        def kill(self) -> None:
            self.exited = True

    started: list[FakeProcess] = []

    def fake_popen(command: list[str], **kwargs: object) -> FakeProcess:
        env = kwargs["env"]
        assert isinstance(env, dict)
        proc = FakeProcess(command, env)
        started.append(proc)
        return proc

    def fake_check_output(command: list[str], **kwargs: object) -> str:
        assert command[:3] == [str(wine), "winepath", "-u"]
        if command[3] == win_socket:
            return f"{unix_socket}\n"
        if command[3] == win_data:
            return f"{profile_dir}\n"
        raise AssertionError(f"unexpected winepath argument: {command[3]}")

    requests: list[tuple[Path, str]] = []

    def fake_request(socket_path: Path, command: str) -> tuple[bool, str]:
        requests.append((socket_path, command))
        if command == "tree":
            return True, 'region "start" #1\n'
        return True, ""

    monkeypatch.setattr(subprocess, "Popen", fake_popen)
    monkeypatch.setattr(subprocess, "check_output", fake_check_output)
    monkeypatch.setattr(live, "request", fake_request)

    shown = app.start_screen(target="windows")
    assert shown == "vellum: first frame shown at 10.0 ms"
    assert len(started) == 1
    assert started[0].command[0] == str(wine)
    assert started[0].command[1].endswith("vellum.exe")
    assert "--window" in started[0].command
    assert "--images" in started[0].command
    assert started[0].env["WINEPREFIX"] == str(prefix)
    assert started[0].env["WINEDEBUG"] == "-all"
    assert started[0].env["VELLUM_NO_DIALOG"] == "1"
    assert started[0].env["VELLUM_PROFILE"] == profile_dir.name
    assert requests == [(unix_socket, "tree"), (unix_socket, "quit")]
    assert not profile_dir.exists()
