use super::{Hybrid, ManaCost, mana};

#[test]
fn mana_reads_scryfall_notation() {
    const DRAIN: ManaCost = mana("{1}{U}{U}");
    assert_eq!(DRAIN, ManaCost::new(1, [0, 2, 0, 0, 0, 0]));
    assert_eq!(mana(""), ManaCost::NONE);
    assert_eq!(mana("{0}"), ManaCost::NONE);
    assert_eq!(mana("{12}"), ManaCost::generic(12));
    assert_eq!(mana("{X}"), ManaCost::X);
    assert_eq!(
        mana("{X}{X}{2}{W}{B}{R}{G}{C}"),
        ManaCost {
            generic: 2,
            symbols: [1, 0, 1, 1, 1, 1],
            x: 2,
            hybrid: Hybrid::NONE,
        }
    );
}

#[test]
fn mana_reads_hybrid_symbols() {
    let lurrus = mana("{1}{W/B}{W/B}");
    let wb = Hybrid::pair(0b00101).expect("W/B");
    assert_eq!(lurrus.hybrid.count(wb), 2);
    assert_eq!(lurrus.hybrid.total(), 2);
    assert_eq!(lurrus.mana_value(), 3);
    assert_eq!(lurrus.total(0), 3);
    assert_eq!(lurrus.color_bits(), 0b00101);
    assert_eq!(mana("{B/W}"), mana("{W/B}"));
    let leyline = mana("{G/W}{G/U}{B/G}{R/G}");
    assert_eq!(leyline.hybrid.pairs().count(), 4);
    assert_eq!(leyline.color_bits(), 0b11111);
    assert_eq!(lurrus.plus(lurrus).hybrid.count(wb), 4);
    assert_eq!(
        format!("{lurrus:?}"),
        "ManaCost { generic: 1, symbols: [0, 0, 0, 0, 0, 0], x: 0, hybrid: Hybrid { W/B: 2 } }"
    );
    assert_eq!(
        format!("{:?}", mana("{U}")),
        "ManaCost { generic: 0, symbols: [0, 1, 0, 0, 0, 0], x: 0 }"
    );
}

#[test]
#[should_panic(expected = "a mana symbol a cost cannot hold")]
fn mana_refuses_monocolored_hybrid() {
    mana("{2/W}");
}

/// A Phyrexian symbol is a symbol of its color, counted as Phyrexian: Dismember's
/// {1}{B/P}{B/P} has mana value 3 and is black, and a cost of no Phyrexian symbol is the
/// cost it was.
#[test]
fn mana_reads_phyrexian_symbols() {
    let dismember = mana("{1}{B/P}{B/P}");
    assert_eq!(dismember.symbols, [0, 0, 2, 0, 0, 0]);
    assert_eq!(dismember.phyrexian(), 2);
    assert_eq!(dismember.phyrexian_color(), Some(2));
    assert_eq!(dismember.mana_value(), 3);
    assert_eq!(dismember.color_bits(), 0b00100);
    assert!(!dismember.hybrid.has_pairs());
    assert_ne!(dismember, mana("{1}{B}{B}"));
    assert_eq!(dismember.paying_life(1), mana("{1}{B}"));
    assert_eq!(dismember.paying_life(0), mana("{1}{B}{B}"));
    assert_eq!(dismember.paying_life(2), mana("{1}"));
    let watchers = mana("{2}{U}{U/P}");
    assert_eq!((watchers.symbols[1], watchers.phyrexian()), (2, 1));
    assert_eq!(mana("{1}{B}{B}").phyrexian(), 0);
    assert_eq!(
        format!("{dismember:?}"),
        "ManaCost { generic: 1, symbols: [0, 0, 2, 0, 0, 0], x: 0, phyrexian: 2 }"
    );
    assert_eq!(dismember.plus(mana("{1}")).phyrexian(), 2);
    assert_eq!(mana("{1}").plus(dismember).phyrexian(), 2);
}

/// A cost of no Phyrexian symbol hashes as it did before costs held them.
#[test]
fn a_cost_of_no_phyrexian_symbol_hashes_as_before() {
    use std::hash::{Hash, Hasher};
    fn hash(value: impl Hash) -> u64 {
        let mut h = std::collections::hash_map::DefaultHasher::new();
        value.hash(&mut h);
        h.finish()
    }
    let drain = mana("{1}{U}{U}");
    assert_eq!(hash(drain), hash((drain.generic, drain.symbols, drain.x)));
    let lurrus = mana("{1}{W/B}{W/B}");
    assert_eq!(
        hash(lurrus),
        hash((lurrus.generic, lurrus.symbols, lurrus.x, lurrus.hybrid))
    );
    assert_ne!(hash(mana("{B/P}")), hash(mana("{B}")));
}

#[test]
#[should_panic(expected = "Phyrexian symbols of one color")]
fn mana_refuses_phyrexian_symbols_of_two_colors() {
    mana("{W/P}{U/P}");
}

#[test]
#[should_panic(expected = "Phyrexian symbols of one color")]
fn mana_refuses_phyrexian_with_another_color() {
    mana("{1}{G}{U/P}");
}

#[test]
#[should_panic(expected = "a mana symbol a cost cannot hold")]
fn mana_refuses_hybrid_phyrexian() {
    mana("{G/U/P}");
}

#[test]
#[should_panic(expected = "a mana symbol a cost cannot hold")]
fn mana_refuses_snow() {
    mana("{S}");
}

#[test]
#[should_panic(expected = "a mana symbol closes with a brace")]
fn mana_refuses_an_open_symbol() {
    mana("{1}{U");
}
