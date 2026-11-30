//! Generic layout checks cannot see the repeated rows or columns in a painted floor.

use image::{Rgb, RgbImage};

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
        let text = beryl_test_files::read(format!("client/crates/game_table/stories/{name}"))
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
