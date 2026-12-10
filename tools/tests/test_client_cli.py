"""`just client`'s cargo commands and the text commands it hands to the `client` program."""

import json
import os
import plistlib
import subprocess
import sys
from argparse import Namespace
from collections.abc import Iterator
from pathlib import Path
from types import SimpleNamespace

import pytest

from vellum_tools import cli as public_cli
from vellum_tools import mobile_sdk, paths
from vellum_tools.client import app, cli, packaging, phone


def test_release_replaces_the_macos_app_with_a_signed_bundle(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    binary = tmp_path / "release" / "vellum"
    binary.parent.mkdir()
    binary.write_bytes(b"release executable")
    binary.chmod(0o755)
    bundle: Path = binary.with_name("Vellum.app")
    bundle.mkdir()
    (bundle / "old").touch()

    manifest = tmp_path / "crates" / "vellum_client" / "Cargo.toml"
    manifest.parent.mkdir(parents=True)
    manifest.write_text('[package]\nversion = "0.2.3"\n')
    audio_root = tmp_path / "data" / "audio" / "assets"
    audio: Path = audio_root / "music" / "menu-0.m4a"
    audio.parent.mkdir(parents=True)
    audio.write_bytes(b"music")
    icon = manifest.parent / "macos" / "icon.icns"
    icon.parent.mkdir()
    icon.write_bytes(b"icon")

    def sign(
        command: list[str | Path], *, check: bool
    ) -> subprocess.CompletedProcess[str]:
        assert command[:-1] == ["/usr/bin/codesign", "--force", "--sign", "-"] and check
        assert (bundle / "old").exists()
        contents = Path(command[-1]) / "Contents"
        assert (contents / "Resources" / "audio" / "music" / audio.name).exists()
        (contents / "signed").touch()
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(packaging, "RELEASE_BINARY", binary)
    monkeypatch.setattr(app, "build_release", lambda: 0)
    monkeypatch.setattr(app.paths, "WORKSPACE", tmp_path)
    monkeypatch.setattr(app.paths, "build_lock", lambda: tmp_path / "build.lock")
    monkeypatch.setattr(packaging.audio, "OUTPUT", audio_root)
    monkeypatch.setattr(
        app, "sys", SimpleNamespace(platform="darwin", stderr=sys.stderr)
    )
    monkeypatch.setattr(subprocess, "run", sign)

    assert cli.main(["release"]) == 0
    assert f"release: {bundle}" in capsys.readouterr().out
    contents = bundle / "Contents"
    info = plistlib.loads((contents / "Info.plist").read_bytes())
    assert info["CFBundlePackageType"] == "APPL"
    assert info["CFBundleIdentifier"] == "com.playvellum"
    assert info["CFBundleShortVersionString"] == "0.2.3"
    executable = contents / "MacOS" / info["CFBundleExecutable"]
    assert executable.read_bytes() == binary.read_bytes() and os.access(
        executable, os.X_OK
    )
    assert (contents / "Resources" / info["CFBundleIconFile"]).read_bytes() == b"icon"
    assert (
        contents / "Resources" / "audio" / "music" / audio.name
    ).read_bytes() == b"music"
    assert (contents / "signed").exists()
    assert not (bundle / "old").exists()


def test_windows_release_carries_audio_next_to_its_executable(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    binary = tmp_path / "vellum3d.exe"
    binary.write_bytes(b"release executable")
    audio = tmp_path / "assets"
    audio.mkdir()
    (audio / "sound.wav").write_bytes(b"audio")
    monkeypatch.setattr(packaging, "RELEASE_BINARY", binary)
    monkeypatch.setattr(packaging.audio, "OUTPUT", audio)

    portable = tmp_path / "the client"
    packaging.package_windows(portable)
    assert (portable / binary.name).read_bytes() == binary.read_bytes()
    assert (portable / "audio" / "sound.wav").read_bytes() == b"audio"


def test_native_iphone_build_only_does_not_contact_a_paired_device(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(paths, "is_agent", lambda: True)

    def unexpected(*_args: object) -> str:
        pytest.fail("the command contacted the paired device")

    monkeypatch.setattr(phone.mobile, "paired_device", unexpected)
    monkeypatch.setattr(phone, "devicectl", unexpected)
    builds: list[tuple[str, bool, bool]] = []

    def build(sdk: str, release: bool, sign: bool) -> Path:
        builds.append((sdk, release, sign))
        return tmp_path / "Vellum.app"

    monkeypatch.setattr(phone, "ios_app", build)
    assert cli.main(["ios-device"]) == 2
    assert builds == []
    assert cli.main(["ios-device", "--no-sign"]) == 0
    assert builds == [("iphoneos", True, False)]


def paired_devices(monkeypatch: pytest.MonkeyPatch) -> None:
    """Lists a paired iPhone, an unpaired iPad and a paired iPad, in that order."""

    def listing(identifier: str, device_type: str, pairing: str) -> dict[str, object]:
        return {
            "identifier": identifier,
            "hardwareProperties": {"platform": "iOS", "deviceType": device_type},
            "connectionProperties": {"pairingState": pairing},
        }

    devices: list[dict[str, object]] = [
        listing("phone", "iPhone", "paired"),
        listing("old-pad", "iPad", "unpaired"),
        {
            "identifier": "pad",
            "hardwareProperties": {"platform": "iOS", "productType": "iPad14,3"},
            "connectionProperties": {"pairingState": "paired"},
        },
    ]

    def fake_run(*args: str, **_kwargs: object) -> subprocess.CompletedProcess[str]:
        Path(args[-1]).write_text(json.dumps({"result": {"devices": devices}}))
        return subprocess.CompletedProcess[str](args, 0, "", "")

    monkeypatch.setattr(mobile_sdk, "run", fake_run)


def test_ios_device_picks_the_paired_device_of_the_requested_family(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    monkeypatch.setattr(paths, "cache_root", lambda: tmp_path)
    paired_devices(monkeypatch)
    assert mobile_sdk.paired_device() == "phone"
    assert mobile_sdk.paired_device("iphone") == "phone"
    assert mobile_sdk.paired_device("ipad") == "pad"


def test_ios_device_ipad_installs_on_the_ipad_and_names_a_missing_one(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch, capsys: pytest.CaptureFixture[str]
) -> None:
    monkeypatch.setattr(paths, "is_agent", lambda: False)
    wanted: list[str | None] = []
    paired: dict[str | None, str | None] = {"ipad": "pad", "iphone": None}

    def find(family: str | None = None) -> str | None:
        wanted.append(family)
        return paired[family]

    monkeypatch.setattr(phone.mobile, "paired_device", find)
    monkeypatch.setattr(phone, "ios_app", lambda *_a, **_k: tmp_path / "Vellum.app")
    installs: list[tuple[str, ...]] = []

    def devicectl(*args: str) -> subprocess.CompletedProcess[str]:
        installs.append(args)
        return subprocess.CompletedProcess[str](args, 0, "", "")

    monkeypatch.setattr(phone, "devicectl", devicectl)
    assert cli.main(["ios-device", "--ipad", "--live"]) == 0
    assert installs[0][:4] == ("device", "install", "app", "--device")
    assert installs[0][4] == "pad"
    assert cli.main(["ios-device", "--iphone"]) == 1
    assert "no iPhone is paired" in capsys.readouterr().out
    assert wanted == ["ipad", "iphone"]
    with pytest.raises(SystemExit):
        cli.main(["ios-device", "--ipad", "--iphone"])


def test_release_build_records_the_local_filing_tools(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    tools = {
        "uv": str(tmp_path / "package-manager" / "uv"),
        "ignite": str(tmp_path / "local-tools" / "ignite"),
    }
    monkeypatch.setattr(app.bugs.shutil, "which", tools.get)
    monkeypatch.setattr(app.paths, "build_lock", lambda: tmp_path / "build.lock")
    envs: list[dict[str, str]] = []

    def cargo(arguments: list[str], env: dict[str, str] | None = None) -> int:
        assert "--release" in arguments
        assert "--features" in arguments
        assert "developer-filing" in arguments
        assert env is not None
        envs.append(env)
        return 0

    monkeypatch.setattr(cli.cargo, "run", cargo)

    assert app.build_release() == 0
    (env,) = envs
    assert env["VELLUM_BUNDLE_BUGS_REPO"] == str(paths.REPO)
    assert env["VELLUM_BUNDLE_BUGS_UV"] == tools["uv"]
    assert str(Path(tools["ignite"]).parent) in env["VELLUM_BUNDLE_BUGS_PATH"].split(
        os.pathsep
    )


def test_tests_run_the_workspace_or_the_named_crates() -> None:
    assert cli.test_command([], [], nextest=False) == ["test", "-q", "--workspace"]
    assert cli.test_command([], ["pose", "turn"], nextest=False) == [
        "test",
        "-q",
        "--workspace",
        "--",
        "pose",
        "turn",
    ]
    plain = cli.test_command(["a", "b"], ["pose", "turn"], nextest=False)
    assert plain == [
        "test",
        "-q",
        "--workspace",
        "--no-run",
        "--message-format=json-render-diagnostics",
    ]
    fast = cli.test_command(["a"], [], nextest=True)
    assert fast[:2] == ["nextest", "run"] and "--no-tests=pass" in fast
    assert fast[-3:] == ["--workspace", "-E", "(package(=a))"]
    assert cli.test_command([], [], nextest=True)[-1] == "--workspace"


def test_named_crates_under_nextest_build_what_the_shared_build_built() -> None:
    """Naming packages to cargo changes which features it resolves, so nextest builds the
    whole workspace, as `SHARED_BUILD` does, and filters the tests instead."""
    named = cli.test_command(["a", "b"], ["pose", "turn"], nextest=True)
    assert "-p" not in named and "--workspace" in named
    assert named[-2:] == [
        "-E",
        "(package(=a) | package(=b)) & (test(pose) | test(turn))",
    ]


def test_original_package_selectors_include_the_moved_tests(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    commands: list[list[str]] = []

    def run(arguments: list[str]) -> int:
        commands.append(arguments)
        return 0

    monkeypatch.setattr(cli.shutil, "which", lambda _: "cargo-nextest")
    monkeypatch.setattr(cli, "record", lambda: 0)
    monkeypatch.setattr(cli.cargo, "run", run)

    assert (
        cli.run_cargo_test(
            Namespace(package=["app_client", "vellum_inspect"], filter=[])
        )
        == 0
    )
    assert commands[0][-1] == (
        "(package(=app_client) | package(=vellum_inspect) | "
        "package(=app_client_tests) | package(=vellum_inspect_tests))"
    )


def test_text_commands_hand_every_argument_to_the_b3d_program(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ran: list[list[str]] = []
    envs: list[dict[str, str]] = []

    def cargo(arguments: list[str], env: dict[str, str] | None = None) -> int:
        ran.append(arguments)
        envs.append(env or {})
        return 0

    monkeypatch.setattr(cli.cargo, "run", cargo)

    def program(
        command: list[str], env: dict[str, str] | None = None, **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        ran.append(command)
        envs.append(env or {})
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(cli.subprocess, "run", program)
    monkeypatch.setattr(cli, "linked", lambda name: Path("/linked") / name)
    assert cli.main(["tree", "verbs-zones", "--at", "1500ms", "--help"]) == 0
    build, run = ran
    assert build == ["build", "-q", "-p", "vellum_inspect", "--bin", "client"]
    assert run == [
        str(Path("/linked/client")),
        "tree",
        "verbs-zones",
        "--at",
        "1500ms",
        "--help",
    ]
    # The one-thread program is told to use one thread.
    _build_env, run_env = envs
    assert run_env[cli.CORES_ENV] == "1"


def test_map_includes_every_launcher_command_with_its_source(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    def program(
        command: list[str], env: dict[str, str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        assert command == [str(Path("/linked/client")), "map", "commands", "--json"]
        entries = json.loads(env["VELLUM_CLIENT_LAUNCHER_COMMANDS"])
        assert {entry["name"] for entry in entries} == {
            command.name for command in cli.COMMANDS
        }
        for entry in entries:
            assert (paths.REPO / entry["path"]).is_file(), entry
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(cli, "quick_build", lambda _arguments: 0)
    monkeypatch.setattr(cli, "linked", lambda name: Path("/linked") / name)
    monkeypatch.setattr(cli.subprocess, "run", program)
    assert cli.main(["map", "commands", "--json"]) == 0


def test_interface_tests_run_the_shared_builds_b3d(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    """`test` builds nothing beyond the shared build, which `cargo-test` and `record` also
    start with (`cli.run_shared_b3d`)."""
    ran: list[list[str]] = []
    monkeypatch.delenv(cli.PACK_ENV, raising=False)
    monkeypatch.setattr(
        cli.cargo, "run", lambda arguments, env=None: ran.append(arguments) or 0
    )

    def program(
        command: list[str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        ran.append(command)
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(cli.subprocess, "run", program)
    monkeypatch.setattr(cli, "linked", lambda name: Path("/linked") / name)
    monkeypatch.setattr(cli, "program", lambda name: Path("/built") / name)
    assert cli.main(["test"]) == 0
    assert ran == [cli.SHARED_BUILD, [str(Path("/built/client")), "test"]]


@pytest.mark.parametrize(
    ("command", "binary", "options"),
    [
        ("check", "client", ["--profile", "phone"]),
        ("test", "client", []),
        ("film", "client-render", ["--frame-width", "512", "--frames=2"]),
    ],
)
def test_a_named_fixture_builds_only_its_tool_and_records_a_current_pack(
    command: str,
    binary: str,
    options: list[str],
    monkeypatch: pytest.MonkeyPatch,
    tmp_path: Path,
) -> None:
    name = "verbs-zones"
    stale = tmp_path / "recordings-old.bin"
    stale.write_text("old messages")
    current: Path = tmp_path / "recordings-current.bin"
    ran: list[list[str]] = []
    args = [command, *options, name]

    def run(
        line: list[str], env: dict[str, str] | None = None, **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        ran.append(line)
        if line[0] == str(Path("/built/record")):
            assert not current.exists()
            current.write_text("current messages")
            return subprocess.CompletedProcess(line, 0, f"{current}\n")
        assert env is not None
        assert Path(env[cli.PACK_ENV]).read_text() == "current messages"
        return subprocess.CompletedProcess(line, 0)

    monkeypatch.delenv(cli.PACK_ENV, raising=False)
    monkeypatch.setattr(
        cli.cargo, "run", lambda arguments, env=None: ran.append(arguments) or 0
    )
    monkeypatch.setattr(cli, "program", lambda name: Path("/built") / name)
    monkeypatch.setattr(cli.subprocess, "run", run)

    assert cli.main(args) == 0
    assert ran == [
        [
            "build",
            "-q",
            "--workspace",
            "--profile",
            "test",
            "--features",
            "game_play/driver,vellum_host/drive,tools,windows-sys/Win32_Graphics_Gdi",
            "--bin",
            binary,
            "--bin",
            "record",
        ],
        [
            str(Path("/built/record")),
            "--prefix",
            name if command == "test" else f"{name}/",
        ],
        [str(Path("/built") / binary), *args],
    ]


def test_a_missing_pack_is_recorded_and_the_command_run_again(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ran: list[list[str]] = []
    monkeypatch.setattr(
        cli.cargo, "run", lambda arguments, env=None: ran.append(arguments) or 0
    )
    codes: Iterator[int] = iter([cli.MISSING_PACK, 0, 0])

    def program(
        command: list[str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        ran.append(command)
        return subprocess.CompletedProcess(command, next(codes))

    monkeypatch.setattr(cli.subprocess, "run", program)
    monkeypatch.setattr(cli, "linked", lambda name: Path("/linked") / name)
    monkeypatch.setattr(cli, "program", lambda name: Path("/built") / name)
    assert cli.main(["tree", "verbs-zones"]) == 0
    assert ran == [
        ["build", "-q", "-p", "vellum_inspect", "--bin", "client"],
        [str(Path("/linked/client")), "tree", "verbs-zones"],
        cli.SHARED_BUILD,
        [str(Path("/linked/record"))],
        [str(Path("/linked/client")), "tree", "verbs-zones"],
    ]


def test_the_linkers_newest_binary_is_run(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(cli.paths, "WORKSPACE", tmp_path)
    monkeypatch.setattr(cli.system, "WINDOWS", False)
    debug = tmp_path / "target" / "debug"
    deps = debug / "deps"
    deps.mkdir(parents=True)
    assert cli.linked("client") == cli.system.exe(debug / "client")
    old = cli.system.exe(deps / "client-0000000000000000")
    new = cli.system.exe(deps / "client-1111111111111111")
    for path in (old, new, deps / "client-1111111111111111.d"):
        path.write_text("")
    os.utime(old, (1, 1))
    os.utime(new, (2, 2))
    assert cli.linked("client") == new
    render = cli.system.exe(deps / "client_render-2222222222222222")
    render.write_text("")
    assert cli.linked("client-render") == render


def test_a_newer_test_harness_of_the_crate_is_not_run_as_the_program(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(cli.paths, "WORKSPACE", tmp_path)
    monkeypatch.setattr(cli.system, "WINDOWS", False)
    debug = tmp_path / "target" / "debug"
    deps = debug / "deps"
    deps.mkdir(parents=True)
    program = cli.system.exe(deps / "client-0000000000000000")
    harness = cli.system.exe(deps / "client-1111111111111111")
    for path in (program, harness):
        path.write_text("")
    os.utime(program, (1, 1))
    os.utime(harness, (2, 2))
    for hash_, kind in (("0000000000000000", "bin"), ("1111111111111111", "test-bin")):
        (debug / ".fingerprint" / f"vellum_inspect-{hash_}").mkdir(parents=True)
        (
            debug / ".fingerprint" / f"vellum_inspect-{hash_}" / f"{kind}-client"
        ).write_text("")
    assert cli.linked("client") == program


def test_windows_runs_the_programs_own_file_not_a_file_in_deps(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    monkeypatch.setattr(cli.paths, "WORKSPACE", tmp_path)
    monkeypatch.setattr(cli.system, "WINDOWS", True)
    debug = tmp_path / "target" / "debug"
    deps = debug / "deps"
    deps.mkdir(parents=True)
    (deps / "client-1111111111111111.exe").write_text("")
    assert cli.linked("client") == debug / "client.exe"


def test_the_listing_names_every_text_command() -> None:
    listed = cli.listing()
    for name in ("list", "info", "tree", "diff", "check", "test", "png", "film"):
        assert f"\n  {name} " in listed


def test_the_listing_names_every_command_once_and_includes_the_phone_commands() -> None:
    names = [command.name for command in cli.COMMANDS]
    assert len(names) == len(set(names))
    listed = cli.listing()
    for name in names:
        assert f"\n  {name} " in listed
    for name in (
        "ios",
        "ios-build",
        "ios-smoke",
        "ios-device",
        "android",
        "android-build",
        "android-smoke",
        "phone-search",
        "mobile-setup",
        "mobile-check",
        "mobile-bugs",
        "table-pair",
    ):
        assert name in names


@pytest.mark.parametrize(
    "command",
    ["ios", "android", "ios-build", "android-build", "mobile-check", "mobile-setup"],
)
def test_native_phone_commands_have_help(command: str) -> None:
    with pytest.raises(SystemExit) as exited:
        cli.main([command, "--help"])
    assert exited.value.code == 0


@pytest.mark.parametrize(
    ("public", "native"),
    [
        ("dev", "app"),
        ("bundle", "release"),
        ("smoke", "smoke"),
        ("crash-check", "crash-check"),
        ("table-pair", "table-pair"),
        ("mobile-setup", "mobile-setup"),
        ("ios", "ios"),
        ("ios-smoke", "ios-smoke"),
        ("ios-device", "ios-device"),
        ("android", "android"),
        ("android-smoke", "android-smoke"),
        ("mobile-bugs", "mobile-bugs"),
    ],
)
def test_public_app_commands_use_the_native_parser(
    public: str, native: str, capsys: pytest.CaptureFixture[str]
) -> None:
    with pytest.raises(SystemExit) as public_exit:
        public_cli.main([public, "--help"])
    public_help = capsys.readouterr().out
    with pytest.raises(SystemExit) as native_exit:
        cli.main([native, "--help"])
    assert public_exit.value.code == native_exit.value.code == 0
    assert public_help == capsys.readouterr().out


def test_picture_commands_hand_every_argument_to_the_b3d_render_program(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    ran: list[list[str]] = []
    monkeypatch.setattr(
        cli.cargo, "run", lambda arguments, env=None: ran.append(arguments) or 0
    )

    def program(
        command: list[str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        ran.append(command)
        return subprocess.CompletedProcess(command, 0)

    monkeypatch.setattr(cli.subprocess, "run", program)
    monkeypatch.setattr(cli, "linked", lambda name: Path("/linked") / name)
    assert cli.main(["png", "verbs-zones", "--at", "1500ms", "--tree"]) == 0
    build, run = ran
    assert build == ["build", "-q", "-p", "vellum_pictures", "--bin", "client-render"]
    assert run == [
        str(Path("/linked/client-render")),
        "png",
        "verbs-zones",
        "--at",
        "1500ms",
        "--tree",
    ]


def test_a_build_runs_under_the_checkouts_build_lock(
    monkeypatch: pytest.MonkeyPatch,
) -> None:
    held: list[bool] = []

    def cargo(arguments: list[str], env: dict[str, str] | None = None) -> int:
        assert env is None
        # Another build of this checkout would wait here, before it starts cargo.
        try:
            with cli.system.file_lock(cli.paths.build_lock(), timeout=0):
                held.append(False)
        except cli.system.LockHeld:
            held.append(True)
        return 0

    monkeypatch.setattr(cli.cargo, "run", cargo)
    assert cli.shared_build() == 0
    assert held == [True]


# A compiler controlled through stdin, so concurrent builds and cancellation are tested
# without sleeps or assumptions about how quickly either process gets scheduled.
BUILD_CHILD = """
import sys
from pathlib import Path
from vellum_tools.client import cli

root = Path(sys.argv[1])
cli.paths.build_lock = lambda: root / 'build.lock'

def cargo(arguments, env=None):
    assert env is None
    assert arguments == cli.SHARED_BUILD
    try:
        with cli.system.file_lock(cli.paths.build_lock(), timeout=0):
            raise AssertionError('cargo started outside the build lock')
    except cli.system.LockHeld:
        pass
    print('locked', flush=True)
    assert sys.stdin.read(1) == 'x'
    built = root / 'built'
    if built.exists():
        print('reused', flush=True)
        return 0
    print('compiling', flush=True)
    built.write_text('ready')
    return 0

cli.cargo.run = cargo
print('started', flush=True)
raise SystemExit(cli.shared_build())
"""


@pytest.mark.parametrize("cancel", [False, True])
def test_parallel_builds_reuse_a_build_and_a_canceled_holder_releases_it(
    tmp_path: Path, cancel: bool
) -> None:
    children: list[subprocess.Popen[str]] = []
    try:
        for _ in range(3):
            child = subprocess.Popen(
                [sys.executable, "-c", BUILD_CHILD, str(tmp_path)],
                stdin=subprocess.PIPE,
                stdout=subprocess.PIPE,
                text=True,
            )
            children.append(child)
            output_pipe = child.stdout
            assert output_pipe is not None
            assert output_pipe.readline().strip() == "started"
            if len(children) == 1:
                assert output_pipe.readline().strip() == "locked"

        first, *followers = children
        if cancel:
            first.kill()
            first.wait()
            assert not (tmp_path / "built").exists()
        else:
            input_pipe = first.stdin
            assert input_pipe is not None
            input_pipe.write("x")
            input_pipe.flush()
            assert first.wait() == 0

        # Either follower may acquire the released lock first.
        for child in followers:
            input_pipe = child.stdin
            assert input_pipe is not None
            input_pipe.write("x")
            input_pipe.flush()
        results = []
        for child in followers:
            output, _ = child.communicate()
            assert child.returncode == 0
            locked, result = output.splitlines()
            assert locked == "locked"
            results.append(result)
        assert sorted(results) == (
            ["compiling", "reused"] if cancel else ["reused"] * 2
        )
        assert (tmp_path / "built").read_text() == "ready"
    finally:
        for child in children:
            if child.poll() is None:
                child.kill()
            child.wait()
            for pipe in (child.stdin, child.stdout):
                if pipe is not None:
                    pipe.close()


def test_a_named_spec_uses_a_cached_local_pack(
    monkeypatch: pytest.MonkeyPatch, tmp_path: Path
) -> None:
    selected: Path = tmp_path / "recordings-spec.bin"
    launched: list[list[str]] = []

    def program(
        command: list[str], env: dict[str, str], **_kwargs: object
    ) -> subprocess.CompletedProcess[str]:
        launched.append(command)
        assert env[cli.PACK_ENV] == str(selected)
        return subprocess.CompletedProcess(command, 0)

    recorded: list[tuple[str, ...]] = []

    def record(_binary: Path, *selection: str) -> Path:
        recorded.append(selection)
        return selected

    monkeypatch.delenv(cli.PACK_ENV, raising=False)
    monkeypatch.setattr(cli, "scoped_build", lambda _name: 0)
    monkeypatch.setattr(cli, "program", lambda name: Path("/built") / name)
    monkeypatch.setattr(cli.pack, "record", record)
    monkeypatch.setattr(cli.paths, "DATA", tmp_path)
    (tmp_path / "corpus.txt").write_text("counterspell/other-moment\n")
    monkeypatch.setattr(cli.subprocess, "run", program)
    name = "counterspell/cast"
    args = ["tree", "--seat", "opponent", name]
    assert cli.main(args) == 0
    assert launched == [[str(Path("/built/client")), *args]]
    assert recorded == [("--prefix", f"{name}/")]
    assert cli.pack_selection(["tree", f"client:{name}/you/1440x900/japanese"]) == (
        "--prefix",
        f"{name}/",
    )
    assert cli.pack_selection(
        ["film", "client:verbs-zones/opponent/852x393@3/@150"]
    ) == (
        "--prefix",
        "verbs-zones/",
    )
    assert cli.pack_selection(["test", "client:counterspell/"]) == (
        "--prefix",
        "client:counterspell/",
    )
    assert cli.pack_selection(["corpus", "--update", "island/"]) == (
        "--prefix",
        "island/",
    )
    assert cli.pack_selection(["corpus", "--update", "island/", "dandn/"]) == ("--all",)
    assert cli.pack_selection(["corpus", "--update"]) == ("--all",)

    single_file = tmp_path / "single.txt"
    single_file.write_text(
        f"client:{name}/you/1440x900\nclient:{name}/opponent/375x647/japanese/@130\n"
    )
    assert cli.pack_selection(
        ["test", "--tests-file", str(single_file), "--update"]
    ) == (
        "--prefix",
        f"{name}/",
    )

    same_card_file = tmp_path / "same-card.txt"
    same_card_file.write_text(
        f"client:{name}/you/1440x900\nclient:counterspell/resolve/you/1440x900\n"
    )
    assert cli.pack_selection(
        ["test", "--tests-file", str(same_card_file), "--update"]
    ) == ("--prefix", "counterspell/")

    corpus_file = tmp_path / "corpus-only.txt"
    corpus_file.write_text(
        "client:counterspell/other-moment/you/1440x900\nclient:verbs-zones/you/1440x900\n"
    )
    assert (
        cli.pack_selection(["test", "--tests-file", str(corpus_file), "--update"]) == ()
    )

    mixed_file = tmp_path / "mixed.txt"
    mixed_file.write_text(
        f"client:{name}/you/1440x900\nclient:verbs-zones/you/1440x900\n"
    )
    assert cli.pack_selection(
        ["test", "--tests-file", str(mixed_file), "--update"]
    ) == ("--all",)
    assert cli.pack_selection(["test", "--tests-file", "-", "--update"]) == ()
