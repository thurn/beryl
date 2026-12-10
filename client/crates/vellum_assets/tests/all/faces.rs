//! The asset workers against scan caches made here: no test reads or assumes the user's own
//! downloaded scans. Cache misses use loopback origins.

use std::collections::BTreeMap;
use std::fs::{self, File};
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::Receiver;
use std::time::{Duration, SystemTime};

use kit_base::atlas::{AssetReady, FaceId, FaceSize};
use vellum_art::{ArtCache, Origins};
use vellum_assets::{
    CacheKey, Config, ENCODER_VERSION, FaceText, Format, Full, Layer, MatchFace, MatchFaces,
    Prepared, Preparer, Source, Upload, faces_built_on_this_thread, frames_drawn_on_this_thread,
};

use crate::test_scans::{Scratch, scan};

/// A card back followed by distinct front faces, in face ID order.
fn test_faces(cards: u16) -> MatchFaces {
    let face = |image: &str, name: String| {
        MatchFace::from_image(
            image,
            name,
            vec!["U".to_owned()],
            FaceText {
                type_line: "Instant".to_owned(),
                ..FaceText::default()
            },
            None,
            None,
        )
    };
    let back = face(
        "https://backs.scryfall.io/large/0/a/0a000000-0000-0000-0000-000000000000.jpg",
        "Card back".to_owned(),
    );
    let fronts = (1..=cards).map(|index| {
        face(
            &format!(
                "https://cards.scryfall.io/large/front/a/b/ab000000-0000-0000-0000-{index:012x}.jpg"
            ),
            format!("Example {index}"),
        )
    });
    MatchFaces {
        faces: std::iter::once(back).chain(fronts).collect(),
    }
}

/// No host, so a download fails at once.
const NOWHERE: Origins<'static> = Origins::NOWHERE;

/// Only catches a hang: a face takes milliseconds.
const HANG: Duration = Duration::from_secs(120);

fn preparer(dir: &Path) -> Preparer {
    Preparer::new(Config {
        art: Arc::new(ArtCache::new(dir.join("art"), NOWHERE)),
        faces_dir: dir.join("faces"),
        workers: 2,
        wake: Arc::new(|| {}),
        start: || {},
    })
}

/// Puts a scan in `dir`'s scan cache for every face of the match.
fn cache_every_scan(dir: &Path, faces: &MatchFaces) {
    let bytes = scan();
    for face in &faces.faces {
        let file = dir.join("art").join(&face.scan[1..]);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, &bytes).unwrap();
    }
}

/// A face's layer and where it came from.
fn face_layer(prepared: &Prepared) -> (&Layer, Source) {
    match &prepared.upload {
        Upload::Face { layer, source } => (layer, *source),
        Upload::AtlasPage { .. } => panic!("a face worker sent a glyph page"),
    }
}

/// Receives `count` faces.
fn receive(results: &Receiver<Prepared>, count: usize) -> Vec<Prepared> {
    (0..count)
        .map(|_| results.recv_timeout(HANG).unwrap())
        .collect()
}

#[test]
fn the_cache_key_changes_with_the_encoder_version() {
    let key = |encoder| CacheKey {
        image: "0aeebaf5-8c7d-4636-9e82-8c27447861f7-front",
        size: FaceSize::Board,
        format: Format::Astc4x4,
        encoder,
    };
    let dir = Path::new("/faces");
    assert_ne!(
        key(ENCODER_VERSION).file(dir),
        key(ENCODER_VERSION + 1).file(dir)
    );
}

/// Receives each board face once, naming any missing IDs if a worker stalls.
fn receive_board(results: &Receiver<Prepared>, count: usize, phase: &str) -> BTreeMap<u16, Layer> {
    let mut layers = BTreeMap::new();
    while layers.len() < count {
        let prepared = results.recv_timeout(HANG).unwrap_or_else(|error| {
            let missing: Vec<_> = (0..count as u16)
                .filter(|id| !layers.contains_key(id))
                .collect();
            panic!("{phase}: {error}; missing face IDs: {missing:?}");
        });
        let AssetReady::Face { face, size, layer } = prepared.ready else {
            panic!("{phase}: a face worker sent an atlas page");
        };
        assert_eq!(size, FaceSize::Board, "{phase}");
        assert_eq!(face, FaceId(layer), "{phase}");
        assert!(
            usize::from(layer) < count,
            "{phase}: unexpected face {face:?}"
        );
        assert!(
            layers
                .insert(layer, face_layer(&prepared).0.clone())
                .is_none(),
            "{phase}: duplicate face {face:?}"
        );
        let expected = if phase == "cold" {
            Source::Encoded
        } else {
            Source::Cache
        };
        assert_eq!(face_layer(&prepared).1, expected, "{phase}: face {face:?}");
    }
    layers
}

#[test]
fn a_second_match_reads_every_face_from_the_cache_on_worker_threads() {
    let scratch = Scratch::new("second");
    let seeds = test_faces(2);
    cache_every_scan(&scratch.0, &seeds);
    // A different scan makes the second front's compressed bytes distinguishable.
    let mut picture = image::load_from_memory(&scan()).unwrap();
    picture.invert();
    let mut bytes = std::io::Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .unwrap();
    fs::write(
        scratch.0.join("art").join(&seeds.faces[2].scan[1..]),
        bytes.into_inner(),
    )
    .unwrap();
    let formats = [Format::Etc2Rgba8];
    let mut first = preparer(&scratch.0);
    let results = first.prepare_match(seeds.clone(), &formats);
    let cold = receive_board(&results, seeds.faces.len(), "cold");
    drop(first);
    assert_ne!(cold[&1], cold[&2]);

    // Copy real cache files to the larger match's keys without repeating the encodes.
    let faces = test_faces(21);
    let cache_file = |face: &MatchFace| {
        CacheKey {
            image: &face.key,
            size: FaceSize::Board,
            format: Format::Etc2Rgba8,
            encoder: ENCODER_VERSION,
        }
        .file(&scratch.0.join("faces"))
    };
    for index in 3..faces.faces.len() {
        let seed = 1 + index % 2;
        fs::copy(
            cache_file(&seeds.faces[seed]),
            cache_file(&faces.faces[index]),
        )
        .unwrap();
    }
    fs::remove_dir_all(scratch.0.join("art")).unwrap();
    let old = SystemTime::now() - Duration::from_hours(48);
    let first_file = cache_file(&faces.faces[0]);
    File::options()
        .write(true)
        .open(&first_file)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let mut second = preparer(&scratch.0);
    let results = second.prepare_match(faces.clone(), &formats);
    let warm = receive_board(&results, faces.faces.len(), "warm");
    assert!(fs::metadata(first_file).unwrap().modified().unwrap() > old + Duration::from_hours(24));
    assert!(warm.len() > 20);
    for index in 0..faces.faces.len() {
        let seed = if index < 3 { index } else { 1 + index % 2 };
        assert_eq!(
            warm[&(index as u16)],
            cold[&(seed as u16)],
            "face {index}, key {}",
            faces.faces[index].key
        );
    }
    assert_eq!(faces_built_on_this_thread(), 0);
}

#[test]
fn a_face_with_no_scan_is_drawn_and_is_not_cached() {
    let scratch = Scratch::new("drawn");
    let mut assets = preparer(&scratch.0);
    let results = assets.prepare_match(test_faces(2), &[Format::Etc2Rgba8]);
    let count = assets.faces().unwrap().faces.len();
    let prepared = receive(&results, count);
    for prepared in &prepared {
        let (layer, source) = face_layer(prepared);
        assert_eq!(source, Source::Drawn);
        assert_eq!((layer.width, layer.height), (256, 360));
        assert_eq!(layer.format, Format::Etc2Rgba8);
        // A 256 by 360 face halves to 1 by 1 in nine levels; 8 bits a pixel at the top.
        assert_eq!(layer.levels.len(), 9);
        assert_eq!(layer.levels[0].len(), 256 * 360);
    }
    assert!(!scratch.0.join("faces").exists());
    assert_eq!(faces_built_on_this_thread(), 0);
    assert_eq!(frames_drawn_on_this_thread(), 0);
}

/// An address that answers every request with `body`, until the test ends.
fn serve(body: Vec<u8>) -> String {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            let head = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: image/jpeg\r\nContent-Length: {}\r\n\
                 Connection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&body);
        }
    });
    address
}

/// Counts requests while serving the same response to each one.
fn counted_server(body: Vec<u8>) -> (String, Arc<std::sync::atomic::AtomicUsize>) {
    use std::io::{Read, Write};
    use std::sync::atomic::{AtomicUsize, Ordering};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let origin = format!("http://{}", listener.local_addr().unwrap());
    let count = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&count);
    std::thread::spawn(move || {
        for mut stream in listener.incoming().flatten() {
            let mut request = [0; 4096];
            let _ = stream.read(&mut request);
            seen.fetch_add(1, Ordering::SeqCst);
            let _ = write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            );
            let _ = stream.write_all(&body);
        }
    });
    (origin, count)
}

fn corrupt_scan_recovers(body: &[u8], valid: bool) {
    use std::sync::atomic::Ordering;
    let scratch = Scratch::new(if valid { "corrupt-good" } else { "corrupt-bad" });
    let faces = test_faces(1);
    cache_every_scan(&scratch.0, &faces);
    let file = scratch.0.join("art").join(&faces.faces[1].scan[1..]);
    fs::write(&file, b"broken cache").unwrap();
    let (origin, requests) = counted_server(body.to_owned());
    let (wake, wakes) = std::sync::mpsc::channel();
    let mut assets = Preparer::new(Config {
        art: Arc::new(ArtCache::new(
            scratch.0.join("art"),
            Origins {
                cards: &origin,
                backs: &origin,
            },
        )),
        faces_dir: scratch.0.join("faces"),
        workers: 1,
        wake: Arc::new(move || {
            let _ = wake.send(());
        }),
        start: || {},
    });
    let results = assets.prepare_match(faces.clone(), &[Format::Rgba8]);
    let first = receive(&results, 2);
    assert_eq!(
        face_layer(
            first
                .iter()
                .find(|p| matches!(
                    p.ready,
                    AssetReady::Face {
                        face: FaceId(1),
                        ..
                    }
                ))
                .unwrap()
        )
        .1,
        Source::Drawn
    );
    // Both initial deliveries and the late success or terminal decode failure wake the host.
    for _ in 0..3 {
        wakes.recv_timeout(HANG).unwrap();
    }
    if valid {
        assert_eq!(
            face_layer(&results.recv_timeout(HANG).unwrap()).1,
            Source::Encoded
        );
    }
    assert_eq!(fs::read(&file).unwrap(), body);
    // A later match rechecks the scan and must not request a third copy of broken data.
    let again = assets.prepare_match(faces, &[Format::Rgba8]);
    let second = receive(&again, 2);
    let source = face_layer(
        second
            .iter()
            .find(|p| {
                matches!(
                    p.ready,
                    AssetReady::Face {
                        face: FaceId(1),
                        ..
                    }
                )
            })
            .unwrap(),
    )
    .1;
    assert_eq!(source, if valid { Source::Cache } else { Source::Drawn });
    drop(assets);
    assert_eq!(requests.load(Ordering::SeqCst), 1);
}

#[test]
fn a_corrupt_cached_scan_is_replaced_by_a_valid_download() {
    corrupt_scan_recovers(&scan(), true);
}

#[test]
fn a_scan_that_is_corrupt_twice_is_not_requested_again() {
    corrupt_scan_recovers(b"broken download", false);
}

#[test]
fn a_drawn_face_is_sent_again_from_its_scan_once_the_scan_downloads() {
    let scratch = Scratch::new("late");
    let origin = serve(scan());
    let origins = Origins {
        cards: &origin,
        backs: &origin,
    };
    let mut assets = Preparer::new(Config {
        art: Arc::new(ArtCache::new(scratch.0.join("art"), origins)),
        faces_dir: scratch.0.join("faces"),
        workers: 2,
        wake: Arc::new(|| {}),
        start: || {},
    });
    let results = assets.prepare_match(test_faces(1), &[Format::Rgba8]);
    let count = assets.faces().unwrap().faces.len();
    // A scan can replace one face while another worker is still drawing a fallback. Check
    // the order for each face and require both uploads to use its board texture layer.
    let prepared = receive(&results, 2 * count);
    for index in 0..count {
        let layer = u16::try_from(index).unwrap();
        let ready = AssetReady::Face {
            face: FaceId(layer),
            size: FaceSize::Board,
            layer,
        };
        let sources: Vec<_> = prepared
            .iter()
            .filter(|prepared| prepared.ready == ready)
            .map(|prepared| face_layer(prepared).1)
            .collect();
        assert_eq!(sources, [Source::Drawn, Source::Encoded], "{ready:?}");
    }
    assert_eq!(faces_built_on_this_thread(), 0);
    assert_eq!(frames_drawn_on_this_thread(), 0);
}

/// A hand or stack card is asked for at full size once, when it appears. When the player then
/// hovered more cards than the full-size layers hold, the least recently asked-for layer was
/// reused, which was the card back's or a hand card's, so the cards still in the hand and on
/// the stack were drawn from their board-size faces until theirs came back. A face the host
/// says is on screen keeps its layer while another face's can be reused.
#[test]
fn a_full_size_face_on_screen_keeps_its_layer() {
    let scratch = Scratch::new("kept");
    let mut assets = preparer(&scratch.0);
    let _results = assets.prepare_match(test_faces(17), &[Format::Etc2Rgba8]);
    // The card back and five hand cards, then ten cards the player hovered.
    for face in 0..16 {
        assets.full(FaceId(face));
    }
    let shown: Vec<FaceId> = (0..6).map(FaceId).collect();
    assets.keep(&shown);
    assert_eq!(
        assets.full(FaceId(16)),
        Some(Full::Queued {
            layer: 6,
            evicted: Some(FaceId(6))
        }),
        "the oldest face not on screen gives up its layer"
    );
    // With every layer's face on screen, the least recently asked-for one gives way.
    let all: Vec<FaceId> = (0..17).map(FaceId).collect();
    assets.keep(&all);
    assert_eq!(
        assets.full(FaceId(6)),
        Some(Full::Queued {
            layer: 0,
            evicted: Some(FaceId(0))
        })
    );
}

#[test]
fn the_seventeenth_full_size_face_drops_the_least_recently_used() {
    let scratch = Scratch::new("full");
    let mut assets = preparer(&scratch.0);
    let results = assets.prepare_match(test_faces(17), &[Format::Etc2Rgba8]);
    let board = assets.faces().unwrap().faces.len();
    assert!(board > 17);
    for face in 1..=16 {
        assert_eq!(
            assets.full(FaceId(face)),
            Some(Full::Queued {
                layer: face - 1,
                evicted: None
            })
        );
    }
    // Face 1 is read again, so face 2 is now the least recently used.
    assert_eq!(assets.full(FaceId(1)), Some(Full::Kept { layer: 0 }));
    assert_eq!(
        assets.full(FaceId(17)),
        Some(Full::Queued {
            layer: 1,
            evicted: Some(FaceId(2))
        })
    );

    // Face 2's job may finish before face 17 takes its layer, or be dropped as stale, so the
    // number of results is not fixed: receive until every board face has come and layer 1
    // holds face 17. A result for face 2 after face 17's would leave layer 1 wrong.
    let (mut boards, mut full) = (0, BTreeMap::new());
    while boards < board || full.len() < 16 || full.get(&1) != Some(&FaceId(17)) {
        let prepared = results.recv_timeout(HANG).unwrap();
        match prepared.ready {
            AssetReady::Face {
                face,
                size: FaceSize::Full,
                layer,
            } => {
                let (picture, _) = face_layer(&prepared);
                assert_eq!((picture.width, picture.height), (672, 936));
                full.insert(layer, face);
            }
            _ => boards += 1,
        }
    }
    assert_eq!(faces_built_on_this_thread(), 0);
}

/// A card in hand whose cost a reduction changed, as Thought Monitor's affinity does, is its
/// scan with the current cost drawn over the printed one, a picture for each cost: two costs
/// over the same scan never share a cached picture, and neither shares the plain scan's.
#[test]
fn each_changed_cost_is_a_picture_of_its_own() {
    let face = |cost: &str| {
        MatchFace::from_image(
            "https://cards.scryfall.io/large/front/a/b/ab000000-0000-0000-0000-000000000001.jpg",
            "Thought Monitor".to_owned(),
            vec!["U".to_owned()],
            FaceText {
                mana_cost: Some(cost.to_owned()),
                type_line: "Artifact Creature — Construct".to_owned(),
                ..FaceText::default()
            },
            None,
            Some("{6}{U}".to_owned()),
        )
    };
    assert_ne!(face("{4}{U}").key, face("{3}{U}").key);
    let printed = MatchFace::from_image(
        "https://cards.scryfall.io/large/front/a/b/ab000000-0000-0000-0000-000000000001.jpg",
        "Thought Monitor".to_owned(),
        vec!["U".to_owned()],
        FaceText::default(),
        None,
        None,
    );
    assert_ne!(face("{4}{U}").key, printed.key);
}
