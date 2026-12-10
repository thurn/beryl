"""`vl cards` on tests/fixtures/scryfall-sample.jsonl, a pruned sample of Scryfall's bulk file:
the printings of the decks' cards (`cards.implemented_names`), the pinned ones, and every printing of a
few cards the pool rule drops or keeps. After `just cards` changes those cards' records in
data/card-store.tsv, regenerate it with
`just cards --sample tools/tests/fixtures/scryfall-sample.jsonl "Falling Star" Shahrazad
"Fire // Ice" "Kemba's Outfitter" "Goblin Bowling Team"`."""

from pathlib import Path
from typing import cast

import pytest

from vellum_tools import card_images, card_store, cards, catalogs, scryfall, set_groups
from vellum_tools.cli import main

FIXTURES: Path = Path(__file__).parent / "fixtures"
SAMPLE: Path = FIXTURES / "scryfall-sample.jsonl"
ALL_SAMPLE: Path = FIXTURES / "scryfall-all-sample.jsonl"


def sample_pool() -> cards.Pool:
    return cards.read_pool(
        scryfall.objects(SAMPLE),
        cards.printings(cards.PRINTINGS),
        cards.exclusions(cards.EXCLUSIONS),
    )


@pytest.fixture(autouse=True)
def no_scryfall(monkeypatch: pytest.MonkeyPatch) -> None:
    """The catalogs come from the committed file, not Scryfall's API."""
    found = cast(dict[str, list[str]], catalogs.load()["catalogs"])
    monkeypatch.setattr(catalogs, "fetch", lambda refresh: found)


def run(tmp_path: Path) -> Path:
    store = tmp_path / "store.tsv"
    assert main(["cards", "--bulk", str(SAMPLE), "--store", str(store)]) == 0
    return store


def first_face(record: cards.Json) -> cards.Json:
    return cast(list[cards.Json], record["faces"])[0]


def test_the_sample_s_store_holds_the_decks_cards_and_their_tokens(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    store = run(tmp_path)
    # The sample holds the printings of only some implemented cards, and `listed` fails on a
    # name the store lacks, so list the implemented cards the sample's store has.
    with card_store.Store(store) as opened:
        held = set(opened.names("card"))
    implemented = [n for n in cards.implemented_names() if n in held]
    assert {"Swamp", "Mountain", "Forest"} <= set(implemented)
    monkeypatch.setattr(cards, "implemented_names", lambda: implemented)
    found, made = cards.listed(store)
    assert len(found) == len(implemented)
    # Pinned printings are honored: the basics are John Avon's Unstable full arts.
    island = next(c for c in found if c["name"] == "Island")
    assert (island["set"], island["collector_number"]) == ("ust", "213")
    copy = next(t for t in made if t["name"] == "Copy")
    assert (copy["set"], copy["collector_number"]) == ("t2xm", "31")
    tokens = {
        (t["name"], first_face(t).get("power"), first_face(t).get("toughness"))
        for t in made
    }
    assert {
        ("Map Token", None, None),
        ("Insect Token", "2", "1"),
        ("Human Token", "1", "1"),
        ("Samurai Token", "2", "2"),
        ("Spirit Token", "1", "1"),
        ("Thundertrap Trainer", "1", "1"),
        ("Jace, Telepath Unbound Emblem", None, None),
    } <= tokens


def test_the_store_answers_every_name_a_card_goes_by(tmp_path: Path) -> None:
    path = run(tmp_path)
    with card_store.Store(path) as store:
        jace = store.card("Jace, Vryn's Prodigy")
        assert jace is not None
        assert jace["name"] == "Jace, Vryn's Prodigy // Jace, Telepath Unbound"
        assert store.card("Jace, Telepath Unbound") == jace
        assert jace["keywords"] == ["Transform", "Mill"]
        assert jace["color_identity"] == ["U"]
        front, back = cast(list[card_store.Json], jace["faces"])
        assert (front["side"], back["side"]) == ("front", "back")
        assert back["loyalty"] == "5" and back["color_indicator"] == ["U"]
        (emblem,) = cast(list[card_store.Json], jace["tokens"])
        assert (
            store.tokens(str(emblem["name"]))[0]["scryfall_id"] == emblem["scryfall_id"]
        )

        fire = store.card("Fire")
        assert fire is not None and fire["name"] == "Fire // Ice"
        # A printing with a name of its own is keyed by it, and found by the oracle's.
        ademi = store.card("Ademi of the Silkchutes")
        assert ademi is not None and ademi["set"] == "om1"
        assert store.card("Spectacular Spider-Man") == ademi

        # A card and the token it makes share a name, and stay apart.
        trainer = store.card("Thundertrap Trainer")
        (offspring,) = store.tokens("Thundertrap Trainer")
        assert trainer is not None
        assert "Token" not in trainer["faces"][0]["type_line"]  # type: ignore[index]
        assert offspring["set"] == "tblb"
        # Two printings of a token answer its name.
        treasures = store.tokens("Treasure Token")
        assert {t["set"] for t in treasures} == {"tfra", "tblb"}

        assert store.card("Nonexistent Card") is None
        assert store.tokens("Nonexistent Token") == []
        found = store.cards(["Island", "Fire", "Island"])
        assert [c["name"] for c in found] == ["Island", "Fire // Ice", "Island"]
        with pytest.raises(LookupError, match="Nonexistent Card"):
            store.cards(["Island", "Nonexistent Card"])

        records = list(store)
    kinds = [kind for kind, _ in records]
    assert kinds == sorted(kinds)
    # The tokens are exactly those the cards make, and the designations no card makes.
    made = {
        str(t["scryfall_id"])
        for _, r in records
        for t in cast(list[card_store.Json], r.get("tokens", []))
    }
    designations = set(cards.DESIGNATION_TOKENS.values())
    tokens = {str(r["scryfall_id"]): r["name"] for k, r in records if k == "token"}
    assert {i for i, name in tokens.items() if name not in designations} == made
    assert designations <= set(tokens.values())
    ids = [r["scryfall_id"] for _, r in records]
    assert len(ids) == len(set(ids))


def test_cards_name_their_first_printing_and_the_run_writes_its_groups(
    tmp_path: Path,
) -> None:
    path = run(tmp_path)
    with card_store.Store(path) as store:
        jace = store.card("Jace, Vryn's Prodigy")
        assert jace is not None
        assert (jace["first_set"], jace["first_released"]) == ("ori", "2015-07-17")
        # The card shows a later printing of its first art, but its file goes by the first.
        island = store.card("Island")
        assert island is not None and island["set"] == "ust"
        assert island["first_set"] == "lea"
        assert all("first_set" not in t for kind, t in store if kind == "token")
        records = [r for kind, r in store if kind == "card"]
    groups = set_groups.SetGroups(set_groups.load(tmp_path / "set-groups.json"))
    assert {str(r["first_set"]) for r in records} <= set(groups.crates)
    kinds = catalogs.load(tmp_path / "catalogs.json")["counter_kinds"]
    assert "+1/+1" in cast(list[str], kinds)


def test_the_store_keeps_no_volatile_fields(tmp_path: Path) -> None:
    path = run(tmp_path)
    text = path.read_text()
    for field in ("prices", "legalities", "edhrec_rank", "image_uris", "images"):
        assert f'"{field}"' not in text
    assert "scryfall.io" not in text
    first = path.read_bytes()
    run(tmp_path)
    assert path.read_bytes() == first


def test_the_pool_is_vintage_legality_less_the_exclusions() -> None:
    pool = sample_pool()
    names = {str(c["name"]) for c in pool.shown.values()}
    # Banned in Vintage is still in the pool, but a dexterity card is not.
    assert "Shahrazad" in names
    assert "Falling Star" not in names
    # Neither is an Alchemy card, an un-card, a token or an emblem.
    assert not {"Kemba's Outfitter", "Goblin Bowling Team", "Treasure"} & names
    assert pool.dropped[cards.exclusions(cards.EXCLUSIONS)["Falling Star"]] == 1
    assert pool.dropped[cards.NOT_LEGAL] > 2
    assert pool.not_legal["alchemy"] == 1 and pool.not_legal["funny"] == 1


def test_a_card_printed_only_in_un_sets_is_out_of_the_pool() -> None:
    # Tournament legal, as most of Unfinity is, but printed only in an un-set.
    unset_only: dict[str, object] = {"legalities": {"vintage": "legal"}}
    printings = [
        {**c, **unset_only} if c["name"] == "Goblin Bowling Team" else c
        for c in scryfall.objects(SAMPLE)
        if c["name"] != "Island" or c["set"] == "ust"
    ]
    pool = cards.read_pool(
        printings, cards.printings(cards.PRINTINGS), cards.exclusions(cards.EXCLUSIONS)
    )
    names = {str(c["name"]) for c in pool.shown.values()}
    assert "Goblin Bowling Team" not in names
    # Unstable's Island stays, though printed only in an un-set here: a basic land.
    assert "Island" in names
    assert pool.dropped[cards.IN_UN_SETS_ONLY] == 1


def printing(set_code: str, number: str, released: str, **extra: object) -> cards.Json:
    return {
        "id": f"{set_code}-{number}",
        "oracle_id": "oracle",
        "name": "Card",
        "set": set_code,
        "collector_number": number,
        "released_at": released,
        "lang": "en",
        "layout": "normal",
        "legalities": {"vintage": "legal"},
        "illustration_id": "art",
        "border_color": "black",
        "frame": "2015",
        "set_type": "expansion",
        "games": ["paper"],
        "image_status": "highres_scan",
        **extra,
    }


def test_printings_go_oldest_first_and_pins_win() -> None:
    newest = printing("fdn", "9", "2024-11-15")
    found = [
        newest,
        printing("m11", "10", "2010-07-16"),
        printing("m11", "9", "2010-07-16"),
    ]
    pool = cards.read_pool(found, {}, {})
    assert pool.shown["oracle"]["id"] == newest["id"]
    pool = cards.read_pool(found, {"Card": ("m11", "10")}, {})
    assert pool.shown["oracle"]["collector_number"] == "10"
    with pytest.raises(LookupError, match="Lost Card"):
        cards.read_pool(found, {"Lost Card": ("lea", "1")}, {})


def test_a_card_takes_its_first_real_printing() -> None:
    def printing(set_code: str, **extra: object) -> cards.Json:
        return {"set": set_code, "collector_number": "1", "lang": "en", **extra}

    found: dict[str, list[cards.Json]] = {
        "Damn": [
            printing("pmh2", promo=True, set_type="promo"),
            printing("ovnt", oversized=True),
            printing("amh2", set_type="memorabilia"),
            printing("mh2", set_type="expansion"),
            printing("2x2", set_type="masters"),
        ],
        "Booster Tutor": [
            printing("pal", promo=True),
            printing("unh", set_type="funny"),
        ],
        "Arena Only": [printing("ymid", digital=True, set_type="alchemy")],
    }
    first = {n: cards.choose(f)["set"] for n, f in found.items()}
    assert first == {"Damn": "mh2", "Booster Tutor": "unh", "Arena Only": "ymid"}


def test_a_card_takes_the_newest_ordinary_printing_of_its_first_art() -> None:
    def printing(set_code: str, art: str = "alpha", **extra: object) -> cards.Json:
        return {
            "set": set_code,
            "collector_number": "1",
            "lang": "en",
            "illustration_id": art,
            "border_color": "black",
            "frame": "1993",
            "set_type": "core",
            "games": ["paper"],
            "image_status": "highres_scan",
            **extra,
        }

    found = [
        printing("lea"),
        printing("leb"),
        printing("2ed", border_color="white"),
        printing("ice", art="ice age"),
        printing("me4", frame="1997", digital=True, games=["mtgo"]),
        printing("dmr", frame="1997", promo=True, promo_types=["release"]),
        # None of these: a promo set's foil and watermark, an all-foil set, The List's
        # stamp, a playtest card, a borderless treatment, the Future Sight frame, Arena
        # renders, a scan waiting for its high-resolution image, and new art.
        printing("g99", frame="1997", promo=True, set_type="promo"),
        printing("v16", frame="2015", set_type="from_the_vault"),
        printing("plst", frame="2015", set_type="masters"),
        printing("sld", frame="2015", promo_types=["playtest"]),
        printing("sld", frame="2015", border_color="borderless"),
        printing("mb2", frame="future"),
        printing("aa1", frame="2015", digital=True, games=["arena"]),
        printing("omb", frame="2015", digital=True, games=["arena", "mtgo"]),
        printing("fdc", frame="2015", image_status="lowres"),
        printing("fdc", art="new", frame="2015"),
    ]
    # Only Magic Online renders a reserved card in a newer frame.
    reserved = found[:5]
    # A modern card never takes a retro frame.
    modern = [
        printing("mh2", frame="2015"),
        printing("h2r", frame="1997", promo_types=["boosterfun"]),
    ]
    chosen = [cards.choose(f)["set"] for f in (found, reserved, modern)]
    assert chosen == ["dmr", "me4", "mh2"]


def test_tokens_take_the_engine_s_names() -> None:
    assert cards.engine_name("Samurai", "Token Creature — Samurai") == "Samurai Token"
    assert cards.engine_name("Map", "Token Artifact — Map") == "Map Token"
    # A named token keeps its name, as does an emblem.
    named = cards.engine_name("Thundertrap Trainer", "Token Creature — Otter Wizard")
    assert named == "Thundertrap Trainer"
    emblem = "Jace, Telepath Unbound Emblem"
    assert cards.engine_name(emblem, "Emblem — Jace") == emblem


def omenpaths(lang: str) -> cards.Json:
    images: dict[str, str] = {
        v: "https://cards.scryfall.io/x.jpg" for v in cards.IMAGE_VERSIONS
    }

    def face(name: str, printed: str) -> cards.Json:
        return {
            "name": name,
            "printed_name": printed,
            "oracle_text": f"{name} can't be blocked.",
            "printed_text": f"{printed} can't be blocked.",
            "image_uris": images,
        }

    return {
        "id": "osborn",
        "oracle_id": "oracle",
        "name": "Norman Osborn // Green Goblin",
        "lang": lang,
        "set": "om1",
        "collector_number": "30",
        "layout": "modal_dfc",
        "card_faces": [face("Norman Osborn", "Goben"), face("Green Goblin", "Fleem")],
    }


def test_a_printing_s_own_name_and_text_replace_the_oracle_s() -> None:
    record = cards.store_record(omenpaths("en"), token=False)
    assert record["name"] == "Goben // Fleem"
    faces = cast(list[cards.Json], record["faces"])
    assert [f["name"] for f in faces] == ["Goben", "Fleem"]
    assert faces[0]["oracle_text"] == "Goben can't be blocked."
    assert cards.aliases(omenpaths("en"), record) == [
        "Goben",
        "Fleem",
        "Norman Osborn // Green Goblin",
        "Norman Osborn",
        "Green Goblin",
    ]
    # A translation's printed name is not the card's.
    translated = cards.store_record(omenpaths("ja"), token=False)
    assert translated["name"] == "Norman Osborn // Green Goblin"


def test_the_committed_store_holds_the_sample_s_records(tmp_path: Path) -> None:
    """data/card-store.tsv is built as the sample's store is: the fixture is not stale."""
    path = run(tmp_path)
    with card_store.Store(path) as sample, card_store.Store() as committed:
        for kind, record in sample:
            name = str(record["name"])
            if kind == "card":
                assert committed.card(name) == record
            else:
                assert record in committed.tokens(name)


def test_split_halves_use_their_own_colors() -> None:
    faces = cards.store_faces(
        {
            "layout": "split",
            "colors": ["U", "R", "G"],
            "card_faces": [
                {"name": "Front", "mana_cost": "{1}{R/G}", "type_line": "Instant"},
                {"name": "Back", "mana_cost": "{2}{U}", "type_line": "Sorcery"},
            ],
        },
        token=False,
    )
    assert [face["colors"] for face in faces] == [["R", "G"], ["U"]]


def test_the_forgetful_fish_printings_resolve_and_their_copies_sum_to_the_deck(
    tmp_path: Path,
) -> None:
    rows = [r for r in cards.deck_printings() if r.deck == "forgetful-fish"]
    assert len(rows) == 27
    assert sum(r.copies for r in rows) == 80
    assert all(r.set == "sld" for r in rows)
    with card_store.Store(run(tmp_path)) as store:
        for row in rows:
            record = store.printing(row.set, row.collector_number)
            assert record is not None, row
            assert record["name"] == row.name
            assert (record["set"], record["collector_number"]) == row.where
    # A printing's record is not a card or a token.
    with card_store.Store(run(tmp_path)) as store:
        assert {kind for kind, _ in store} == {"card", "token"}


def test_a_deck_printing_that_matches_nothing_fails_the_run_naming_the_row() -> None:
    row = cards.DeckPrinting("forgetful-fish", "Island", "sld", "9999", 5)
    with pytest.raises(LookupError, match="9999"):
        cards.read_pool(
            scryfall.objects(SAMPLE),
            cards.printings(cards.PRINTINGS),
            cards.exclusions(cards.EXCLUSIONS),
            [row],
        )
    misnamed = cards.DeckPrinting("forgetful-fish", "Island", "sld", "2138", 5)
    with pytest.raises(LookupError, match="2138"):
        cards.read_pool(
            scryfall.objects(SAMPLE),
            cards.printings(cards.PRINTINGS),
            cards.exclusions(cards.EXCLUSIONS),
            [misnamed],
        )


def test_a_card_keeps_its_printing_s_rarity() -> None:
    """The client picks mythic rare effects by rarity, so pruning the bulk file keeps it."""
    pool = sample_pool()
    built = cards.build_store(pool)
    rarities = {str(r["name"]): str(r["rarity"]) for r in built.records}
    assert rarities["Counterspell"] in {
        "common",
        "uncommon",
        "rare",
        "mythic",
        "special",
    }
    assert all(rarity for rarity in rarities.values())


def test_a_dungeon_stays_in_the_pool_though_no_format_holds_it() -> None:
    not_legal: dict[str, object] = {"legalities": {"vintage": "not_legal"}}
    undercity = {
        **not_legal,
        "name": "Undercity // The Initiative",
        "card_faces": [{"type_line": "Dungeon — Undercity"}, {"type_line": "Card"}],
    }
    mine = {**not_legal, "name": "Lost Mine of Phandelver", "type_line": "Dungeon"}
    treasure = {
        **not_legal,
        "name": "Treasure",
        "type_line": "Token Artifact — Treasure",
    }
    assert cards.drop_reason(undercity, {}) is None
    assert cards.drop_reason(mine, {}) is None
    assert cards.drop_reason(treasure, {}) == cards.NOT_LEGAL


def test_language_tables_build_from_sample_and_support_binary_search(
    tmp_path: Path,
) -> None:
    store = tmp_path / "store.tsv"
    assert (
        main(
            [
                "cards",
                "--bulk",
                str(SAMPLE),
                "--all-bulk",
                str(ALL_SAMPLE),
                "--store",
                str(store),
            ]
        )
        == 0
    )
    ja = tmp_path / "cards-ja.bin"
    assert ja.stat().st_size == 4 * card_images.RECORD_SIZE
    # Sorted by big-endian English UUID: Island (105b), Dandân (1a05), Counterspell (1b73), Treasure (ff03).
    raw = ja.read_bytes()
    keys = [raw[i : i + 16] for i in range(0, len(raw), card_images.RECORD_SIZE)]
    assert keys == sorted(keys)
    # Card, token, and printing records are all mapped; missing/placeholder are excluded.
    assert (
        card_images.lookup(ja, "1b73577a-8ca1-41d7-9b2b-7300286fde43")
        == "11111111-1111-4111-8111-111111111101"
    )
    assert (
        card_images.lookup(ja, "105b2118-b22c-4ef5-bac7-836db4b8b9ee")
        == "22222222-2222-4222-8222-222222222201"
    )
    assert (
        card_images.lookup(ja, "ff0357fb-d90c-49c7-b16a-8b52ac686c3b")
        == "33333333-3333-4333-8333-333333333301"
    )
    assert (
        card_images.lookup(ja, "1a056620-f9a3-4643-bf4a-1b7cfe2fcb63")
        == "44444444-4444-4444-8444-444444444401"
    )
    assert card_images.lookup(ja, "00000000-0000-0000-0000-000000000000") is None
    # Fr and it exclude missing/placeholder Island, keeping only Counterspell.
    for lang, expected in (
        ("fr", "11111111-1111-4111-8111-111111111102"),
        ("it", "11111111-1111-4111-8111-111111111103"),
        ("de", "11111111-1111-4111-8111-111111111104"),
        ("es", "11111111-1111-4111-8111-111111111105"),
    ):
        table = tmp_path / f"cards-{lang}.bin"
        assert table.stat().st_size == card_images.RECORD_SIZE
        assert (
            card_images.lookup(table, "1b73577a-8ca1-41d7-9b2b-7300286fde43")
            == expected
        )
    assert not (tmp_path / "cards-pt.bin").exists()


def test_cards_languages_rebuilds_only_language_tables(tmp_path: Path) -> None:
    store = run(tmp_path)
    sentinel = b"sentinel"
    store_bytes = store.read_bytes()
    assert not (tmp_path / "cards-ja.bin").exists()
    # --languages leaves the existing store untouched and writes all five tables.
    (tmp_path / "set-groups.json").write_bytes(sentinel)
    assert (
        main(
            [
                "cards",
                "--languages",
                "--all-bulk",
                str(ALL_SAMPLE),
                "--store",
                str(store),
            ]
        )
        == 0
    )
    assert store.read_bytes() == store_bytes
    assert (tmp_path / "set-groups.json").read_bytes() == sentinel
    assert (
        card_images.lookup(
            tmp_path / "cards-ja.bin", "1b73577a-8ca1-41d7-9b2b-7300286fde43"
        )
        == "11111111-1111-4111-8111-111111111101"
    )


def test_language_table_keeps_previous_file_if_replace_fails(
    tmp_path: Path, monkeypatch: pytest.MonkeyPatch
) -> None:
    path: Path = tmp_path / "cards-ja.bin"
    previous: bytes = b"e" * 16 + b"a" * 16
    replacement: bytes = b"e" * 16 + b"b" * 16
    path.write_bytes(previous)
    pairs = {lang: {} for lang in card_images.LANGUAGES}
    pairs["ja"] = {replacement[:16]: replacement[16:]}

    def fail_replace(staged: Path, target: Path) -> Path:
        assert target == path
        assert path.read_bytes() == previous
        assert staged.read_bytes() == replacement
        raise OSError("replace failed")

    monkeypatch.setattr(Path, "replace", fail_replace)
    with pytest.raises(OSError, match="replace failed"):
        card_images.write_tables(tmp_path, pairs)
    assert list(tmp_path.iterdir()) == [path]
    assert path.read_bytes() == previous
