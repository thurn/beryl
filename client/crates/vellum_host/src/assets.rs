//! One asset service for every rendering host. It hands the client's glyph, icon and face
//! requests to the workers, then hands back the cells and layers the renderer uploaded.
//! Live hosts advance the service around each frame. Pictures wait for the same deliveries.

use kit_ui::input::Input as DeviceInput;
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

use app_client::settings::Locale;
use app_client::{Client, FontError, Input};
use game_hud::art::{self, orb};
use game_table::faces::{AdventureBox as ListedAdventureBox, FaceList, PrintedText};
use kit_base::atlas::{AssetReady, FaceId, FaceSize, GlyphKey};
use kit_base::data::{
    Data,
    light::{Light, Own},
    profiles::Profiles,
};
use kit_frame::frame::Wake;
use kit_ui::art::icons as icon_artwork;
use kit_ui::widgets::icon_shadows;
use sha2::{Digest, Sha256};
use vellum_art::{ArtCache, Origins};
use vellum_assets::glyphs::{GlyphWorker, IconSet, prepare_latin};
use vellum_assets::{
    AdventureBox, AdventureFace, Config, FULL_LAYERS, FaceText, Format, Full, MatchFace,
    MatchFaces, Placeholders, Plate, Prepared, Preparer, default_workers,
};
use vellum_render::Renderer;

use crate::cache_maintenance::CacheMaintenance;
use crate::frames::When;
use crate::language_table::{LanguageTable, open_language_table};

const FONT_MANIFEST: &str = include_str!("../../../../data/fonts.json");

/// How long a picture waits for one delivery from the workers before it gives up: long enough
/// for any face, short enough to detect a hung worker or an encoder that never answered.
#[cfg(feature = "headless")]
const FACE_WAIT: Duration = Duration::from_mins(2);

/// Starts the glyph worker with the widget icons, their shadows, and the game's artwork.
#[must_use]
pub fn spawn_glyph_worker(
    out: Sender<Prepared>,
    wake: impl Fn() + Send + 'static,
    profiles: Option<&Profiles>,
) -> GlyphWorker {
    GlyphWorker::spawn(
        out,
        wake,
        crate::threads::asset_thread,
        IconSet {
            icons: icon_artwork::ALL.to_vec(),
            shadows: &icon_shadows::CHAINS,
            layers: profiles.map_or_else(Vec::new, art::atlas_artwork),
        },
    )
}

/// Converts a table's faces into worker inputs in the same [`FaceId`] order, using English
/// printings.
#[must_use]
pub fn match_faces(list: &FaceList) -> MatchFaces {
    match_faces_with_table(list, None)
}

/// Converts a table's faces into worker inputs in the same [`FaceId`] order. When `table` is
/// present, front faces with a localized printing use that printing's scan and keep the English
/// printing as a fallback if the server does not have the localized scan.
#[must_use]
pub fn match_faces_with_table(list: &FaceList, table: Option<&LanguageTable>) -> MatchFaces {
    let faces = list
        .faces()
        .iter()
        .map(|face| {
            // Plates have no lookup names of their own. Their fallback frame prints the
            // source card's name.
            let named = face
                .plate
                .as_ref()
                .and_then(|plate| list.get(plate.source))
                .unwrap_or(face);
            let text = face_text(&face.text);
            let adventure = face.adventure.as_ref().map(|adventure| AdventureFace {
                name: adventure.name.clone(),
                colors: adventure.colors.clone(),
                text: face_text(&adventure.text),
                active: match adventure.active {
                    ListedAdventureBox::Permanent => AdventureBox::Permanent,
                    ListedAdventureBox::Adventure => AdventureBox::Adventure,
                },
            });
            let plate = face.plate.as_ref().map(|plate| Plate {
                source: plate.source,
                triggered: plate.triggered,
                choice: plate.choice,
                rules: plate.rules.clone(),
            });
            let name = named.names.first().cloned().unwrap_or_default();
            let built = if let Some(localized) =
                table.and_then(|table| table.localize_image_url(&face.image))
            {
                MatchFace::from_image(
                    &localized,
                    name,
                    face.colors.clone(),
                    text,
                    plate,
                    face.printed_cost.clone(),
                )
                .with_fallback(&face.image)
            } else {
                MatchFace::from_image(
                    &face.image,
                    name,
                    face.colors.clone(),
                    text,
                    plate,
                    face.printed_cost.clone(),
                )
            };
            built
                .with_printed_type_line(face.printed_type_line.clone())
                .with_adventure(adventure)
                .with_mode(face.mode.clone())
        })
        .collect();
    MatchFaces { faces }
}

fn face_text(text: &PrintedText) -> FaceText {
    FaceText {
        mana_cost: text.mana_cost.clone(),
        type_line: text.type_line.clone(),
        rules: text.rules.clone(),
        power: text.power.clone(),
        toughness: text.toughness.clone(),
        loyalty: text.loyalty.clone(),
        token: text.token,
    }
}

/// The name each face of `list` is looked up by, in [`FaceId`] order: what the workers draw
/// its placeholder from.
fn face_names(list: &FaceList) -> Vec<String> {
    list.faces()
        .iter()
        .map(|face| face.names.first().cloned().unwrap_or_default())
        .collect()
}

/// The app's identifier, which names its cache directory.
const APP: &str = "com.playvellum";

/// Where card pictures are read from: the scan cache that `vellum_art` keeps, and the cache of
/// compressed faces beside it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scans {
    pub art: PathBuf,
    pub faces: PathBuf,
}

impl Scans {
    /// The app's own caches: `~/Library/Caches/<app>` on macOS and iOS, `%LOCALAPPDATA%\<app>`
    /// on Windows and `$XDG_CACHE_HOME/<app>` (or `~/.cache`) elsewhere. On iOS, `$HOME` is the
    /// app's sandbox container, where only `Documents`, `Library` and `tmp` can be written, so
    /// `~/.cache` there fails every write and no downloaded scan is ever kept. An Android app has
    /// no writable home folder either, so its host sets `XDG_CACHE_HOME` to the app's cache
    /// folder before it starts the library. `VELLUM_CLIENT_SCANS` names another directory to use in their place, such as an
    /// empty one, to see every face drawn as Vellum's frame.
    #[must_use]
    pub fn app() -> Self {
        let var = |name: &str| std::env::var_os(name).map(PathBuf::from);
        if let Some(dir) = var("VELLUM_CLIENT_SCANS") {
            return Self::in_dir(&dir);
        }
        let home = || var("HOME").unwrap_or_default();
        let base = if cfg!(windows) {
            var("LOCALAPPDATA").unwrap_or_default()
        } else if cfg!(any(target_os = "macos", target_os = "ios")) {
            home().join("Library/Caches")
        } else {
            var("XDG_CACHE_HOME").unwrap_or_else(|| home().join(".cache"))
        };
        Self::in_dir(&base.join(APP))
    }

    /// The caches `art` and `faces` in `dir`.
    #[must_use]
    pub fn in_dir(dir: &std::path::Path) -> Self {
        Self {
            art: dir.join("art"),
            faces: dir.join("faces"),
        }
    }
}

/// The workers and their deliveries to one renderer and client.
pub struct Assets {
    cache_maintenance: CacheMaintenance,
    /// The tuning the atlas's shapes of light were last drawn from, so that an edit of it
    /// draws and uploads the page again.
    light: Option<(Light, Own)>,
    glyphs: GlyphWorker,
    pages: Receiver<Prepared>,
    next_page: Option<Prepared>,
    scale: Option<f32>,
    tuning: Option<Arc<Data>>,
    faces: Preparer,
    results: Option<Receiver<Prepared>>,
    /// Whether the current list belongs to a story, and its generation.
    active: Option<(bool, u64)>,
    /// The placeholders asked of the workers for a newer list than `active`'s, and that list's
    /// generation. The arrays of `active` stay in use until they arrive.
    placeholders: Option<((bool, u64), Receiver<Placeholders>)>,
    /// How many faces of `active`'s list the arrays and the workers hold, and their format.
    /// The list grows during play (a plate for an ability whose text no card prints, or a card
    /// whose text an effect changed), and the faces past this count are added to both.
    listed: (usize, Format),
    /// The placeholders asked of the workers for the faces of `active`'s list from `listed`
    /// on, and the length of the list they were asked for.
    added: Option<(usize, Receiver<Placeholders>)>,
    /// Owners of uploaded full-size layers. An assignment alone doesn't mean it was uploaded.
    full: [Option<FaceId>; FULL_LAYERS],
    /// The wake before a nudge or another input sets the client's wake to `Now`.
    after_frame: Wake,
    wake: Arc<dyn Fn() + Send + Sync>,
    /// Whether startup has already scanned the checkout's `data/fonts/ja/` directory.
    checkout_fonts_loaded: bool,
    /// Opened printing tables cached by locale for the run.
    tables: HashMap<Locale, Arc<LanguageTable>>,
    /// The printing table captured when the current match's faces were prepared. Switching
    /// locale mid-match takes effect on the next match without rebuilding current faces.
    match_table: Option<Arc<LanguageTable>>,
}

impl Assets {
    /// Starts the asset workers. The host's `wake` asks its event loop for a frame after a
    /// delivery or while face uploads are queued.
    pub fn start(scans: &Scans, origins: Origins, wake: impl Fn() + Send + Sync + 'static) -> Self {
        let wake: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
        let (out, pages) = mpsc::channel();
        let glyphs = spawn_glyph_worker(
            out,
            {
                let wake = Arc::clone(&wake);
                move || wake()
            },
            None,
        );
        let faces = Preparer::new(Config {
            art: Arc::new(ArtCache::new(scans.art.clone(), origins)),
            faces_dir: scans.faces.clone(),
            workers: default_workers(),
            wake: Arc::clone(&wake),
            start: crate::threads::asset_thread,
        });
        Self {
            cache_maintenance: CacheMaintenance::start(scans.clone()),
            light: None,
            glyphs,
            pages,
            next_page: None,
            scale: None,
            tuning: None,
            faces,
            results: None,
            active: None,
            placeholders: None,
            listed: (0, Format::Rgba8),
            added: None,
            full: [None; FULL_LAYERS],
            after_frame: Wake::Never,
            wake,
            checkout_fonts_loaded: false,
            tables: HashMap::new(),
            match_table: None,
        }
    }

    pub(crate) fn observe(&mut self, input: &Input) {
        self.cache_maintenance.observe(input);
    }

    /// Replays register one optional font immediately after the bundled files.
    /// The page has already registered it for layout, so only the worker needs it.
    #[cfg(feature = "headless")]
    pub(crate) fn register_replay_font(&self, bytes: Arc<Vec<u8>>) {
        let first = u8::try_from(kit_base::typography::fonts::ALL.len())
            .expect("the replay has a script font index");
        self.glyphs.register_font(first, bytes);
    }

    /// Registers a script font file at run time in the client's text shaper, the glyph worker,
    /// and the card-frame typesetters, returning the file index assigned to it.
    ///
    /// # Errors
    ///
    /// Returns [`FontError`] if `bytes` holds no font or all 255 font file indices are in use.
    /// A download caller must verify the bytes against the signed update manifest first.
    pub fn register_font(&mut self, client: &mut Client, bytes: Vec<u8>) -> Result<u8, FontError> {
        let bytes = Arc::new(bytes);
        let index = client.register_font_bytes(Arc::clone(&bytes))?;
        self.glyphs.register_font(index, Arc::clone(&bytes));
        let _ = vellum_assets::register_font_bytes(bytes);
        Ok(index)
    }

    /// Registers every `.ttf` and `.otf` font file in `dir`, sorted by file name. Does nothing
    /// if `dir` is absent or unreadable. Files named in the developer font manifest must match
    /// its SHA-256 before registration.
    pub fn register_fonts_from_dir(&mut self, client: &mut Client, dir: &Path) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        let mut paths: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| {
                            ext.eq_ignore_ascii_case("ttf") || ext.eq_ignore_ascii_case("otf")
                        })
            })
            .collect();
        paths.sort();
        let manifest: serde_json::Value =
            serde_json::from_str(FONT_MANIFEST).expect("valid bundled font manifest");
        let files = manifest["groups"]["ja"]["files"]
            .as_array()
            .expect("bundled Japanese font entries");
        for path in paths {
            match fs::read(&path) {
                Ok(bytes) => {
                    let pinned = files.iter().find(|file| {
                        path.file_name()
                            .and_then(|name| name.to_str())
                            .zip(file["name"].as_str())
                            .is_some_and(|(name, pinned)| name.eq_ignore_ascii_case(pinned))
                    });
                    if let Some(file) = pinned {
                        let sha = hex::encode(Sha256::digest(&bytes));
                        if file["sha256"].as_str() != Some(&sha) {
                            eprintln!(
                                "vellum_host: ignoring font {}: SHA-256 mismatch",
                                path.display()
                            );
                            continue;
                        }
                    }
                    if let Err(error) = self.register_font(client, bytes) {
                        eprintln!("vellum_host: ignoring font {}: {error}", path.display());
                    }
                }
                Err(error) => {
                    eprintln!(
                        "vellum_host: could not read font {}: {error}",
                        path.display()
                    );
                }
            }
        }
    }

    /// Loads any script fonts present in the checkout's `data/fonts/ja/` directory once at
    /// startup.
    fn register_checkout_fonts(&mut self, client: &mut Client) {
        if self.checkout_fonts_loaded {
            return;
        }
        self.checkout_fonts_loaded = true;
        // In the static developer binary, startup loads any Japanese font files placed under
        // `data/fonts/ja/` (with `VELLUM_CLIENT_DATA` overriding the data root). Where the update
        // manifest exists, the optional-group downloader fetches the `font-ja` group into the
        // cache folder and calls `Assets::register_font` directly.
        let dir = checkout_fonts_dir();
        self.register_fonts_from_dir(client, &dir);
    }

    /// Registers an opened printing table for `locale`. Takes effect on the next match.
    pub fn set_language_table(&mut self, locale: Locale, table: LanguageTable) {
        if locale != Locale::English {
            self.tables.insert(locale, Arc::new(table));
        }
    }

    /// Opens a `cards-<lang>.bin` table at `path` and registers it for `locale`. A download
    /// caller must verify the file against the signed update manifest first. Returns `true`
    /// when the file was read and structurally valid. Takes effect on the next match.
    pub fn load_language_table(&mut self, locale: Locale, path: &Path) -> bool {
        if locale == Locale::English {
            return false;
        }
        let Some(table) = LanguageTable::open(path) else {
            return false;
        };
        self.tables.insert(locale, Arc::new(table));
        true
    }

    fn table_for(&mut self, locale: Locale) -> Option<Arc<LanguageTable>> {
        if locale == Locale::English {
            return None;
        }
        if let Some(table) = self.tables.get(&locale) {
            return Some(Arc::clone(table));
        }
        let table = open_language_table(locale).map(Arc::new)?;
        self.tables.insert(locale, Arc::clone(&table));
        Some(table)
    }
    pub(crate) fn live(wake: impl Fn() + Send + Sync + 'static) -> Self {
        Self::start(&Scans::app(), vellum_art::SCRYFALL, wake)
    }

    /// Draws the shapes of light from `data`'s tuning and uploads them as atlas page 0, unless
    /// the page already holds that tuning. A host calls it before each frame, so the page is
    /// there for the first frame and follows an edit of `light.json` or `own.json`.
    pub fn sync_light(&mut self, renderer: &mut Renderer, data: &Data) {
        let tuning = (data.light, data.own);
        if self.light != Some(tuning) {
            renderer.upload_page(&vellum_assets::light::prepared(&data.light, &data.own));
            self.light = Some(tuning);
        }
    }

    /// Advances the service without waiting on a worker. In a live frame, card faces are
    /// uploaded only before the frame, at the rate the renderer allows.
    pub fn deliver(&mut self, client: &mut Client, renderer: &mut Renderer, when: When) {
        if when == When::AfterFrame {
            self.after_frame = client.wake();
        }
        self.sync_light(renderer, client.data());
        self.register_checkout_fonts(client);
        self.request_text(client);
        self.prepare_faces(client, renderer, None);
        // A face the workers do not know yet would be dropped, so the client's requests wait
        // until faces added to the list have reached them.
        if self.active == Some(client.face_generation())
            && client.faces().faces().len() <= self.listed.0
        {
            self.faces.keep(client.shown_full_faces());
            let wanted = client.wanted_faces().collect::<Vec<_>>();
            for face in wanted {
                self.request_full(client, face);
            }
        }
        self.receive_faces(renderer);
        if when == When::AfterFrame {
            if renderer.waiting() > 0 {
                (self.wake)();
            }
        } else {
            self.upload_text(client, renderer, |_| {});
            self.upload_faces(client, renderer, self.after_frame);
        }
    }

    /// Whether startup's text and artwork have been prepared and uploaded. A page that
    /// arrives after the frame is held for the next upload.
    pub(crate) fn idle(&mut self, renderer: &Renderer) -> bool {
        if !self.glyphs.idle() {
            return false;
        }
        if self.next_page.is_none() {
            self.next_page = self.pages.try_recv().ok();
        }
        self.next_page.is_none()
            && self.placeholders.is_none()
            && self.added.is_none()
            && renderer.waiting() == 0
    }

    pub(crate) fn low_memory(&mut self, renderer: &mut Renderer) {
        self.faces.forget_full();
        self.full.fill(None);
        // Keep board deliveries that were already sent and discard the old full-size ones.
        self.receive_faces(renderer);
        renderer.low_memory();
    }

    /// Waits for the picture's current requests before drawing, with the same workers and
    /// uploads as a live frame. The replay driver retains atlas deliveries across seeks.
    #[cfg(feature = "headless")]
    pub(crate) fn settle(
        &mut self,
        client: &mut Client,
        renderer: &mut Renderer,
        mut remember_atlas: impl FnMut(AssetReady),
    ) {
        self.sync_light(renderer, client.data());
        self.register_checkout_fonts(client);
        self.request_text(client);
        self.glyphs.flush();
        self.upload_text(client, renderer, |ready| remember_atlas(ready.clone()));
        self.prepare_faces(client, renderer, Some(FACE_WAIT));
        if self.active != Some(client.face_generation()) {
            return;
        }
        // A backward seek creates a new client. Board layers keep their contents in the
        // renderer and can be announced again without decoding any pictures.
        let count = client.faces().faces().len();
        for index in 0..count {
            let layer = index as u16;
            let face = FaceId(layer);
            if client.face_layers().board_layer_of(face).is_none()
                && renderer.layer_uploaded(FaceSize::Board, layer)
            {
                client.handle(Input::Device(DeviceInput::Assets(AssetReady::Face {
                    face,
                    size: FaceSize::Board,
                    layer,
                })));
            }
        }
        self.faces.keep(client.shown_full_faces());
        // A picture can wait for only as many full-size faces as fit at once.
        let faces = client.wanted_faces().take(FULL_LAYERS).collect::<Vec<_>>();
        let wanted = faces
            .into_iter()
            .filter(|&face| self.request_full(client, face))
            .collect::<Vec<_>>();
        self.receive_faces(renderer);
        while renderer.uploaded(FaceSize::Board) < count
            || wanted
                .iter()
                .any(|&face| client.face_layers().full_layer_of(face).is_none())
            || renderer.waiting() > 0
        {
            if renderer.waiting() == 0 {
                let Some(prepared) = self
                    .results
                    .as_ref()
                    .and_then(|faces| faces.recv_timeout(FACE_WAIT).ok())
                else {
                    break;
                };
                renderer.hold(prepared);
                self.receive_faces(renderer);
            }
            self.upload_faces(client, renderer, Wake::Never);
        }
    }

    /// Waits for a toolkit scene's glyphs and icons, then delivers the assets uploaded
    /// to the renderer. The scene supplies its scale and glyph requests directly.
    #[cfg(feature = "headless")]
    pub fn settle_glyphs(
        &mut self,
        renderer: &mut Renderer,
        data: &Arc<Data>,
        scale: f32,
        wanted: impl IntoIterator<Item = GlyphKey>,
        deliver: impl FnMut(AssetReady),
    ) {
        self.sync_light(renderer, data);
        self.request_artwork(data, scale);
        self.request_glyphs(scale, wanted);
        self.glyphs.flush();
        self.upload_glyphs(renderer, deliver);
    }

    fn request_text(&mut self, client: &mut Client) {
        let scale = client.surface_scale();
        self.request_artwork(client.data(), scale);
        self.request_glyphs(scale, client.wanted_glyphs());
    }

    fn request_artwork(&mut self, data: &Arc<Data>, scale: f32) {
        if self
            .tuning
            .as_ref()
            .is_none_or(|old| !Arc::ptr_eq(old, data))
        {
            if self.tuning.as_ref().is_none_or(|old| {
                !orb::atlas_scales(&old.profiles)
                    .map(f32::to_bits)
                    .eq(orb::atlas_scales(&data.profiles).map(f32::to_bits))
            }) {
                self.glyphs
                    .layers(scale, art::atlas_artwork(&data.profiles));
            }
            self.tuning = Some(Arc::clone(data));
        }
    }

    fn request_glyphs(&mut self, scale: f32, wanted: impl IntoIterator<Item = GlyphKey>) {
        if self
            .scale
            .is_none_or(|previous| (scale - previous).abs() > f32::EPSILON)
        {
            self.scale = Some(scale);
            self.glyphs.icons(scale);
            self.glyphs.prepare(prepare_latin(scale));
        }
        self.glyphs.request(wanted);
    }

    fn upload_text(
        &mut self,
        client: &mut Client,
        renderer: &mut Renderer,
        mut delivered: impl FnMut(&AssetReady),
    ) {
        self.upload_glyphs(renderer, |ready| {
            delivered(&ready);
            client.handle(Input::Device(DeviceInput::Assets(ready)));
        });
    }

    fn upload_glyphs(&mut self, renderer: &mut Renderer, mut deliver: impl FnMut(AssetReady)) {
        for prepared in self
            .next_page
            .take()
            .into_iter()
            .chain(self.pages.try_iter())
        {
            if renderer.upload_page(&prepared) {
                deliver(prepared.ready);
            }
        }
    }

    /// Makes the face arrays of a new face list and starts preparing its faces. The workers
    /// draw the list's placeholders first: when they arrive, on this call or a later one, the
    /// arrays are made from them and the faces are asked for. A picture passes `wait`, how long
    /// to block for the placeholders; a live frame passes `None` and keeps the old arrays until
    /// they arrive.
    fn prepare_faces(
        &mut self,
        client: &mut Client,
        renderer: &mut Renderer,
        wait: Option<Duration>,
    ) {
        let active = client.face_generation();
        let list = client.faces();
        if self.active == Some(active) {
            self.prepare_added(client, renderer, wait);
            return;
        }
        // A match's list is empty until its card records arrive.
        if list.faces().is_empty() {
            return;
        }
        if self
            .placeholders
            .as_ref()
            .is_none_or(|(generation, _)| *generation != active)
        {
            let format = Format::choose(&renderer.formats());
            let answer = self.faces.placeholders(face_names(list), format);
            self.placeholders = Some((active, answer));
        }
        let Some((_, answer)) = &self.placeholders else {
            return;
        };
        let delivered = match wait {
            Some(wait) => answer.recv_timeout(wait).ok(),
            None => answer.try_recv().ok(),
        };
        let Some(placeholders) = delivered else {
            return;
        };
        self.placeholders = None;
        self.listed = (placeholders.layers.len(), placeholders.format);
        self.added = None;
        renderer.set_faces(&placeholders);
        self.match_table = self.table_for(client.locale());
        self.results = Some(self.faces.prepare_match(
            match_faces_with_table(client.faces(), self.match_table.as_deref()),
            &[placeholders.format],
        ));
        self.full.fill(None);
        client.face_arrays_made();
        self.active = Some(active);
    }

    /// Adds the faces that `active`'s list gained during play to the arrays and the workers,
    /// keeping every face already uploaded. As in `prepare_faces`, the workers draw the new
    /// faces' placeholders first, and a picture passes `wait`, how long to block for them.
    fn prepare_added(&mut self, client: &Client, renderer: &mut Renderer, wait: Option<Duration>) {
        let list = client.faces();
        let count = list.faces().len();
        let (from, format) = self.listed;
        if count <= from {
            return;
        }
        if self.added.as_ref().is_none_or(|(asked, _)| *asked != count) {
            let answer = self.faces.more_placeholders(face_names(list), from, format);
            self.added = Some((count, answer));
        }
        let Some((asked, answer)) = &self.added else {
            return;
        };
        let delivered = match wait {
            Some(wait) => answer.recv_timeout(wait).ok(),
            None => answer.try_recv().ok(),
        };
        let Some(placeholders) = delivered else {
            return;
        };
        let asked = *asked;
        self.added = None;
        renderer.extend_faces(from as u16, &placeholders);
        let mut faces = match_faces_with_table(list, self.match_table.as_deref());
        faces.faces.truncate(asked);
        self.faces.extend_match(faces);
        self.listed.0 = asked;
    }

    fn request_full(&mut self, client: &mut Client, face: FaceId) -> bool {
        let Some(request) = self.faces.full(face) else {
            return false;
        };
        if let Full::Kept { layer } = request
            && self.full[usize::from(layer)] == Some(face)
        {
            client.handle(Input::Device(DeviceInput::Assets(AssetReady::Face {
                face,
                size: FaceSize::Full,
                layer,
            })));
        }
        true
    }

    fn receive_faces(&self, renderer: &mut Renderer) {
        if let Some(results) = &self.results {
            for prepared in results.try_iter() {
                renderer.hold(prepared);
            }
        }
    }

    fn upload_faces(&mut self, client: &mut Client, renderer: &mut Renderer, wake: Wake) {
        if self.active != Some(client.face_generation()) {
            return;
        }
        for ready in renderer.upload_waiting(wake) {
            if let AssetReady::Face {
                face,
                size: FaceSize::Full,
                layer,
            } = ready
            {
                self.full[usize::from(layer)] = Some(face);
            }
            client.handle(Input::Device(DeviceInput::Assets(ready)));
        }
    }
}

/// Where the static developer binary looks for optional Japanese font files: under
/// `VELLUM_CLIENT_DATA` when set, otherwise in the checkout's `data/fonts/ja/`.
fn checkout_fonts_dir() -> PathBuf {
    if let Some(override_dir) = std::env::var_os("VELLUM_CLIENT_DATA") {
        let base = PathBuf::from(override_dir);
        let inside = base.join("fonts/ja");
        if inside.is_dir() {
            return inside;
        }
        return base.join("../fonts/ja");
    }
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../data/fonts/ja")
}
