//! The colourblind palette keeps apart each pair of colours that tells two states apart, for
//! people with protanopia, deuteranopia or tritanopia. The default palette is Arena's look and
//! is not tested.

use kit_base::palette::Palette;
use kit_base::tokens::badge;

/// The least CIE76 distance (Euclidean distance in CIELAB) that two colours must keep under every
/// simulated deficiency. About 2.3 is one just-noticeable difference; 25 is clearly different at
/// a glance, which a thin outline or arrow over a busy card needs.
const MIN_DISTANCE: f32 = 25.0;

/// Machado, Oliveira and Fernandes 2009, "A Physiologically-based Model for Simulation of Color
/// Vision Deficiency", table 1 at severity 1.0. Each applies to linear RGB.
const DEFICIENCIES: [(&str, [[f32; 3]; 3]); 3] = [
    (
        "protanopia",
        [
            [0.152_286, 1.052_583, -0.204_868],
            [0.114_503, 0.786_281, 0.099_216],
            [-0.003_882, -0.048_116, 1.051_998],
        ],
    ),
    (
        "deuteranopia",
        [
            [0.367_322, 0.860_646, -0.227_968],
            [0.280_085, 0.672_501, 0.047_413],
            [-0.011_820, 0.042_940, 0.968_881],
        ],
    ),
    (
        "tritanopia",
        [
            [1.255_528, -0.076_749, -0.178_779],
            [-0.078_411, 0.930_809, 0.147_602],
            [0.004_733, 0.691_367, 0.303_900],
        ],
    ),
];

fn to_linear(channel: u8) -> f32 {
    let c = f32::from(channel) / 255.0;
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

/// The colour as CIELAB (D65) after the deficiency's matrix, or unchanged for `None`.
fn lab(rgba: [u8; 4], matrix: Option<&[[f32; 3]; 3]>) -> [f32; 3] {
    let lin = [to_linear(rgba[0]), to_linear(rgba[1]), to_linear(rgba[2])];
    let lin = match matrix {
        Some(m) => {
            m.map(|row| (row[0] * lin[0] + row[1] * lin[1] + row[2] * lin[2]).clamp(0.0, 1.0))
        }
        None => lin,
    };
    let x = 0.412_456_4 * lin[0] + 0.357_576_1 * lin[1] + 0.180_437_5 * lin[2];
    let y = 0.212_672_9 * lin[0] + 0.715_152_2 * lin[1] + 0.072_175_0 * lin[2];
    let z = 0.019_333_9 * lin[0] + 0.119_192_0 * lin[1] + 0.950_304_1 * lin[2];
    let f = |t: f32| {
        if t > 216.0 / 24389.0 {
            t.cbrt()
        } else {
            (24389.0 / 27.0 * t + 16.0) / 116.0
        }
    };
    let (fx, fy, fz) = (f(x / 0.950_47), f(y), f(z / 1.088_83));
    [116.0 * fy - 16.0, 500.0 * (fx - fy), 200.0 * (fy - fz)]
}

fn distance(a: [u8; 4], b: [u8; 4], matrix: &[[f32; 3]; 3]) -> f32 {
    let (a, b) = (lab(a, Some(matrix)), lab(b, Some(matrix)));
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)).sqrt()
}

#[test]
fn colourblind_pairs_stay_distinguishable() {
    let p = Palette::COLOURBLIND;
    // What an outline or arrow is drawn over: the tabletop in the middle, at the sides and in
    // the corners (`tabletop` in `data/design-tokens.json`), and the near-black border of a
    // card frame, where an outline sits against the card.
    let backgrounds: [(&str, [u8; 4]); 4] = [
        ("table middle", [0x83, 0x70, 0x69, 0xff]),
        ("table side", [0x49, 0x3f, 0x3b, 0xff]),
        ("table corner", [0x1b, 0x18, 0x18, 0xff]),
        ("card border", badge::PLAQUE_BORDER),
    ];
    // The colours that mean a state. What may attack and what may be played share
    // `mark_eligible`; what was chosen to attack is `mark_selected`.
    let states: [(&str, [u8; 4]); 6] = [
        ("own arrow", p.friendly_target),
        ("opposing arrow", p.hostile_target),
        ("own target mark", p.mark_friendly_target),
        ("opposing target mark", p.mark_hostile_target),
        ("playable or attacker outline", p.mark_eligible),
        ("chosen attacker outline", p.mark_selected),
    ];
    let mut pairs: Vec<(String, [u8; 4], [u8; 4])> = Vec::new();
    pairs.push((
        "own arrow vs opposing arrow".into(),
        states[0].1,
        states[1].1,
    ));
    for (i, a) in states[2..].iter().enumerate() {
        for b in &states[2 + i + 1..] {
            pairs.push((format!("{} vs {}", a.0, b.0), a.1, b.1));
        }
    }
    for (name, colour) in states {
        for (bg_name, bg) in backgrounds {
            pairs.push((format!("{name} vs {bg_name}"), colour, bg));
        }
    }
    let mut failures = Vec::new();
    for (name, a, b) in &pairs {
        let (worst, which) = DEFICIENCIES
            .iter()
            .map(|(d, m)| (distance(*a, *b, m), *d))
            .fold((f32::MAX, ""), |w, c| if c.0 < w.0 { c } else { w });
        println!("{name}: worst {worst:.1} under {which}");
        if worst < MIN_DISTANCE {
            failures.push(format!("{name}: {worst:.1} under {which}"));
        }
    }
    assert!(
        failures.is_empty(),
        "pairs closer than {MIN_DISTANCE} in CIE76 under simulated deficiencies:\n{}",
        failures.join("\n")
    );
}
