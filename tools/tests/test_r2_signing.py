"""Signature Version 4 against the published AWS examples, byte for byte."""

import json
from pathlib import Path

import pytest

from vellum_tools.publish import r2

VECTORS: list[Path] = sorted(
    (Path(__file__).parent / "fixtures" / "sigv4").glob("*.json")
)
IDS: list[str] = [p.stem for p in VECTORS]


@pytest.mark.parametrize("path", VECTORS, ids=IDS)
def test_signature_matches_published_vector(path: Path) -> None:
    v = json.loads(path.read_text())
    header = r2.authorization(
        v["method"], v["path"], [tuple(q) for q in v["query"]], v["headers"],
        v["payload_hash"], v["access_key_id"], v["secret_access_key"], v["amz_date"],
        region=v["region"], service=v["service"],
    )  # fmt: skip
    assert header.endswith("Signature=" + v["expected_signature"])
    assert header.startswith(
        f"AWS4-HMAC-SHA256 Credential={v['access_key_id']}/{v['amz_date'][:8]}/"
        f"{v['region']}/{v['service']}/aws4_request, SignedHeaders="
    )


def test_there_are_six_vectors() -> None:
    assert len(VECTORS) == 6
