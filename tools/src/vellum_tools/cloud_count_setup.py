"""Provision the native count runtime during Codex Cloud setup."""

from __future__ import annotations

import json
import os
import platform
import shutil
import subprocess
import sys
import tomllib
from pathlib import Path

from . import bench, calibration, count_gate, paths
from .deps import CANNOT_RUN

PACKAGE_INSTALLER = "/usr/local/bin/cloud-agent-packages"


def installed_version(package: str) -> str:
    status, _, version = bench.output(
        "dpkg-query", "-W", "-f=${db:Status-Status}\t${Version}", package
    ).partition("\t")
    if status == "installed":
        return version.strip()
    if package == "valgrind" and (codex := os.environ.get("VELLUM_CODEX_HOME")):
        stamp = Path(codex) / "valgrind/version"
        if stamp.is_file():
            return stamp.read_text(encoding="utf-8").strip()
    return ""


def install_valgrind(packages: dict[str, str]) -> None:
    # Pin every probed package (valgrind) in the APT transaction.
    pins = [f"{name}={version}" for name, version in packages.items()]
    prefix = [] if os.geteuid() == 0 else ["sudo", "-n"]
    if os.access(PACKAGE_INSTALLER, os.X_OK):
        apt = [*prefix, PACKAGE_INSTALLER]
        install = [*apt, "install", *pins]
    elif not prefix:
        apt = ["apt-get"]
        install = [*apt, "install", "-y", "--no-install-recommends", *pins]
    else:
        raise calibration.SetupError(
            f"installing valgrind={packages['valgrind']} needs the managed package "
            "installer or a privileged Ubuntu setup phase"
        )
    try:
        subprocess.run([*apt, "update"], check=True)
        subprocess.run(install, check=True)
    except subprocess.CalledProcessError as error:
        raise calibration.SetupError(
            f"the image's package installer could not install valgrind={packages['valgrind']}"
        ) from error


def provision(root: Path, profile: calibration.Profile) -> None:
    release = platform.freedesktop_os_release()
    guest = f"{release['ID']} {release.get('VERSION_ID', '')}".strip()
    arch = platform.machine()
    runtime = {**profile.runtime, **(profile.sharer_runtime or {})}
    if runtime["backend"] != "native" or (guest, arch) != (
        runtime["guest"],
        runtime["arch"],
    ):
        raise calibration.SetupError(
            f"incompatible calibration for {guest} {arch}; "
            f"need a native {runtime['guest']} {runtime['arch']} image"
        )
    packages = profile.packages
    if packages is None or packages.keys() != set(count_gate.PROBED_PACKAGES):
        raise calibration.SetupError("the cloud profile must pin all probed packages")
    installed = {package: installed_version(package) for package in packages}
    for package, expected in packages.items():
        version = installed[package]
        if package == "valgrind" and not version:
            continue
        if version != expected:
            raise calibration.SetupError(
                f"incompatible calibration for {package}: found {version or 'missing'}, "
                f"need {expected}"
            )
    if not installed["valgrind"]:
        install_valgrind(packages)

    lock = (root / "engine/Cargo.lock").read_text(encoding="utf-8")
    runner = bench.locked_version(lock, "gungraun-runner")
    if runner is None or runner != bench.locked_version(lock, "gungraun"):
        raise calibration.SetupError(
            "engine/Cargo.lock needs matching Gungraun packages"
        )
    channel = tomllib.loads((root / "rust-toolchain.toml").read_text(encoding="utf-8"))[
        "toolchain"
    ]["channel"]
    target = bench.count_target(arch)
    installed_targets = bench.output(
        "rustup", "target", "list", "--toolchain", channel, "--installed"
    ).splitlines()
    if target not in installed_targets:
        subprocess.run(
            ["rustup", "target", "add", "--toolchain", channel, target],
            cwd=root,
            check=True,
        )
    runner_command = shutil.which("gungraun-runner")
    if runner_command and bench.output(runner_command, "--version").strip() == (
        f"gungraun-runner {runner}"
    ):
        return
    subprocess.run(
        [
            "cargo",
            f"+{channel}",
            "install",
            "--locked",
            "--force",
            "--root",
            os.environ["CARGO_HOME"],
            "--version",
            f"={runner}",
            "gungraun-runner",
        ],
        cwd=root,
        check=True,
    )


def main() -> int:
    os.environ["IGNITE_MACHINE"] = "cloud-setup"
    try:
        root = paths.REPO
        gate = tomllib.loads((root / count_gate.GATE_FILE).read_text(encoding="utf-8"))
        profile = calibration.registered(gate["profile"], gate["fixture"])
        provision(root, profile)
        live = count_gate.observe_runtime(root)
        calibration.require_runtime(profile, live)
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        print(f"setup_codex: count preflight: {error}", file=sys.stderr)
        return CANNOT_RUN
    print(
        f"setup_codex: count preflight matches {profile.verifier} at {profile.revision}: "
        f"{json.dumps(live, sort_keys=True)}"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
