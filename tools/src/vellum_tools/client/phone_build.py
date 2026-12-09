"""Build the native phone hosts and package their Rust libraries."""

from __future__ import annotations

import json
import os
import shutil
import subprocess
import time
from pathlib import Path
from typing import Any

from .. import android_sdk, mobile_sdk, system
from . import paths

CRATE: Path = paths.WORKSPACE / "crates" / "vellum_client"
IOS_SIMULATOR = "iphonesimulator"
ANDROID: Path = CRATE / "android"
XCODE_LIMIT_S = 600

# The native phone checks link the Swift and Kotlin hosts but don't run the app.
# Keep the card-store generator fast because every card crate runs it.
CHECK_PROFILE_CONFIG = (
    "profile.dev.debug=0",
    'profile.dev.package."*".opt-level=0',
    "profile.dev.package.app_client.opt-level=0",
    "profile.dev.package.ctt.opt-level=0",
    "profile.dev.package.ctt-astcenc.opt-level=0",
    "profile.dev.package.ctt-bc7f.opt-level=0",
    "profile.dev.package.ctt-etcpak.opt-level=0",
    "profile.dev.package.fast_image_resize.opt-level=0",
    "profile.dev.package.fearless_simd.opt-level=0",
    "profile.dev.package.half.opt-level=0",
    "profile.dev.package.miniz_oxide.opt-level=0",
    "profile.dev.package.vellum_card_build.opt-level=1",
    "profile.dev.package.vellum_card_store.opt-level=1",
    "profile.dev.package.serde_json.opt-level=1",
)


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
    config: tuple[str, ...] = (),
) -> Path:
    """Builds vellum_client's library for `target` (or the host when `None`) as a `staticlib`
    or `cdylib`, and returns the file. Cargo leaves a crate type the manifest does not declare
    in `deps`, so its path is read from cargo's messages."""
    command = [
        *["cargo", "rustc", "-p", "vellum_client", "--lib", "--crate-type", crate_type],
        *(["--no-default-features"] if no_default_features else []),
        "--locked",
        *(["--target", target] if target is not None else []),
        "--message-format",
        "json-render-diagnostics",
        *(["--release"] if release else []),
    ]
    for setting in config:
        command.extend(("--config", setting))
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
            and message.get("target", {}).get("name") == "vellum_client"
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
    return project / "Vellum.xcodeproj"


def simulator_ready() -> bool:
    root = build_dir("ios")
    with system.file_lock(root / "build.lock"):
        return mobile_sdk.can_build_for_simulator(ios_project(root), "Vellum")


def ios_bundle(sdk: str) -> Path:
    return (
        build_dir("ios")
        / "derived"
        / "Build"
        / "Products"
        / f"Debug-{sdk}"
        / "Vellum.app"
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


def ios_app(
    sdk: str,
    release: bool,
    sign: bool,
    tests: bool = False,
    *,
    library_config: tuple[str, ...] = (),
) -> Path:
    """Builds the library and the Swift host for `sdk` (iphonesimulator or iphoneos), and
    returns the app. With `tests`, also builds the UI test bundle, and the `.xctestrun` file
    that runs it is in the app's products folder's parent."""
    root = build_dir("ios")
    with system.file_lock(root / "build.lock"):
        target = (
            "aarch64-apple-ios-sim" if sdk == IOS_SIMULATOR else "aarch64-apple-ios"
        )
        env = {**os.environ, "IPHONEOS_DEPLOYMENT_TARGET": "15.0"}
        built = library(target, "staticlib", release, env, config=library_config)
        lib = root / sdk / "lib"
        lib.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(built, lib / "libvellum_client.a")
        project = ios_project(root)
        signing = ["-allowProvisioningUpdates"] if sign else ["CODE_SIGNING_ALLOWED=NO"]
        platform = "iOS Simulator" if sdk == IOS_SIMULATOR else "iOS"
        started = time.monotonic()
        code = subprocess.run(
            [
                *["xcodebuild", "-quiet", "-project", str(project)],
                *["-scheme", "Vellum", "-sdk", sdk, "-configuration", "Debug"],
                *["-destination", f"generic/platform={platform}"],
                *["-derivedDataPath", str(root / "derived"), *signing],
                *worker_limit("-jobs"),
                f"VELLUM_CLIENT_LIB_DIR={lib}",
                f"VELLUM_CLIENT_CRATE_DIR={CRATE}",
                "build-for-testing" if tests else "build",
            ],
            check=False,
            timeout=XCODE_LIMIT_S,
        ).returncode
        if code != 0:
            raise SystemExit("xcodebuild failed")
        print(f"ios: host built in {time.monotonic() - started:.0f} s")
        return ios_bundle(sdk)


def android_apk(*, library_config: tuple[str, ...] = ()) -> Path:
    """Builds the library and the Kotlin host, and returns the APK."""
    root = build_dir("android")
    with system.file_lock(root / "build.lock"):
        prebuilt = android_sdk.ndk_tools().parent
        for abi in android_sdk.build_abis():
            target = android_sdk.RUST_TARGETS[abi]
            built = library(
                target,
                "cdylib",
                False,
                android_sdk.native_env(target),
                config=library_config,
            )
            jni = root / "jniLibs" / abi
            jni.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(built, jni / "libvellum_client.so")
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
                f"-Pvellum.buildDir={root / 'build'}",
                f"-Pvellum.jniLibs={root / 'jniLibs'}",
                f"-Pkotlin.project.persistent.dir={root / 'kotlin'}",
            ],
            env=mobile_sdk.android_env(),
            check=False,
        ).returncode
        if code != 0:
            raise SystemExit("gradle failed")
        print(f"android: host built in {time.monotonic() - started:.0f} s")
        return android_bundle()
