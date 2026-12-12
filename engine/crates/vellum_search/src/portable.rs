//! `exp` and `ln` that give the same bits on every platform.
//!
//! `f64::exp` and `f64::ln` call the platform's C math library, and Apple's and glibc's
//! differ in the last bit for some inputs. A search that draws a rollout move from softmax
//! weights, or compares UCT bounds, can then take a different branch on macOS than on
//! Linux from the same seed, and play a different move. These use only IEEE 754 addition,
//! multiplication and division, which round the same everywhere, so a fixed seed gives
//! the same search on every machine. `engine/clippy.toml` forbids the platform versions in
//! this crate.
//!
//! Both follow FreeBSD's `e_exp.c` and `e_log.c` (from Sun's fdlibm, also used by musl),
//! with an error below 1 ulp.

const LN2_HI: f64 = 6.931_471_803_691_238e-1;
const LN2_LO: f64 = 1.908_214_929_270_587_7e-10;

/// `e` to the power `x`.
#[must_use]
pub fn exp(x: f64) -> f64 {
    const P1: f64 = 1.666_666_666_666_660_2e-1;
    const P2: f64 = -2.777_777_777_701_559_3e-3;
    const P3: f64 = 6.613_756_321_437_934e-5;
    const P4: f64 = -1.653_390_220_546_525_2e-6;
    const P5: f64 = 4.138_136_797_057_238_5e-8;
    if x.is_nan() {
        return x;
    }
    if x > 709.782_712_893_384 {
        return f64::INFINITY;
    }
    if x < -745.133_219_101_941_1 {
        return 0.0;
    }
    let abs = x.abs();
    // Below 2^-28, e^x rounds to 1 + x.
    if abs < f64::from_bits(0x3e30_0000_0000_0000) {
        return 1.0 + x;
    }
    // Reduce x to r = x - k ln 2 with |r| <= ln 2 / 2, carrying ln 2 in two parts so that
    // the product k ln 2 loses nothing.
    let (k, hi, lo) = if abs > 0.5 * std::f64::consts::LN_2 {
        let k = (std::f64::consts::LOG2_E * x + 0.5f64.copysign(x)) as i32;
        let kf = f64::from(k);
        (k, x - kf * LN2_HI, kf * LN2_LO)
    } else {
        (0, x, 0.0)
    };
    let r = hi - lo;
    let rr = r * r;
    let c = r - rr * (P1 + rr * (P2 + rr * (P3 + rr * (P4 + rr * P5))));
    let y = 1.0 + (r * c / (2.0 - c) - lo + hi);
    scale(y, k)
}

/// The natural logarithm of `x`.
#[must_use]
pub fn ln(x: f64) -> f64 {
    const LG1: f64 = 6.666_666_666_666_735e-1;
    const LG2: f64 = 3.999_999_999_940_942e-1;
    const LG3: f64 = 2.857_142_874_366_239e-1;
    const LG4: f64 = 2.222_219_843_214_978_4e-1;
    const LG5: f64 = 1.818_357_216_161_805e-1;
    const LG6: f64 = 1.531_383_769_920_937_3e-1;
    const LG7: f64 = 1.479_819_860_511_658_6e-1;
    if x.is_nan() || x < 0.0 {
        return f64::NAN;
    }
    if x == 0.0 {
        return f64::NEG_INFINITY;
    }
    if x == f64::INFINITY {
        return x;
    }
    // Write x as 2^k * m with m in [sqrt(2)/2, sqrt(2)), scaling a subnormal up first.
    let mut k = 0;
    let mut bits = x.to_bits();
    if bits < 1 << 52 {
        k -= 54;
        bits = (x * f64::from_bits(0x4350_0000_0000_0000)).to_bits();
    }
    let mut hx = (bits >> 32) as u32;
    hx += 0x3ff0_0000 - 0x3fe6_a09e;
    k += (hx >> 20) as i32 - 0x3ff;
    hx = (hx & 0x000f_ffff) + 0x3fe6_a09e;
    let m = f64::from_bits(u64::from(hx) << 32 | (bits & 0xffff_ffff));
    // ln(m) = ln(1 + f) = 2s + s * R(s^2), with s = f / (2 + f).
    let f = m - 1.0;
    let hfsq = 0.5 * f * f;
    let s = f / (2.0 + f);
    let z = s * s;
    let w = z * z;
    let t1 = w * (LG2 + w * (LG4 + w * LG6));
    let t2 = z * (LG1 + w * (LG3 + w * (LG5 + w * LG7)));
    let dk = f64::from(k);
    s * (hfsq + t2 + t1) + dk * LN2_LO - hfsq + f + dk * LN2_HI
}

/// `y * 2^n`, exactly unless the result is subnormal.
fn scale(mut y: f64, mut n: i32) -> f64 {
    let pow = |n: i32| f64::from_bits(((0x3ff + n) as u64) << 52);
    if n > 1023 {
        y *= pow(1023);
        n = (n - 1023).min(1023);
    } else if n < -1022 {
        // Two steps, so that the rounding into a subnormal happens once, at the end.
        y *= pow(-1022) * pow(53);
        n = (n + 1022 - 53).max(-1022);
    }
    y * pow(n)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ulps(a: f64, b: f64) -> u64 {
        a.to_bits().abs_diff(b.to_bits())
    }

    /// Pinned bits, the same on every platform. A change here changes every seeded search.
    #[test]
    fn pinned_values() {
        assert_eq!(exp(-0.3).to_bits(), 0x3fe7_b4c8_69c3_7c05, "{}", exp(-0.3));
        assert_eq!(
            exp(-12.5).to_bits(),
            0x3ecf_42ed_3f68_e690,
            "{}",
            exp(-12.5)
        );
        assert_eq!(ln(7.0).to_bits(), 0x3fff_2272_ae32_5a57, "{}", ln(7.0));
        assert_eq!(
            ln(300_001.0).to_bits(),
            0x4029_391b_e9d1_5c09,
            "{}",
            ln(300_001.0)
        );
    }

    #[test]
    #[expect(
        clippy::disallowed_methods,
        reason = "compares with the platform library"
    )]
    fn within_one_ulp_of_the_platform() {
        let mut x = -746.0;
        while x < 710.0 {
            assert!(ulps(exp(x), x.exp()) <= 1, "exp({x})");
            x += 0.013_7;
        }
        for i in 1..200_000u32 {
            let x = f64::from(i);
            assert!(ulps(ln(x), x.ln()) <= 1, "ln({x})");
            let y = x / 199_999.0;
            assert!(ulps(ln(y), y.ln()) <= 1, "ln({y})");
        }
        assert_eq!(exp(0.0).to_bits(), 1.0f64.to_bits());
        assert_eq!(exp(f64::NEG_INFINITY).to_bits(), 0);
        assert_eq!(ln(1.0).to_bits(), 0);
        assert_eq!(ln(0.0).to_bits(), f64::NEG_INFINITY.to_bits());
        assert!(ln(-1.0).is_nan() && exp(f64::NAN).is_nan());
        assert!(ulps(ln(f64::MIN_POSITIVE / 8.0), (f64::MIN_POSITIVE / 8.0).ln()) <= 1);
        assert!(ulps(exp(-740.0), (-740.0f64).exp()) <= 1);
    }
}
