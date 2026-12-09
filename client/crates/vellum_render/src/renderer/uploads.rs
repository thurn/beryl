//! How the renderer takes the pictures the asset workers prepared: the card face arrays of a
//! match, each face's layer as it arrives, the atlas's pages, and what it frees when memory is
//! low.

use kit_base::atlas::{AssetReady, FaceSize};
use kit_frame::frame::Wake;
use vellum_assets::{Placeholders, Prepared, dimensions};

use super::{Renderer, bind_groups, face_array};
use crate::faces::{Waiting, face_arrays, face_upload, full_array, token_array};

impl Renderer {
    /// Makes both card face arrays for a match, in the placeholders' format, which must be one
    /// of `formats` or `Format::Rgba8`. `placeholders` holds one finished layer per face in
    /// `FaceId` order, which the asset workers drew (`Preparer::placeholders`); layer 0 is the
    /// card back's. They are copied as they are, so the frame thread draws none. A face keeps its
    /// placeholder until its layer is uploaded. The full-size array has `FULL_LAYERS` empty
    /// layers. The floor's limits allow 256 layers, so at most 256 faces.
    pub fn set_faces(&mut self, placeholders: &Placeholders) {
        self.faces = face_arrays(&self.device, &self.queue, placeholders);
        self.waiting = Waiting::default();
        self.freed_full = None;
        self.rebind();
    }

    /// Grows the board-size array for faces added to the match during play, such as a plate
    /// for an ability whose text no card prints: layers `0..from` keep what they hold,
    /// uploaded faces included, and the `placeholders` of the new faces (which a worker drew,
    /// `Preparer::more_placeholders`) fill the layers from `from` on. The full-size array is
    /// kept. Making the arrays again with `set_faces` would show every card's placeholder
    /// until its face was uploaded again.
    pub fn extend_faces(&mut self, from: u16, placeholders: &Placeholders) {
        let board = &self.faces[face_array(FaceSize::Board)];
        if placeholders.format != board.format || placeholders.layers.is_empty() {
            return;
        }
        let limit = self.device.limits().max_texture_array_layers;
        let wanted = u32::from(from) + placeholders.layers.len() as u32;
        if wanted > limit {
            eprintln!(
                "vellum_render: the match has {wanted} faces but the device allows {limit} layers; \
                 the rest draw from layer 0"
            );
        }
        let layers = wanted.min(limit);
        if layers <= u32::from(from) {
            return;
        }
        let grown = board.grown(
            &self.device,
            &self.queue,
            u32::from(from),
            layers,
            &placeholders.layers,
        );
        self.faces[face_array(FaceSize::Board)] = grown;
        self.rebind();
    }

    pub(super) fn rebind(&mut self) {
        let (device, layout, sampler) = (&self.device, &self.layout, &self.sampler);
        let atlas = &self.atlas.view;
        let arrays = [
            &self.faces[0].view,
            &self.faces[1].view,
            atlas,
            self.table_images.as_ref().unwrap_or(atlas),
        ];
        self.slots
            .rebind(|uniforms| bind_groups(device, layout, uniforms, sampler, arrays));
    }

    /// Uploads a face's layer now, into the layer of the array its `AssetReady` names: for the
    /// faces that arrive before the match is shown. Returns whether it was uploaded; anything
    /// but a face, or a face of another format or size than the arrays, is not.
    pub fn upload_layer(&mut self, prepared: &Prepared) -> bool {
        let Some((size, index, layer)) = face_upload(prepared) else {
            return false;
        };
        if size == FaceSize::Full
            && let Some(format) = self.freed_full.take()
        {
            self.faces[face_array(size)] = full_array(&self.device, format);
            self.rebind();
        }
        self.faces[face_array(size)].write(&self.queue, index, layer)
    }

    /// How many layers of the array for `size` hold a face uploaded since the array was made.
    #[must_use]
    pub fn uploaded(&self, size: FaceSize) -> usize {
        self.faces[face_array(size)].filled()
    }

    /// Whether the array holds an uploaded face in this layer.
    #[must_use]
    pub fn layer_uploaded(&self, size: FaceSize, layer: u16) -> bool {
        self.faces[face_array(size)].layer_uploaded(layer)
    }

    /// Frees what can be made again when the platform says memory is low (docs/vellum-3d.md,
    /// "Hosts": "Low memory"): the full-size face array, which the next full-size upload makes
    /// again, empty, and the full-size faces waiting to be uploaded. The client forgets its
    /// full-size layers on the same `Lifecycle::LowMemory`, so those cards draw from their
    /// board-size faces. Board-size faces and glyph pages are kept. The Enhanced tier's
    /// four-sample targets are freed too, and made again by its next frame.
    pub fn low_memory(&mut self) {
        self.waiting.drop_full();
        if let Some(enhanced) = &mut self.enhanced {
            enhanced.low_memory();
        }
        self.backdrop.low_memory();
        if let Some(upscale) = &mut self.upscale {
            upscale.blit.discard_target();
        }
        if let Some(blur) = &mut self.panel_blur {
            blur.low_memory();
        }
        let full = &self.faces[face_array(FaceSize::Full)];
        // A renderer with no match holds only the token array, which there is no need to free.
        if full.size != dimensions(FaceSize::Full) {
            return;
        }
        self.freed_full = Some(full.format);
        self.faces[face_array(FaceSize::Full)] = token_array(&self.device);
        self.rebind();
    }

    /// Uploads a whole page into its page of the atlas: the shapes of light
    /// (`vellum_assets::light::prepared`), which a host uploads before its first frame, or a
    /// glyph page from the glyph worker. Returns whether it was uploaded: anything but a page,
    /// or a page past `ATLAS_PAGES`, is not. For a glyph page the host then gives the client
    /// the page's `AssetReady`, so that its text draws.
    pub fn upload_page(&mut self, prepared: &Prepared) -> bool {
        let pages = self.atlas.pages();
        let uploaded = self.atlas.upload(&self.device, &self.queue, prepared);
        if self.atlas.pages() != pages {
            self.rebind();
        }
        uploaded
    }

    /// Keeps a face that arrived during play until `upload_waiting` lets it through.
    pub fn hold(&mut self, prepared: Prepared) {
        self.waiting.push(prepared);
    }

    /// How many faces `hold` keeps that have not been uploaded yet.
    #[must_use]
    pub fn waiting(&self) -> usize {
        self.waiting.len()
    }

    /// Uploads what this frame may of the faces `hold` keeps, given the client's `wake` as of
    /// its last frame: at most one full-size face, and one board-size face only when the client
    /// is not animating, so that no card changes its picture in the middle of a flight. Returns
    /// what the client must be told of each face uploaded, to give it as `Input::Assets`.
    pub fn upload_waiting(&mut self, wake: Wake) -> impl Iterator<Item = AssetReady> + use<> {
        let mut uploaded = [None, None];
        for (slot, prepared) in uploaded.iter_mut().zip(self.waiting.next(wake)) {
            if let Some(prepared) = prepared
                && self.upload_layer(&prepared)
            {
                *slot = Some(prepared.ready);
            }
        }
        uploaded.into_iter().flatten()
    }
}
