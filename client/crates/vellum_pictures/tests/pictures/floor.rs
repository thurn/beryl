//! Generic layout checks cannot see the repeated rows or columns in a painted floor.

use app_client::{Client, Input};
use glam::Affine3A;
use image::{DynamicImage, Rgb, RgbImage, RgbaImage};
use kit_frame::frame::{Draw, Material};
use kit_ui::input::{Input as DeviceInput, Insets, Size};
use vellum_inspect::scene::Scene;
use vellum_protocol::protocol::Side;
use vellum_render::{Limits, Renderer, Target};

use super::{Scratch, render, written};

#[test]
fn the_floor_keeps_its_texture_at_the_captured_perspective_edges() {
    let scratch = Scratch::new("floor-edges");
    for (edge, floor, tier, region) in [
        ("far", "ember", "enhanced", "280,43,193,20"),
        ("near", "ember", "enhanced", "1450,1059,235,24"),
        ("far", "cedar", "baseline", "63,42,205,15"),
    ] {
        let name = format!("ember-foundry-{edge}-edge.story");
        let text = vellum_test_files::read(format!("client/crates/game_table/stories/{name}"))
            .expect("the reported table moment");
        let story = scratch.0.join(name);
        std::fs::write(&story, text).expect("a copy of the story");
        let (path, _) = written(&render(&[
            "png",
            story.to_str().expect("a UTF-8 path"),
            "--size",
            "1728x1117",
            "--scale",
            "2",
            "--layout",
            "desktop",
            "--tier",
            tier,
            "--floor",
            floor,
            "--region",
            region,
        ]));
        let image = image::open(path).expect("the rendered edge").into_rgb8();
        let (along, across, samples) = pixel_differences(&image);
        // A smeared edge varies mostly along its boundary. A flat patch would pass the
        // ratio alone, so require visible detail across the boundary as well.
        assert!(
            across * 2 > along && across * 5 > 12 * samples,
            "{tier} {floor} {edge} edge: RGB differences across {across}, along {along}, over {samples} samples"
        );
    }
}

#[test]
fn cedar_fills_the_captured_landscape_png() {
    let scratch = Scratch::new("cedar-landscape-png");
    let story = cedar_story(&scratch);
    let (path, size) = written(&render(&[
        "png",
        story.to_str().unwrap(),
        "--seat",
        "you",
        "--layout",
        "phone",
        "--size",
        "852x393",
        "--scale",
        "3",
        "--floor",
        "cedar",
        "--at",
        "end",
    ]));
    assert_eq!(size, (2556, 1179));
    let image = image::open(path)
        .expect("the landscape capture")
        .into_rgb8();
    assert_cedar_edges(&image);
}

#[test]
fn cedar_fills_the_view_after_rotation() {
    let scratch = Scratch::new("cedar-rotation");
    let story = cedar_story(&scratch);
    let portrait = Size {
        width: 393.0,
        height: 852.0,
    };
    let portrait_safe = Insets {
        top: 59.0,
        bottom: 34.0,
        ..Insets::default()
    };
    let landscape_safe = Insets {
        left: 59.0,
        right: 59.0,
        bottom: 20.0,
        ..Insets::default()
    };
    let Scene::Recording(mut page) =
        Scene::open(story.to_str().unwrap(), Side::You, None, portrait, 3.0).expect("a capture")
    else {
        panic!("the story replays the reported game");
    };
    let now = page.now();
    let (client, _) = page.host_assets();
    let mut renderer = Renderer::headless(Limits::Default, client.data().lighting).expect("a GPU");
    let upright = render_cedar(&mut renderer, client, now, portrait, portrait_safe);
    for width in [852.0, 874.0] {
        let size = Size {
            width,
            height: 393.0,
        };
        let image = render_cedar(&mut renderer, client, now, size, landscape_safe);
        assert_cedar_edges(&image);
    }
    let upright_again = render_cedar(&mut renderer, client, now, portrait, portrait_safe);
    assert!(
        upright_again == upright,
        "rotating back restores the portrait floor"
    );
}

fn cedar_story(scratch: &Scratch) -> std::path::PathBuf {
    let name = "cedar-landscape-edge.story";
    let text = vellum_test_files::read(format!("client/crates/game_table/stories/{name}"))
        .expect("the reported table moment");
    let story = scratch.0.join(name);
    std::fs::write(&story, text).expect("a copy of the story");
    story
}

fn assert_cedar_edges(image: &RgbImage) {
    // Both the window's edges and the safe area's edges should show stone detail.
    // The original capture repeated the same outer texel across many of these columns.
    for x in [0, 59 * 3, image.width() - 59 * 3 - 64, image.width() - 64] {
        let crop = image::imageops::crop_imm(image, x, 320, 64, 240).to_image();
        let (horizontal, vertical, samples) = pixel_differences(&crop);
        assert!(
            horizontal > 2 * samples && vertical > 2 * samples,
            "width {} px at x={x}: stone detail {horizontal}, {vertical} over {samples} samples",
            image.width()
        );
    }
}

fn render_cedar(
    renderer: &mut Renderer,
    client: &mut Client,
    now: u64,
    size: Size,
    safe_area: Insets,
) -> RgbImage {
    const SCALE: f32 = 3.0;
    client.handle(Input::Device(DeviceInput::Surface {
        size,
        scale: SCALE,
        safe_area,
    }));
    let mut frame = client.frame(now).clone();
    let tabletop = frame
        .draws
        .iter()
        .position(|draw| draw.material == Material::Table as u8 && draw.params[2] < 0.0)
        .expect("the captured game draws a floor");
    frame.keep_records(|index| index == tabletop);
    // The capture does not record the random floor choice. Use Cedar Sanctuary, as shown
    // in the report. Keep its world transform and the camera from the live resize path.
    let draw = &mut frame.draws[0];
    draw.flags = Draw::tabletop_image(Affine3A::IDENTITY, 0).flags;
    draw.layer = 0;
    draw.params[3] = -1.0;
    let (width, height) = ((size.width * SCALE) as u32, (size.height * SCALE) as u32);
    let mut target = Target::offscreen(renderer, width, height);
    renderer.render(&frame, &mut target);
    let pixels = RgbaImage::from_raw(width, height, renderer.read(&target)).expect("floor pixels");
    DynamicImage::ImageRgba8(pixels).into_rgb8()
}

/// Four physical pixels span about two source texels in these cropped perspective views.
fn pixel_differences(image: &RgbImage) -> (u32, u32, u32) {
    let mut horizontal = 0;
    let mut vertical = 0;
    let mut samples = 0;
    for y in (0..image.height() - 4).step_by(3) {
        for x in (0..image.width() - 4).step_by(3) {
            let pixel = *image.get_pixel(x, y);
            horizontal += difference(pixel, *image.get_pixel(x + 4, y));
            vertical += difference(pixel, *image.get_pixel(x, y + 4));
            samples += 1;
        }
    }
    (horizontal, vertical, samples)
}

fn difference(a: Rgb<u8>, b: Rgb<u8>) -> u32 {
    a.0.into_iter()
        .zip(b.0)
        .map(|(a, b)| u32::from(a.abs_diff(b)))
        .sum()
}
