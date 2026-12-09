"""Packages the optimized app for `just client release` and `just bundle`: a signed macOS bundle,
a Windows folder, and installing the bundle in `/Applications`."""

from __future__ import annotations

import plistlib
import shutil
import subprocess
import time
import tempfile
import tomllib
from collections.abc import Iterator
from contextlib import contextmanager
from pathlib import Path

from .. import audio, system
from . import paths

RELEASE_BINARY: Path = system.exe(paths.WORKSPACE / "target" / "release" / "vellum")
MAC_APP_NAME = "Vellum"
BUNDLE_ID = "com.playvellum"


@contextmanager
def staging(bundle: Path) -> Iterator[Path]:
    """Replace the previous release only once the new one has been packaged."""
    with tempfile.TemporaryDirectory(
        prefix=".vellum-client-", dir=bundle.parent
    ) as scratch:
        staged = Path(scratch) / bundle.name
        yield staged
        previous = Path(scratch) / "previous"
        if bundle.exists():
            bundle.rename(previous)
        try:
            staged.rename(bundle)
        finally:
            if previous.exists() and not bundle.exists():
                previous.rename(bundle)


def package_macos(bundle: Path) -> None:
    """Build and sign a complete bundle before replacing an earlier release."""
    crate = paths.WORKSPACE / "crates" / "vellum_client"
    manifest = crate / "Cargo.toml"
    version = tomllib.loads(manifest.read_text())["package"]["version"]
    icon = crate / "macos" / "icon.icns"
    with staging(bundle) as staged:
        contents = staged / "Contents"
        executable = contents / "MacOS" / RELEASE_BINARY.name
        executable.parent.mkdir(parents=True)
        shutil.copy(RELEASE_BINARY, executable)
        resources = contents / "Resources"
        shutil.copytree(
            audio.OUTPUT,
            resources / "audio",
            copy_function=shutil.copy,
        )
        shutil.copyfile(icon, resources / icon.name)
        with (contents / "Info.plist").open("wb") as info:
            plistlib.dump(
                {
                    "CFBundleExecutable": executable.name,
                    "CFBundleIconFile": icon.name,
                    "CFBundleIdentifier": BUNDLE_ID,
                    "CFBundleInfoDictionaryVersion": "6.0",
                    "CFBundleName": MAC_APP_NAME,
                    "CFBundlePackageType": "APPL",
                    "CFBundleShortVersionString": version,
                    "CFBundleVersion": version,
                    # What the app is, and that macOS's Game Mode may run it.
                    "LSApplicationCategoryType": "public.app-category.card-games",
                    "LSSupportsGameMode": True,
                    "NSHighResolutionCapable": True,
                },
                info,
            )
        subprocess.run(
            ["/usr/bin/codesign", "--force", "--sign", "-", staged], check=True
        )


# What `cargo xwin build --release` makes on Linux or macOS, in the client's target directory.
CROSS_WINDOWS_BINARY: Path = (
    paths.WORKSPACE / "target" / "x86_64-pc-windows-msvc" / "release" / "vellum.exe"
)


def package_windows(folder: Path, binary: Path | None = None) -> None:
    """Writes `folder` holding `binary` and `audio/`, and `folder` plus `.zip` beside it."""
    source = RELEASE_BINARY if binary is None else binary
    with staging(folder) as staged:
        staged.mkdir()
        shutil.copy(source, staged)
        shutil.copytree(audio.OUTPUT, staged / "audio")
    shutil.make_archive(str(folder), "zip", folder.parent, folder.name)


# Where `just bundle --install` puts the app on macOS.
INSTALLED_APP: Path = Path("/Applications") / f"{MAC_APP_NAME}.app"


def install_macos(bundle: Path, launch: bool) -> None:
    """Replace the installed app with `bundle`, quitting a running copy first so the new one is
    what opens, and open it when asked."""
    system.ignite_step("Installing")
    running = ["/usr/bin/pgrep", "-f", str(INSTALLED_APP / "Contents" / "MacOS")]
    if subprocess.run(running, check=False, capture_output=True).returncode == 0:
        # Ask the app to quit, as the Dock's Quit does, and give it ten seconds.
        subprocess.run(
            ["/usr/bin/osascript", "-e", f'quit app id "{BUNDLE_ID}"'],
            check=False,
            capture_output=True,
        )
        for _ in range(20):
            if subprocess.run(running, check=False, capture_output=True).returncode:
                break
            time.sleep(0.5)
    with staging(INSTALLED_APP) as target:
        shutil.copytree(bundle, target, symlinks=True)
    if launch:
        system.ignite_step("Launching")
        subprocess.run(["/usr/bin/open", INSTALLED_APP], check=True)
