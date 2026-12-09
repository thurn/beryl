//! Run-time script font registration across the flat layer, glyph worker, card frames, and
//! headless rendering.

use std::fs;
use std::sync::mpsc;

use app_client::{Client, Config};
use glam::camera::rh::{proj::directx, view::look_at_mat4};
use glam::{Affine3A, Mat4, Vec2, Vec3};
use kit_base::atlas::{AssetReady, FaceSize, GlyphKey, Tier};
use kit_base::geometry::plane::ScreenPlane;
use kit_base::geometry::{Insets, Size, Window};
use kit_base::tokens::type_style;
use kit_frame::frame::{Frame, FrameBuilder};
use kit_text::text::fonts::ALL;
use kit_ui::element::{column, text};
use kit_ui::layout::Layer;
use vellum_assets::glyphs::{GlyphWorker, IconSet};
use vellum_assets::{FaceText, MatchFace, register_font};
use vellum_host::{Assets, ImageOrigin, Scans};
use vellum_render::{Limits, Renderer, Target};

const SCRIPT: &[u8] = include_bytes!("../../../kit_text/tests/fonts/TestScript.ttf");
const JAPANESE: &str = "\u{3042}";

fn window() -> Window {
    Window {
        size: Size {
            width: 200.0,
            height: 200.0,
        },
        scale: 1.0,
        safe_area: Insets::default(),
        ..Window::default()
    }
}

fn render_layer(
    layer: &mut Layer,
    worker: &GlyphWorker,
    pages: &mpsc::Receiver<vellum_assets::Prepared>,
    renderer: &mut Renderer,
    glyph_keys: Vec<GlyphKey>,
) -> (Vec<u8>, Vec<GlyphKey>) {
    worker.request(glyph_keys);
    worker.flush();
    let mut delivered = Vec::new();
    for prepared in pages.try_iter() {
        assert!(renderer.upload_page(&prepared));
        if let AssetReady::Glyphs { page, glyphs } = prepared.ready {
            for cell in &glyphs {
                delivered.push(cell.key);
            }
            layer.glyphs_mut().add(page, &glyphs);
        }
    }
    let camera: Mat4 = directx::orthographic(-100.0, 100.0, -100.0, 100.0, 0.0, 2000.0)
        * look_at_mat4(Vec3::new(0.0, 0.0, 1000.0), Vec3::ZERO, Vec3::Y);
    let plane = ScreenPlane::new(Affine3A::IDENTITY, window(), 100.0, 10.0);
    let mut frame = Frame::with_capacity(64, 256, 256);
    let mut builder = FrameBuilder::new(&mut frame, Tier::Baseline, Vec2::ONE);
    builder.camera(camera);
    layer.write(&mut builder, &plane, true);
    let frame = builder.finish();
    let mut target = Target::offscreen(renderer, 200, 200);
    renderer.render(frame, &mut target);
    (renderer.read(&target), delivered)
}

#[test]
fn runtime_font_registration_relays_out_and_renders_japanese_glyphs() {
    let mut renderer = Renderer::headless(Limits::Default, crate::test_data::data().lighting)
        .expect("headless renderer");
    let (out, pages) = mpsc::channel();
    let worker = GlyphWorker::spawn(out, || {}, || {}, IconSet::default());

    let mut layer = Layer::new();
    layer.resize(window());
    layer.show(Some(
        column().child(text(JAPANESE).style(type_style::TITLE)),
    ));

    let before_keys: Vec<GlyphKey> = layer.glyphs_mut().drain_wanted().collect();
    assert_eq!(before_keys.len(), 1);
    assert_eq!(
        before_keys[0].glyph, 0,
        "before registration, U+3042 shapes as the missing-glyph box"
    );
    let (pixels_before, _) = render_layer(&mut layer, &worker, &pages, &mut renderer, before_keys);

    let index = layer
        .register_font(SCRIPT.to_vec())
        .expect("registering test Japanese font succeeds");
    assert_eq!(index, u8::try_from(ALL.len()).unwrap());
    worker.register_font(index, SCRIPT.to_vec());

    // Without calling `layer.show` again, `register_font` cleared cached shaping and re-laid out
    // the visible text, so the wanted glyphs now come from the newly registered font.
    let after_keys: Vec<GlyphKey> = layer.glyphs_mut().drain_wanted().collect();
    assert!(
        after_keys
            .iter()
            .any(|key| key.font == index && key.glyph != 0),
        "expected a non-missing glyph from registered font {index}, got {after_keys:?}"
    );
    let (pixels_after, delivered) =
        render_layer(&mut layer, &worker, &pages, &mut renderer, after_keys);
    assert!(
        delivered
            .iter()
            .any(|key| key.font == index && key.glyph != 0),
        "glyph worker should deliver a cell for registered font {index}: {delivered:?}"
    );
    assert_ne!(
        pixels_before, pixels_after,
        "headless render should change once the registered font draws the Japanese glyph"
    );
}

#[test]
fn assets_loads_ttf_and_otf_fonts_from_directory_and_card_frames_use_them() {
    let dir = std::env::temp_dir().join(format!("vellum-fonts-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("create temp font dir");
    fs::write(dir.join("NotoSansJP-VF.ttf"), SCRIPT).expect("write valid font with wrong digest");
    let scans = Scans::in_dir(&dir);
    let mut assets = Assets::start(&scans, ImageOrigin::Nowhere.origins(), || {});
    let mut client = Client::new(crate::test_data::data(), Config::LARGEST);
    assets.register_fonts_from_dir(&mut client, &dir);
    assert_eq!(
        assets.register_font(&mut client, SCRIPT.to_vec()),
        Ok(ALL.len() as u8)
    );

    fs::write(dir.join("01-sample.ttf"), SCRIPT).expect("write ttf");
    fs::write(dir.join("02-sample.otf"), SCRIPT).expect("write otf");
    fs::write(dir.join("README.txt"), b"ignored").expect("write ignored file");

    assets.register_fonts_from_dir(&mut client, &dir);
    assert_eq!(
        assets.register_font(&mut client, SCRIPT.to_vec()),
        Ok(ALL.len() as u8 + 3)
    );

    // Card-frame typesetter also renders the registered script font without panicking.
    let index = register_font(SCRIPT.to_vec()).expect("card frame registers font");
    assert!(usize::from(index) >= ALL.len());
    let face = MatchFace::from_image(
        "",
        JAPANESE.to_owned(),
        vec!["U".to_owned()],
        FaceText {
            mana_cost: Some("{U}".to_owned()),
            type_line: JAPANESE.to_owned(),
            rules: Some(JAPANESE.to_owned()),
            power: None,
            toughness: None,
            loyalty: None,
            token: false,
        },
        None,
        false,
    );
    let pixels = vellum_assets::frame(&face, FaceSize::Full);
    assert!(!pixels.is_empty());

    let _ = fs::remove_dir_all(&dir);
}
