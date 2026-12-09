"""List and run the native desktop smoke and build-only phone checks."""

from __future__ import annotations

import subprocess
import sys
from collections.abc import Callable

from ..client import app, phone_build, swap_check
from . import Listed, Result, listed, report

CHECKS = {
    "native-app": "native-app:smoke",
    "client-windows-smoke": "client-windows-smoke:smoke",
    "native-swap": "native-swap:swap",
    "client-windows-swap": "client-windows-swap:swap",
    "native-package": "native-package:package",
    "client-windows-package": "client-windows-package:package",
    "native-ios": "native-ios:simulator-build",
    "native-android": "native-android:arm64-build",
}


def desktop() -> None:
    if app.smoke() != 0:
        raise RuntimeError("native desktop smoke failed")


def windows_smoke() -> None:
    if app.smoke(target="windows") != 0:
        raise RuntimeError("Windows desktop smoke under Wine failed")


def package() -> None:
    # Imported here so that only the two package families declare the packers as inputs.
    from ..client import package_check

    package_check.macos()


def windows_package() -> None:
    from ..client import package_check

    package_check.windows()


def swap() -> None:
    swap_check.run()


def windows_swap() -> None:
    # Imported here so that only this family declares the cross-build module as an input.
    from ..client import swap_windows

    swap_windows.run()


def ios() -> None:
    bundle = phone_build.ios_app(
        phone_build.IOS_SIMULATOR,
        release=False,
        sign=False,
        library_config=phone_build.CHECK_PROFILE_CONFIG,
    )
    if not (bundle / "Vellum").is_file():
        raise RuntimeError(f"iOS built no executable in {bundle}")


def android() -> None:
    apk = phone_build.android_apk(library_config=phone_build.CHECK_PROFILE_CONFIG)
    if not apk.is_file():
        raise RuntimeError(f"Android built no APK at {apk}")


RUN: dict[str, Callable[[], None]] = {
    "native-app": desktop,
    "client-windows-smoke": windows_smoke,
    "native-swap": swap,
    "client-windows-swap": windows_swap,
    "native-package": package,
    "client-windows-package": windows_package,
    "native-ios": ios,
    "native-android": android,
}


def main(argv: list[str]) -> int:
    match argv:
        case ["list", family] if family in CHECKS:
            listed([Listed(CHECKS[family])])
            return 0
        case ["run", family, check] if CHECKS.get(family) == check:
            try:
                RUN[family]()
            except (
                OSError,
                RuntimeError,
                subprocess.SubprocessError,
                SystemExit,
            ) as error:
                report([Result(check, "fail", str(error))])
                return 1
            report([Result(check, "pass")])
            return 0
        case _:
            print(
                "usage: native_app (list FAMILY | run FAMILY CHECK)",
                file=sys.stderr,
            )
            return 2


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
