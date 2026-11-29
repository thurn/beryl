//! Draw records for the ground plane.

use glam::{Affine3A, Vec2};

use super::{Draw, Material, Mesh, TABLE_IMAGE_BATCH, TextureArray};

/// How many images the renderer supplies for the table.
pub const TABLE_IMAGES: u16 = 3;

impl Draw {
    /// A solid shape of the table material, drawn in its tint. It reads no `uv` or `layer`, and
    /// `params` is zero.
    #[must_use]
    pub fn table(transform: Affine3A, tint: [u8; 4]) -> Self {
        Self::new(
            transform,
            tint,
            Material::Table,
            TextureArray::SmallFaces,
            Mesh::Card,
        )
    }

    /// The table's cloth, painted with the web interface's `--tabletop`: a radial gradient
    /// spanning the window, from warm brown in the middle to near black in the corners, darkened
    /// by its grain. The gradient lies on the screen, not on the cloth, as the web's lies on its
    /// page, so the cloth's place and size do not move it. The gradient is multiplied by `tint`,
    /// so white draws it as the web does. `params.z` is -1 for an unshaded tabletop.
    #[must_use]
    pub fn tabletop(transform: Affine3A, tint: [u8; 4]) -> Self {
        let mut draw = Self::table(transform, tint);
        draw.params = [0.0, 0.0, -1.0, 0.0];
        draw
    }

    /// The table's flat floor image, chosen by its layer in the renderer's image array.
    #[must_use]
    pub fn tabletop_image(transform: Affine3A, layer: u16) -> Self {
        debug_assert!(layer < TABLE_IMAGES);
        let mut draw = Self::tabletop(transform, [255; 4]);
        draw.params[3] = -1.0;
        draw.flags = TABLE_IMAGE_BATCH;
        draw.layer = layer;
        draw
    }

    /// Darkens a tabletop with an ellipse given by its centre and radii in physical pixels
    /// of the target. The shade is 80% opaque at the centre and fades out at the edge.
    /// The fourth parameter is the negative of the vertical radius for an image, whose
    /// shader uses that sign to sample the image. The rest is the centre and horizontal radius.
    #[must_use]
    pub fn with_tabletop_shade(mut self, centre: Vec2, radii: Vec2) -> Self {
        debug_assert!(
            self.material == Material::Table as u8 && self.params[2] != 0.0,
            "only the tabletop carries a shade"
        );
        debug_assert!(radii.x > 0.0 && radii.y > 0.0, "positive shade radii");
        self.params = [
            centre.x,
            centre.y,
            radii.x,
            radii.y.copysign(self.params[3]),
        ];
        self
    }
}
