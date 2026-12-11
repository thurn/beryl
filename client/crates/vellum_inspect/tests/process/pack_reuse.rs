//! A pack build copies the recordings of an earlier pack, built from the same sources but for
//! card files, that read no card file which changed since, and records only the rest.

use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use vellum_inspect::pack::{self, Copies, NoCopies, Recorded, Recorder, sources::Inputs};
use vellum_protocol::Seat;
use vellum_protocol::ipc::FixtureMessage;

/// Three recordings: `counterspell/cast` from both seats, which reads Counterspell's file,
/// `verbs-zones`, which reads Island's, and `table-board`, whose reads are unknown.
#[derive(Default)]
struct Reading {
    made: Mutex<Vec<String>>,
}

impl Recorder for Reading {
    fn record(&self, write: &(dyn Fn(Recorded) -> io::Result<()> + Sync)) -> io::Result<()> {
        self.record_except(&NoCopies, write)
    }

    fn record_except(
        &self,
        copies: &dyn Copies,
        write: &(dyn Fn(Recorded) -> io::Result<()> + Sync),
    ) -> io::Result<()> {
        let message = |n: u32| FixtureMessage::Event {
            event: "game-update".to_owned(),
            payload: serde_json::json!({ "n": n }),
        };
        let all = [
            ("counterspell/cast", Seat::P0, 1),
            ("counterspell/cast", Seat::P1, 2),
            ("verbs-zones", Seat::P0, 3),
            ("table-board", Seat::P0, 4),
        ];
        for (name, seat, n) in all {
            if copies.copy(name) {
                continue;
            }
            self.made.lock().unwrap().push(name.to_owned());
            write(Recorded {
                name: name.to_owned(),
                seat,
                messages: Ok(vec![message(n)]),
            })?;
        }
        Ok(())
    }

    fn reads(&self, recorded: &Recorded, json: Option<&[u8]>) -> Option<BTreeSet<String>> {
        assert!(
            json.is_some(),
            "a recording with messages comes with their JSON"
        );
        match recorded.name.as_str() {
            "counterspell/cast" => Some(BTreeSet::from(["counterspell".to_owned()])),
            "verbs-zones" => Some(BTreeSet::from(["island".to_owned()])),
            _ => None,
        }
    }
}

fn inputs(base: &str, cards: &[(&str, &str)]) -> Inputs {
    Inputs {
        base: base.to_owned(),
        cards: cards
            .iter()
            .map(|(module, hash)| ((*module).to_owned(), (*hash).to_owned()))
            .collect::<BTreeMap<_, _>>(),
    }
}

fn scratch(test: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join(format!("pack-reuse-{test}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn build(dir: &Path, hash: &str, inputs: &Inputs) -> (Vec<u8>, Vec<String>) {
    let recorder = Reading::default();
    let path = pack::ensure_reusing(dir, hash, Some(inputs), &recorder).unwrap();
    let mut made = recorder.made.into_inner().unwrap();
    made.sort();
    (std::fs::read(path).unwrap(), made)
}

#[test]
fn a_card_edit_records_again_only_the_recordings_that_read_that_card() {
    let dir = scratch("card-edit");
    let (first, made) = build(
        &dir,
        "01",
        &inputs("b", &[("counterspell", "1"), ("island", "1")]),
    );
    assert_eq!(made.len(), 4);
    // Counterspell's file changed and a new card's file was added.
    let changed = inputs("b", &[("counterspell", "2"), ("island", "1"), ("opt", "1")]);
    let (second, made) = build(&dir, "02", &changed);
    assert_eq!(
        made,
        ["counterspell/cast", "counterspell/cast", "table-board"],
        "verbs-zones read only Island, and table-board's reads are unknown"
    );
    assert_eq!(
        first, second,
        "a copied recording is the recording made before"
    );
    // The copy kept what verbs-zones read, so the next edit to Island records it again.
    let island = inputs("b", &[("counterspell", "2"), ("island", "2"), ("opt", "1")]);
    let (_, made) = build(&dir, "03", &island);
    assert_eq!(made, ["table-board", "verbs-zones"]);
}

#[test]
fn a_change_outside_the_card_files_records_everything() {
    let dir = scratch("base");
    let cards = [("counterspell", "1"), ("island", "1")];
    build(&dir, "01", &inputs("b", &cards));
    let (_, made) = build(&dir, "02", &inputs("c", &cards));
    assert_eq!(made.len(), 4);
}

#[test]
fn inputs_hash_card_files_apart_from_the_rest() {
    let root = scratch("inputs");
    let card = PathBuf::from("engine/cards/cards_2024_h1/mh3/opt.rs");
    let data = PathBuf::from("data/set-groups.json");
    let not_a_card = PathBuf::from("engine/cards/cards_2024_h1/lib.rs");
    for file in [&card, &data, &not_a_card] {
        std::fs::create_dir_all(root.join(file).parent().unwrap()).unwrap();
        std::fs::write(root.join(file), "1").unwrap();
    }
    let files = [card.clone(), data.clone(), not_a_card.clone()];
    let read = || pack::sources::inputs(&root, &files, &[]).unwrap();
    let before = read();
    assert_eq!(before.cards.keys().collect::<Vec<_>>(), ["opt"]);
    std::fs::write(root.join(&card), "2").unwrap();
    let edited = read();
    assert_eq!(edited.base, before.base);
    assert_ne!(edited.cards["opt"], before.cards["opt"]);
    std::fs::write(root.join(&not_a_card), "2").unwrap();
    assert_ne!(read().base, before.base);
}
