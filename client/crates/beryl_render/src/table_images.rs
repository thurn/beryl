//! The shipped floor textures. Each layer covers the same rectangle of the table in
//! millimetres (`table_image_uv` in `shader.wgsl`).

use kit_frame::frame::TABLE_IMAGES;

const WIDTH: u32 = 1600;
const HEIGHT: u32 = 942;

const IMAGES: [&[u8]; TABLE_IMAGES as usize] = [
    include_bytes!("../assets/tabletops/cedar-sanctuary.png"),
    include_bytes!("../assets/tabletops/ember-foundry.png"),
    include_bytes!("../assets/tabletops/tideglass-observatory.png"),
];

/// Uploads the images once per renderer, when it first draws a table that uses them.
pub(crate) fn upload(device: &wgpu::Device, queue: &wgpu::Queue) -> wgpu::TextureView {
    let layer = wgpu::Extent3d {
        width: WIDTH,
        height: HEIGHT,
        depth_or_array_layers: 1,
    };
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("table images"),
        size: wgpu::Extent3d {
            depth_or_array_layers: u32::from(TABLE_IMAGES),
            ..layer
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for (index, png) in IMAGES.into_iter().enumerate() {
        let mut rgba = image::load_from_memory_with_format(png, image::ImageFormat::Png)
            .expect("the shipped table image is a PNG")
            .into_rgba8();
        assert_eq!(rgba.dimensions(), (WIDTH, HEIGHT), "table image {index}");
        restore_overscan(&mut rgba);
        feather_edges(&mut rgba);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    z: index as u32,
                    ..Default::default()
                },
                aspect: wgpu::TextureAspect::All,
            },
            rgba.as_raw(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * WIDTH),
                rows_per_image: Some(HEIGHT),
            },
            layer,
        );
    }
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

// The source paintings were projected onto the table from a 16:9 review image. Beyond
// the resulting trapezoid, the PNGs contain rows and columns copied from that image's
// boundary. A taller or wider camera can see this padding even while sampling inside
// the PNG. Blend the usable painting into unadorned stone sampled from its own centre.
fn restore_overscan(image: &mut image::RgbaImage) {
    const TOP: u32 = 45;
    const BOTTOM: u32 = 894;
    const TOP_INSET: u32 = 55;
    const BOTTOM_INSET: u32 = 202;
    const BLEND: f32 = 36.0;

    let stone = image::imageops::crop_imm(image, 320, 210, 960, 520).to_image();
    for (y, row) in image.rows_mut().enumerate() {
        let y = y as u32;
        let down = y.clamp(TOP, BOTTOM) - TOP;
        let inset = TOP_INSET + (BOTTOM_INSET - TOP_INSET) * down / (BOTTOM - TOP);
        let vertical = y.saturating_sub(TOP).min(BOTTOM.saturating_sub(y));
        let stone_y = mirrored(y, stone.height());
        for (x, pixel) in row.enumerate() {
            let x = x as u32;
            let horizontal = x.min(WIDTH - 1 - x).saturating_sub(inset);
            let distance = vertical.min(horizontal) as f32;
            if distance >= BLEND {
                continue;
            }
            let t = distance / BLEND;
            let weight = t * t * (3.0 - 2.0 * t);
            let stone = stone.get_pixel(mirrored(x, stone.width()), stone_y);
            for (channel, base) in pixel.0[..3].iter_mut().zip(stone.0) {
                *channel = f32::from(base)
                    .mul_add(1.0 - weight, f32::from(*channel) * weight)
                    .round() as u8;
            }
        }
    }
}

// Reflect the quiet stone patch at its ends so that the fill has no tile seams.
fn mirrored(coordinate: u32, length: u32) -> u32 {
    let in_pair = coordinate % (length * 2);
    in_pair.min(length * 2 - 1 - in_pair)
}

// The table extends beyond the image. Its sampler clamps to the outermost texels, so a
// varied edge would stretch into visible stripes. Fade all four edges to one surface color.
fn feather_edges(image: &mut image::RgbaImage) {
    const FEATHER: u32 = 24;
    let (width, height) = image.dimensions();
    let count = u64::from(width) * u64::from(height);
    let mut sum = [0_u64; 3];
    for pixel in image.pixels() {
        for (total, channel) in sum.iter_mut().zip(pixel.0) {
            *total += u64::from(channel);
        }
    }
    let color = sum.map(|total| (total / count) as u8);
    for (x, y, pixel) in image.enumerate_pixels_mut() {
        let distance = x.min(y).min(width - 1 - x).min(height - 1 - y).min(FEATHER);
        for (channel, target) in pixel.0[..3].iter_mut().zip(color) {
            *channel = ((u32::from(*channel) * distance + u32::from(target) * (FEATHER - distance))
                / FEATHER) as u8;
        }
    }
}
