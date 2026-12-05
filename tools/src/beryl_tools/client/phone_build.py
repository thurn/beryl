"""Build the native phone hosts and package their Rust libraries."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import time
from pathlib import Path
from typing import Any

from .. import android_sdk, bug_receiver, bugs, mobile_sdk, system
from . import paths

CRATE: Path = paths.WORKSPACE / "crates" / "beryl_client"
IOS_SIMULATOR = "iphonesimulator"
ANDROID: Path = CRATE / "android"
XCODE_LIMIT_S = 600


def build_dir(platform: str) -> Path:
    """Keep host projects and Cargo artifacts from different checkouts apart."""
    path = paths.cache() / paths.build_lock().stem / platform
    path.mkdir(parents=True, exist_ok=True)
    return path


def worker_limit(flag: str) -> list[str]:
    cores = os.environ.get("IGNITE_CORES")
    return [flag, cores] if cores else []


def library(
    target: str | None,
    crate_type: str,
    release: bool,
    env: dict[str, str],
    *,
    no_default_features: bool = False,
) -> Path:
    """Builds beryl_client's library for `target` (or the host when `None`) as a `staticlib`
    or `cdylib`, and returns the file. Cargo leaves a crate type the manifest does not declare
    in `deps`, so its path is read from cargo's messages."""
    command = [
        *["cargo", "rustc", "-p", "beryl_client", "--lib", "--crate-type", crate_type],
        *(["--no-default-features"] if no_default_features else []),
        "--locked",
        *(["--target", target] if target is not None else []),
        "--message-format",
        "json-render-diagnostics",
        *(["--release"] if release else []),
    ]
    label = target or "host"
    started = time.monotonic()
    with system.file_lock(paths.build_lock()):
        built = subprocess.run(
            command, cwd=paths.WORKSPACE, env=env, stdout=subprocess.PIPE, text=True
        )
    if built.returncode != 0:
        raise SystemExit(f"cargo could not build the library for {label}")
    suffixes = (
        (".a", ".lib") if crate_type == "staticlib" else (".dylib", ".dll", ".so")
    )
    found = None
    for line in built.stdout.splitlines():
        message: dict[str, Any] = json.loads(line)
        if (
            message.get("reason") == "compiler-artifact"
            and message.get("target", {}).get("name") == "beryl_client"
        ):
            found = next(
                (f for f in message["filenames"] if f.endswith(suffixes)), found
            )
    if found is None:
        raise SystemExit(f"cargo built no {'/'.join(suffixes)} for {label}")
    size = Path(found).stat().st_size / 1e6
    print(
        f"library: {label} {crate_type}, {size:.1f} MB,"
        f" built in {time.monotonic() - started:.0f} s",
        flush=True,
    )
    return Path(found)


def ios_project(root: Path) -> Path:
    project = root / "project"
    project.mkdir(exist_ok=True)
    generated = mobile_sdk.run(
        "xcodegen",
        "generate",
        "--spec",
        str(CRATE / "ios" / "project.yml"),
        "--project",
        str(project),
    )
    if generated.returncode != 0:
        raise SystemExit(f"xcodegen failed: {generated.stdout}{generated.stderr}")
    return project / "Beryl.xcodeproj"


def simulator_ready() -> bool:
    root = build_dir("ios")
    with system.file_lock(root / "build.lock"):
        return mobile_sdk.can_build_for_simulator(ios_project(root), "Beryl")


def ios_bundle(sdk: str) -> Path:
    return (
        build_dir("ios")
        / "derived"
        / "Build"
        / "Products"
        / f"Debug-{sdk}"
        / "Beryl.app"
    )


def android_bundle() -> Path:
    return (
        build_dir("android")
        / "build"
        / "app"
        / "outputs"
        / "apk"
        / "debug"
        / "app-debug.apk"
    )


def bug_endpoint(sdk: str) -> str:
    """Where the app built for `sdk` uploads saved bug reports; empty turns uploading off.
    `BERYL_BUG_ENDPOINT` decides when it is set, even to nothing. Otherwise an app built for
    a device uploads to the receiver of this machine's bugs folder while one is running, and
    anything else uploads nothing, so reports stay on the phone for `just mobile-bugs`. A
    simulator build never takes the receiver, so that tests do not file tickets."""
    if "BERYL_BUG_ENDPOINT" in os.environ:
        return os.environ["BERYL_BUG_ENDPOINT"]
    if sdk == IOS_SIMULATOR:
        return ""
    return bug_receiver.published_endpoint(bugs.bugs_dir()) or ""


def ios_app(sdk: str, release: bool, sign: bool, tests: bool = False) -> Path:
    """Builds the library and the Swift host for `sdk` (iphonesimulator or iphoneos), and
    returns the app. With `tests`, also builds the UI test bundle, and the `.xctestrun` file
    that runs it is in the app's products folder's parent."""
    root = build_dir("ios")
    with system.file_lock(root / "build.lock"):
        target = (
            "aarch64-apple-ios-sim" if sdk == IOS_SIMULATOR else "aarch64-apple-ios"
        )
        env = {**os.environ, "IPHONEOS_DEPLOYMENT_TARGET": "15.0"}
        built = library(target, "staticlib", release, env)
        lib = root / sdk / "lib"
        lib.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(built, lib / "libberyl_client.a")
        project = ios_project(root)
        signing = ["-allowProvisioningUpdates"] if sign else ["CODE_SIGNING_ALLOWED=NO"]
        platform = "iOS Simulator" if sdk == IOS_SIMULATOR else "iOS"
        started = time.monotonic()
        code = subprocess.run(
            [
                *["xcodebuild", "-quiet", "-project", str(project)],
                *["-scheme", "Beryl", "-sdk", sdk, "-configuration", "Debug"],
                *["-destination", f"generic/platform={platform}"],
                *["-derivedDataPath", str(root / "derived"), *signing],
                *worker_limit("-jobs"),
                f"BERYL_CLIENT_LIB_DIR={lib}",
                f"BERYL_CLIENT_CRATE_DIR={CRATE}",
                f"BERYL_BUG_ENDPOINT={bug_endpoint(sdk)}",
                "build-for-testing" if tests else "build",
            ],
            check=False,
            timeout=XCODE_LIMIT_S,
        ).returncode
        if code != 0:
            raise SystemExit("xcodebuild failed")
        print(f"ios: host built in {time.monotonic() - started:.0f} s")
        return ios_bundle(sdk)


def android_apk() -> Path:
    """Builds the library and the Kotlin host, and returns the APK."""
    root = build_dir("android")
    with system.file_lock(root / "build.lock"):
        prebuilt = android_sdk.ndk_tools().parent
        for abi in android_sdk.build_abis():
            target = android_sdk.RUST_TARGETS[abi]
            built = library(target, "cdylib", False, android_sdk.native_env(target))
            jni = root / "jniLibs" / abi
            jni.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(built, jni / "libberyl_client.so")
            # The C++ texture encoders (ctt) need the NDK's shared runtime beside the library.
            runtime = prebuilt / "sysroot" / "usr" / "lib" / target
            shutil.copyfile(runtime / "libc++_shared.so", jni / "libc++_shared.so")
        started = time.monotonic()
        wrapper = "gradlew.bat" if system.WINDOWS else "gradlew"
        code = subprocess.run(
            [
                *[
                    str(ANDROID / wrapper),
                    "--quiet",
                    "-p",
                    str(ANDROID),
                    "assembleDebug",
                ],
                *worker_limit("--max-workers"),
                *["--project-cache-dir", str(root / "gradle")],
                f"-Pberyl.buildDir={root / 'build'}",
                f"-Pberyl.jniLibs={root / 'jniLibs'}",
                f"-Pkotlin.project.persistent.dir={root / 'kotlin'}",
            ],
            env=mobile_sdk.android_env(),
            check=False,
        ).returncode
        if code != 0:
            raise SystemExit("gradle failed")
        print(f"android: host built in {time.monotonic() - started:.0f} s")
        return android_bundle()
