//! The font files text is shaped with, registered once with parley, and the fallback chain of
//! each [`Font`] (`Font::chain`). `Text`, the text editor and the card frame's typesetter all
//! shape through these, so a character a run's font lacks is taken from the next font of its
//! chain, and every glyph names the file parley took it from (`Faces::file`).

use std::borrow::Cow;
use std::sync::Arc;

use parley::fontique::{Blob, Collection, CollectionOptions, SourceCache};
use parley::{FontContext, FontData, FontFamily, FontFamilyName};

use super::fonts::{self, ALL, FONTS, Font};

/// The bundled fonts as parley knows them: each [`Font`]'s chain of family names, and which
/// file each registered blob is.
#[derive(Clone, Debug)]
pub struct Faces {
    /// Each [`Font`]'s chain of family names, in the order of [`Font`], followed by the family of
    /// each script font.
    chains: Vec<Vec<FontFamilyName<'static>>>,
    /// Each registered blob's id and the index of its file: in [`ALL`], or past its end for
    /// a script font.
    files: Vec<(u64, u8)>,
}

impl Faces {
    /// A font context that holds the bundled files and, after them, each of `scripts` as a
    /// script font, with system fonts switched off, and the faces that shape with it.
    ///
    /// A script font's file index is past the end of [`ALL`], in the order of `scripts`. Only
    /// shaping knows it: the rasterizer draws a glyph of a file outside [`ALL`] as nothing.
    ///
    /// # Panics
    ///
    /// If a file holds no font, or there are more than 255 files.
    #[must_use]
    pub fn bundled(scripts: &[&'static [u8]]) -> (FontContext, Self) {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        let mut files = Vec::with_capacity(ALL.len() + scripts.len());
        let mut register = |data: &'static [u8], index: usize| {
            let blob = Blob::new(Arc::new(data) as Arc<dyn AsRef<[u8]> + Send + Sync>);
            let id = blob.id();
            let registered = collection.register_fonts(blob, None);
            let (family, _) = registered
                .first()
                .unwrap_or_else(|| panic!("font file {index} holds a font"));
            let index = u8::try_from(index).expect("fewer than 256 font files");
            files.push((id, index));
            collection
                .family_name(*family)
                .expect("a registered family has a name")
                .to_owned()
        };
        let families = fonts::register_all(|file| {
            let index = (ALL.iter())
                .position(|other| std::ptr::eq(other, file))
                .expect("a file of ALL");
            register(file.data, index)
        });
        let scripts: Vec<FontFamilyName<'static>> = (scripts.iter().enumerate())
            .map(|(at, data)| FontFamilyName::Named(register(data, ALL.len() + at).into()))
            .collect();
        let chains = FONTS
            .iter()
            .map(|font| {
                let named = (font.chain().iter())
                    .map(|link| FontFamilyName::Named(families[*link as usize].clone().into()));
                named.chain(scripts.iter().cloned()).collect()
            })
            .collect();
        let fonts = FontContext {
            collection,
            source_cache: SourceCache::default(),
        };
        let faces = Self { chains, files };
        (fonts, faces)
    }

    /// The families a run in `font` is shaped with, in the order parley tries them.
    #[must_use]
    pub fn family(&self, font: Font) -> FontFamily<'_> {
        FontFamily::List(Cow::Borrowed(&self.chains[font as usize]))
    }

    /// [`Faces::family`], owned, for a style that outlives these faces (a text editor's).
    #[must_use]
    pub fn owned_family(&self, font: Font) -> FontFamily<'static> {
        FontFamily::List(Cow::Owned(self.chains[font as usize].clone()))
    }

    /// The index of the file a glyph run was shaped from: in [`ALL`], or past its end for a
    /// script font. A font these faces did not register, which parley never hands back, is
    /// `u8::MAX`, which names no file and draws nothing.
    #[must_use]
    pub fn file(&self, font: &FontData) -> u8 {
        let id = font.data.id();
        (self.files.iter())
            .find(|(registered, _)| *registered == id)
            .map_or(u8::MAX, |(_, index)| *index)
    }
}
