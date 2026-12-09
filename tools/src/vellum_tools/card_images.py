"""Per-language card image lookup tables, `data/cards-<lang>.bin`, built by `vl cards`.

For each supported non-English language (`ja`, `fr`, `it`, `de`, `es`), `data/cards-<lang>.bin`
maps each English printing id in `data/card-store.tsv` (`card:`, `token:`, and `printing:`
records) to the Scryfall id of the printing with the same `(set, collector_number)` in that
language, when Scryfall's `all_cards` bulk file has one whose `image_status` is `highres_scan`
or `lowres`.

Format. Packed 32-byte records with no header, sorted in ascending big-endian (bytewise) order
of the first 16 bytes so a reader can binary-search without loading the file:

- bytes `0..16`: the English printing's Scryfall UUID in big-endian 16-byte form;
- bytes `16..32`: the localized printing's Scryfall UUID in big-endian 16-byte form.
"""

from __future__ import annotations

import json
import sys
import tempfile
import uuid
from collections import defaultdict
from collections.abc import Iterable
from pathlib import Path
from typing import cast

from . import scryfall

LANGUAGES: tuple[str, ...] = ("ja", "fr", "it", "de", "es")
USABLE_IMAGE_STATUSES: frozenset[str] = frozenset({"highres_scan", "lowres"})
RECORD_SIZE = 32

Json = dict[str, object]


def store_printings(store_path: Path) -> dict[tuple[str, str], list[bytes]]:
    """Every printing's `(set, collector_number)` -> English UUID bytes from `store_path`."""
    by_where: defaultdict[tuple[str, str], list[bytes]] = defaultdict(list)
    seen: set[bytes] = set()
    with store_path.open("rb") as f:
        for raw in f:
            _, _, value = raw.partition(b"\t")
            record = cast(Json, json.loads(value))
            if "alias" in record:
                continue
            en_bytes = uuid.UUID(str(record["scryfall_id"])).bytes
            if en_bytes in seen:
                continue
            seen.add(en_bytes)
            where = (str(record["set"]), str(record["collector_number"]))
            by_where[where].append(en_bytes)
    return dict(by_where)


def collect_pairs(
    all_cards: Iterable[Json],
    by_where: dict[tuple[str, str], list[bytes]],
) -> dict[str, dict[bytes, bytes]]:
    """Streams `all_cards` and matches localized printings with usable scans to `by_where`."""
    wanted_langs = frozenset(LANGUAGES)
    pairs: dict[str, dict[bytes, bytes]] = {lang: {} for lang in LANGUAGES}
    for raw in all_cards:
        lang = raw.get("lang")
        if not isinstance(lang, str) or lang not in wanted_langs:
            continue
        if raw.get("image_status") not in USABLE_IMAGE_STATUSES:
            continue
        where = (str(raw.get("set", "")), str(raw.get("collector_number", "")))
        en_ids = by_where.get(where)
        if not en_ids:
            continue
        loc_bytes = uuid.UUID(str(raw["id"])).bytes
        lang_pairs = pairs[lang]
        for en_bytes in en_ids:
            lang_pairs.setdefault(en_bytes, loc_bytes)
    return pairs


def write_tables(out_dir: Path, pairs: dict[str, dict[bytes, bytes]]) -> dict[str, int]:
    """Writes sorted `cards-<lang>.bin` tables into `out_dir`, returning pair counts."""
    counts: dict[str, int] = {}
    for lang in LANGUAGES:
        lang_pairs = pairs[lang]
        path = out_dir / f"cards-{lang}.bin"
        out = tempfile.NamedTemporaryFile(
            dir=out_dir, prefix=f".{path.name}.", delete=False
        )
        partial = Path(out.name)
        try:
            with out:
                for en_bytes, loc_bytes in sorted(lang_pairs.items()):
                    out.write(en_bytes)
                    out.write(loc_bytes)
            partial.replace(path)
        finally:
            partial.unlink(missing_ok=True)
        counts[lang] = len(lang_pairs)
    return counts


def build(store_path: Path, all_bulk: Path) -> dict[str, int]:
    """Builds `cards-<lang>.bin` beside `store_path` from `all_bulk`."""
    by_where = store_printings(store_path)
    pairs = collect_pairs(scryfall.objects(all_bulk), by_where)
    return write_tables(store_path.parent, pairs)


def build_from_cli(
    store_path: Path, all_bulk: str | None, refresh: bool
) -> dict[str, int]:
    """Resolves `all_cards` (from `all_bulk` or Scryfall cache), writes tables, and logs."""
    bulk = Path(all_bulk) if all_bulk else scryfall.bulk_file("all_cards", refresh)
    counts = build(store_path, bulk)
    summary = ", ".join(f"{lang}={counts[lang]}" for lang in LANGUAGES)
    print(
        f"cards: wrote language tables beside {store_path} ({summary})", file=sys.stderr
    )
    return counts


def lookup(path: Path, english_id: str) -> str | None:
    """Finds `english_id` in a `cards-<lang>.bin` table by binary search."""
    target = uuid.UUID(english_id).bytes
    with path.open("rb") as f:
        count = path.stat().st_size // RECORD_SIZE
        low, high = 0, count
        while low < high:
            mid = (low + high) // 2
            f.seek(mid * RECORD_SIZE)
            chunk = f.read(RECORD_SIZE)
            key = chunk[:16]
            if key < target:
                low = mid + 1
            elif key > target:
                high = mid
            else:
                return str(uuid.UUID(bytes=chunk[16:32]))
    return None
