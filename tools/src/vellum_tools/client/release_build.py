"""The release build: builds the shipped binaries from a clean checkout of exactly one commit and
copies them, their debug files and the version's data files into a folder, with a size report.

The checks are here and not in `client/crates/vellum_client/build.rs` because cargo reruns a build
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

from typing import Any

from .. import (
    audio,
    card_images,
    card_store,
    linux_cross,
    paths as repo_paths,
    system,
    windows_cross,
)
from . import linux_icon, paths

# The developer-only variables `bugs.bundle_filing_env` adds to a local bundle's build. A release
# build must not see them.
DEVELOPER_PREFIX = "VELLUM_BUNDLE_BUGS_"
# A release is built only from its commit: every `VELLUM_` variable other than `VELLUM_COMMIT` (such
# as the developer-only ones above, or a stray `VELLUM_CHANNEL`) is dropped, and so are the
# variables that add compiler flags, change the release profile, or run another program in rustc's
# place. Cargo's own settings (`CARGO_HOME`, `PATH`, a cross target's linker, the SDK variables)
# are kept.
PROJECT_PREFIX = "VELLUM_"
COMPILER_PREFIXES = ("CARGO_PROFILE_",)
COMPILER_SUFFIXES = ("RUSTFLAGS", "RUSTDOCFLAGS")
COMPILER_VARIABLES: frozenset[str] = frozenset(
    {
        "RUSTC",
        "RUSTC_WRAPPER",
        "RUSTC_WORKSPACE_WRAPPER",
        "CARGO_BUILD_RUSTC",
        "CARGO_BUILD_RUSTC_WRAPPER",
        "CARGO_BUILD_RUSTC_WORKSPACE_WRAPPER",
    }
)
RELEASE_PROFILE = "release"
SIZE_REPORT = "size-report.json"
# File extensions that mark an image, besides the first bytes of PNG, JPEG and WebP.
IMAGE_EXTENSIONS: frozenset[str] = frozenset(
    {"png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "icns", "ico", "svg"}
)
# The macOS app icon, the one drawing of the app icon, which the Linux release scales to a PNG.
MACOS_ICON: Path = paths.WORKSPACE / "crates" / "vellum_client" / "macos" / "icon.icns"
# The image files a release may hold, with the reason for each.
IMAGE_ALLOWLIST: Path = Path(__file__).with_name("release_images.json")
# Where the library reads the card store and the audio files in a version folder.
CARD_STORE_NAME = "card-store.tsv"
AUDIO_DIR_NAME = "audio"
# A data file at least this large that ships beside the binaries must not also be compiled into
# one of them. A binary changes with every release, so each update would download the file's
# bytes a second time inside it. Smaller files cost little even when duplicated.
COMPILED_IN_MIN_BYTES = 1 << 20
# How many bytes, taken from the middle of such a file, are looked for in each binary.
COMPILED_IN_SAMPLE = 4096
OPTIONAL_GROUPS: tuple[str, ...] = (
    *(f"cards-{lang}" for lang in card_images.LANGUAGES),
    "font-ja",
)


def file_group(rel_path: str) -> str:
    """The download group for a file path relative to the release build output folder."""
    for lang in card_images.LANGUAGES:
        if rel_path == f"data/cards-{lang}.bin":
            return f"cards-{lang}"
    if rel_path.startswith("data/fonts/ja/"):
        return "font-ja"
    return "base"


def default_data_files(root: Path) -> list[tuple[Path, str]]:
    """The base data files and any optional language tables or Japanese fonts in `root`.

    Each name is the file's path in a version folder. The library reads the card store and the
    audio at fixed places there, `card-store.tsv` and `audio/` (`load_card_store` and
    `audio::files::set_version_dir` in `vellum_client`), so those two have no `data/` prefix.
    The library finds the optional tables and fonts by their download group and file name, so
    their folder does not matter."""
    files: list[tuple[Path, str]] = [
        (root / card_store.STORE.relative_to(repo_paths.REPO), CARD_STORE_NAME),
        (root / audio.OUTPUT.relative_to(repo_paths.REPO), AUDIO_DIR_NAME),
    ]
    for lang in card_images.LANGUAGES:
        table = root / "data" / f"cards-{lang}.bin"
        if table.is_file():
            files.append((table, f"data/cards-{lang}.bin"))
    fonts_ja = root / "data" / "fonts" / "ja"
    if fonts_ja.is_dir() and any(p.is_file() for p in fonts_ja.rglob("*")):
        files.append((fonts_ja, "data/fonts/ja"))
    return files


def cdylib_name(stem: str, platform: str | None = None) -> str:
    """The platform's shared-library file name for `stem` (`lib<stem>.dylib`, `<stem>.dll` or
    `lib<stem>.so`)."""
    plat = sys.platform if platform is None else platform
    if plat == "darwin":
        return f"lib{stem}.dylib"
    if plat == "win32":
        return f"{stem}.dll"
    return f"lib{stem}.so"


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
    # The artifact's stem under the target directory's `release` folder. `artifact` adds the
    # platform's executable suffix for a binary, or shared-library prefix and suffix for a cdylib.
    path: str
    # Output file stem in `out_dir`, when different from `path` (e.g. `vellum_game` for the
    # `vellum_client` cdylib).
    output_name: str | None = None

    def arguments(self, target_dir: Path) -> list[str]:
        arguments = [self.subcommand, "--release", "--locked"]
        arguments += ["--target-dir", str(target_dir), "-p", self.package]
        arguments += ["--bin", self.binary] if self.binary else ["--lib"]
        if self.crate_type:
            arguments += ["--crate-type", self.crate_type]
            arguments += ["--message-format", "json-render-diagnostics"]
        if self.no_default_features:
            arguments.append("--no-default-features")
        if self.features:
            arguments += ["--features", ",".join(self.features)]
        return arguments

    def artifact(self, target_dir: Path, platform: str | None = None) -> Path:
        if self.binary:
            plat = sys.platform if platform is None else platform
            name = f"{self.path}.exe" if plat == "win32" else self.path
            return target_dir / RELEASE_PROFILE / name
        if self.crate_type == "cdylib":
            return target_dir / RELEASE_PROFILE / cdylib_name(self.path, platform)
        return target_dir / RELEASE_PROFILE / self.path

    def output(self, platform: str | None = None) -> str:
        """The shipped file name written into `out_dir`."""
        stem = self.output_name or self.path
        if self.binary:
            plat = sys.platform if platform is None else platform
            return f"{stem}.exe" if plat == "win32" else stem
        if self.crate_type == "cdylib":
            return cdylib_name(stem, platform)
        return stem


# The desktop host executable and the game shared library.
HOST_BUILD: Build = Build(
    "build", "vellum_desktop", "vellum_desktop", None, (), False, "vellum_desktop"
)
LIBRARY_BUILD: Build = Build(
    "rustc",
    "vellum_client",
    None,
    "cdylib",
    (),
    True,
    "vellum_client",
    output_name="vellum_game",
)
BUILDS: tuple[Build, ...] = (HOST_BUILD, LIBRARY_BUILD)


def host_name(platform: str | None = None) -> str:
    """The release host executable's file name (`vellum_desktop` on macOS and Linux, or
    `vellum_desktop.exe` on Windows)."""
    return HOST_BUILD.output(platform)


def library_name(platform: str | None = None) -> str:
    """The release game library's file name (`libvellum_game.dylib`, `libvellum_game.so` or
    `vellum_game.dll`)."""
    return LIBRARY_BUILD.output(platform)


def _artifact_from_messages(build: Build, stdout: str, platform: str) -> Path | None:
    """When `cargo rustc` builds a crate type that Cargo.toml does not declare, Cargo writes it
    under `deps/` and names its exact path in `compiler-artifact` JSON lines."""
    if build.crate_type != "cdylib":
        return None
    suffix = Path(cdylib_name(build.path, platform)).suffix
    found: Path | None = None
    for line in stdout.splitlines():
        if not line.startswith("{"):
            continue
        try:
            message = json.loads(line)
        except json.JSONDecodeError:
            continue
        if (
            message.get("reason") == "compiler-artifact"
            and message.get("target", {}).get("name") == build.package
        ):
            for filename in message.get("filenames", ()):
                if filename.endswith(suffix):
                    found = Path(filename)
    return found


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
    """The caller's environment without project or compiler variables, with `VELLUM_COMMIT` set."""
    env = {
        k: v
        for k, v in environ.items()
        if not k.startswith((PROJECT_PREFIX, *COMPILER_PREFIXES))
        and not k.endswith(COMPILER_SUFFIXES)
        and k not in COMPILER_VARIABLES
    }
    env["VELLUM_COMMIT"] = commit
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


def size_options(platform: str) -> list[str]:
    """The `--config` options that split the debug information out and strip the binaries. On
    macOS, `packed` makes a `.dSYM` that still matches the stripped binary (same UUID, with the
    line table); on Windows the linker already writes a `.pdb`."""
    options = ["--config", 'profile.release.strip="symbols"']
    if platform == "darwin":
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


def check_not_compiled_in(binaries: list[Path], data: list[Path]) -> None:
    """Raises `Refused` when one of `binaries` holds a run of bytes from the middle of a file of
    `data` of at least `COMPILED_IN_MIN_BYTES`. This happens when a crate that embeds such a file
    with `include_bytes!`, such as `vellum_card_store` with its `embedded` feature, has that
    feature turned on by another crate's dependency: Cargo merges features across the build.
    """
    samples: list[tuple[Path, bytes]] = []
    for file in data:
        size = file.stat().st_size
        if size < COMPILED_IN_MIN_BYTES:
            continue
        with file.open("rb") as handle:
            handle.seek(size // 2)
            samples.append((file, handle.read(COMPILED_IN_SAMPLE)))
    found: list[str] = []
    for binary in binaries:
        contents = binary.read_bytes()
        found += [
            f"  {file.name} in {binary.name}"
            for file, sample in samples
            if sample in contents
        ]
    if found:
        raise Refused(
            "data files that ship on their own are also compiled into a binary; find the crate "
            "that turns on the embedding feature (`cargo tree -e features -i <crate>`):\n"
            + "\n".join(found)
        )


def size_report(files: list[Path], out_dir: Path) -> dict[str, dict[str, Any]]:
    """Each file's raw and gzip-compressed bytes and download group, by path relative to
    `out_dir`."""
    report: dict[str, dict[str, Any]] = {}
    for file in sorted(files):
        rel = file.relative_to(out_dir).as_posix()
        data = file.read_bytes()
        report[rel] = {
            "raw": len(data),
            "gzip": len(gzip.compress(data, mtime=0)),
            "group": file_group(rel),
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
    cross_windows: bool = False,
    cross_linux: bool | None = None,
    data_files: list[tuple[Path, str]] | None = None,
    allowlist: Path = IMAGE_ALLOWLIST,
) -> dict[str, dict[str, Any]]:
    """Builds the release of `commit` into `out_dir` and returns the size report, also written to
    `out_dir/size-report.json`. Raises `Refused` for a dirty tree, a `HEAD` other than `commit`
    (checked before and after the build), a failed build or an image off the allowlist.
    `root` is the checkout and `workspace` its client workspace, where cargo runs; both default
    to this checkout's. `cross_windows` uses cargo-xwin to build MSVC artifacts. `cross_linux`
    (by default, true on Linux) uses cargo-zigbuild to link against glibc 2.31, so that the host
    runs on Debian stable and Ubuntu 20.04 (`linux_cross`).
    """
    if not re.fullmatch(r"[0-9a-f]{40}", commit):
        raise Refused(f"{commit!r} is not a full commit hash")
    root = root or repo_paths.REPO
    workspace = workspace or paths.WORKSPACE
    target_dir = target_dir or workspace / "target"
    builds = BUILDS if builds is None else builds
    check_clean(commit, run, root, "before the build")
    env = release_environment(os.environ if environ is None else environ, commit)
    if cross_linux is None:
        cross_linux = sys.platform.startswith("linux") and not cross_windows
    platform = "win32" if cross_windows else "linux" if cross_linux else sys.platform
    artifact_dir = target_dir
    if cross_windows:
        artifact_dir = target_dir / windows_cross.TARGET
        env = windows_cross.environment(env)
    elif cross_linux:
        # `cargo zigbuild --target` writes under `<target dir>/<triple>/release`.
        artifact_dir = target_dir / linux_cross.TARGET
        env = linux_cross.environment(env)
        lacking = linux_cross.missing()
        if lacking is not None:
            raise Refused(lacking)
    artifacts: list[tuple[Build, Path]] = []
    for build in builds:
        subcommand, *arguments = build.arguments(target_dir)
        if cross_windows:
            cargo = windows_cross.cargo_command(subcommand)
        elif cross_linux:
            cargo = linux_cross.cargo_command(subcommand)
        else:
            cargo = ["cargo", subcommand]
        command = [*cargo, *arguments, *size_options(platform)]
        with system.file_lock(paths.build_lock()):
            result = run(command, env, workspace)
        if result.returncode != 0:
            raise Refused(f"{' '.join(command)} failed:\n{result.stderr.strip()}")
        found = _artifact_from_messages(
            build, result.stdout, platform
        ) or build.artifact(artifact_dir, platform)
        artifacts.append((build, found))
    check_clean(commit, run, root, "after the build")
    out_dir.mkdir(parents=True, exist_ok=True)
    written: list[Path] = []
    binaries: list[Path] = []
    for build, artifact in artifacts:
        dest_name = build.output(platform)
        written += copy_into(artifact, out_dir / dest_name)
        binaries.append(out_dir / dest_name)
        for debug in debug_files(artifact):
            # Named after the shipped file, so that the publish finds the game library's
            # debug file by its name (`publish.symbols.library_debug_file`).
            debug_name = (
                f"{dest_name}.dSYM"
                if debug.name.endswith(".dSYM")
                else Path(dest_name).with_suffix(debug.suffix).name
            )
            written += copy_into(debug, out_dir / debug_name)
    if data_files is None:
        data_files = default_data_files(root)
        if platform == "linux":
            # The library writes the launcher entry's icon from this file (`launcher` in
            # `vellum_client`).
            icon = out_dir / linux_icon.ICON_NAME
            icon.write_bytes(linux_icon.make(MACOS_ICON.read_bytes()))
            written.append(icon)
    data: list[Path] = []
    for source, name in data_files:
        data += copy_into(source, out_dir / name)
    written += data
    check_not_compiled_in(binaries, data)
    check_images(written, allowlist)
    report = size_report(written, out_dir)
    (out_dir / SIZE_REPORT).write_text(
        json.dumps(report, indent=2, sort_keys=True) + "\n"
    )
    print(json.dumps(report, indent=2, sort_keys=True))
    return report
