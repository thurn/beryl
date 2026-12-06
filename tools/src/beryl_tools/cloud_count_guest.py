"""Run Codex Cloud instruction counts in the pinned Ubuntu runtime."""

from __future__ import annotations

import hashlib
import os
import platform
import shlex
import subprocess
import sys
import tomllib
from pathlib import Path

from . import calibration

DISTRO = "ubuntu"
RELEASE = "24.04"
PLATFORM = "linux/amd64"
CA = Path("/etc/ssl/certs/ca-certificates.crt")
CARGO_HOME = "/tmp/ignite-cloud-cargo-home"
TOOLCHAIN = "/opt/beryl-rust"
PACKED_TARGET = "/opt/beryl-packed-count"
SOCKETS = ("/var/run/docker.sock", "/run/codex-docker/docker.sock")
DOCKER_SETTINGS = (
    "DOCKER_HOST",
    "DOCKER_CONTEXT",
    "DOCKER_TLS",
    "DOCKER_TLS_VERIFY",
    "DOCKER_CERT_PATH",
)


def enabled() -> bool:
    """A saved Codex worker can provide Ubuntu even when its host boots Debian."""
    if not sys.platform.startswith("linux") or not os.environ.get("BERYL_CODEX_HOME"):
        return False
    try:
        release = platform.freedesktop_os_release()
    except OSError:
        return False
    return (release.get("ID"), release.get("VERSION_ID")) != (DISTRO, RELEASE)


def docker_endpoint(env: dict[str, str]) -> list[str]:
    for socket in SOCKETS:
        command = ["docker", "--host", f"unix://{socket}"]
        probe = subprocess.run(
            [*command, "info", "--format", "{{.ServerVersion}}"],
            env=env,
            capture_output=True,
            check=False,
        )
        if probe.returncode == 0:
            return command
    raise calibration.SetupError("Codex Cloud's managed Docker socket is unavailable")


def dockerfile(packages: dict[str, str]) -> str:
    # libc-bin and libc6-dev must come from the same glibc release as the runtime.
    libc = packages["libc6"]
    install = shlex.join(
        [
            "build-essential",
            "ca-certificates",
            "git",
            "libssl-dev",
            "pkg-config",
            "python3",
            f"libc-bin={libc}",
            f"libc6-dev={libc}",
            f"libc-dev-bin={libc}",
            *(f"{package}={version}" for package, version in sorted(packages.items())),
        ]
    )
    # APT's unprivileged HTTPS method also needs to read the public CA bundle.
    return f"""FROM {DISTRO}:{RELEASE}
RUN --mount=type=secret,id=proxy_ca,required=true,mode=0444 \\
    sed -i 's|http://|https://|g' /etc/apt/sources.list.d/ubuntu.sources && \\
    apt-get -o Acquire::https::CaInfo=/run/secrets/proxy_ca update && \\
    DEBIAN_FRONTEND=noninteractive apt-get -o Acquire::https::CaInfo=/run/secrets/proxy_ca \\
      install -y --allow-downgrades --no-install-recommends {install}
"""


def image_for(root: Path, docker: list[str], env: dict[str, str]) -> str:
    # Import here because the gate uses this module to observe its guest.
    import fcntl

    from . import count_gate

    data = tomllib.loads((root / count_gate.GATE_FILE).read_text(encoding="utf-8"))
    profile = calibration.registered(data["profile"], data["fixture"])
    if (
        profile.runtime["guest"] != f"{DISTRO} {RELEASE}"
        or profile.runtime["arch"] != "x86_64"
        or profile.packages is None
        or profile.packages.keys() != set(count_gate.PROBED_PACKAGES)
    ):
        raise calibration.SetupError(
            "the Codex count guest needs the Ubuntu x86-64 sharer"
        )
    definition = dockerfile(profile.packages)
    tag = f"beryl-count:{hashlib.sha256(definition.encode()).hexdigest()[:16]}"
    with (Path(os.environ["BERYL_CODEX_HOME"]) / "count-image.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX)
        inspect = subprocess.run(
            [*docker, "image", "inspect", tag],
            env=env,
            capture_output=True,
            check=False,
        )
        if inspect.returncode != 0:
            print("bench: preparing the pinned Ubuntu count guest", file=sys.stderr)
            subprocess.run(
                [
                    *docker,
                    "build",
                    "--platform",
                    PLATFORM,
                    "--secret",
                    f"id=proxy_ca,src={CA}",
                    "--tag",
                    tag,
                    "-",
                ],
                input=definition,
                env=env,
                text=True,
                stdout=sys.stderr,
                check=True,
            )
    return tag


def bind(source: Path, target: Path | str) -> list[str]:
    return ["--mount", f"type=bind,source={source},target={target},readonly"]


def seed_script(packed: str, target_path: str) -> str:
    """Copy executables and metadata into `target_path`, symlinking large library artifacts."""
    return f"""shopt -s nullglob dotglob
mkdir -p {target_path}
trap 'rm -rf -- {target_path}' EXIT
for entry in {packed}/*; do
    name="${{entry##*/}}"
    case "$name" in
        release)
            mkdir -p {target_path}/release/deps
            for item in "$entry"/*; do
                item_name="${{item##*/}}"
                case "$item_name" in
                    deps)
                        for dep in "$item"/*; do
                            case "$dep" in
                                *.rlib|*.rmeta|*.so) ln -sfn "$dep" {target_path}/release/deps/ ;;
                                *) cp -a --no-preserve=ownership "$dep" {target_path}/release/deps/ ;;
                            esac
                        done
                        ;;
                    *)
                        cp -a --no-preserve=ownership "$item" {target_path}/release/
                        ;;
                esac
            done
            ;;
        *)
            cp -a --no-preserve=ownership "$entry" {target_path}/
            ;;
    esac
done
shopt -u dotglob
"""


def run(
    root: Path,
    channel: str,
    runner: str,
    script: str,
    *,
    workdir: Path,
    capture: bool = True,
    seed_target: str | None = None,
) -> subprocess.CompletedProcess[str]:
    """Run a probe or measurement with the same compiler and calibrated Ubuntu tools."""
    from .bench import COUNT_SOURCES

    if platform.machine() != "x86_64":
        raise calibration.SetupError("the Codex count guest needs an x86-64 host")
    env = {
        key: value for key, value in os.environ.items() if key not in DOCKER_SETTINGS
    }
    try:
        # Buildx writes state even when the managed home and its cache are read-only.
        # Keep the Docker configuration that supplies the provider's proxy and credentials.
        state = Path(os.environ["BERYL_CODEX_HOME"])
        for variable, folder in (
            ("XDG_CACHE_HOME", state / "docker-cache"),
            ("BUILDX_CONFIG", state / "docker-buildx"),
            ("TMPDIR", state / "tmp"),
        ):
            folder.mkdir(parents=True, exist_ok=True)
            env[variable] = str(folder)
        docker = docker_endpoint(env)
        image = image_for(root, docker, env)
        sysroot = subprocess.run(
            ["rustc", f"+{channel}", "--print", "sysroot"],
            cwd=root,
            capture_output=True,
            text=True,
            check=True,
        ).stdout.strip()
        rust = Path(sysroot).resolve(strict=True)
        home = Path.home()
        root = root.absolute()
        args = [
            *docker,
            "run",
            "--rm",
            "--platform",
            PLATFORM,
            "--workdir",
            str(workdir.absolute()),
            *bind(rust, TOOLCHAIN),
            *bind(CA, "/run/beryl-proxy-ca.pem"),
            "--mount",
            f"type=volume,source=beryl-count-cargo,target={CARGO_HOME}",
            "--env",
            f"HOME={home}",
            "--env",
            f"CARGO_HOME={CARGO_HOME}",
            "--env",
            "SSL_CERT_FILE=/run/beryl-proxy-ca.pem",
            "--env",
            "CARGO_HTTP_SSL_CAINFO=/run/beryl-proxy-ca.pem",
            "--env",
            "GIT_SSL_CAINFO=/run/beryl-proxy-ca.pem",
            "--env",
            "GUNGRAUN_ALLOW_ASLR=yes",
        ]
        for source in COUNT_SOURCES:
            args.extend(bind(root / source, root / source))
        # Keep the original checkout and target paths so the pack's dependency files still
        # describe the worktree. Valgrind must run binaries from the container's filesystem.
        seed = ""
        if (
            seed_target is not None
            and (target := home / "targets" / seed_target).is_dir()
        ):
            args.extend(bind(target, PACKED_TARGET))
            target_path = shlex.quote(str(target))
            # Host UIDs are not the guest's. Keep permissions and mtimes, giving the
            # measuring user ownership of the binaries before Callgrind opens them.
            seed = seed_script(PACKED_TARGET, target_path)
        version = shlex.quote(f"gungraun-runner {runner}")
        install = shlex.join(
            [
                "cargo",
                "install",
                "--locked",
                "--force",
                "--version",
                f"={runner}",
                "gungraun-runner",
            ]
        )
        prepare = f"""set -e
export PATH="{TOOLCHAIN}/bin:$CARGO_HOME/bin:$PATH"
mkdir -p "$HOME" "$CARGO_HOME"
(
    flock -x 7
    if [ "$(gungraun-runner --version 2>/dev/null)" != {version} ]; then
        {install} >&2
    fi
) 7>"$CARGO_HOME/.beryl-count-runner.lock"
{seed}
"""
        return subprocess.run(
            [*args, image, "bash", "-c", prepare + script],
            env=env,
            stdout=subprocess.PIPE if capture else None,
            text=True,
            check=False,
        )
    except (OSError, subprocess.CalledProcessError) as error:
        raise calibration.SetupError(
            f"could not prepare the managed Ubuntu count guest: {error}"
        ) from error
