//! Localized card image lookup and 404 fallback through `Assets` and `vellum_art`, against a
//! local stub HTTP server (`vellum_art::Origins`) and a tiny `LanguageTable`.

use std::collections::HashSet;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

use app_client::settings::{Locale, Settings};
use app_client::{Client, Config, Input};
use game_table::faces::FaceList;
use kit_ui::input::FaceId;
use vellum_art::Origins;
use vellum_host::{Assets, LanguageTable, Scans, When, match_faces, match_faces_with_table};
use vellum_protocol::card_records::{
    CARD_BACK_ID, CardEntry, CardFace, CardImages, CardRecords, image,
};
use vellum_render::{Limits, Renderer};

const EN_FOUND: &str = "1850d1d5-f506-4e50-9d51-408f987bbbbd";
const JA_FOUND: &str = "a1b2c3d4-e5f6-4a7b-8c9d-0e1f2a3b4c5d";
const EN_NO_PRINTING: &str = "1b73577a-8ca1-41d7-9b2b-7300286fde43";
const EN_MISSING_JA: &str = "43ab3ed2-2b50-4488-a21f-60965222970a";
const JA_MISSING: &str = "f0e1d2c3-b4a5-4968-8776-655443322110";

fn parse_uuid(id: &str) -> [u8; 16] {
    let hex: String = id.chars().filter(|&c| c != '-').collect();
    assert_eq!(hex.len(), 32);
    let mut out = [0u8; 16];
    for (i, slot) in out.iter_mut().enumerate() {
        *slot = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16).unwrap();
    }
    out
}

fn card_entry(name: &str, id: &str) -> CardEntry {
    CardEntry {
        name: name.to_owned(),
        scryfall_id: id.to_owned(),
        set: "tst".to_owned(),
        collector_number: "1".to_owned(),
        layout: "normal".to_owned(),
        rarity: "common".to_owned(),
        artist: "Tester".to_owned(),
        faces: vec![CardFace {
            name: name.to_owned(),
            mana_cost: Some("{U}".to_owned()),
            type_line: "Instant".to_owned(),
            oracle_text: Some("Draw a card.".to_owned()),
            power: None,
            toughness: None,
            loyalty: None,
            colors: vec!["U".to_owned()],
            images: CardImages {
                art_crop: image("art_crop", "front", id),
                normal: image("normal", "front", id),
                large: image("large", "front", id),
            },
        }],
    }
}

fn three_card_records() -> CardRecords {
    let mut records = CardRecords::none();
    records
        .cards
        .insert("Alpha".to_owned(), card_entry("Alpha", EN_FOUND));
    records
        .cards
        .insert("Beta".to_owned(), card_entry("Beta", EN_NO_PRINTING));
    records
        .cards
        .insert("Gamma".to_owned(), card_entry("Gamma", EN_MISSING_JA));
    records
}

fn scan_path(id: &str) -> String {
    format!("/large/front/{}/{}/{id}.jpg", &id[0..1], &id[1..2])
}

/// A local HTTP server that records every requested path, answers 404 for paths in `missing`,
/// and answers 200 with a valid JPEG for every other path.
struct StubServer {
    origin: String,
    requested: Arc<Mutex<Vec<String>>>,
    stop: Arc<AtomicBool>,
    thread: Option<thread::JoinHandle<()>>,
}

impl StubServer {
    fn start(missing: HashSet<String>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let origin = format!("http://{addr}");
        let jpeg = crate::test_scans::scan();
        let requested = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let requested_thread = Arc::clone(&requested);
        let stop_thread = Arc::clone(&stop);
        let thread = thread::spawn(move || {
            for stream in listener.incoming() {
                if stop_thread.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else {
                    break;
                };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 {
                    continue;
                }
                loop {
                    let mut header = String::new();
                    if reader.read_line(&mut header).unwrap_or(0) == 0 || header.trim().is_empty() {
                        break;
                    }
                }
                let path = line
                    .split_whitespace()
                    .nth(1)
                    .unwrap_or_default()
                    .to_owned();
                if path == "/__stop" {
                    let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Length: 0\r\n\r\n");
                    break;
                }
                requested_thread.lock().unwrap().push(path.clone());
                let (status, body): (u16, &[u8]) = if missing.contains(&path) {
                    (404, b"not found")
                } else {
                    (200, &jpeg)
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status} X\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(body);
            }
        });
        Self {
            origin,
            requested,
            stop,
            thread: Some(thread),
        }
    }

    fn origins(&self) -> Origins<'_> {
        Origins {
            cards: &self.origin,
            backs: &self.origin,
        }
    }

    fn requests(&self) -> Vec<String> {
        self.requested.lock().unwrap().clone()
    }
}

impl Drop for StubServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let addr = self.origin.trim_start_matches("http://");
        if let Ok(mut stream) = std::net::TcpStream::connect(addr) {
            let _ = write!(stream, "GET /__stop HTTP/1.1\r\nHost: localhost\r\n\r\n");
        }
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

struct Host {
    client: Client,
    renderer: Renderer,
    assets: Assets,
    wakes: Receiver<()>,
    dir: PathBuf,
    now: u64,
}

impl Host {
    fn new(name: &str, origins: Origins) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "vellum-host-localized-{}-{name}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        let (woke, wakes) = mpsc::channel();
        let renderer = Renderer::headless(Limits::Default, crate::test_data::data().lighting)
            .expect("a GPU adapter and device");
        let assets = Assets::start(&Scans::in_dir(&dir), origins, move || {
            let _ = woke.send(());
        });
        Self {
            client: Client::new(crate::test_data::data(), Config::LARGEST),
            renderer,
            assets,
            wakes,
            dir,
            now: 0,
        }
    }

    fn set_locale(&mut self, locale: Locale) {
        let settings = Settings {
            locale: Some(locale),
            ..Settings::default()
        };
        self.client.handle(Input::Settings(settings));
    }

    fn frame(&mut self) {
        self.assets
            .deliver(&mut self.client, &mut self.renderer, When::BeforeFrame);
        self.now += 16_666_667;
        self.client.prepare(self.now);
        self.client.frame(self.now);
        self.assets
            .deliver(&mut self.client, &mut self.renderer, When::AfterFrame);
    }

    fn until(&mut self, done: impl Fn(&Client) -> bool) {
        let deadline = Instant::now() + Duration::from_mins(2);
        loop {
            self.frame();
            if done(&self.client) {
                return;
            }
            let left = deadline
                .checked_duration_since(Instant::now())
                .expect("timed out waiting for faces");
            self.wakes
                .recv_timeout(left)
                .expect("the workers wake the host");
            self.client.handle(Input::Nudge);
        }
    }
}

impl Drop for Host {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn japanese_locale_uses_localized_printing_falls_back_on_404_and_remembers_missing() {
    let missing_ja_path = scan_path(JA_MISSING);
    let server = StubServer::start(HashSet::from([missing_ja_path.clone()]));
    let table = LanguageTable::from_pairs(vec![
        (parse_uuid(EN_FOUND), parse_uuid(JA_FOUND)),
        (parse_uuid(EN_MISSING_JA), parse_uuid(JA_MISSING)),
    ]);

    let mut host = Host::new("ja-stub", server.origins());
    host.assets.set_language_table(Locale::Japanese, table);
    host.set_locale(Locale::Japanese);
    host.client
        .handle(Input::Cards(Box::new(three_card_records())));

    let expected_en_fallback = scan_path(EN_MISSING_JA);
    let expected_ja_found = scan_path(JA_FOUND);
    let expected_en_no_printing = scan_path(EN_NO_PRINTING);

    // Wait until all faces are uploaded AND the stub has received every expected download
    // (including the English fallback after the 404).
    host.until(|client| {
        let all_board = (0..4).all(|i| client.face_layers().board_layer_of(FaceId(i)).is_some());
        let seen = server.requests();
        all_board
            && seen.contains(&expected_ja_found)
            && seen.contains(&expected_en_no_printing)
            && seen.contains(&missing_ja_path)
            && seen.contains(&expected_en_fallback)
    });

    let first_requests = server.requests();
    // Card with a Japanese printing requested its Japanese id and never its English id.
    assert!(first_requests.contains(&expected_ja_found));
    assert!(!first_requests.contains(&scan_path(EN_FOUND)));
    // Card without a Japanese printing requested its English id.
    assert!(first_requests.contains(&expected_en_no_printing));
    // Card whose Japanese printing returned 404 requested it once and fell back to English.
    assert_eq!(
        first_requests
            .iter()
            .filter(|p| p.as_str() == missing_ja_path)
            .count(),
        1
    );
    assert!(first_requests.contains(&expected_en_fallback));
    // Card back requested its unchanged back path.
    assert!(first_requests.iter().any(|p| p.contains(CARD_BACK_ID)));

    // Start a second match in the same run after clearing the compressed face cache so the
    // workers must check `ArtCache` again. The 404'd Japanese id must not be requested twice.
    let _ = fs::remove_dir_all(host.dir.join("faces"));
    host.client
        .handle(Input::Cards(Box::new(three_card_records())));
    host.until(|client| (0..4).all(|i| client.face_layers().board_layer_of(FaceId(i)).is_some()));

    let second_requests = server.requests();
    assert_eq!(
        second_requests
            .iter()
            .filter(|p| p.as_str() == missing_ja_path)
            .count(),
        1,
        "a 404'd localized image must not be requested a second time in the same run"
    );
}

#[test]
fn switching_locale_mid_match_applies_to_next_match_and_english_keys_are_unchanged() {
    let server = StubServer::start(HashSet::new());
    let table = LanguageTable::from_pairs(vec![(parse_uuid(EN_FOUND), parse_uuid(JA_FOUND))]);

    let records = three_card_records();
    let list = FaceList::from_records(&records);
    let english_faces = match_faces(&list);
    let none_faces = match_faces_with_table(&list, None);
    assert_eq!(english_faces, none_faces);
    assert!(english_faces.faces.iter().all(|f| f.fallback.is_none()));

    let mut host = Host::new("switch-locale", server.origins());
    host.assets.set_language_table(Locale::Japanese, table);
    host.set_locale(Locale::English);
    host.client.handle(Input::Cards(Box::new(records.clone())));

    let en_found_path = scan_path(EN_FOUND);
    let ja_found_path = scan_path(JA_FOUND);
    host.until(|client| {
        (0..4).all(|i| client.face_layers().board_layer_of(FaceId(i)).is_some())
            && server.requests().contains(&en_found_path)
    });

    // Switching locale during the match must not rebuild current faces or request Japanese scans.
    host.set_locale(Locale::Japanese);
    for _ in 0..5 {
        host.frame();
    }
    assert!(
        !server.requests().contains(&ja_found_path),
        "switching locale mid-match must not rebuild current faces"
    );

    // Starting the next match picks up Japanese and requests the localized printing.
    host.client.handle(Input::Cards(Box::new(records)));
    host.until(|client| {
        (0..4).all(|i| client.face_layers().board_layer_of(FaceId(i)).is_some())
            && server.requests().contains(&ja_found_path)
    });
    assert!(server.requests().contains(&ja_found_path));
}
