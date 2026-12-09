//! The glyph rasterizer (docs/vellum-3d.md, "Text": glyphs are drawn from an atlas; "Hosts":
//! `AssetReady::Glyphs`). A [`GlyphWorker`] owns a thread that rasterizes each glyph the host
//! asks for with `swash`, once, into an 8-bit coverage bitmap, packs it into a single-channel
//! atlas page and sends each new or changed page as a [`Prepared`]. The caller's thread only
//! sends keys, so the frame thread never rasterizes. The same thread rasterizes the flat
//! layer's icons into the same pages ([`GlyphWorker::icons`], [`crate::icons`]), with the
//! cells their drop shadows are drawn from.

use std::cell::Cell;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};

use kit_base::atlas::artwork::{Artwork, CoverageLayer};
use kit_base::atlas::shadows::{self, ShadowChain};
use kit_base::atlas::{AssetReady, GlyphCell, GlyphKey, IconCell};
use kit_base::paint::MOST_DROP_SHADOWS;
use kit_base::tokens::type_style;
use kit_text::text::fonts::ALL;
use kit_text::text::glyph_key;
use swash::FontRef;
use swash::scale::{Render, ScaleContext, Source};
use swash::zeno::Format;
use vellum_threads::{Handle, spawn_named};

use crate::packer::{ATLAS_PAGES, Full, PAGE_SIZE, Shelves};
use crate::{Prepared, Upload};
use crate::{blur, icons, layers};

/// The atlas page the worker fills first. Page 0 holds the shapes of light ([`crate::light`]).
pub const FIRST_PAGE: u16 = 1;

/// The atlas's last page, past which the worker never fills one: the renderer refuses a page
/// past it, and the client would never learn of the glyphs on it.
const LAST_PAGE: u16 = ATLAS_PAGES - 1;

/// The last page available to prewarm printable ASCII. Later pages are for artwork and
/// glyphs requested by laid-out text, including the extra cells for text shadows.
const PREWARM_LAST_PAGE: u16 = 4;

/// The keys of the printable ASCII characters, space to tilde, of every type style in
/// `kit_base::tokens` at `scale` physical pixels per point, for a host to hand to
/// [`GlyphWorker::prepare`] before its first frame. A character a font lacks is left out.
#[must_use]
pub fn prepare_latin(scale: f32) -> Vec<GlyphKey> {
    let mut keys = Vec::new();
    for style in type_style::ALL {
        let face = style.font.face(style.weight, style.italic);
        let file = &ALL[usize::from(face)];
        let Some(font) = FontRef::from_index(file.data, 0) else {
            continue;
        };
        let charmap = font.charmap();
        for character in ' '..='~' {
            let glyph = charmap.map(character);
            if glyph != 0 {
                keys.push(glyph_key(face, style, scale, glyph));
            }
        }
    }
    keys
}

thread_local! {
    static GLYPHS_RASTERIZED: Cell<u64> = const { Cell::new(0) };
}

/// How many glyphs this thread has rasterized. Only the glyph worker rasterizes, so on any
/// other thread, such as the one that draws frames, this stays zero.
#[must_use]
pub fn glyphs_rasterized_on_this_thread() -> u64 {
    GLYPHS_RASTERIZED.with(Cell::get)
}

/// The icon descriptions a host installs for the life of its glyph worker.
#[derive(Debug, Default)]
pub struct IconSet {
    pub icons: Vec<Artwork>,
    /// Each chain and the icons that cast it, in atlas code order.
    pub shadows: &'static [ShadowChain],
    pub layers: Vec<CoverageLayer>,
}

/// A thread that rasterizes glyphs. Dropping it stops the thread once it has finished what it
/// was asked.
#[derive(Debug)]
pub struct GlyphWorker {
    requests: Option<Sender<Message>>,
    pending: Arc<AtomicUsize>,
    thread: Option<Handle<()>>,
}

impl GlyphWorker {
    /// Starts the thread, which first calls `start` to set its scheduling class (`vellum_host`'s
    /// `asset_thread`), since it would otherwise inherit its maker's. It sends each finished
    /// page to `out` and then calls `wake`, so that a host whose event loop is idle draws the
    /// new glyphs at once.
    #[must_use]
    pub fn spawn(
        out: Sender<Prepared>,
        wake: impl Fn() + Send + 'static,
        start: fn(),
        icons: IconSet,
    ) -> Self {
        let (requests, inbox) = mpsc::channel();
        let pending = Arc::new(AtomicUsize::new(0));
        let work = Arc::clone(&pending);
        let thread = spawn_named("vellum-glyphs", move || {
            start();
            run(&inbox, &out, &wake, icons, &work);
        });
        Self {
            requests: Some(requests),
            pending,
            thread: Some(thread),
        }
    }

    /// Asks for glyphs. A glyph asked for before, in this call or an earlier one, is not
    /// rasterized or sent again.
    pub fn request(&self, keys: impl IntoIterator<Item = GlyphKey>) {
        let keys: Vec<GlyphKey> = keys.into_iter().collect();
        if keys.is_empty() {
            return;
        }
        self.send(Message::Keys(keys));
    }

    /// Asks for glyphs ahead of time, so that text drawn in the first frames has them. Unlike
    /// [`GlyphWorker::request`], it fills only the first four glyph pages, after the icons and
    /// glyphs asked for with it. A glyph left out is rasterized when it is requested. Ask for the icons
    /// ([`GlyphWorker::icons`]) first: the worker batches the requests that are waiting, and a
    /// batch rasterizes icons before these glyphs, so asking for these first lets a batch that
    /// holds only them fill the pages the icons need, and which batches form is a matter of
    /// timing.
    pub fn prepare(&self, keys: impl IntoIterator<Item = GlyphKey>) {
        let keys: Vec<GlyphKey> = keys.into_iter().collect();
        if keys.is_empty() {
            return;
        }
        self.send(Message::Prepare(keys));
    }

    /// Asks for the installed icons rasterized at `scale` physical
    /// pixels per point, which a host does before its first frame and again whenever the
    /// display's scale changes. The cells come in an `AssetReady::Icons` that replaces the
    /// client's cells of the old scale, which it draws scaled until then. Asking for the scale
    /// asked for last does nothing.
    pub fn icons(&self, scale: f32) {
        self.send(Message::Icons(scale));
    }

    /// Supplies coverage artwork for the current layout profiles.
    pub fn layers(&self, scale: f32, layers: Vec<CoverageLayer>) {
        self.send(Message::Layers(scale, layers));
    }

    /// Registers a script font file at run time under `index`, the file index shaping gave it,
    /// so later glyph requests for that index rasterize from `bytes`.
    pub fn register_font(&self, index: u8, bytes: impl Into<Arc<Vec<u8>>>) {
        self.send(Message::Font {
            index,
            bytes: bytes.into(),
        });
    }

    /// Whether all requests so far have been processed and their pages sent.
    #[must_use]
    pub fn idle(&self) -> bool {
        self.pending.load(Ordering::Acquire) == 0
    }

    fn send(&self, message: Message) {
        if let Some(requests) = &self.requests {
            self.pending.fetch_add(1, Ordering::Relaxed);
            if requests.send(message).is_err() {
                self.pending.fetch_sub(1, Ordering::Release);
            }
        }
    }

    /// Waits until every glyph and icon asked for so far has been rasterized and its page sent, so
    /// that a host drawing a picture of one moment, such as the headless host, can take every
    /// page it needs before it draws. A host drawing frames as they come never calls it.
    pub fn flush(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        self.send(Message::Flush(done));
        // An error means the worker stopped, and has nothing left to send.
        let _ = wait.recv();
    }
}

/// What a host sends the worker.
#[derive(Debug)]
enum Message {
    /// Glyphs to rasterize.
    Keys(Vec<GlyphKey>),
    /// Glyphs to rasterize ahead of time, while the prewarm pages have room.
    Prepare(Vec<GlyphKey>),
    /// Every icon, at this scale.
    Icons(f32),
    Layers(f32, Vec<CoverageLayer>),
    /// A script font file registered at run time, under the index shaping assigned it.
    Font {
        index: u8,
        bytes: Arc<Vec<u8>>,
    },
    /// Answer once every glyph asked for before this has been sent.
    Flush(SyncSender<()>),
}

impl Drop for GlyphWorker {
    fn drop(&mut self) {
        self.requests = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The worker's loop: takes every request waiting, rasterizes them together so that a burst
/// of requests uploads each page once, sends the pages, and then answers the flushes that were
/// waiting with them. The icons come first and glyphs asked for ahead of time last, so that
/// what is on screen has room in the atlas before what may be.
fn run(
    inbox: &Receiver<Message>,
    out: &Sender<Prepared>,
    wake: &dyn Fn(),
    mut icons: IconSet,
    pending: &AtomicUsize,
) {
    let mut atlas = Atlas::new();
    while let Ok(first) = inbox.recv() {
        let mut keys = Vec::new();
        let mut ahead = Vec::new();
        let mut scale = None;
        let mut flushes = Vec::new();
        let mut processed = 0;
        for message in std::iter::once(first).chain(inbox.try_iter()) {
            processed += 1;
            match message {
                Message::Keys(more) => keys.extend(more),
                Message::Prepare(more) => ahead.extend(more),
                Message::Icons(asked) => scale = Some(asked),
                Message::Layers(asked, layers) => {
                    icons.layers = layers;
                    scale = Some(asked);
                }
                Message::Font { index, bytes } => atlas.add_font(index, bytes),
                Message::Flush(done) => flushes.push(done),
            }
        }
        let mut prepared = Vec::new();
        if let Some(scale) = scale {
            prepared.extend(atlas.add_icons(&icons, scale));
        }
        prepared.extend(atlas.add(&keys, LAST_PAGE));
        prepared.extend(atlas.add(&ahead, PREWARM_LAST_PAGE));
        let sent = !prepared.is_empty();
        for page in prepared {
            if out.send(page).is_err() {
                return;
            }
        }
        let idle = pending.fetch_sub(processed, Ordering::Release) == processed;
        if sent || idle {
            wake();
        }
        for done in flushes {
            let _ = done.send(());
        }
    }
}

/// The atlas's pages: every glyph rasterized so far and the page being filled.
struct Atlas {
    context: ScaleContext,
    done: BTreeSet<GlyphKey>,
    /// The number of the page being filled.
    page: u16,
    pixels: Vec<u8>,
    shelves: Shelves,
    /// The scale the icons were last rasterized at.
    icon_scale: Option<f32>,
    coverage_cells: BTreeSet<(kit_base::atlas::IconId, u16)>,
    /// Script font files registered at run time, keyed by their shaping file index.
    extra_fonts: BTreeMap<u8, Arc<Vec<u8>>>,
}

impl Atlas {
    fn new() -> Self {
        Self {
            context: ScaleContext::new(),
            done: BTreeSet::new(),
            page: FIRST_PAGE,
            pixels: blank_page(),
            shelves: Shelves::new(PAGE_SIZE),
            icon_scale: None,
            coverage_cells: BTreeSet::new(),
            extra_fonts: BTreeMap::new(),
        }
    }

    fn add_font(&mut self, index: u8, bytes: Arc<Vec<u8>>) {
        self.extra_fonts.insert(index, bytes);
        self.done.retain(|key| key.font != index);
    }

    /// Rasterizes each glyph of `keys` not rasterized before, on pages up to `last`, and returns
    /// the pages that changed, each with the glyphs added to it. A page that fills up is sent
    /// and the next one started. A glyph whose outline is empty, such as a space, is sent with
    /// an empty rectangle. A glyph too large for a page, or of a font that does not exist, is
    /// never sent, and draws nothing. Once page `last` is full the rest of `keys` is left out,
    /// to be rasterized if asked for again with a later `last`.
    fn add(&mut self, keys: &[GlyphKey], last: u16) -> Vec<Prepared> {
        let mut prepared = Vec::new();
        if self.page > last {
            return prepared;
        }
        let mut cells = Vec::new();
        for (index, &key) in keys.iter().enumerate() {
            if self.done.contains(&key) {
                continue;
            }
            let Some(bitmap) = self.rasterize(key) else {
                self.done.insert(key);
                continue;
            };
            let (width, height) = (bitmap.width, bitmap.height);
            let placed = match self.shelves.insert(width, height) {
                Err(Full) if self.page < last => {
                    let glyphs = std::mem::take(&mut cells);
                    prepared.push(self.finish_page(|page| AssetReady::Glyphs { page, glyphs }));
                    self.shelves.insert(width, height)
                }
                Err(Full) => {
                    if last == LAST_PAGE {
                        eprintln!(
                            "vellum_assets: the atlas's {ATLAS_PAGES} pages are full, so {} glyphs \
                             asked for draw nothing",
                            keys.len() - index
                        );
                    }
                    break;
                }
                placed => placed,
            };
            self.done.insert(key);
            let Ok(corner) = placed else {
                continue;
            };
            self.blit(&bitmap, corner);
            cells.push(GlyphCell {
                key,
                rect: [corner[0], corner[1], bitmap.width, bitmap.height],
                bearing: bitmap.bearing,
            });
        }
        if !cells.is_empty() {
            let page = self.page;
            prepared.push(self.this_page(AssetReady::Glyphs {
                page,
                glyphs: cells,
            }));
        }
        prepared
    }

    /// Rasterizes every icon at `scale` into fresh space of the pages, leaving the cells of
    /// any earlier scale in place, since the client draws those until these arrive, and
    /// returns the pages that changed, each with the icons added to it.
    fn add_icons(&mut self, catalog: &IconSet, scale: f32) -> Vec<Prepared> {
        let scale_changed = self.icon_scale != Some(scale);
        if scale_changed {
            self.icon_scale = Some(scale);
            self.coverage_cells.clear();
        }
        // Pack tallest cells first so each shelf holds cells of similar height. Packing by
        // ID left most of six pages empty at three pixels per point.
        let mut rasterized: Vec<(Bitmap, IconCell)> = Vec::new();
        if scale_changed {
            for artwork in &catalog.icons {
                let bitmap = icons::rasterize(artwork, scale);
                rasterized.push((bitmap, artwork.cell([0; 4], 0)));
            }
        }
        for layer in &catalog.layers {
            if self
                .coverage_cells
                .insert((layer.cell.icon, layer.cell.size))
            {
                let bitmap = layers::rasterize(layer, scale);
                rasterized.push((bitmap, layer.cell.cell([0; 4])));
            }
        }
        for (chain, &(drawn, shadows)) in
            catalog.shadows.iter().enumerate().filter(|_| scale_changed)
        {
            let shadows = &shadows[..shadows.len().min(MOST_DROP_SHADOWS)];
            for artwork in drawn
                .iter()
                .filter_map(|icon| catalog.icons.iter().find(|artwork| artwork.icon == *icon))
            {
                let stages = icons::rasterize_shadows(artwork, scale, shadows);
                for (stage, bitmap) in stages.into_iter().enumerate() {
                    let code = shadows::code(chain, stage);
                    rasterized.push((bitmap, artwork.cell([0; 4], code)));
                }
            }
        }
        rasterized.sort_by_key(|(bitmap, _)| std::cmp::Reverse((bitmap.height, bitmap.width)));
        let mut prepared = Vec::new();
        let mut cells = Vec::new();
        for (bitmap, cell) in rasterized {
            if let Some(rect) = self.place(&bitmap, &mut cells, &mut prepared) {
                cells.push(IconCell { rect, ..cell });
            }
        }
        if !cells.is_empty() {
            let page = self.page;
            prepared.push(self.this_page(AssetReady::Icons { page, cells }));
        }
        prepared
    }

    /// Copies `bitmap`, an icon's cell, into room on the page being filled and returns its
    /// rectangle. When the page has no room left it is sent, with `cells`, the icons on it not
    /// yet sent, into `prepared`, and the next is started. An icon too large for an empty page,
    /// or with no room left in the atlas, is never placed, and draws nothing.
    fn place(
        &mut self,
        bitmap: &Bitmap,
        cells: &mut Vec<IconCell>,
        prepared: &mut Vec<Prepared>,
    ) -> Option<[u16; 4]> {
        let (width, height) = (bitmap.width, bitmap.height);
        let placed = self.shelves.insert(width, height).or_else(|Full| {
            if self.page == LAST_PAGE {
                return Err(Full);
            }
            let cells = std::mem::take(cells);
            prepared.push(self.finish_page(|page| AssetReady::Icons { page, cells }));
            self.shelves.insert(width, height)
        });
        let corner = placed.ok()?;
        self.blit(bitmap, corner);
        Some([corner[0], corner[1], width, height])
    }

    /// The page being filled as it is now, with `ready` naming what was added to it.
    fn this_page(&self, ready: AssetReady) -> Prepared {
        Prepared {
            upload: Upload::AtlasPage {
                page: self.page,
                pixels: self.pixels.clone(),
            },
            ready,
        }
    }

    /// Hands over the full page with what `ready` makes of its number (the cells on it not yet
    /// sent), and starts the next.
    fn finish_page(&mut self, ready: impl FnOnce(u16) -> AssetReady) -> Prepared {
        let page = self.page;
        self.page += 1;
        self.shelves = Shelves::new(PAGE_SIZE);
        Prepared {
            upload: Upload::AtlasPage {
                page,
                pixels: std::mem::replace(&mut self.pixels, blank_page()),
            },
            ready: ready(page),
        }
    }

    /// Draws the glyph `key` as coverage, without hinting, with the variable font's weight
    /// axis set to the key's weight, and blurred by its `blur` (`blur::blurred`).
    fn rasterize(&mut self, key: GlyphKey) -> Option<Bitmap> {
        if key.blur > 0 {
            let sharp = self.rasterize(GlyphKey { blur: 0, ..key })?;
            let blurred = blur::blurred(&sharp, f32::from(key.blur) / 4.0);
            let too_large = |length: u16| length >= PAGE_SIZE;
            return (!too_large(blurred.width) && !too_large(blurred.height)).then_some(blurred);
        }
        GLYPHS_RASTERIZED.with(|count| count.set(count.get() + 1));
        let data: &[u8] = if let Some(file) = ALL.get(usize::from(key.font)) {
            file.data
        } else {
            self.extra_fonts.get(&key.font)?.as_slice()
        };
        let font = FontRef::from_index(data, 0)?;
        let mut scaler = self
            .context
            .builder(font)
            .size(f32::from(key.size))
            .hint(false)
            .variations([("wght", f32::from(key.weight))])
            .build();
        let image = Render::new(&[Source::Outline])
            .format(Format::Alpha)
            .render(&mut scaler, key.glyph)?;
        let placement = image.placement;
        // The packer leaves a texel's gap beside every glyph, so a glyph as wide as a page has no room.
        let too_large = |length: u32| length >= u32::from(PAGE_SIZE);
        if too_large(placement.width) || too_large(placement.height) {
            return None;
        }
        Some(Bitmap {
            width: placement.width as u16,
            height: placement.height as u16,
            // swash measures the top edge up from the baseline; a cell's bearing is y down.
            bearing: [
                saturate(placement.left),
                saturate(placement.top.saturating_neg()),
            ],
            coverage: image.data,
        })
    }

    /// Copies `bitmap` into the page with its top left texel at `corner`.
    fn blit(&mut self, bitmap: &Bitmap, corner: [u16; 2]) {
        let width = usize::from(bitmap.width);
        if width == 0 {
            return;
        }
        let stride = usize::from(PAGE_SIZE);
        for (row, line) in bitmap.coverage.chunks_exact(width).enumerate() {
            let start = (usize::from(corner[1]) + row) * stride + usize::from(corner[0]);
            self.pixels[start..start + width].copy_from_slice(line);
        }
    }
}

/// One rasterized glyph or icon.
pub(crate) struct Bitmap {
    pub(crate) width: u16,
    pub(crate) height: u16,
    pub(crate) bearing: [i16; 2],
    /// `height` rows of `width` coverage bytes.
    pub(crate) coverage: Vec<u8>,
}

fn blank_page() -> Vec<u8> {
    vec![0; usize::from(PAGE_SIZE) * usize::from(PAGE_SIZE)]
}

fn saturate(value: i32) -> i16 {
    value.clamp(i32::from(i16::MIN), i32::from(i16::MAX)) as i16
}
