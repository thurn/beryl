"""Headless swap and launch-guard check for the desktop host (`native-swap`).

Builds `vellum_desktop` with `test-hooks` and builds `vellum_client` twice as a `cdylib` with
distinct `VELLUM_COMMIT` values, lays out version folders and `current.json` under a temporary
home folder so the real `update/` folder is never touched, and runs the swap cases:

1. Swap from the first library to the second offscreen (and on macOS a second time with
   `--layer`, attaching a standalone `CAMetalLayer` with no window): verify the second
   library's build info, that its Start form (deck, AI effort, fair deal, seed) equals the
   distinguishable values the first library held just before the swap, that `settings.json` is
   byte for byte what it was at that moment, and zero threads remaining in the first library after `vellum_client_close`.
2. Swap to the `null_start` stub library: verify the host falls back to the first library and
   marks the failing commit `bad` in `current.json`.
3. Swap to the `abort_frame` stub library: verify the crash leaves `pending` set and the next
   launch marks it `bad` and runs `current`.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
import threading
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from .. import audio, paths as repo_paths, system
from ..publish import minisign
from . import paths, phone_build

COMMIT_FIRST = "1111111111111111111111111111111111111111"
COMMIT_SECOND = "2222222222222222222222222222222222222222"
# Matches the default `STUB_COMMIT` in `client/crates/vellum_desktop/tests/stubs/stub_common.h`.
COMMIT_STUB = "0000000000000000000000000000000000000000"

BUNDLE_ID = "com.playvellum"
CARD_STORE: Path = repo_paths.REPO / "data" / "card-store.tsv"
CLIENT_HEADER: Path = (
    repo_paths.REPO
    / "client"
    / "crates"
    / "vellum_client"
    / "include"
    / "vellum_client.h"
)
# The effort level that `write_settings` saves as the player's own. The start screen
# shows the player's saved level before the calibrated or built-in default, so the
# handoff must carry this level whatever calibration measures on the machine.
SAVED_EFFORT = 50
# The Start form the first library is given through `--start-handoff`. The deck, fair deal and
# seed differ from the form's defaults and live nowhere on disk, so a replacement that rebuilt
# the form from disk or from defaults fails the comparison. The effort is the saved level: a
# player's slider setting is always saved, and the library shows the saved level whenever the
# settings arrive, so a different level could not be held (the saved 50 differs from the
# default 75).
START_FORM = {
    "deck": "dimir-hogaak",
    "effort": SAVED_EFFORT,
    "fair": True,
    "seed": "swap-check-seed",
}
AFTER_FRAMES = 30
SWAP_RUN_MS = 5000
RECOVERY_RUN_MS = 1000
PROCESS_TIMEOUT_S = 60

SWAP_MS_RE: re.Pattern[str] = re.compile(
    r"swap: \S+ drew its first frame (\d+) ms after the request"
)


class SwapCheckError(RuntimeError):
    """Why a swap check case failed."""


@dataclass(frozen=True)
class HostBuild:
    executable: Path
    stub_null_start: Path
    stub_abort_frame: Path


@dataclass(frozen=True)
class RunResult:
    returncode: int
    output: str
    build_info: dict[str, Any] | None
    handoff: dict[str, Any] | None
    handoff_before: dict[str, Any] | None
    settings_before: bytes | None
    closed_threads: list[int]
    swap_ms: int | None


def library_filename() -> str:
    if sys.platform == "darwin":
        return "libvellum_game.dylib"
    if sys.platform == "win32":
        return "vellum_game.dll"
    return "libvellum_game.so"


def platform_name() -> str:
    if sys.platform == "darwin":
        return "macos-arm64"
    if sys.platform == "win32":
        return "windows-x64"
    return "linux-x64"


def stub_filename(name: str) -> str:
    if sys.platform == "darwin":
        return f"libstub_{name}.dylib"
    if sys.platform == "win32":
        return f"stub_{name}.dll"
    return f"libstub_{name}.so"


def build_host() -> HostBuild:
    """Builds `vellum_desktop` with `test-hooks` and locates the executable and C test stubs."""
    # Cargo's top-level executable is shared by both feature sets. Keep this host in its
    # own target directory so a regular build cannot replace it before the swap runs.
    target_dir = paths.WORKSPACE / "target" / "native-swap-host"
    command = [
        "cargo",
        "build",
        "-p",
        "vellum_desktop",
        "--features",
        "test-hooks",
        "--locked",
        "--target-dir",
        str(target_dir),
        "--message-format",
        "json-render-diagnostics",
    ]
    with system.file_lock(paths.build_lock()):
        built = subprocess.run(
            command,
            cwd=paths.WORKSPACE,
            stdout=subprocess.PIPE,
            text=True,
        )
    if built.returncode != 0:
        raise SwapCheckError("cargo could not build vellum_desktop with test-hooks")
    executable: Path | None = None
    stub_env: dict[str, str] = {}
    out_dir: Path | None = None
    for line in built.stdout.splitlines():
        message: dict[str, Any] = json.loads(line)
        reason = message.get("reason")
        if (
            reason == "compiler-artifact"
            and message.get("target", {}).get("name") == "vellum_desktop"
            and message.get("executable")
        ):
            executable = Path(message["executable"])
        elif reason == "build-script-executed" and "vellum_desktop" in str(
            message.get("package_id", "")
        ):
            if message.get("out_dir"):
                out_dir = Path(message["out_dir"])
            for entry in message.get("env", []):
                if isinstance(entry, list) and len(entry) == 2:
                    stub_env[str(entry[0])] = str(entry[1])
    if executable is None or not executable.is_file():
        raise SwapCheckError("cargo built no vellum_desktop executable")

    def locate_stub(env_key: str, stub_name: str) -> Path:
        if env_key in stub_env:
            candidate = Path(stub_env[env_key])
            if candidate.is_file():
                return candidate
        if out_dir is not None:
            candidate = out_dir / "stubs" / stub_filename(stub_name)
            if candidate.is_file():
                return candidate
        raise SwapCheckError(f"could not locate stub library {stub_name}")

    return HostBuild(
        executable=executable,
        stub_null_start=locate_stub("VELLUM_STUB_NULL_START", "null_start"),
        stub_abort_frame=locate_stub("VELLUM_STUB_ABORT_FRAME", "abort_frame"),
    )


def build_game_library(commit: str, dest: Path) -> Path:
    """Builds `vellum_client` as a `cdylib` with `VELLUM_COMMIT=commit` and copies it to `dest`."""
    env = {**os.environ, "VELLUM_COMMIT": commit}
    built = phone_build.library(
        target=None,
        crate_type="cdylib",
        release=False,
        env=env,
        no_default_features=True,
    )
    shutil.copy2(built, dest)
    return dest


def data_dir_for_home(home: Path) -> Path:
    """Matches `vellum_update::installed_base()` for a temporary `HOME` or `APPDATA`."""
    if sys.platform == "win32":
        return home / BUNDLE_ID
    if sys.platform == "darwin":
        return home / "Library" / "Application Support" / BUNDLE_ID
    return home / ".local" / "share" / BUNDLE_ID


def link_or_copy(src: Path, dst: Path) -> None:
    try:
        os.link(src, dst)
    except OSError:
        shutil.copy2(src, dst)


def interface_version() -> list[int]:
    """Reads `[VELLUM_INTERFACE_MAJOR, VELLUM_INTERFACE_MINOR]` from `vellum_client.h`."""
    text = CLIENT_HEADER.read_text(encoding="utf-8")
    major = re.search(r"^#define\s+VELLUM_INTERFACE_MAJOR\s+(\d+)", text, re.MULTILINE)
    minor = re.search(r"^#define\s+VELLUM_INTERFACE_MINOR\s+(\d+)", text, re.MULTILINE)
    if major is None or minor is None:
        raise SwapCheckError(f"could not read interface version from {CLIENT_HEADER}")
    return [int(major.group(1)), int(minor.group(1))]


def install_version(
    data_dir: Path,
    sha: str,
    serial: int,
    library: Path,
    *,
    with_assets: bool,
    secret_key: minisign.SecretKey,
) -> Path:
    """Creates `update/versions/<sha>/` with its library, assets, and signed manifest."""
    version_dir = data_dir / "update" / "versions" / sha
    version_dir.mkdir(parents=True, exist_ok=True)
    shutil.copy2(library, version_dir / library_filename())
    if with_assets:
        link_or_copy(CARD_STORE, version_dir / "card-store.tsv")
        shutil.copytree(
            audio.OUTPUT,
            version_dir / "audio",
            copy_function=link_or_copy,
        )
    files: list[dict[str, Any]] = []
    for file_path in sorted(p for p in version_dir.rglob("*") if p.is_file()):
        rel = file_path.relative_to(version_dir).as_posix()
        if rel in ("manifest.json", "manifest.sig"):
            continue
        digest = hashlib.sha256()
        size = 0
        with file_path.open("rb") as handle:
            for chunk in iter(lambda: handle.read(1 << 16), b""):
                size += len(chunk)
                digest.update(chunk)
        files.append(
            {
                "path": rel,
                "sha256": digest.hexdigest(),
                "size": size,
                "group": "base",
            }
        )
    manifest = {
        "format": 1,
        "serial": serial,
        "sha": sha,
        "built_at": "2026-12-01T00:00:00Z",
        "platform": platform_name(),
        "interface": interface_version(),
        "save_format": 1,
        "files": files,
    }
    manifest_bytes = (json.dumps(manifest, indent=2) + "\n").encode("utf-8")
    signature = minisign.sign(
        secret_key,
        manifest_bytes,
        trusted_comment=f"timestamp:1764669600\tfile:manifest.json",
    )
    (version_dir / "manifest.sig").write_bytes(signature)
    (version_dir / "manifest.json").write_bytes(manifest_bytes)
    return version_dir


def write_current(data_dir: Path, sha: str, serial: int = 1) -> Path:
    update_dir = data_dir / "update"
    update_dir.mkdir(parents=True, exist_ok=True)
    path = update_dir / "current.json"
    current = {
        "format": 1,
        "channel": "public",
        "current": sha,
        "previous": None,
        "pending": None,
        "serial": serial,
        "bad": [],
    }
    path.write_text(json.dumps(current, indent=2) + "\n", encoding="utf-8")
    return path


def read_current(data_dir: Path) -> dict[str, Any]:
    path = data_dir / "update" / "current.json"
    return json.loads(path.read_text(encoding="utf-8"))


def write_settings(data_dir: Path) -> bytes:
    """Writes a `settings.json` in the data folder and returns its exact bytes."""
    data_dir.mkdir(parents=True, exist_ok=True)
    raw = (
        json.dumps(
            {
                "version": 2,
                "effort": SAVED_EFFORT,
                "calibrated_effort": 50,
                "analytics_answered": True,
            },
            indent=2,
        )
        + "\n"
    ).encode("utf-8")
    (data_dir / "settings.json").write_bytes(raw)
    return raw


def run_host(host: Path, home: Path, args: list[str]) -> RunResult:
    """Starts `vellum_desktop` with `home` as `HOME` (or `APPDATA` on Windows) and parses its
    `test-hooks` output lines."""
    env = {k: v for k, v in os.environ.items() if k != "VELLUM_PROFILE"}
    if sys.platform == "win32":
        env["APPDATA"] = str(home)
    else:
        env["HOME"] = str(home)
        if sys.platform.startswith("linux"):
            env.pop("XDG_DATA_HOME", None)
    env["VELLUM_NO_DIALOG"] = "1"

    process = subprocess.Popen(
        [str(host), *args],
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
    )
    output_stream = process.stdout
    if output_stream is None:
        raise SwapCheckError("host output is not a pipe")
    watchdog = threading.Timer(PROCESS_TIMEOUT_S, process.kill)
    watchdog.start()
    lines: list[str] = []
    try:
        for line in output_stream:
            lines.append(line.rstrip("\n"))
        returncode = process.wait(timeout=PROCESS_TIMEOUT_S)
    except subprocess.TimeoutExpired as error:
        process.kill()
        process.wait()
        raise SwapCheckError(
            f"host timed out after {PROCESS_TIMEOUT_S}s:\n" + "\n".join(lines)
        ) from error
    finally:
        watchdog.cancel()
        output_stream.close()

    build_info: dict[str, Any] | None = None
    handoff: dict[str, Any] | None = None
    handoff_before: dict[str, Any] | None = None
    settings_before: bytes | None = None
    closed_threads: list[int] = []
    swap_ms: int | None = None
    for line in lines:
        if line.startswith("test-hook: build-info "):
            build_info = json.loads(line.removeprefix("test-hook: build-info "))
        elif line.startswith("test-hook: handoff "):
            handoff = json.loads(line.removeprefix("test-hook: handoff "))
        elif line.startswith("test-hook: handoff-before "):
            handoff_before = json.loads(line.removeprefix("test-hook: handoff-before "))
        elif line.startswith("test-hook: settings-before "):
            hexed = line.removeprefix("test-hook: settings-before ")
            settings_before = None if hexed == "none" else bytes.fromhex(hexed)
        elif line.startswith("test-hook: closed-threads "):
            closed_threads.append(int(line.removeprefix("test-hook: closed-threads ")))
        elif match := SWAP_MS_RE.search(line):
            swap_ms = int(match.group(1))
    return RunResult(
        returncode=returncode,
        output="\n".join(lines),
        build_info=build_info,
        handoff=handoff,
        handoff_before=handoff_before,
        settings_before=settings_before,
        closed_threads=closed_threads,
        swap_ms=swap_ms,
    )


def check_happy_swap(
    host: Path,
    lib_first: Path,
    lib_second: Path,
    home: Path,
    *,
    layer: bool,
    secret_key: minisign.SecretKey,
    public_key_path: Path,
) -> int | None:
    """Case 1: swap from `COMMIT_FIRST` to `COMMIT_SECOND` and verify build info, handoff,
    unchanged `settings.json`, and zero closed threads."""
    label = "layer" if layer else "offscreen"
    data_dir = data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
    )
    install_version(
        data_dir,
        COMMIT_SECOND,
        2,
        lib_second,
        with_assets=True,
        secret_key=secret_key,
    )
    write_current(data_dir, COMMIT_FIRST, serial=1)

    # A first launch calibrates and migrates `settings.json`, which rewrites it. Launch once
    # without a swap so that the file the swap run starts from is the settled one.
    settle = run_host(
        host,
        home,
        [
            "--public-key",
            str(public_key_path),
            "--offscreen",
            "--for",
            str(SWAP_RUN_MS),
        ],
    )
    if settle.returncode != 0:
        raise SwapCheckError(
            f"{label} swap: the settling launch exited with status "
            f"{settle.returncode}:\n{settle.output}"
        )

    args = [
        "--public-key",
        str(public_key_path),
        "--offscreen",
        *(["--layer"] if layer else []),
        "--for",
        str(SWAP_RUN_MS),
        "--swap-to",
        COMMIT_SECOND,
        "--after-frames",
        str(AFTER_FRAMES),
        "--start-handoff",
        json.dumps({"screen": "start", "start": START_FORM}),
    ]
    result = run_host(host, home, args)
    if result.returncode != 0:
        raise SwapCheckError(
            f"{label} swap exited with status {result.returncode}:\n{result.output}"
        )
    if result.swap_ms is None:
        raise SwapCheckError(
            f"{label} swap: second library never drew a frame after the swap:\n{result.output}"
        )
    if result.build_info is None or result.build_info.get("commit") != COMMIT_SECOND:
        raise SwapCheckError(
            f"{label} swap: expected build-info commit {COMMIT_SECOND}, "
            f"got {result.build_info!r}:\n{result.output}"
        )
    if result.handoff is None:
        raise SwapCheckError(f"{label} swap: host printed no handoff:\n{result.output}")
    if result.handoff_before is None or result.settings_before is None:
        raise SwapCheckError(
            f"{label} swap: host printed no state from just before the swap:\n{result.output}"
        )
    # The first library must hold the given values, or the comparison below proves nothing.
    if result.handoff_before.get("start") != START_FORM:
        raise SwapCheckError(
            f"{label} swap: the first library's Start form is not the one given: "
            f"expected {START_FORM!r}, got {result.handoff_before!r}"
        )
    for handoff in (result.handoff_before, result.handoff):
        if handoff.get("screen") != "start":
            raise SwapCheckError(
                f"{label} swap: expected handoff screen 'start', got {handoff!r}"
            )
    if result.handoff.get("start") != result.handoff_before.get("start"):
        raise SwapCheckError(
            f"{label} swap: the replacement's Start form "
            f"{result.handoff.get('start')!r} differs from the first library's "
            f"{result.handoff_before.get('start')!r}"
        )
    if not result.closed_threads or result.closed_threads[0] != 0:
        raise SwapCheckError(
            f"{label} swap: expected first library closed-threads == 0, "
            f"got {result.closed_threads!r}:\n{result.output}"
        )
    # The bytes were read after startup calibration, which may rewrite the file (it saves the
    # measured level, processor and core count), so any change now came from the swap.
    settings_after = (data_dir / "settings.json").read_bytes()
    if settings_after != result.settings_before:
        raise SwapCheckError(
            f"{label} swap: settings.json changed across the swap:\n"
            f"before: {result.settings_before!r}\nafter:  {settings_after!r}"
        )
    return result.swap_ms


def check_null_start(
    host: Path,
    lib_first: Path,
    stub_null: Path,
    home: Path,
    *,
    secret_key: minisign.SecretKey,
    public_key_path: Path,
) -> None:
    """Case 2: second library returns NULL on start; host falls back to the first library and
    marks the failing commit `bad` in `current.json`."""
    data_dir = data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
    )
    install_version(
        data_dir,
        COMMIT_STUB,
        2,
        stub_null,
        with_assets=False,
        secret_key=secret_key,
    )
    write_current(data_dir, COMMIT_FIRST, serial=1)

    args = [
        "--public-key",
        str(public_key_path),
        "--offscreen",
        "--for",
        str(SWAP_RUN_MS),
        "--swap-to",
        COMMIT_STUB,
        "--after-frames",
        str(AFTER_FRAMES),
    ]
    result = run_host(host, home, args)
    if result.returncode != 0:
        raise SwapCheckError(
            f"null-start case exited with status {result.returncode}:\n{result.output}"
        )
    if result.build_info is None or result.build_info.get("commit") != COMMIT_FIRST:
        raise SwapCheckError(
            f"null-start case: expected fallback to {COMMIT_FIRST}, "
            f"got {result.build_info!r}:\n{result.output}"
        )
    current = read_current(data_dir)
    if current.get("current") != COMMIT_FIRST:
        raise SwapCheckError(
            f"null-start case: expected current == {COMMIT_FIRST}, got {current!r}"
        )
    if current.get("pending") is not None:
        raise SwapCheckError(
            f"null-start case: expected pending to be cleared, got {current!r}"
        )
    if COMMIT_STUB not in current.get("bad", []):
        raise SwapCheckError(
            f"null-start case: expected {COMMIT_STUB} in bad, got {current!r}"
        )


def check_abort_recovery(
    host: Path,
    lib_first: Path,
    stub_abort: Path,
    home: Path,
    *,
    secret_key: minisign.SecretKey,
    public_key_path: Path,
) -> None:
    """Case 3: second library aborts on its first frame, leaving `pending` set; the next
    launch marks it `bad` and runs `current`."""
    data_dir = data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
    )
    install_version(
        data_dir,
        COMMIT_STUB,
        2,
        stub_abort,
        with_assets=False,
        secret_key=secret_key,
    )
    write_current(data_dir, COMMIT_FIRST, serial=1)

    crash = run_host(
        host,
        home,
        [
            "--public-key",
            str(public_key_path),
            "--offscreen",
            "--for",
            str(SWAP_RUN_MS),
            "--swap-to",
            COMMIT_STUB,
            "--after-frames",
            str(AFTER_FRAMES),
        ],
    )
    if crash.returncode == 0:
        raise SwapCheckError(
            f"abort case: expected host to abort, but it exited 0:\n{crash.output}"
        )
    after_crash = read_current(data_dir)
    if after_crash.get("pending") != COMMIT_STUB:
        raise SwapCheckError(
            f"abort case: expected pending == {COMMIT_STUB} after crash, got {after_crash!r}"
        )

    recovery = run_host(
        host,
        home,
        [
            "--public-key",
            str(public_key_path),
            "--offscreen",
            "--for",
            str(RECOVERY_RUN_MS),
        ],
    )
    if recovery.returncode != 0:
        raise SwapCheckError(
            f"abort recovery exited with status {recovery.returncode}:\n{recovery.output}"
        )
    if recovery.build_info is None or recovery.build_info.get("commit") != COMMIT_FIRST:
        raise SwapCheckError(
            f"abort recovery: expected {COMMIT_FIRST}, "
            f"got {recovery.build_info!r}:\n{recovery.output}"
        )
    after_recovery = read_current(data_dir)
    if after_recovery.get("current") != COMMIT_FIRST:
        raise SwapCheckError(
            f"abort recovery: expected current == {COMMIT_FIRST}, got {after_recovery!r}"
        )
    if after_recovery.get("pending") is not None:
        raise SwapCheckError(
            f"abort recovery: expected pending to be cleared, got {after_recovery!r}"
        )
    if COMMIT_STUB not in after_recovery.get("bad", []):
        raise SwapCheckError(
            f"abort recovery: expected {COMMIT_STUB} in bad, got {after_recovery!r}"
        )


def check_tampered_swap(
    host: Path,
    lib_first: Path,
    stub_abort: Path,
    home: Path,
    *,
    secret_key: minisign.SecretKey,
    public_key_path: Path,
) -> None:
    """Case 4: swap target has an invalid signature (even with an aborting library); host refuses
    it before calling the loader, marks it `bad`, and falls back to `COMMIT_FIRST`."""
    data_dir = data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
    )
    bad_dir = install_version(
        data_dir,
        COMMIT_STUB,
        2,
        stub_abort,
        with_assets=False,
        secret_key=secret_key,
    )
    (bad_dir / "manifest.sig").unlink()
    write_current(data_dir, COMMIT_FIRST, serial=1)

    result = run_host(
        host,
        home,
        [
            "--public-key",
            str(public_key_path),
            "--offscreen",
            "--for",
            str(SWAP_RUN_MS),
            "--swap-to",
            COMMIT_STUB,
            "--after-frames",
            str(AFTER_FRAMES),
        ],
    )
    if result.returncode != 0:
        raise SwapCheckError(
            f"tampered swap exited with status {result.returncode}:\n{result.output}"
        )
    if result.build_info is None or result.build_info.get("commit") != COMMIT_FIRST:
        raise SwapCheckError(
            f"tampered swap: expected fallback to {COMMIT_FIRST}, "
            f"got {result.build_info!r}:\n{result.output}"
        )
    current = read_current(data_dir)
    if current.get("current") != COMMIT_FIRST or current.get("pending") is not None:
        raise SwapCheckError(
            f"tampered swap: unexpected current.json state: {current!r}"
        )
    if COMMIT_STUB not in current.get("bad", []):
        raise SwapCheckError(
            f"tampered swap: expected {COMMIT_STUB} in bad, got {current!r}"
        )


def run() -> None:
    """Builds the host and two distinct game libraries and runs all swap check cases."""
    host = build_host()
    with tempfile.TemporaryDirectory(prefix="vellum-swap-check-") as scratch_str:
        scratch = Path(scratch_str)
        secret_key = minisign.generate()
        public_key_path = scratch / "public.key"
        public_key_path.write_text(secret_key.public().file_text(), encoding="utf-8")

        lib_first = build_game_library(
            COMMIT_FIRST, scratch / f"first-{library_filename()}"
        )
        lib_second = build_game_library(
            COMMIT_SECOND, scratch / f"second-{library_filename()}"
        )
        host_mb = host.executable.stat().st_size / 1e6
        lib_mb = lib_first.stat().st_size / 1e6

        offscreen_ms = check_happy_swap(
            host.executable,
            lib_first,
            lib_second,
            scratch / "case-offscreen",
            layer=False,
            secret_key=secret_key,
            public_key_path=public_key_path,
        )
        layer_ms: int | None = None
        if sys.platform == "darwin":
            layer_ms = check_happy_swap(
                host.executable,
                lib_first,
                lib_second,
                scratch / "case-layer",
                layer=True,
                secret_key=secret_key,
                public_key_path=public_key_path,
            )
        check_null_start(
            host.executable,
            lib_first,
            host.stub_null_start,
            scratch / "case-null",
            secret_key=secret_key,
            public_key_path=public_key_path,
        )
        check_abort_recovery(
            host.executable,
            lib_first,
            host.stub_abort_frame,
            scratch / "case-abort",
            secret_key=secret_key,
            public_key_path=public_key_path,
        )
        check_tampered_swap(
            host.executable,
            lib_first,
            host.stub_abort_frame,
            scratch / "case-tampered",
            secret_key=secret_key,
            public_key_path=public_key_path,
        )

        timings = [f"offscreen swap {offscreen_ms} ms"]
        if layer_ms is not None:
            timings.append(f"layer swap {layer_ms} ms")
        print(
            f"native-swap: host {host_mb:.1f} MB, library {lib_mb:.1f} MB; "
            + ", ".join(timings),
            flush=True,
        )
