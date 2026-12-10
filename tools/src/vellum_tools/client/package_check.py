"""Smoke of the packaged desktop host with its seed library (`native-package` on macOS,
`client-windows-package` under Wine).

`app.smoke()` starts the static `vellum` binary. The form that ships is different: the host
(`vellum_desktop`) loading the seed library from a package the publish tool built. This module
builds that package with the publish tool's packers, in their ad-hoc (macOS) and unsigned
(Windows) modes, so no upload, certificate or secret is involved, and starts the packaged host
under a temporary home folder, so the real data and update folders are never touched.

The host and library are built with the host's `test-hooks` feature, the only way to give a
host a public key to trust, since the package's manifest is signed with a key made for the run,
and to run it offscreen for a fixed time. Neither changes how the host picks the seed or loads
the library. The seed's card store and audio files come from the checkout, under the names the
release build gives them (`release_build.default_data_files`).

On macOS the host inside `Vellum.app` runs. On Windows `VellumSetup.exe` runs under Wine and
installs into a temporary folder (the `VELLUM_TEST_*` variables the installer reads in a
`test-hooks` build), then starts the installed host with the installer's own flags and waits for
it, so the installed host's output and exit status reach this module.

Both cases assert what `app.smoke()` asserts of the static binary where it applies: the host
presents frames (`offscreen: <n> frames`) and exits 0. They also assert that the library
loaded is the seed's commit while the data folder has no downloaded version, which shows the
seed was selected and loaded. A shipped library has no image origin option, so the check cannot
name `nowhere` for it. The start screen requests no card image, and the process runs with its
proxy variables pointing at a closed local port so that a request would fail.
"""

from __future__ import annotations

import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import threading
from pathlib import Path

from .. import paths as repo_paths, system, windows_cross
from ..publish import manifest, minisign, pack_macos, pack_windows
from . import paths, release_build, swap_check

COMMIT = "3333333333333333333333333333333333333333"
SERIAL = 1
RUN_MS = 3000
PROCESS_TIMEOUT_S = 120
# What the host prints when its offscreen run ends.
FRAMES_RE: re.Pattern[str] = re.compile(r"^offscreen: (\d+) frames in \d+ ms$")
BUILD_INFO = "test-hook: build-info "
# Closed on every machine: nothing listens on the discard port, so a request through it fails.
DEAD_PROXY = "http://127.0.0.1:9"
UNINSTALL_KEY = "Software\\VellumPackageCheck"


class PackageCheckError(RuntimeError):
    """Why a packaged-host check failed."""


def stage_build(
    built: Path,
    platform: str,
    host: Path,
    library: Path,
    secret_key: minisign.SecretKey,
) -> tuple[bytes, bytes]:
    """Lays the release build folder the packers read (`host`, `library`, the card store and the
    audio files) in `built`, and returns the seed's manifest and its signature."""
    win = platform == "windows-x64"
    plat = "win32" if win else "darwin"
    built.mkdir(parents=True, exist_ok=True)
    shutil.copy2(host, built / release_build.host_name(plat))
    shutil.copy2(library, built / release_build.library_name(plat))
    # The release build's own names, so a seed laid out where the library does not look fails
    # here rather than in a player's installed app.
    for source, name in release_build.default_data_files(repo_paths.REPO):
        if release_build.file_group(name) != "base":
            continue
        dest = built / name
        if source.is_dir():
            shutil.copytree(source, dest, copy_function=swap_check.link_or_copy)
        else:
            dest.parent.mkdir(parents=True, exist_ok=True)
            swap_check.link_or_copy(source, dest)
    entries = []
    for file in sorted(p for p in built.rglob("*") if p.is_file()):
        rel = file.relative_to(built).as_posix()
        if rel == release_build.host_name(plat):
            continue
        digest = hashlib.sha256(file.read_bytes()).hexdigest()
        entries.append(manifest.FileEntry(rel, digest, file.stat().st_size))
    major, minor = swap_check.interface_version()
    seed = manifest.build(
        SERIAL,
        COMMIT,
        "2026-12-01T00:00:00Z",
        platform,
        (major, minor),
        1,
        entries,
        [],
    )
    body = manifest.to_bytes(seed)
    signature = minisign.sign(
        secret_key, body, trusted_comment="timestamp:1764669600\tfile:manifest.json"
    )
    return body, signature


def run(
    command: list[str], env: dict[str, str], cwd: Path | None = None
) -> tuple[int, list[str]]:
    """Runs `command` to its end and gives its exit status and output lines. A hang is killed
    after `PROCESS_TIMEOUT_S`."""
    process = subprocess.Popen(
        command,
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.STDOUT,
        text=True,
        env=env,
        cwd=cwd,
    )
    output = process.stdout
    if output is None:
        raise PackageCheckError("the process's output is not a pipe")
    watchdog = threading.Timer(PROCESS_TIMEOUT_S, process.kill)
    watchdog.start()
    try:
        lines = [line.rstrip("\n") for line in output]
        return process.wait(), lines
    finally:
        watchdog.cancel()
        output.close()
        if process.poll() is None:
            process.kill()
            process.wait()


def offline(env: dict[str, str]) -> dict[str, str]:
    """`env` with every proxy variable pointing at a closed port, and no `VELLUM_PROFILE`."""
    out = {k: v for k, v in env.items() if k != "VELLUM_PROFILE"}
    for name in ("HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY"):
        out[name] = DEAD_PROXY
        out[name.lower()] = DEAD_PROXY
    out["NO_PROXY"] = ""
    out["VELLUM_NO_DIALOG"] = "1"
    return out


def check_run(label: str, code: int, lines: list[str], data_dir: Path) -> int:
    """Asserts a packaged host's run: exit 0, frames presented, the seed's library loaded and no
    version downloaded. Gives the number of frames."""
    output = "\n".join(lines)
    if code != 0:
        raise PackageCheckError(f"{label} exited with status {code}:\n{output}")
    frames = next(
        (int(m.group(1)) for line in lines if (m := FRAMES_RE.match(line))), None
    )
    if not frames:
        raise PackageCheckError(f"{label} presented no frames:\n{output}")
    info = next(
        (
            json.loads(line.removeprefix(BUILD_INFO))
            for line in lines
            if line.startswith(BUILD_INFO)
        ),
        None,
    )
    if info is None or info.get("commit") != COMMIT:
        raise PackageCheckError(
            f"{label} did not load the seed library ({COMMIT}); build info {info!r}:\n{output}"
        )
    if (data_dir / "update" / "versions").exists():
        raise PackageCheckError(f"{label} ran a downloaded version, not the seed")
    return frames


def macos() -> None:
    """Packs `Vellum.app` ad hoc and runs its host offscreen with a temporary home folder."""
    host = swap_check.build_host()
    with tempfile.TemporaryDirectory(prefix="vellum-package-check-") as scratch_name:
        scratch = Path(scratch_name)
        secret_key = minisign.generate()
        key_file = scratch / "public.key"
        key_file.write_text(secret_key.public().file_text(), encoding="utf-8")
        library = swap_check.build_game_library(COMMIT, scratch / "game.dylib")
        built = scratch / "built"
        body, signature = stage_build(
            built, "macos-arm64", host.executable, library, secret_key
        )
        package = pack_macos.pack(
            COMMIT,
            built,
            body,
            signature,
            out_dir=scratch / "package",
            identity=pack_macos.ADHOC_IDENTITY,
        )
        executable = package.app / "Contents" / "MacOS" / pack_macos.APP_NAME
        home = scratch / "home"
        home.mkdir()
        env = offline({**os.environ, "HOME": str(home)})
        code, lines = run(
            [str(executable), "--public-key", str(key_file)]
            + ["--offscreen", "--for", str(RUN_MS)],
            env,
        )
        frames = check_run(
            "the packaged host", code, lines, swap_check.NATIVE.data_dir_for_home(home)
        )
        print(f"native-package: {frames} frames from the seed library in Vellum.app")


def build_windows_artifacts(commit: str) -> tuple[Path, Path]:
    """Cross-builds the `test-hooks` host and the game library for Windows into the workspace's
    `target/windows-package`, and gives their paths."""
    lacking = windows_cross.missing()
    if lacking is not None:
        raise PackageCheckError(lacking)
    target_dir = paths.WORKSPACE / "target" / "windows-package"
    base = ["cargo", "xwin"]
    flags = ["--locked", "--target", windows_cross.TARGET]
    flags += ["--target-dir", str(target_dir)]
    for setting in windows_cross.CHECK_PROFILE_CONFIG:
        flags += ["--config", setting]
    commands = [
        [*base, "build", *flags, "-p", "vellum_desktop", "--features", "test-hooks"],
        [
            *[*base, "rustc", *flags, "-p", "vellum_client", "--lib"],
            *["--crate-type", "cdylib", "--no-default-features"],
        ],
    ]
    env = windows_cross.environment({**os.environ, "VELLUM_COMMIT": commit})
    with system.file_lock(paths.build_lock()):
        for command in commands:
            if subprocess.run(command, cwd=paths.WORKSPACE, env=env).returncode != 0:
                raise PackageCheckError(f"{' '.join(command[:4])} failed")
    debug = target_dir / windows_cross.TARGET / "debug"
    host = debug / "vellum_desktop.exe"
    library = debug / release_build.cdylib_name("vellum_client", "win32")
    for file in (host, library):
        if not file.is_file():
            raise PackageCheckError(f"the cross-build left no {file}")
    return host, library


def windows_path(wine: Path, env: dict[str, str], unix: Path) -> str:
    return subprocess.check_output(
        [str(wine), "winepath", "-w", str(unix)], env=env, text=True
    ).strip()


def windows() -> None:
    """Packs `VellumSetup.exe` unsigned and runs it under Wine into a temporary install folder,
    which starts the installed host offscreen."""
    wine, why = windows_cross.wine_ready()
    if wine is None:
        raise PackageCheckError(why or "Wine is missing")
    with tempfile.TemporaryDirectory(prefix="vellum-package-check-") as scratch_name:
        scratch = Path(scratch_name)
        host, library = build_windows_artifacts(COMMIT)
        secret_key = minisign.generate()
        key_file = scratch / "public.key"
        key_file.write_text(secret_key.public().file_text(), encoding="utf-8")
        built = scratch / "built"
        body, signature = stage_build(built, "windows-x64", host, library, secret_key)
        package = pack_windows.pack(
            COMMIT,
            built,
            body,
            signature,
            out_dir=scratch / "package",
            unsigned=True,
        )
        env = windows_cross.wine_environment(wine)
        data, install, menu = (scratch / n for n in ("data", "install", "menu"))
        for folder in (data, menu):
            folder.mkdir()
        key = f"{UNINSTALL_KEY}{os.getpid()}"
        env.update(
            offline(env),
            VELLUM_TEST_INSTALL_DIR=windows_path(wine, env, install),
            VELLUM_TEST_START_MENU_DIR=windows_path(wine, env, menu),
            VELLUM_TEST_UNINSTALL_KEY=key,
        )
        try:
            code, lines = run(
                [str(wine), str(package.installer)]
                + ["--public-key", windows_path(wine, env, key_file)]
                + ["--data-dir", windows_path(wine, env, data)]
                + ["--offscreen", "--for", str(RUN_MS)],
                env,
            )
            frames = check_run("the installed host", code, lines, data)
        finally:
            subprocess.run(
                [str(wine), "reg", "delete", f"HKCU\\{key}", "/f"],
                env=env,
                capture_output=True,
            )
        for installed in (install / "Vellum.exe", install / "seed" / "manifest.json"):
            if not installed.is_file():
                raise PackageCheckError(f"the installer left no {installed}")
        print(f"client-windows-package: {frames} frames from the installed host")
