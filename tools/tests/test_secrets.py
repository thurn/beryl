import os
import stat
from pathlib import Path

import pytest

from vellum_tools import secrets


def write(tmp_path: Path, text: str, mode: int = 0o600) -> Path:
    path = tmp_path / "secrets.toml"
    path.write_text(text)
    os.chmod(path, mode)
    return path


def test_refuses_file_others_can_read(tmp_path: Path) -> None:
    path = write(tmp_path, 'sentry_token = "hunter2"\n', 0o644)
    with pytest.raises(secrets.SecretsError) as e:
        secrets.load(path, platform="darwin")
    assert "hunter2" not in str(e.value)
    os.chmod(path, 0o600)
    assert secrets.load(path, platform="darwin").get("sentry_token") == "hunter2"


def test_missing_key_is_named(tmp_path: Path) -> None:
    have = secrets.load(write(tmp_path, 'sentry_org = "o"\n'), platform="darwin")
    with pytest.raises(secrets.NotConfigured) as e:
        have.require("sentry_org", "sentry_token", "posthog_key")
    assert e.value.keys == ("sentry_token", "posthog_key")
    assert "sentry_token" in str(e.value)


def test_missing_file_is_not_configured(tmp_path: Path) -> None:
    have = secrets.load(tmp_path / "absent.toml")
    assert have.present() == []
    with pytest.raises(secrets.NotConfigured):
        have.get("r2_bucket")


def test_value_never_in_text(tmp_path: Path) -> None:
    have = secrets.load(write(tmp_path, 'sentry_token = "hunter2"\n'))
    assert "hunter2" not in repr(have) and "hunter2" not in str(have)
    broken = write(tmp_path, 'sentry_token = "hunter2" x\n')
    with pytest.raises(secrets.SecretsError) as e:
        secrets.load(broken, platform="darwin")
    assert "hunter2" not in str(e.value)
    with pytest.raises(secrets.NotConfigured) as n:
        have.require("r2_bucket")
    assert "hunter2" not in str(n.value)


def test_fake_and_unknown_keys() -> None:
    have = secrets.fake({"r2_bucket": "b", "mystery": "x"})
    assert have.present() == ["r2_bucket"]
    assert "x" not in repr(have).replace("keys", "")


def test_default_path(tmp_path: Path) -> None:
    assert secrets.default_path({"VELLUM_SECRETS": "/x/s.toml"}) == Path("/x/s.toml")
    assert secrets.default_path({}, "darwin", tmp_path) == (
        tmp_path / ".config" / "vellum" / "secrets.toml"
    )
    assert secrets.default_path({"APPDATA": str(tmp_path)}, "win32") == (
        tmp_path / "vellum" / "secrets.toml"
    )
    assert stat.S_IRWXO == 0o007


def test_symlink_to_a_readable_file_is_refused(tmp_path: Path) -> None:
    target = write(tmp_path, 'sentry_token = "hunter2"\n', 0o644)
    link = tmp_path / "link.toml"
    link.symlink_to(target)
    with pytest.raises(secrets.SecretsError):
        secrets.load(link, platform="darwin")


def test_add_to_list_never_leaves_the_file_readable(tmp_path: Path) -> None:
    path = write(tmp_path, 'sentry_token = "hunter2"\n')
    # A partial file left by an interrupted run, readable by everyone.
    leftover = tmp_path / "secrets.toml.part"
    leftover.write_text("")
    os.chmod(leftover, 0o644)
    assert secrets.add_to_list(path, "owner_install_ids", "abc")
    assert stat.S_IMODE(path.stat().st_mode) == 0o600
    assert secrets.load(path, platform="darwin").strings("owner_install_ids") == ["abc"]
