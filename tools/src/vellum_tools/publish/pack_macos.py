"""Packages, signs, notarizes and verifies the macOS release disk image (`Vellum.app` inside a
`.dmg`) and submits the game library as a zip for notarization on record.

All external commands go through one injectable `Runner` so tests can record and assert the
exact command order without invoking macOS signing or notarization tools. Passing `identity="-"`
signs ad hoc with `--timestamp=none` and skips notarization, stapling and Gatekeeper assessment,
so the full layout and `codesign --verify --deep --strict` run on any Mac with no certificate or
network access.
"""

from __future__ import annotations

import json
import plistlib
import re
import shutil
import subprocess
import tempfile
import zipfile
from collections.abc import Callable, Iterable
from dataclasses import dataclass
from datetime import datetime, timezone
from pathlib import Path

from .. import secrets
from ..client import packaging, paths as client_paths, release_build
from . import manifest

APP_NAME: str = packaging.MAC_APP_NAME
BUNDLE_ID: str = packaging.BUNDLE_ID
MIN_MACOS: str = "13.0"
ADHOC_IDENTITY: str = "-"
SECRETS_KEYS: tuple[str, ...] = ("apple_identity", "apple_notary_profile")
DEFAULT_ICON: Path = (
    client_paths.WORKSPACE / "crates" / "vellum_client" / "macos" / "icon.icns"
)

_HEX40: re.Pattern[str] = re.compile(r"[0-9a-f]{40}")

# Runs an external command and returns its CompletedProcess without raising.
Runner = Callable[[list[str]], "subprocess.CompletedProcess[str]"]


class PackError(Exception):
    """Packaging, signing, notarization, stapling or verification failed."""


@dataclass(frozen=True)
class Package:
    """The macOS installer and the app bundle it holds."""

    installer: Path
    app: Path
    files: tuple[str, ...]


def system_clock() -> datetime:
    return datetime.now(timezone.utc)


def run_command(command: list[str]) -> subprocess.CompletedProcess[str]:
    try:
        return subprocess.run(command, check=False, capture_output=True, text=True)
    except FileNotFoundError:
        return subprocess.CompletedProcess(command, 127, "", f"{command[0]}: not found")


def bundle_version(built_at: datetime) -> str:
    """Numeric `CFBundleVersion` from the UTC build date in `YY.MMDD.HHMM` form."""
    utc = built_at.astimezone(timezone.utc)
    return (
        f"{utc.year % 100}.{utc.month:02d}{utc.day:02d}.{utc.hour:02d}{utc.minute:02d}"
    )


def info_plist(
    commit: str, built_at: datetime, icon_name: str = "icon.icns"
) -> dict[str, object]:
    """The `Contents/Info.plist` dictionary for a macOS release bundle."""
    version = bundle_version(built_at)
    return {
        "CFBundleExecutable": APP_NAME,
        "CFBundleIconFile": icon_name,
        "CFBundleIdentifier": BUNDLE_ID,
        "CFBundleInfoDictionaryVersion": "6.0",
        "CFBundleName": APP_NAME,
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": version,
        "CFBundleVersion": version,
        "VellumCommit": commit,
        "LSMinimumSystemVersion": MIN_MACOS,
        # What the app is, and that macOS's Game Mode may run it.
        "LSApplicationCategoryType": "public.app-category.card-games",
        "LSSupportsGameMode": True,
        "NSHighResolutionCapable": True,
        # macOS 15 and later ask before an app reaches addresses on the local network, and the
        # permission belongs to the host app, whose Info.plist cannot change after an installer
        # ships. The manual table connects peers through iroh, which can use such addresses.
        # NSBonjourServices is absent on purpose: the locked iroh has no mDNS or Bonjour
        # browsing (its address_lookup.rs says mDNS lives in the separate
        # iroh-mdns-address-lookup crate, which Cargo.lock does not contain).
        "NSLocalNetworkUsageDescription": (
            "Vellum connects to other players on your network for local games."
        ),
    }


def _scrub(text: str, redact: Iterable[str]) -> str:
    cleaned = text
    for secret in redact:
        if secret:
            cleaned = cleaned.replace(secret, "<redacted>")
    return cleaned


def _run(
    runner: Runner,
    command: list[str],
    *,
    redact: tuple[str, ...] = (),
) -> subprocess.CompletedProcess[str]:
    result = runner(command)
    if result.returncode != 0:
        detail = _scrub((result.stderr or result.stdout).strip(), redact)
        cmd = _scrub(" ".join(command), redact)
        raise PackError(f"{cmd} failed (exit {result.returncode}): {detail}")
    return result


def _codesign(
    runner: Runner,
    target: Path,
    identity: str,
    *,
    runtime: bool,
) -> None:
    adhoc = identity == ADHOC_IDENTITY
    redact = () if adhoc else (identity,)
    command = ["/usr/bin/codesign", "--force", "--sign", identity]
    # Hardened runtime turns on library validation, which refuses to load a library whose
    # signature has no team identifier into a host with none. An ad-hoc signature has none, so
    # an ad-hoc host could not load its own seed library with it.
    if runtime and not adhoc:
        command += ["--options", "runtime"]
    command += ["--timestamp=none" if adhoc else "--timestamp", str(target)]
    _run(runner, command, redact=redact)
    _verify_signature(runner, target)


def _verify_signature(runner: Runner, target: Path) -> None:
    _run(
        runner,
        ["/usr/bin/codesign", "--verify", "--deep", "--strict", str(target)],
    )


def prepare_library(
    built: Path, *, identity: str, runner: Runner = run_command
) -> None:
    """Replace the built dylib with a signed, verified copy before hashing it."""
    library = built / release_build.library_name("darwin")
    if not library.is_file():
        raise PackError(f"missing game library: {library}")
    with packaging.staging(library) as staged:
        shutil.copy(library, staged)
        _codesign(runner, staged, identity, runtime=True)


def _parse_notary_json(stdout: str) -> dict[str, object]:
    text = stdout.strip()
    if not text:
        return {}
    try:
        parsed = json.loads(text)
    except json.JSONDecodeError:
        return {}
    return parsed if isinstance(parsed, dict) else {}


def _notarize(
    runner: Runner,
    artifact: Path,
    notary_profile: str,
    *,
    out: Callable[[str], None],
) -> None:
    redact = (notary_profile,)
    result = runner(
        [
            "/usr/bin/xcrun",
            "notarytool",
            "submit",
            str(artifact),
            "--wait",
            "--keychain-profile",
            notary_profile,
            "--output-format",
            "json",
        ]
    )
    payload = _parse_notary_json(result.stdout)
    status = payload.get("status")
    submission_id = payload.get("id")
    if result.returncode == 0 and (status is None or status == "Accepted"):
        return
    log_text = ""
    if isinstance(submission_id, str) and submission_id:
        log_result = runner(
            [
                "/usr/bin/xcrun",
                "notarytool",
                "log",
                submission_id,
                "--keychain-profile",
                notary_profile,
            ]
        )
        raw_log = (log_result.stdout or log_result.stderr).strip()
        if raw_log:
            log_text = _scrub(raw_log, redact)
            out(log_text)
    detail = _scrub((result.stderr or result.stdout).strip(), redact)
    summary = f"notarization failed for {artifact.name}"
    if isinstance(status, str):
        summary += f" (status {status})"
    if log_text:
        raise PackError(f"{summary}:\n{log_text}")
    raise PackError(f"{summary}: {detail}")


def _notarize_app(
    runner: Runner,
    app_path: Path,
    target_dir: Path,
    notary_profile: str,
    *,
    out: Callable[[str], None],
) -> None:
    """Submits the signed app for notarization as a zip, the form notarytool takes for a bundle.

    `ditto --keepParent` keeps the bundle's signature and extended attributes, which a zip made
    with `zipfile` would not.
    """
    with tempfile.TemporaryDirectory(
        prefix=".vellum-appzip-", dir=target_dir
    ) as zip_scratch:
        app_zip = Path(zip_scratch) / f"{app_path.name}.zip"
        _run(
            runner,
            [
                "/usr/bin/ditto",
                "-c",
                "-k",
                "--keepParent",
                str(app_path),
                str(app_zip),
            ],
        )
        _notarize(runner, app_zip, notary_profile, out=out)


def _assemble_bundle(
    staged: Path,
    commit: str,
    built: Path,
    manifest_bytes: bytes,
    signature: bytes,
    *,
    icon: Path,
    built_at: datetime,
) -> tuple[Path, Path]:
    """Writes `Vellum.app` into `staged` and returns `(framework_library, host_executable)`."""
    parsed = manifest.parse(manifest_bytes)
    if parsed.sha != commit:
        raise PackError(
            f"manifest commit {parsed.sha} does not match requested commit {commit}"
        )
    host_src = built / release_build.host_name("darwin")
    lib_name = release_build.library_name("darwin")
    lib_src = built / lib_name
    for label, path in (
        ("host executable", host_src),
        ("game library", lib_src),
        ("app icon", icon),
    ):
        if not path.is_file():
            raise PackError(f"missing {label}: {path}")

    contents = staged / "Contents"
    executable = contents / "MacOS" / APP_NAME
    framework = contents / "Frameworks" / lib_name
    resources = contents / "Resources"
    seed = resources / "seed"
    executable.parent.mkdir(parents=True, exist_ok=True)
    framework.parent.mkdir(parents=True, exist_ok=True)
    seed.mkdir(parents=True, exist_ok=True)

    shutil.copy(host_src, executable)
    shutil.copy(lib_src, framework)
    shutil.copyfile(icon, resources / icon.name)
    (seed / "manifest.json").write_bytes(manifest_bytes)
    (seed / "manifest.sig").write_bytes(signature)

    for entry in parsed.files:
        if entry.path == lib_name or entry.group != "base":
            continue
        source = built / entry.path
        if not source.is_file():
            raise PackError(f"manifest file missing from build output: {source}")
        dest = seed / entry.path
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)

    with (contents / "Info.plist").open("wb") as handle:
        plistlib.dump(info_plist(commit, built_at, icon.name), handle)

    return framework, executable


def _resolve_signing(
    identity: str | None,
    notary_profile: str | None,
    have: secrets.Secrets | None,
) -> tuple[str, str | None]:
    loaded: secrets.Secrets | None = have
    if identity is None:
        loaded = secrets.load() if loaded is None else loaded
        identity = str(loaded.get("apple_identity"))
    if identity == ADHOC_IDENTITY:
        return identity, None
    if notary_profile is None:
        loaded = secrets.load() if loaded is None else loaded
        notary_profile = str(loaded.get("apple_notary_profile"))
    return identity, notary_profile


def pack(
    commit: str,
    built: Path,
    manifest_bytes: bytes,
    signature: bytes,
    *,
    out_dir: Path | None = None,
    library_signed: bool = False,
    identity: str | None = None,
    notary_profile: str | None = None,
    have: secrets.Secrets | None = None,
    runner: Runner = run_command,
    icon: Path = DEFAULT_ICON,
    clock: Callable[[], datetime] = system_clock,
    out: Callable[[str], None] = print,
) -> Package:
    """Builds, signs, notarizes (unless `identity="-"`) and verifies `Vellum.app` and its `.dmg`.

    `publish installer` signs the library before hashing it and sets `library_signed` to preserve
    those bytes in the app and the notarization zip.

    Raises `PackError` on any missing input or failed signing, notarization, stapling or
    verification command, and `secrets.NotConfigured` when real-mode signing keys are absent.
    """
    if not _HEX40.fullmatch(commit):
        raise PackError(f"{commit!r} is not a 40-character lowercase hex commit")

    resolved_identity, resolved_profile = _resolve_signing(
        identity, notary_profile, have
    )
    adhoc = resolved_identity == ADHOC_IDENTITY

    target_dir = out_dir or (built.parent / "package")
    target_dir.mkdir(parents=True, exist_ok=True)
    app_path = target_dir / f"{APP_NAME}.app"
    dmg_path = target_dir / f"{APP_NAME}-{commit[:12]}.dmg"
    built_at = clock()

    with packaging.staging(app_path) as staged:
        framework, executable = _assemble_bundle(
            staged,
            commit,
            built,
            manifest_bytes,
            signature,
            icon=icon,
            built_at=built_at,
        )
        # Verify the library before signing the host and then the app bundle.
        if library_signed:
            _verify_signature(runner, framework)
        else:
            _codesign(runner, framework, resolved_identity, runtime=True)
        _codesign(runner, executable, resolved_identity, runtime=True)
        _codesign(runner, staged, resolved_identity, runtime=True)

    if not adhoc:
        assert resolved_profile is not None
        # The disk image holds a copy of the app, so the app's ticket has to be stapled before
        # the image is made. When the app was stapled after the image, the copy a player
        # dragged to Applications had no ticket, and Gatekeeper had to look it up online on the
        # first launch.
        _notarize_app(runner, app_path, target_dir, resolved_profile, out=out)
        _run(runner, ["/usr/bin/xcrun", "stapler", "staple", str(app_path)])
        _run(runner, ["/usr/bin/xcrun", "stapler", "validate", str(app_path)])

    with tempfile.TemporaryDirectory(
        prefix=".vellum-dmg-", dir=target_dir
    ) as dmg_scratch:
        dmg_stage = Path(dmg_scratch) / "stage"
        dmg_stage.mkdir()
        shutil.copytree(app_path, dmg_stage / app_path.name, symlinks=True)
        (dmg_stage / "Applications").symlink_to("/Applications")
        # hdiutil's estimate can leave the image too small to copy the app. Size it
        # from the logical byte counts and leave room for filesystem metadata.
        payload_bytes = sum(path.lstat().st_size for path in dmg_stage.rglob("*"))
        mib = 1024 * 1024
        image_mib = (payload_bytes + mib - 1) // mib + 64
        _run(
            runner,
            [
                "/usr/bin/hdiutil",
                "create",
                "-volname",
                APP_NAME,
                "-srcfolder",
                str(dmg_stage),
                "-size",
                f"{image_mib}m",
                "-ov",
                "-format",
                "UDZO",
                str(dmg_path),
            ],
        )

    _codesign(runner, dmg_path, resolved_identity, runtime=False)

    if not adhoc:
        assert resolved_profile is not None
        _notarize(runner, dmg_path, resolved_profile, out=out)
        _run(runner, ["/usr/bin/xcrun", "stapler", "staple", str(dmg_path)])
        _run(runner, ["/usr/bin/xcrun", "stapler", "validate", str(dmg_path)])
        _run(
            runner, ["/usr/sbin/spctl", "--assess", "--type", "execute", str(app_path)]
        )
        _run(
            runner,
            [
                "/usr/sbin/spctl",
                "--assess",
                "--type",
                "open",
                "--context",
                "context:primary-signature",
                str(dmg_path),
            ],
        )
        # Submit the signed library as a zip so its notarization is on record
        # (a bare library cannot be stapled).
        lib_name = release_build.library_name("darwin")
        signed_lib = app_path / "Contents" / "Frameworks" / lib_name
        with tempfile.TemporaryDirectory(
            prefix=".vellum-libzip-", dir=target_dir
        ) as zip_scratch:
            lib_zip = Path(zip_scratch) / f"{lib_name}.zip"
            with zipfile.ZipFile(lib_zip, "w", compression=zipfile.ZIP_DEFLATED) as zf:
                zf.write(signed_lib, arcname=lib_name)
            _notarize(runner, lib_zip, resolved_profile, out=out)

    held = tuple(
        sorted(
            p.relative_to(app_path).as_posix()
            for p in app_path.rglob("*")
            if p.is_file()
        )
    )
    return Package(installer=dmg_path, app=app_path, files=held)
