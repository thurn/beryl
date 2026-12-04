"""The release build: builds the shipped binaries from a clean checkout of exactly one commit and
copies them, their debug files and the version's data files into a folder, with a size report.

The checks are here and not in `client/crates/beryl_client/build.rs` because cargo reruns a build
script only when `HEAD` moves, so a check there would go stale as soon as a file changed.
"""

from __future__ import annotations

import gzip
import json
import os
import re
import shutil
import subprocess
import sys
from collections.abc import Callable, Mapping
from dataclasses import dataclass
from pathlib import Path

from .. import audio, card_store, paths as repo_paths, system
from . import paths

# The developer-only variables `bugs.bundle_filing_env` adds to a local bundle's build. A release
# build must not see them.
DEVELOPER_PREFIX = "BERYL_BUNDLE_BUGS_"
RELEASE_PROFILE = "release"
SIZE_REPORT = "size-report.json"
# File extensions that mark an image, besides the first bytes of PNG, JPEG and WebP.
IMAGE_EXTENSIONS: frozenset[str] = frozenset(
    {"png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "icns", "ico", "svg"}
)
# The image files a release may hold, with the reason for each.
IMAGE_ALLOWLIST: Path = Path(__file__).with_name("release_images.json")


@dataclass(frozen=True)
class Build:
    """One whole cargo invocation and the file it produces."""

    # `build` or `rustc`.
    subcommand: str
    package: str
    # The target: `--bin <name>` for a binary, `--lib` for a library.
    binary: str | None
    # `--crate-type`, where one is given (a `rustc` build only).
    crate_type: str | None
    features: tuple[str, ...]
    no_default_features: bool
    # The artifact's path under the target directory's `release` folder, without the platform's
    # executable suffix, which `artifact` adds for a binary.
    path: str

    def arguments(self, target_dir: Path) -> list[str]:
        arguments = [self.subcommand, "--release", "--locked"]
        arguments += ["--target-dir", str(target_dir), "-p", self.package]
        arguments += ["--bin", self.binary] if self.binary else ["--lib"]
        if self.crate_type:
            arguments += ["--crate-type", self.crate_type]
        if self.no_default_features:
            arguments.append("--no-default-features")
        if self.features:
            arguments += ["--features", ",".join(self.features)]
        return arguments

    def artifact(self, target_dir: Path) -> Path:
        path = target_dir / RELEASE_PROFILE / self.path
        return system.exe(path) if self.binary else path


# What to build. The host and the game library are added here when they land.
BUILDS: tuple[Build, ...] = (
    Build("build", "beryl_client", "beryl", None, (), False, "beryl"),
)


class Refused(Exception):
    """The tree is not a clean checkout of the commit, or the outputs hold a forbidden image."""


# Runs a command in a folder with an environment and returns its result, without raising.
Runner = Callable[
    [list[str], Mapping[str, str] | None, Path], "subprocess.CompletedProcess[str]"
]


def run_command(
    command: list[str], env: Mapping[str, str] | None, cwd: Path
) -> subprocess.CompletedProcess[str]:
    return subprocess.run(
        command,
        cwd=cwd,
        env=None if env is None else dict(env),
        check=False,
        capture_output=True,
        text=True,
    )


def release_environment(environ: Mapping[str, str], commit: str) -> dict[str, str]:
    """The caller's environment without the developer-only variables, with `BERYL_COMMIT` set."""
    env = {k: v for k, v in environ.items() if not k.startswith(DEVELOPER_PREFIX)}
    env["BERYL_COMMIT"] = commit
    return env


def check_clean(commit: str, run: Runner, root: Path, when: str) -> None:
    """Raises `Refused` unless `root` has no uncommitted or untracked file and `HEAD` is
    `commit`. `when` says whether this is before or after the build."""
    status = run(["git", "status", "--porcelain"], None, root)
    if status.returncode != 0:
        raise Refused(f"{when}: git status failed: {status.stderr.strip()}")
    if status.stdout.strip():
        raise Refused(
            f"{when}: the tree has uncommitted or untracked files:\n{status.stdout.rstrip()}"
        )
    head = run(["git", "rev-parse", "HEAD"], None, root)
    if head.returncode != 0:
        raise Refused(f"{when}: git rev-parse HEAD failed: {head.stderr.strip()}")
    if head.stdout.strip() != commit:
        raise Refused(
            f"{when}: HEAD is {head.stdout.strip()}, not the commit to release, {commit}"
        )


def size_options() -> list[str]:
    """The `--config` options that split the debug information out and strip the binaries. On
    macOS, `packed` makes a `.dSYM` that still matches the stripped binary (same UUID, with the
    line table); on Windows the linker already writes a `.pdb`."""
    options = ["--config", 'profile.release.strip="symbols"']
    if sys.platform == "darwin":
        options += ["--config", 'profile.release.split-debuginfo="packed"']
    return options


def debug_files(artifact: Path) -> list[Path]:
    """The debug files next to `artifact` that exist: a `.dSYM` folder or a `.pdb`."""
    candidates = [
        artifact.with_name(artifact.name + ".dSYM"),
        artifact.with_suffix(".pdb"),
    ]
    return [path for path in candidates if path.exists()]


def copy_into(source: Path, destination: Path) -> list[Path]:
    """Copies a file or folder to `destination`; returns the files written."""
    if source.is_dir():
        shutil.copytree(source, destination, symlinks=True)
        return sorted(p for p in destination.rglob("*") if p.is_file())
    destination.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, destination)
    return [destination]


def image_kind(path: Path) -> str | None:
    """`png`, `jpeg` or `webp` when the file's first bytes say so, else `icns` or the name's
    extension for the other image extensions, else None."""
    with path.open("rb") as handle:
        head = handle.read(12)
    if head.startswith(b"\x89PNG\r\n\x1a\n"):
        return "png"
    if head.startswith(b"\xff\xd8\xff"):
        return "jpeg"
    if head[:4] == b"RIFF" and head[8:12] == b"WEBP":
        return "webp"
    extension = path.suffix.lower().lstrip(".")
    if extension in IMAGE_EXTENSIONS:
        return extension
    return None


def allowed_images(allowlist: Path) -> set[str]:
    return {entry["name"] for entry in json.loads(allowlist.read_text())["allowed"]}


def check_images(files: list[Path], allowlist: Path = IMAGE_ALLOWLIST) -> list[Path]:
    """Lists every image among `files`, by extension and by first bytes. Raises `Refused` when
    one is not on `allowlist` (by file name). Returns the images found."""
    allowed = allowed_images(allowlist)
    images = [file for file in files if image_kind(file)]
    unlisted = [file for file in images if file.name not in allowed]
    if unlisted:
        names = "\n".join(f"  {file} ({image_kind(file)})" for file in unlisted)
        raise Refused(
            f"images not on the allowlist ({allowlist.name}); a package holds no card "
            f"image or artwork:\n{names}"
        )
    return images


def size_report(files: list[Path], out_dir: Path) -> dict[str, dict[str, int]]:
    """Each file's raw and gzip-compressed bytes, by path relative to `out_dir`."""
    report: dict[str, dict[str, int]] = {}
    for file in sorted(files):
        data = file.read_bytes()
        report[file.relative_to(out_dir).as_posix()] = {
            "raw": len(data),
            "gzip": len(gzip.compress(data, mtime=0)),
        }
    return report


def build_release_artifacts(
    commit: str,
    out_dir: Path,
    *,
    run: Runner = run_command,
    environ: Mapping[str, str] | None = None,
    builds: tuple[Build, ...] | None = None,
    root: Path | None = None,
    workspace: Path | None = None,
    target_dir: Path | None = None,
    data_files: list[tuple[Path, str]] | None = None,
    allowlist: Path = IMAGE_ALLOWLIST,
) -> dict[str, dict[str, int]]:
    """Builds the release of `commit` into `out_dir` and returns the size report, also written to
    `out_dir/size-report.json`. Raises `Refused` for a dirty tree, a `HEAD` other than `commit`
    (checked before and after the build), a failed build or an image off the allowlist.
    `root` is the checkout and `workspace` its client workspace, where cargo runs; both default
    to this checkout's.
    """
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise Refused(f"{commit!r} is not a full commit hash")
    root = root or repo_paths.REPO
    workspace = workspace or paths.WORKSPACE
    target_dir = target_dir or workspace / "target"
    builds = BUILDS if builds is None else builds
    check_clean(commit, run, root, "before the build")
    env = release_environment(os.environ if environ is None else environ, commit)
    artifacts: list[Path] = []
    for build in builds:
        command = ["cargo", *build.arguments(target_dir), *size_options()]
        with system.file_lock(paths.build_lock()):
            result = run(command, env, workspace)
        if result.returncode != 0:
            raise Refused(f"{' '.join(command)} failed:\n{result.stderr.strip()}")
        artifacts.append(build.artifact(target_dir))
    check_clean(commit, run, root, "after the build")
    out_dir.mkdir(parents=True, exist_ok=True)
    written: list[Path] = []
    for artifact in artifacts:
        written += copy_into(artifact, out_dir / artifact.name)
        for debug in debug_files(artifact):
            written += copy_into(debug, out_dir / debug.name)
    if data_files is None:
        data_files = [
            (card_store.STORE, f"data/{card_store.STORE.name}"),
            (audio.OUTPUT, "data/audio"),
        ]
    for source, name in data_files:
        written += copy_into(source, out_dir / name)
    check_images(written, allowlist)
    report = size_report(written, out_dir)
    (out_dir / SIZE_REPORT).write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n"
    )
    print(json.dumps(report, indent=2, sort_keys=True))
    return report
