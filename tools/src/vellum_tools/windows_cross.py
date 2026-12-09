"""Cross-compiling the desktop client for Windows and running its tests on Linux.

`cargo-xwin` downloads Microsoft's C runtime and Windows SDK and sets Cargo up to link with
`lld-link` and compile C and C++ with `clang-cl`. `just windows-setup` installs what it needs
without sudo, `just bundle --target windows` builds and packages the release app, and the
`client-windows-build` check builds the debug app, so a Windows-only compile or link error is
found on a machine that does not run Windows. On Linux and macOS, setup also installs Wine so the
`client-windows-test` check can run the Windows tests.
"""

from __future__ import annotations

import argparse
import hashlib
import os
import platform
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
from pathlib import Path

from . import paths, system

TARGET = "x86_64-pc-windows-msvc"
SETUP_COMMAND = "just windows-setup"

# `cargo install --locked cargo-xwin` at this version.
XWIN_VERSION = "0.24.2"

# The tools `cargo-xwin` runs: the C and C++ compiler for MSVC targets, the linker and the
# archiver. `clang` itself is for the build scripts that ask for it by that name.
LLVM_TOOLS = ("clang", "clang-cl", "lld-link", "llvm-lib")

# Where Linux, which has no Homebrew, gets LLVM when its apt packages (`clang lld llvm`) are not
# installed: the official release, checked against the SHA-256 that GitHub shows for the asset.
LLVM_VERSION = "20.1.8"
LLVM_RELEASE = "https://github.com/llvm/llvm-project/releases/download/llvmorg-"
LLVM_ARCHIVES: dict[str, tuple[str, str]] = {
    "linux-x86_64": (
        "LLVM-20.1.8-Linux-X64.tar.xz",
        "1ead36b3dfcb774b57be530df42bec70ab2d239fbce9889447c7a29a4ddc1ae6",
    ),
    "linux-aarch64": (
        "LLVM-20.1.8-Linux-ARM64.tar.xz",
        "b855cc17d935fdd83da82206b7a7cfc680095efd1e9e8182c4a05e761958bef8",
    ),
    "darwin-arm64": (
        "LLVM-20.1.8-macOS-ARM64.tar.xz",
        "a9a22f450d35f1f73cd61ab6a17c6f27d8f6051d56197395c1eb397f0c9bbec4",
    ),
}

# Wine Staging 11.16 added the WinSock AF_UNIX stream sockets used by the live socket and
# minidump monitor. Stable Wine 10.0 lacks them. WoW64 avoids needing 32-bit system libraries.
WINE_VERSION = "11.23"
WINE_ARCHIVE = f"wine-{WINE_VERSION}-staging-amd64-wow64.tar.xz"
WINE_RELEASE = "https://github.com/Kron4ek/Wine-Builds/releases/download"
WINE_SHA256 = "fc14d129e6c8944b2f0bfe92740ca114ddfd4c6c4b513703fb7eff6b050fcfc8"
# On macOS, Gcenx's Wine Staging build of the same version: x86-64 binaries that run on Apple
# silicon through Rosetta 2. The archive holds `Wine Staging.app`, with Wine under
# `Contents/Resources/wine`.
WINE_MACOS_ARCHIVE = f"wine-staging-{WINE_VERSION}-macos-x64.tar.xz"
WINE_MACOS_RELEASE = "https://github.com/Gcenx/macOS_Wine_builds/releases/download"
WINE_MACOS_SHA256 = "a0ed1eb91bdb90e255c62c4ad60521ac4b7b88bbb8759775c61d8921ef5eed63"
WINE_MACOS_HOME: Path = Path("Contents") / "Resources" / "wine"
ROSETTA_COMMAND = "softwareupdate --install-rosetta --agree-to-license"
WINE_RUNNER = "CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_RUNNER"

JSIGN_VERSION = "7.3"
JSIGN_RELEASE = "https://github.com/ebourg/jsign/releases/download"
JSIGN_SHA256 = "3faabc9207a093660a10deaab968c73a1f786d84c93fcbcc44545de0636da396"


def jsign_jar() -> Path:
    return paths.cache_root() / "jsign" / JSIGN_VERSION / f"jsign-{JSIGN_VERSION}.jar"


def setup_jsign() -> int:
    """Download and verify jsign before putting it in the tool cache."""
    jar = jsign_jar()
    if jar.is_file() and _sha256(jar) == JSIGN_SHA256:
        return 0
    jar.parent.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=jar.parent) as scratch:
        download = Path(scratch) / jar.name
        print(f"windows-setup: downloading {jar.name} into {jar.parent}")
        urllib.request.urlretrieve(
            f"{JSIGN_RELEASE}/{JSIGN_VERSION}/{jar.name}", download
        )
        if not _check_sha256(download, JSIGN_SHA256):
            return 1
        download.replace(jar)
    return 0


def llvm_root() -> Path:
    """Where a downloaded LLVM is unpacked."""
    return paths.cache_root() / "llvm" / LLVM_VERSION


def xwin_cache() -> Path:
    """Where `cargo-xwin` keeps Microsoft's runtime and SDK, shared by every checkout."""
    return paths.cache_root() / "xwin"


def wine_prefix() -> Path:
    """Wine's Windows installation, shared by the checks on this machine."""
    return paths.cache_root() / "wine" / "prefix"


def system_wine() -> Path | None:
    """A system Wine with the Staging patch for WinSock AF_UNIX."""
    wine = shutil.which("wine")
    if wine is None:
        return None
    version = subprocess.run(
        [wine, "--version"], capture_output=True, text=True, check=False
    )
    match = re.match(r"wine-(\d+)\.(\d+).*\(Staging\)", version.stdout, re.IGNORECASE)
    if version.returncode == 0 and match and (int(match[1]), int(match[2])) >= (11, 16):
        return Path(wine)
    return None


def wine_root() -> Path:
    return wine_prefix().parent / WINE_VERSION


def wine_home() -> Path:
    """The folder of the portable Wine that holds `bin/wine`."""
    return wine_root() / WINE_MACOS_HOME if sys.platform == "darwin" else wine_root()


def have_rosetta() -> bool:
    """Whether this Mac runs x86-64 programs, which the macOS Wine build is. Intel Macs do."""
    if platform.machine().lower() != "arm64":
        return True
    ran = subprocess.run(
        ["arch", "-x86_64", "/usr/bin/true"], capture_output=True, check=False
    )
    return ran.returncode == 0


def wine_executable() -> Path | None:
    """Use the system's compatible Wine, or the portable build that setup installed."""
    return system_wine() or (
        wine_home() / "bin" / "wine"
        if shutil.which("wine", path=str(wine_home() / "bin"))
        else None
    )


def wine_environment(wine: Path, base: dict[str, str] | None = None) -> dict[str, str]:
    """The shared prefix and quiet diagnostics for a Wine invocation."""
    env = dict(os.environ if base is None else base)
    env.update(WINEPREFIX=str(wine_prefix()), WINEDEBUG="-all")
    env["PATH"] = f"{wine.parent}{os.pathsep}{env.get('PATH', '')}"
    return env


def wine_ready() -> tuple[Path | None, str | None]:
    """The compatible Wine binary when its prefix is initialized, or an error naming setup."""
    wine = wine_executable()
    if wine is None or not (wine_prefix() / "system.reg").is_file():
        return (
            None,
            f"Wine or its prefix is missing. Run `{SETUP_COMMAND}`.",
        )
    return wine, None


def winepath_unix(wine: Path, env: dict[str, str], windows_path: str) -> Path:
    """Convert a Windows path reported by a process under Wine to its host Unix path."""
    return Path(
        subprocess.check_output(
            [str(wine), "winepath", "-u", windows_path], env=env, text=True
        ).strip()
    )


def homebrew_llvm() -> Path | None:
    """Homebrew's `llvm`, which is keg-only: its tools are not on `PATH`."""
    if sys.platform != "darwin" or shutil.which("brew") is None:
        return None
    prefix = subprocess.run(
        ["brew", "--prefix", "llvm"], capture_output=True, text=True, check=False
    )
    folder = Path(prefix.stdout.strip()) / "bin"
    return folder if prefix.returncode == 0 and folder.is_dir() else None


def tools_dir() -> Path:
    """The folder of symlinks that `link_system_tools` makes, which `windows-setup` controls."""
    return paths.cache_root() / "windows-tools" / "bin"


def link_system_tools() -> bool:
    """Links the system's LLVM tools under their plain names in `tools_dir`, and returns whether
    every tool of `LLVM_TOOLS` is then there. Ubuntu's `clang`, `lld` and `llvm` packages install
    no `clang-cl`, and some tools only under versioned names (`lld-link-18`). `clang-cl` is
    `clang` run under that name, so it is a link to `clang`."""
    folder = tools_dir()
    for tool in LLVM_TOOLS:
        # The tool's own name, else the newest versioned one (`lld-link-18`).
        found = shutil.which(tool)
        if found is None and tool == "clang-cl":
            found = shutil.which("clang")
        if found is None:
            versioned = sorted(
                Path(d, name)
                for d in os.environ.get("PATH", "").split(os.pathsep)
                if d and Path(d).is_dir()
                for name in os.listdir(d)
                if name.startswith(f"{tool}-") and name[len(tool) + 1 :].isdigit()
            )
            found = str(versioned[-1]) if versioned else None
        if found is None:
            return False
        folder.mkdir(parents=True, exist_ok=True)
        link = folder / tool
        if link.is_symlink() or link.exists():
            link.unlink()
        link.symlink_to(Path(found).resolve())
    return has_tools(folder)


def has_tools(folder: Path | None) -> bool:
    """Whether `folder` (or `PATH` for `None`) has every tool of `LLVM_TOOLS`."""
    where = None if folder is None else str(folder)
    return all(shutil.which(tool, path=where) for tool in LLVM_TOOLS)


def llvm_bin() -> Path | None:
    """The folder to put first on `PATH` for LLVM's tools: the empty path when the system's own
    are there, a folder of links to the system's, Homebrew's or the downloaded release's folder otherwise, `None` when none has them.
    """
    if has_tools(None):
        return Path()
    if not system.WINDOWS and link_system_tools():
        return tools_dir()
    for folder in (homebrew_llvm(), llvm_root() / "bin"):
        if folder is not None and has_tools(folder):
            return folder
    return None


def have_xwin() -> bool:
    found = subprocess.run(
        ["cargo", "xwin", "--version"], capture_output=True, text=True, check=False
    )
    return found.returncode == 0 and XWIN_VERSION in found.stdout


def have_target() -> bool:
    installed = subprocess.run(
        ["rustup", "target", "list", "--installed"],
        cwd=paths.REPO,
        capture_output=True,
        text=True,
        check=False,
    )
    return TARGET in installed.stdout.split()


def missing() -> str | None:
    """What a cross-build lacks, as a message that names the command that provides it, or `None`
    when it has everything. The SDK itself is fetched by the first build if it is not cached.
    """
    lacking = []
    if not have_target():
        lacking.append(f"the Rust target {TARGET}")
    if not have_xwin():
        lacking.append(f"cargo-xwin {XWIN_VERSION}")
    if llvm_bin() is None:
        lacking.append(f"LLVM's {', '.join(LLVM_TOOLS)}")
    if not lacking:
        return None
    return f"cannot cross-build for Windows: missing {'; '.join(lacking)}. Run `{SETUP_COMMAND}`."


# Clang 18's MSVC headers expose the enum only with AVX-512 or modules enabled.
# Clang 20 exposes it with AVX2 as well. The header guard tells us whether the
# compiler supplied the enum. The forced include also reaches assembly files.
SHIM = """#ifdef __cplusplus
#include <immintrin.h>
#ifndef __AVX512FINTRIN_H
typedef int _MM_PERM_ENUM;
#endif
#endif
"""


def write_shim() -> Path:
    """The forced include, named by contents so parallel worktrees can use different versions."""
    digest = hashlib.sha256(SHIM.encode()).hexdigest()[:16]
    shim = tools_dir().parent / f"vellum_cross_shim_{digest}.h"
    if not shim.is_file() or shim.read_text() != SHIM:
        system.write_atomic_text(shim, SHIM)
    return shim


def environment(base: dict[str, str] | None = None) -> dict[str, str]:
    """The environment of a cross-build: LLVM's tools on `PATH`, `cargo-xwin`'s cache in the
    cache. `cargo-xwin` accepts Microsoft's license itself, which the operator asked for in `just windows-setup`.
    """
    env = dict(os.environ if base is None else base)
    folder = llvm_bin()
    if folder is not None and str(folder):
        env["PATH"] = f"{folder}{os.pathsep}{env.get('PATH', '')}"
    env["XWIN_CACHE_DIR"] = str(xwin_cache())
    # The SDK's STL headers stop the build with "expected Clang 19.0.0 or newer" under the older
    # Clang that Ubuntu 24.04 packages (18). Microsoft's own switch for that lets them compile; the
    # C++ of `ctt`'s texture encoders (astcenc, etcpak, bc7f) builds with it. `cargo-xwin` replaces
    # `CFLAGS_<target>`, so the switch goes in `CL_FLAGS`, which it appends to the compiler flags.
    # `astcenc` picks its x86 instruction set flags (`-msse4.1`, `-mpopcnt`) only for GCC-style
    # compilers, and `clang-cl` is MSVC-style, so its SSE4.1 intrinsics are undeclared. The same
    # flags go to every C and C++ file of the build, which also gives the encoder's SSE2 variant
    # SSE4.1 and POPCNT instructions. Windows 10 and 11 on x86-64 run only on CPUs that have them.
    #
    # Under `-std:c++20`, `clang-cl` 18 answers `__has_feature(modules)` with yes, so its own
    # `stddef.h` declares `namespace std { typedef decltype(nullptr) nullptr_t; }` again at every
    # include. `etcpak`'s wrappers include its sources inside `namespace etcpak_<variant>`, where
    # that opens `etcpak_<variant>::std` and hides the real `std::min`. `-fno-cxx-modules` stops it.
    # With modules disabled, `SHIM` supplies `_MM_PERM_ENUM` when Clang omits it from the
    # intrinsic headers. The AVX2 variant of `etcpak` uses that type for shuffle constants.
    flags = (
        "-D_ALLOW_COMPILER_AND_STL_VERSION_MISMATCH -msse4.1 -mpopcnt "
        f"-Xclang -fno-cxx-modules /FI{write_shim()}"
    )
    env["CL_FLAGS"] = f"{env.get('CL_FLAGS', '')} {flags}".strip()
    # Only the architecture the build targets, which halves the download.
    env["XWIN_ARCH"] = "x86_64"
    return env


# Cargo `--config` overrides for the debug Windows cross-build (`client-windows-build` and
# `just smoke --target windows`): debuginfo and dependency optimization only waste CPU
# (including C++ `ctt-*` and C `zstd-sys` build scripts). The card-store build-script crates
# stay at opt-level 1 so the per-set `cards_*` scripts stay fast.
_CHECK_OPT0_PACKAGES: tuple[str, ...] = (
    '"*"',
    "app_client",
    "vellum_inspect",
    "ctt",
    "ctt-astcenc",
    "ctt-bc7f",
    "ctt-etcpak",
    "fast_image_resize",
    "fearless_simd",
    "half",
    "miniz_oxide",
)
CHECK_PROFILE_CONFIG: tuple[str, ...] = tuple(
    [
        "profile.dev.debug=0",
        *(f"profile.dev.package.{pkg}.opt-level=0" for pkg in _CHECK_OPT0_PACKAGES),
        *(
            f"profile.dev.package.{pkg}.opt-level=1"
            for pkg in ("vellum_card_build", "vellum_card_store", "serde_json")
        ),
    ]
)


def debug_target_dir(workspace: Path) -> Path:
    """Target directory for the debug Windows cross-build, kept separate from the native build."""
    return workspace / "target" / "windows-build"


def debug_binary(workspace: Path) -> Path:
    """The debug `vellum.exe` produced by `debug_build_command`."""
    return debug_target_dir(workspace) / TARGET / "debug" / "vellum.exe"


def debug_build_command(workspace: Path) -> list[str]:
    """The `cargo xwin build` invocation shared by the `client-windows-build` product, check,
    and `just smoke --target windows`. Includes the `tools` feature so the binary accepts
    `--images` and opens the live socket."""
    return build_command(
        release=False,
        target_dir=debug_target_dir(workspace),
        features=("--features", "tools"),
        config=CHECK_PROFILE_CONFIG,
    )


def cargo_command(subcommand: str) -> list[str]:
    """Start a Cargo command targeting Windows, with the SDK and linker set by cargo-xwin."""
    return ["cargo", "xwin", subcommand, "--target", TARGET]


def build_command(
    release: bool,
    target_dir: Path | None = None,
    features: tuple[str, ...] = (),
    config: tuple[str, ...] = (),
) -> list[str]:
    """`cargo xwin build` of the `vellum` binary. Cargo's `--config` and the linker setting of
    `.cargo/config.toml` (`rust-lld.exe`, a name only a Windows machine has) are overridden by
    the `CARGO_TARGET_*_LINKER` variable that `cargo-xwin` sets."""
    command = [*cargo_command("build"), "--locked"]
    if release:
        command.append("--release")
    if target_dir is not None:
        command += ["--target-dir", str(target_dir)]
    for setting in config:
        command += ["--config", setting]
    return [*command, "-p", "vellum_client", "--bin", "vellum", *features]


def archive_name() -> tuple[str, str] | None:
    machine = platform.machine().lower().replace("amd64", "x86_64")
    system_name = "darwin" if sys.platform == "darwin" else "linux"
    return LLVM_ARCHIVES.get(f"{system_name}-{machine}")


def download_llvm() -> int:
    """Unpacks the official LLVM release into the cache, after checking its SHA-256."""
    archive = archive_name()
    if archive is None:
        print(
            f"windows-setup: install LLVM ({', '.join(LLVM_TOOLS)}) for {platform.machine()}",
            file=sys.stderr,
        )
        return 1
    name, expected = archive
    return download_archive(
        f"{LLVM_RELEASE}{LLVM_VERSION}/{name}", llvm_root(), expected
    )


def _sha256(file: Path) -> str:
    with file.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def _check_sha256(file: Path, expected: str) -> bool:
    actual = _sha256(file)
    if actual == expected:
        return True
    print(f"windows-setup: {file.name} has SHA-256 {actual}", file=sys.stderr)
    return False


def download_archive(url: str, root: Path, expected: str) -> int:
    """Verify and unpack a pinned tool archive before publishing its directory."""
    name = url.rsplit("/", 1)[-1]
    root.parent.mkdir(parents=True, exist_ok=True)
    print(f"windows-setup: downloading {name} into {root}")
    with tempfile.TemporaryDirectory(dir=root.parent) as scratch:
        file = Path(scratch) / name
        urllib.request.urlretrieve(url, file)
        if not _check_sha256(file, expected):
            return 1
        unpacked = Path(scratch) / "unpacked"
        with tarfile.open(file) as tar:
            tar.extractall(unpacked, filter="data")
        # The archive holds one folder, named for the release.
        (inner,) = unpacked.iterdir()
        shutil.rmtree(root, ignore_errors=True)
        inner.rename(root)
    return 0


def setup_llvm() -> int:
    if llvm_bin() is not None:
        return 0
    if sys.platform == "darwin" and shutil.which("brew") is not None:
        print("windows-setup: brew install llvm")
        code = subprocess.run(["brew", "install", "llvm"], check=False).returncode
        if code == 0 and llvm_bin() is not None:
            return 0
    return download_llvm()


def wine_download() -> tuple[str, str] | None:
    """The URL and SHA-256 of the pinned Wine archive for this host, or `None` with the reason
    printed when no pinned build runs here."""
    machine = platform.machine().lower()
    if sys.platform == "darwin":
        if not have_rosetta():
            print(
                f"windows-setup: Wine runs through Rosetta 2. Run `{ROSETTA_COMMAND}`"
                f" (it asks for your password), then `{SETUP_COMMAND}` again",
                file=sys.stderr,
            )
            return None
        return (
            f"{WINE_MACOS_RELEASE}/{WINE_VERSION}/{WINE_MACOS_ARCHIVE}",
            WINE_MACOS_SHA256,
        )
    if machine not in {"x86_64", "amd64"}:
        print(
            "windows-setup: install Wine Staging 11.16 or later on this Linux host",
            file=sys.stderr,
        )
        return None
    return f"{WINE_RELEASE}/{WINE_VERSION}/{WINE_ARCHIVE}", WINE_SHA256


def setup_wine() -> int:
    if sys.platform not in {"linux", "darwin"}:
        print("windows-setup: Windows tests run on Linux and macOS only")
        return 0

    # A second setup must wait until the first has installed Wine and initialized its prefix.
    import fcntl

    prefix = wine_prefix()
    prefix.parent.mkdir(parents=True, exist_ok=True)
    with (prefix.parent / "setup.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        wine = wine_executable()
        if wine is None:
            download = wine_download()
            if download is None:
                return 1
            code = download_archive(download[0], wine_root(), download[1])
            if code != 0:
                return code
            wine = wine_home() / "bin" / "wine"
        if (prefix / "system.reg").is_file():
            return 0
        print(f"windows-setup: initializing Wine in {prefix}")
        env = wine_environment(wine)
        # Wine would otherwise prompt for Mono and Gecko, which the tests do not use.
        env["WINEDLLOVERRIDES"] = "mscoree,mshtml="
        return subprocess.run(["wineboot", "--init"], env=env, check=False).returncode


def setup(_args: argparse.Namespace) -> int:
    """Set up jsign, the cross-build and, on Linux and macOS, Wine without sudo."""
    code = setup_jsign()
    if code != 0:
        return code
    if system.WINDOWS:
        print("windows-setup: a Windows machine builds natively")
        return 0
    if not have_target():
        print(f"windows-setup: rustup target add {TARGET}")
        code = subprocess.run(
            ["rustup", "target", "add", TARGET], cwd=paths.REPO, check=False
        ).returncode
        if code != 0:
            return code
    if not have_xwin():
        print(f"windows-setup: cargo install --locked cargo-xwin@{XWIN_VERSION}")
        code = subprocess.run(
            ["cargo", "install", "--locked", f"cargo-xwin@{XWIN_VERSION}"],
            cwd=paths.REPO,
            check=False,
        ).returncode
        if code != 0:
            return code
    code = setup_llvm()
    if code != 0:
        return code
    # Fetches Microsoft's runtime and SDK once, so a build does not.
    print(f"windows-setup: cargo xwin cache xwin ({xwin_cache()})")
    code = subprocess.run(
        ["cargo", "xwin", "cache", "xwin"],
        cwd=paths.REPO,
        env=environment(),
        check=False,
    ).returncode
    if code == 0:
        print("windows-setup: Windows cross-build ready")
        return setup_wine()
    return code


def register(sub: argparse._SubParsersAction[argparse.ArgumentParser]) -> None:
    p = sub.add_parser(
        "windows-setup",
        help="install the Windows cross-build tools and Wine on Linux or macOS (no sudo)",
    )
    p.set_defaults(func=setup)
