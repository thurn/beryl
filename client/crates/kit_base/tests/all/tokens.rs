//! The design tokens the build script writes from `data/design-tokens.json`, against the CSS
//! values the web interface draws with.

use kit_base::paint::Shadow;
use kit_base::palette::Palette;
use kit_base::tokens::{color, shadow, size, space, type_style};
use kit_base::typography::fonts::Font;

#[test]
fn colors_are_the_css_values() {
    // `--surface: #211f1c`.
    assert_eq!(color::SURFACE, [0x21, 0x1f, 0x1c, 0xff]);
    // `--text-faint: rgb(242 236 225 / 38%)`, the alpha rounded from 96.9.
    assert_eq!(color::TEXT_FAINT, [242, 236, 225, 97]);
    // `--playable: rgb(var(--playable-rgb))`, with `--playable-rgb: 74 222 108`.
    assert_eq!(color::PLAYABLE, [74, 222, 108, 0xff]);
    // The flat layer's panel: `--surface` with the alpha `flat.color.PANEL` gives it.
    assert_eq!(color::PANEL, [0x21, 0x1f, 0x1c, 0xe0]);
    // The flat layer's button: `--surface-raised`.
    assert_eq!(color::BUTTON, color::SURFACE_RAISED);
}

#[test]
fn flat_values_follow_the_tokens_they_name() {
    // `--button-font: 24px`.
    exactly(type_style::BUTTON.size, 24.0);
    assert_eq!(type_style::BUTTON.font, Font::Serif);
    assert_eq!(type_style::BUTTON.weight, 700);
    // `--button-gap: 10px` and `--button-height: 48px`.
    exactly(space::M, 10.0);
    exactly(size::BUTTON_HEIGHT, 48.0);
    assert!(type_style::ALL.contains(&type_style::TITLE));
}

#[test]
fn shadows_are_the_css_lists() {
    // `.tip`: `0 3px 8px rgb(0 0 0 / 50%)`, the alpha rounded from 127.5.
    assert_eq!(shadow::TIP, [Shadow::new(0.0, 3.0, 8.0, [0, 0, 0, 128])]);
    // `flat.shadow.LIFTED` names `--shadow-lifted`: two layers.
    assert_eq!(shadow::LIFTED.len(), 2);
    // An inset ring: `inset 0 0 0 1px rgb(214 192 150 / 16%)`.
    assert_eq!(
        shadow::ICON_BUTTON[0],
        Shadow::new(0.0, 0.0, 0.0, [214, 192, 150, 41])
            .spread(1.0)
            .inset()
    );
}

/// Asserts that `a` is exactly `b`: a token's pixels are written as they are, not computed.
fn exactly(a: f32, b: f32) {
    assert_eq!(a.to_bits(), b.to_bits(), "{a} is not {b}");
}

/// The default palette holds the state colours the client drew before they moved into a palette,
/// so a player with Colourblind indicators off sees no change.
#[test]
fn default_palette_keeps_the_state_colours() {
    let palette = Palette::DEFAULT;
    assert_eq!(palette.aim_line, [20, 194, 255, 255]);
    assert_eq!(palette.friendly_target, [20, 235, 128, 255]);
    assert_eq!(palette.hostile_target, [255, 43, 26, 255]);
    assert_eq!(palette.attack_line, [235, 58, 78, 255]);
    assert_eq!(palette.block_line, [255, 168, 26, 255]);
    assert_eq!(palette.source_line, [136, 208, 192, 255]);
    assert_eq!(palette.aim_line_core, [220, 252, 255, 255]);
    assert_eq!(palette.friendly_target_core, [219, 255, 230, 255]);
    assert_eq!(palette.hostile_target_core, [255, 219, 179, 255]);
    assert_eq!(palette.attack_line_core, [255, 224, 230, 255]);
    assert_eq!(palette.block_line_core, [255, 247, 204, 255]);
    assert_eq!(palette.source_line_core, [224, 248, 242, 255]);
    assert_eq!(palette.mark_eligible, [51, 220, 254, 255]);
    assert_eq!(palette.mark_hover, [90, 175, 255, 255]);
    assert_eq!(palette.mark_selected, [255, 205, 96, 255]);
    assert_eq!(palette.mark_suggested, color::EMBER);
    assert_eq!(palette.mark_paying, [243, 234, 215, 255]);
    assert_eq!(palette.mark_friendly_target, [116, 240, 136, 255]);
    assert_eq!(palette.mark_hostile_target, [255, 92, 74, 255]);
    assert_eq!(Palette::of(false), &Palette::DEFAULT);
}

/// The colourblind palette changes only the colours that told a friendly target from a hostile
/// one, and none of its target colours is the eligible cyan, the outline of a card you can play.
#[test]
fn colourblind_palette_swaps_only_the_target_colours() {
    let palette = Palette::of(true);
    assert_eq!(palette, &Palette::COLOURBLIND);
    let targets = [
        palette.friendly_target,
        palette.hostile_target,
        palette.mark_friendly_target,
        palette.mark_hostile_target,
    ];
    let defaults = [
        Palette::DEFAULT.friendly_target,
        Palette::DEFAULT.hostile_target,
        Palette::DEFAULT.mark_friendly_target,
        Palette::DEFAULT.mark_hostile_target,
    ];
    for (colour, default) in targets.into_iter().zip(defaults) {
        assert_ne!(colour, default);
        assert_ne!(colour, palette.mark_eligible);
    }
    assert_eq!(
        Palette {
            friendly_target: Palette::DEFAULT.friendly_target,
            hostile_target: Palette::DEFAULT.hostile_target,
            friendly_target_core: Palette::DEFAULT.friendly_target_core,
            hostile_target_core: Palette::DEFAULT.hostile_target_core,
            mark_friendly_target: Palette::DEFAULT.mark_friendly_target,
            mark_hostile_target: Palette::DEFAULT.mark_hostile_target,
            ..*palette
        },
        Palette::DEFAULT
    );
}
