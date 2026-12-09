"""The publish size gate checks shipped base files and reports every breach."""

from vellum_tools.publish import limits


def test_sizes_and_missing_artifacts() -> None:
    policy = {
        "limits": [{"name": "game", "raw_bytes": 10, "why": "measured"}],
        "nightly_base_gzip_bytes": {"max": 8, "why": "measured"},
    }
    report = {
        "game": {"raw": 10, "gzip": 8, "group": "base"},
        "optional": {"raw": 1000, "gzip": 1000, "group": "font-ja"},
        "game.dSYM/file": {"raw": 1000, "gzip": 1000, "group": "base"},
        "game.pdb": {"raw": 1000, "gzip": 1000, "group": "base"},
    }
    assert limits.check_sizes(report, policy) == []
    report["game"]["raw"] = 11
    report["game"]["gzip"] = 9
    breaches = limits.check_sizes(report, policy)
    assert len(breaches) == 2
    assert "game" in breaches[0] and "11" in breaches[0] and "10" in breaches[0]
    assert "9" in breaches[1] and "8" in breaches[1]
    del report["game"]
    assert "game" in limits.check_sizes(report, policy)[0]


def test_committed_limits_have_reasons() -> None:
    policies = limits.load_limits()["platforms"]
    mac = policies["macos-arm64"]
    assert {item["name"] for item in mac["limits"]} == {
        "vellum_desktop",
        "libvellum_game.dylib",
    }
    assert all(item["why"] and item["raw_bytes"] > 0 for item in mac["limits"])
    assert mac["nightly_base_gzip_bytes"]["why"]
    linux = policies["linux-x64"]
    assert {item["name"] for item in linux["limits"]} == {
        "vellum_desktop",
        "libvellum_game.so",
    }
    assert all(item["why"] and item["raw_bytes"] > 0 for item in linux["limits"])
    assert linux["nightly_base_gzip_bytes"]["why"]
    assert linux["nightly_base_gzip_bytes"]["max"] > 0
    windows = policies["windows-x64"]
    assert {item["name"] for item in windows["limits"]} == {
        "vellum_desktop.exe",
        "vellum_game.dll",
    }
    assert all(item["why"] and item["raw_bytes"] > 0 for item in windows["limits"])
    assert windows["nightly_base_gzip_bytes"]["why"]
    assert windows["nightly_base_gzip_bytes"]["max"] > 0
