//! Panels, glyphs and icons of the flat layer: text rasterized by `vellum_assets`' glyph worker
//! draws its ink where the glyph has it and nothing in its counters, an icon from the same
//! worker draws its tint on its ink and nothing in its holes, and a panel draws its fill and
//! border but leaves the corners outside its radius untouched. Every test runs on a device with
//! wgpu's default limits and on one with its downlevel limits.

use std::sync::mpsc;

use glam::camera::rh::{proj::directx, view::look_at_mat4};
use glam::{Affine3A, Mat4, Quat, Vec2, Vec3};
use kit_base::atlas::artwork::{Artwork, Fill, Shape};
use kit_base::atlas::{AssetReady, GlyphCell, GlyphKey, IconId, Tier};
use kit_frame::frame::{Band, Draw, Frame, FrameBuilder, Sprite};
use kit_text::text::fonts::Font;
use vellum_assets::glyphs::{GlyphWorker, IconSet};
use vellum_assets::packer::PAGE_SIZE;
use vellum_assets::{Prepared, Upload};
use vellum_render::{Limits, Renderer, Target};

const BOTH: [Limits; 2] = [Limits::Default, Limits::Downlevel];
/// The target's side in pixels.
const SIDE: u32 = 200;
/// The size of the text, in pixels.
const TEXT_SIZE: u16 = 64;

/// A camera that draws the point (x, y) at pixel (x + 100, 100 - y), so that one unit is one
/// pixel.
fn camera() -> Mat4 {
    directx::orthographic(-100.0, 100.0, -100.0, 100.0, 0.0, 2000.0)
        * look_at_mat4(Vec3::new(0.0, 0.0, 1000.0), Vec3::ZERO, Vec3::Y)
}

/// The transform that stretches the unit quad over the pixels from `corner` (top left) and
/// `size` large.
fn over(corner: Vec2, size: Vec2) -> Affine3A {
    let centre = corner + size / 2.0;
    Affine3A::from_scale_rotation_translation(
        size.extend(1.0),
        Quat::IDENTITY,
        Vec3::new(centre.x - 100.0, 100.0 - centre.y, 10.0),
    )
}

/// Draws `records`, each with its band, and returns the target's RGBA pixels.
fn draw(renderer: &mut Renderer, records: &[(Band, Draw)]) -> Vec<u8> {
    let mut frame = Frame::with_capacity(0, records.len(), 0);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, crate::card());
    builder.camera(camera());
    for &(band, record) in records {
        builder.draw(band, record);
    }
    let frame = builder.finish();
    let mut target = Target::offscreen(renderer, SIDE, SIDE);
    renderer.render(frame, &mut target);
    renderer.read(&target)
}

fn at(pixels: &[u8], x: u32, y: u32) -> [u8; 3] {
    let i = ((y * SIDE + x) * 4) as usize;
    [pixels[i], pixels[i + 1], pixels[i + 2]]
}

fn assert_near(found: [u8; 3], expected: [u8; 3], tolerance: u8, what: &str) {
    assert!(
        found
            .iter()
            .zip(expected)
            .all(|(&a, b)| a.abs_diff(b) <= tolerance),
        "{what}: found {found:?}, expected {expected:?}"
    );
}

/// A background covering the whole target, drawn opaque, of `rgb`.
fn background(rgb: [u8; 3]) -> (Band, Draw) {
    let size = Vec3::new(400.0 / crate::card().x, 400.0 / crate::card().y, 1.0);
    let transform = Affine3A::from_scale_rotation_translation(size, Quat::IDENTITY, Vec3::ZERO);
    (
        Band::Opaque,
        Draw::table(transform, [rgb[0], rgb[1], rgb[2], 255]),
    )
}

/// The glyphs of `text` in Open Sans at `TEXT_SIZE` pixels, rasterized by the glyph worker: the
/// page they are on and each glyph's cell, in order.
fn rasterize(text: &str) -> (Prepared, Vec<GlyphCell>) {
    let font = swash::FontRef::from_index(Font::OpenSans.file().data, 0).expect("Open Sans");
    let keys: Vec<GlyphKey> = text
        .chars()
        .map(|character| GlyphKey {
            blur: 0,
            font: Font::OpenSans as u8,
            weight: 400,
            glyph: font.charmap().map(character),
            size: TEXT_SIZE,
        })
        .collect();
    let (out, pages) = mpsc::channel();
    let worker = GlyphWorker::spawn(out, || {}, || {}, IconSet::default());
    worker.request(keys.clone());
    worker.flush();
    let page = pages.try_recv().expect("the worker sent a page");
    let AssetReady::Glyphs { glyphs, .. } = &page.ready else {
        panic!("a glyph worker sends glyphs");
    };
    let cells = keys
        .iter()
        .map(|key| *glyphs.iter().find(|cell| cell.key == *key).expect("a cell"))
        .collect();
    (page, cells)
}

#[test]
fn atlas_growth_keeps_the_old_and_new_glyphs_visible() {
    let (first, cells) = rasterize("P");
    let Upload::AtlasPage {
        page: first_page,
        pixels,
    } = &first.upload
    else {
        panic!("the glyph worker sends a page");
    };
    let new_page = 8;
    let next = Prepared {
        upload: Upload::AtlasPage {
            page: new_page,
            pixels: pixels.clone(),
        },
        ready: AssetReady::Glyphs {
            page: new_page,
            glyphs: cells.clone(),
        },
    };
    let cell = cells[0];
    let record = |page, x| {
        let size = Vec2::new(f32::from(cell.rect[2]), f32::from(cell.rect[3]));
        let sprite = Sprite {
            page,
            rect: cell.rect,
        };
        (
            Band::Layer,
            Draw::glyph(over(Vec2::new(x, 20.0), size), [255; 4], sprite),
        )
    };
    for limits in BOTH {
        let mut renderer =
            Renderer::headless(limits, crate::lighting()).expect("a GPU adapter and device");
        assert!(renderer.upload_page(&first));
        assert!(renderer.upload_page(&next), "page 8 must grow the atlas");
        let pixels = draw(
            &mut renderer,
            &[
                background([0; 3]),
                record(*first_page, 20.0),
                record(new_page, 100.0),
            ],
        );
        for x in [20, 100] {
            let [_, _, width, height] = cell.rect.map(u32::from);
            let inked = (20..20 + height)
                .any(|y| (x..x + width).any(|column| at(&pixels, column, y)[0] > 128));
            assert!(inked, "{limits:?}: no ink at x={x} after growing the atlas");
        }
    }
}

#[test]
fn white_text_on_a_black_panel_is_inked_in_the_stem_and_empty_in_the_bowl() {
    let (page, cells) = rasterize("Pay");
    let Upload::AtlasPage {
        page: number,
        pixels: atlas,
    } = &page.upload
    else {
        panic!("a glyph worker sends glyph pages");
    };
    let coverage = |cell: &GlyphCell, x: u16, y: u16| {
        atlas
            [usize::from(cell.rect[1] + y) * usize::from(PAGE_SIZE) + usize::from(cell.rect[0] + x)]
    };
    // The P's stem: the most inked texel of its middle row. Its bowl: the middle of the
    // empty run between the stem and the bowl's right side, a quarter of the way down.
    let p = cells[0];
    let [_, _, width, height] = p.rect;
    let stem = (0..width)
        .max_by_key(|&x| coverage(&p, x, height / 2))
        .expect("the P has width");
    let row = height / 4;
    let inked: Vec<bool> = (0..width).map(|x| coverage(&p, x, row) > 128).collect();
    let left = inked
        .iter()
        .position(|&ink| !ink)
        .expect("the bowl is empty somewhere");
    let right = left
        + inked[left..]
            .iter()
            .position(|&ink| ink)
            .expect("the bowl closes");
    let bowl = usize::midpoint(left, right) as u16;
    assert_eq!(coverage(&p, bowl, row), 0, "the bowl's middle has no ink");

    // The panel from (10, 40) to (190, 160); the text's pen starts at (30, 120) on the baseline.
    let panel = (
        Band::Layer,
        Draw::panel(
            over(Vec2::new(10.0, 40.0), Vec2::new(180.0, 120.0)),
            [0, 0, 0, 255],
            [0, 0, 0, 255],
            Vec2::new(180.0, 120.0),
            8.0,
            0.0,
        ),
    );
    let mut records = vec![background([30, 60, 50]), panel];
    let mut pen = 30.0;
    let mut corners = Vec::new();
    for cell in &cells {
        let corner = Vec2::new(
            pen + f32::from(cell.bearing[0]),
            120.0 + f32::from(cell.bearing[1]),
        );
        corners.push(corner);
        let size = Vec2::new(f32::from(cell.rect[2]), f32::from(cell.rect[3]));
        let sprite = Sprite {
            page: *number,
            rect: cell.rect,
        };
        records.push((
            Band::Layer,
            Draw::glyph(over(corner, size), [255; 4], sprite),
        ));
        pen += size.x + 4.0;
    }
    for limits in BOTH {
        let mut renderer =
            Renderer::headless(limits, crate::lighting()).expect("a GPU adapter and device");
        assert!(
            renderer.upload_page(&page),
            "{limits:?}: the page was not uploaded"
        );
        let pixels = draw(&mut renderer, &records);
        let screen = |texel: u16, axis: f32| (axis + f32::from(texel)) as u32;
        let what = format!("{limits:?}");
        assert_near(
            at(
                &pixels,
                screen(stem, corners[0].x),
                screen(height / 2, corners[0].y),
            ),
            [255; 3],
            8,
            &format!("{what}: the P's stem"),
        );
        assert_near(
            at(
                &pixels,
                screen(bowl, corners[0].x),
                screen(row, corners[0].y),
            ),
            [0; 3],
            8,
            &format!("{what}: the P's bowl"),
        );
    }
}

#[test]
fn a_panel_draws_its_fill_and_border_and_leaves_its_corners_untouched() {
    let table = [30, 60, 50];
    let fill = [200, 40, 40];
    let border = [240, 220, 90];
    // A panel from (40, 40) to (160, 160), with corners of radius 30 and a border 6 wide.
    let panel = (
        Band::Layer,
        Draw::panel(
            over(Vec2::splat(40.0), Vec2::splat(120.0)),
            [fill[0], fill[1], fill[2], 255],
            [border[0], border[1], border[2], 255],
            Vec2::splat(120.0),
            30.0,
            6.0,
        ),
    );
    for limits in BOTH {
        let mut renderer =
            Renderer::headless(limits, crate::lighting()).expect("a GPU adapter and device");
        let pixels = draw(&mut renderer, &[background(table), panel]);
        let what = format!("{limits:?}");
        assert_eq!(
            at(&pixels, 41, 41),
            table,
            "{what}: the corner outside the radius"
        );
        assert_eq!(
            at(&pixels, 158, 158),
            table,
            "{what}: the corner outside the radius"
        );
        assert_near(at(&pixels, 100, 100), fill, 1, &format!("{what}: the fill"));
        assert_near(
            at(&pixels, 100, 42),
            border,
            1,
            &format!("{what}: the top border"),
        );
        assert_near(
            at(&pixels, 42, 100),
            border,
            1,
            &format!("{what}: the left border"),
        );
        assert_eq!(at(&pixels, 100, 30), table, "{what}: outside the panel");
    }
}

#[test]
fn an_icon_is_tinted_on_its_ink_and_empty_in_its_hole() {
    // A square outline at four pixels to a point, in an 88-pixel cell.
    const ICON: IconId = IconId(0);
    let (out, pages) = mpsc::channel();
    let worker = GlyphWorker::spawn(
        out,
        || {},
        || {},
        IconSet {
            icons: vec![Artwork {
                icon: ICON,
                size: 22,
                view: [0.0, 0.0, 24.0, 24.0],
                shapes: &[Shape {
                    data: "M2 2H22V22H2Z M6 6H18V18H6Z",
                    fill: Some(Fill {
                        ink: 1.0,
                        even_odd: true,
                    }),
                    stroke: None,
                    rotate: None,
                }],
            }],
            ..IconSet::default()
        },
    );
    worker.icons(4.0);
    worker.flush();
    let (page, icon) = pages
        .try_iter()
        .find_map(|page| {
            let AssetReady::Icons { cells, .. } = &page.ready else {
                return None;
            };
            let icon = *cells
                .iter()
                .find(|cell| cell.icon == ICON && cell.shadow == 0)?;
            Some((page, icon))
        })
        .expect("the worker sent a page with the icon");
    let (
        AssetReady::Icons { .. },
        Upload::AtlasPage {
            page: number,
            pixels: atlas,
        },
    ) = (&page.ready, &page.upload)
    else {
        panic!("only icons were asked for");
    };
    let [x, y, side, _] = icon.rect;
    let coverage = |dx: u16, dy: u16| {
        atlas[usize::from(y + dy) * usize::from(PAGE_SIZE) + usize::from(x + dx)]
    };
    // A texel the icon covers fully, found along its middle row, and the hole at its centre.
    let middle = side / 2;
    let inked = (0..side)
        .find(|&dx| coverage(dx, middle) == 255)
        .expect("the icon's middle row crosses its outline");
    assert_eq!(coverage(middle, middle), 0, "the hole is empty");

    // The cell drawn at one texel to a pixel, its top left corner at (50, 50), in gold.
    let gold = [228, 162, 66];
    let table = [30, 60, 50];
    let corner = Vec2::splat(50.0);
    let sprite = Sprite {
        page: *number,
        rect: icon.rect,
    };
    let icon = (
        Band::Layer,
        Draw::icon(
            over(corner, Vec2::splat(f32::from(side))),
            [gold[0], gold[1], gold[2], 255],
            sprite,
        ),
    );
    for limits in BOTH {
        let mut renderer =
            Renderer::headless(limits, crate::lighting()).expect("a GPU adapter and device");
        assert!(
            renderer.upload_page(&page),
            "{limits:?}: the page was not uploaded"
        );
        let pixels = draw(&mut renderer, &[background(table), icon]);
        let screen = |texel: u16| 50 + u32::from(texel);
        assert_near(
            at(&pixels, screen(inked), screen(middle)),
            gold,
            8,
            &format!("{limits:?}: the outline"),
        );
        assert_near(
            at(&pixels, screen(middle), screen(middle)),
            table,
            8,
            &format!("{limits:?}: the hole"),
        );
    }
}

/// A pale label on a focused row, optionally under an opaque popup. Use the
/// same physical sample points at both display scales.
fn menu_row(glyph: Draw, scale: f32, popup: bool, tier: Tier) -> Frame {
    use kit_base::geometry::Rect;
    use kit_base::paint::MenuSurface;
    use kit_frame::frame::{ElementId, NameRef, Place, Resolved, Role, StateBits};

    let rect = Rect {
        x: 20.0 / scale,
        y: 40.0 / scale,
        width: 160.0 / scale,
        height: 120.0 / scale,
    };
    let clip = Rect {
        x: 35.0 / scale,
        y: 0.0,
        width: 165.0 / scale,
        height: 200.0 / scale,
    };
    let mut frame = Frame::with_capacity(2, 10, 64);
    let mut builder = FrameBuilder::new(&mut frame, tier, crate::card());
    builder.camera(camera());
    let (band, floor) = background([12, 16, 20]);
    builder.draw(band, floor);
    let face = |builder: &mut FrameBuilder, kind, id| {
        builder.resolved(
            "box",
            Resolved {
                id: ElementId(id),
                parent: u32::MAX,
                role: Role::Button,
                name: NameRef::default(),
                place: Place::Layer,
                pose: None,
                corners: [Vec2::ZERO; 4],
                depth: 0.0,
                opacity: 1.0,
                clip: Some(clip),
                interactive: true,
                state: StateBits(if id == 1 { StateBits::FOCUSED } else { 0 }),
                face: None,
                count: 1,
                annotations: Default::default(),
            },
        );
        builder.menu_face(kind, rect, 6.0, scale, id == 1, |b| {
            // Magenta makes an accidentally retained fallback visible.
            b.draw(
                Band::Layer,
                Draw::panel(
                    over(Vec2::new(20.0, 40.0), Vec2::new(160.0, 120.0)),
                    [255, 0, 255, 255],
                    [0; 4],
                    Vec2::new(160.0, 120.0),
                    6.0,
                    0.0,
                ),
            );
        });
    };
    face(&mut builder, MenuSurface::Button, 1);
    builder.draw(Band::Layer, glyph);
    if popup {
        face(&mut builder, MenuSurface::Popup, 2);
    }
    builder.finish();
    frame
}

pub(super) fn render_menu(renderer: &mut Renderer, frame: &Frame) -> Vec<u8> {
    let mut target = Target::offscreen(renderer, SIDE, SIDE);
    renderer.render(frame, &mut target);
    renderer.read(&target)
}

#[test]
fn menu_rims_stop_at_the_clip_and_a_popup_covers_the_sharp_label() {
    let (page, cells) = rasterize("P");
    let Upload::AtlasPage { page: number, .. } = &page.upload else {
        panic!("the glyph worker sends a page");
    };
    let rect = cells[0].rect;
    let size = Vec2::new(f32::from(rect[2]), f32::from(rect[3]));
    let glyph = Draw::glyph(
        over(Vec2::new(80.0, 70.0), size),
        [255; 4],
        Sprite {
            page: *number,
            rect,
        },
    );
    for limits in BOTH {
        let mut renderer = Renderer::headless(limits, crate::lighting()).expect("a GPU adapter");
        assert!(renderer.upload_page(&page));
        for (tier, scale) in [
            (Tier::Baseline, 1.0),
            (Tier::Baseline, 2.0),
            (Tier::Enhanced, 1.0),
            (Tier::Enhanced, 2.0),
        ] {
            let pixels = render_menu(&mut renderer, &menu_row(glyph, scale, false, tier));
            assert_near(at(&pixels, 34, 100), [12, 16, 20], 1, "outside the clip");
            let rim = at(&pixels, 100, 40);
            assert!(
                rim[2] > 220 && rim[1] > 155,
                "a bright rim at {scale}: {rim:?}"
            );
            let spill = at(&pixels, 100, 36);
            assert!(spill[2] > spill[0] + 10, "violet beyond the rim: {spill:?}");
            let covered = render_menu(&mut renderer, &menu_row(glyph, scale, true, tier));
            let mut ink = 0;
            for y in 70..120 {
                for x in 80..130 {
                    if at(&pixels, x, y).into_iter().all(|channel| channel > 245) {
                        ink += 1;
                        assert!(at(&covered, x, y).into_iter().all(|channel| channel < 90));
                    }
                }
            }
            assert!(ink > 30, "glyph had only {ink} fully inked pixels");
        }
    }
}

/// Pixels distinguish the local light, the blurred emission and the key's
/// projected shadow. All three have identical semantic geometry.
pub(super) fn raised_row() -> Frame {
    use kit_base::paint::MenuSurface;
    let mut frame = menu_row(
        Draw::panel(
            over(Vec2::ZERO, Vec2::ONE),
            [0; 4],
            [0; 4],
            Vec2::ONE,
            0.0,
            0.0,
        ),
        1.0,
        true,
        Tier::Enhanced,
    );
    let row = &mut frame.menu_faces[1];
    row.material = MenuSurface::Button;
    row.elevation = 3.0;
    row.focus_visible = true;
    row.rect.y = 65.0;
    row.rect.height = 70.0;
    let panel = &mut frame.menu_faces[0];
    panel.material = MenuSurface::Panel;
    panel.focus_visible = false;
    panel.elevation = 0.0;
    panel.rect.x = 5.0;
    panel.rect.width = 190.0;
    panel.clip = None;
    frame
}

#[test]
fn the_nearest_bevel_follows_the_light_and_the_shadow_follows_height() {
    use kit_frame::frame::MenuLight;
    let mut renderer = super::enhanced::enhanced();
    let mut frame = raised_row();
    frame.menu_faces[1].focus_visible = false;
    let [left, right] = [48.0, 158.0].map(|x| {
        frame.menu_light = Some(MenuLight {
            position: Vec2::new(x, 65.0),
            intensity: 1.0,
        });
        render_menu(&mut renderer, &frame)
    });
    for (x, near, far) in [(48, &left, &right), (158, &right, &left)] {
        let bright = at(near, x, 66);
        let dim = at(far, x, 66);
        assert!(
            bright[0] > dim[0] + 12,
            "at {x}, near {bright:?}, far {dim:?}"
        );
    }
    frame.menu_light = None;
    let [high, low] = [7.0, 1.0].map(|height| {
        frame.menu_faces[1].elevation = height;
        render_menu(&mut renderer, &frame)
    });
    let shadow = at(&high, 100, 139);
    let open = at(&low, 100, 139);
    assert!(open[2] > shadow[2] + 5, "high {shadow:?}, low {open:?}");
}

// The layout and the label stay still. Only rendered pixels distinguish
// a sunken face with a narrow rim from a raised, focused one.
#[test]
fn a_pressed_button_darkens_and_keeps_a_narrow_ring() {
    use kit_base::tokens::size;
    let mut renderer = super::enhanced::enhanced();
    for tier in [Tier::Baseline, Tier::Enhanced] {
        let mut frame = raised_row();
        frame.tier = tier;
        let [up, down] = [1.0, -1.0].map(|offset| {
            frame.menu_faces[1].elevation = size::AMETHYST_BUTTON_DEPTH + offset;
            render_menu(&mut renderer, &frame)
        });
        let blue = |pixels: &[u8], y| at(pixels, 100, y)[2];
        assert!(blue(&down, 100) + 10 < blue(&up, 100), "{tier:?} face");
        assert!(blue(&down, 61) + 8 < blue(&up, 61), "{tier:?} spill");
        assert!(blue(&down, 65) > 185, "{tier:?} ring");
    }
}

#[test]
fn menu_emission_blooms_until_covered() {
    use kit_base::paint::MenuSurface;
    let mut renderer = super::enhanced::enhanced();
    let mut frame = raised_row();
    let lit = render_menu(&mut renderer, &frame);
    let mut tuning = crate::lighting();
    tuning.enhanced.bloom.strength = 0.0;
    renderer.set_lighting(tuning);
    let dim = render_menu(&mut renderer, &frame);
    let bright = at(&lit, 100, 62);
    let dark = at(&dim, 100, 62);
    assert!(
        bright[2] > dark[2] + 8,
        "with bloom {bright:?}, without {dark:?}"
    );
    assert!(at(&dim, 100, 65)[2] > 225);
    renderer.set_lighting(crate::lighting());
    frame.menu_faces[0].material = MenuSurface::Button;
    frame.menu_faces[0].focus_visible = true;
    frame.menu_faces[0].rect.y = 79.0;
    frame.menu_faces[0].rect.height = 30.0;
    frame.menu_faces[1].material = MenuSurface::Popup;
    frame.menu_faces[1].elevation = 8.0;
    frame.menu_faces[1].focus_visible = false;
    let covered = render_menu(&mut renderer, &frame);
    frame.menu_faces[0].focus_visible = false;
    let off = render_menu(&mut renderer, &frame);
    for y in 72..90 {
        assert_near(at(&covered, 100, y), at(&off, 100, y), 1, "under the popup");
    }
}
