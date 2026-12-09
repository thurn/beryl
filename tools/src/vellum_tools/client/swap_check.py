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
from collections.abc import Callable
from dataclasses import dataclass
from pathlib import Path
from typing import Any

from .. import audio, paths as repo_paths, system
from ..publish import minisign
from . import paths, phone_build
from .swap_run import (  # noqa: F401
    NATIVE,
    PROCESS_TIMEOUT_S,
    RunResult,
    SwapCheckError,
    Target,
    run_host,
)

COMMIT_FIRST = "1111111111111111111111111111111111111111"
COMMIT_SECOND = "2222222222222222222222222222222222222222"
# Matches the default `STUB_COMMIT` in `client/crates/vellum_desktop/tests/stubs/stub_common.h`.
COMMIT_STUB = "0000000000000000000000000000000000000000"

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
START_FORM: dict[str, int | str | bool] = {
    "deck": "dimir-hogaak",
    "effort": SAVED_EFFORT,
    "fair": True,
    "seed": "swap-check-seed",
}
AFTER_FRAMES = 30
SWAP_RUN_MS = 5000
RECOVERY_RUN_MS = 1000


@dataclass(frozen=True)
class HostBuild:
    executable: Path
    stub_null_start: Path
    stub_abort_frame: Path


def host_build_command(target_dir: Path) -> list[str]:
    """The native `cargo build` of `vellum_desktop` with `test-hooks`."""
    return [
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


def build_host(
    command: list[str] | None = None,
    env: dict[str, str] | None = None,
    target: Target = NATIVE,
) -> HostBuild:
    """Builds `vellum_desktop` with `test-hooks` and locates the executable and C test stubs.
    `command` is the cargo command that builds it, which must print JSON messages, and by
    default builds for this system in its own target directory."""
    if command is None:
        # Cargo's top-level executable is shared by both feature sets. Keep this host in its
        # own target directory so a regular build cannot replace it before the swap runs.
        command = host_build_command(paths.WORKSPACE / "target" / "native-swap-host")
    with system.file_lock(paths.build_lock()):
        built = subprocess.run(
            command,
            cwd=paths.WORKSPACE,
            env=env,
            stdout=subprocess.PIPE,
            text=True,
        )
    if built.returncode != 0:
        raise SwapCheckError("cargo could not build vellum_desktop with test-hooks")
    executable: Path | None = None
    stub_env: dict[str, str] = {}
    out_dir: Path | None = None
    for line in built.stdout.splitlines():
        if not line.startswith("{"):
            continue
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
            candidate = out_dir / "stubs" / target.stub_filename(stub_name)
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
    target: Target,
) -> Path:
    """Creates `update/versions/<sha>/` with its library, assets, and signed manifest."""
    version_dir = data_dir / "update" / "versions" / sha
    version_dir.mkdir(parents=True, exist_ok=True)
    shutil.copy2(library, version_dir / target.library_filename)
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
        "platform": target.platform_name,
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


def check_happy_swap(
    host: Path,
    lib_first: Path,
    lib_second: Path,
    home: Path,
    *,
    layer: bool,
    secret_key: minisign.SecretKey,
    public_key_path: Path,
    target: Target,
) -> int | None:
    """Case 1: swap from `COMMIT_FIRST` to `COMMIT_SECOND` and verify build info, handoff,
    unchanged `settings.json`, and zero closed threads."""
    label = "layer" if layer else "offscreen"
    data_dir = target.data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
        target=target,
    )
    install_version(
        data_dir,
        COMMIT_SECOND,
        2,
        lib_second,
        with_assets=True,
        secret_key=secret_key,
        target=target,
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
        target,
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
    result = run_host(host, home, args, target)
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
    target: Target,
) -> None:
    """Case 2: second library returns NULL on start; host falls back to the first library and
    marks the failing commit `bad` in `current.json`."""
    data_dir = target.data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
        target=target,
    )
    install_version(
        data_dir,
        COMMIT_STUB,
        2,
        stub_null,
        with_assets=False,
        secret_key=secret_key,
        target=target,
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
    result = run_host(host, home, args, target)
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
    target: Target,
) -> None:
    """Case 3: second library aborts on its first frame, leaving `pending` set; the next
    launch marks it `bad` and runs `current`."""
    data_dir = target.data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
        target=target,
    )
    install_version(
        data_dir,
        COMMIT_STUB,
        2,
        stub_abort,
        with_assets=False,
        secret_key=secret_key,
        target=target,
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
        target,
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
        target,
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
    target: Target,
) -> None:
    """Case 4: swap target has an invalid signature (even with an aborting library); host refuses
    it before calling the loader, marks it `bad`, and falls back to `COMMIT_FIRST`."""
    data_dir = target.data_dir_for_home(home)
    write_settings(data_dir)
    install_version(
        data_dir,
        COMMIT_FIRST,
        1,
        lib_first,
        with_assets=True,
        secret_key=secret_key,
        target=target,
    )
    bad_dir = install_version(
        data_dir,
        COMMIT_STUB,
        2,
        stub_abort,
        with_assets=False,
        secret_key=secret_key,
        target=target,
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
        target,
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
    run_cases(build_host(), build_game_library, NATIVE, "native-swap")


def run_cases(
    host: HostBuild,
    build_library: Callable[[str, Path], Path],
    target: Target,
    name: str,
) -> None:
    """Runs the swap cases against `host` for `target`, building each of the two game libraries
    with `build_library(commit, destination)`, and prints a summary line that starts with `name`.
    """
    with tempfile.TemporaryDirectory(prefix="vellum-swap-check-") as scratch_str:
        scratch = Path(scratch_str)
        secret_key = minisign.generate()
        public_key_path = scratch / "public.key"
        public_key_path.write_text(secret_key.public().file_text(), encoding="utf-8")
        lib_first = build_library(
            COMMIT_FIRST, scratch / f"first-{target.library_filename}"
        )
        lib_second = build_library(
            COMMIT_SECOND, scratch / f"second-{target.library_filename}"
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
            target=target,
        )
        layer_ms: int | None = None
        if target.os == "darwin":
            layer_ms = check_happy_swap(
                host.executable,
                lib_first,
                lib_second,
                scratch / "case-layer",
                layer=True,
                secret_key=secret_key,
                public_key_path=public_key_path,
                target=target,
            )
        check_null_start(
            host.executable,
            lib_first,
            host.stub_null_start,
            scratch / "case-null",
            secret_key=secret_key,
            public_key_path=public_key_path,
            target=target,
        )
        check_abort_recovery(
            host.executable,
            lib_first,
            host.stub_abort_frame,
            scratch / "case-abort",
            secret_key=secret_key,
            public_key_path=public_key_path,
            target=target,
        )
        check_tampered_swap(
            host.executable,
            lib_first,
            host.stub_abort_frame,
            scratch / "case-tampered",
            secret_key=secret_key,
            public_key_path=public_key_path,
            target=target,
        )

        timings = [f"offscreen swap {offscreen_ms} ms"]
        if layer_ms is not None:
            timings.append(f"layer swap {layer_ms} ms")
        print(
            f"{name}: host {host_mb:.1f} MB, library {lib_mb:.1f} MB; "
            + ", ".join(timings),
            flush=True,
        )
