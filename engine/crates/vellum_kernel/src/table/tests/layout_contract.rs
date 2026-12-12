//! The shared kernel layout: the numbers that tickets working in parallel each take one of,
//! the bits each store keeps them in, and the sizes that must not grow. A new capability,
//! event kind, casting kind, memo, mark or flag takes the next free number and adds its line
//! here.

use std::hash::{Hash, Hasher};

use vellum_card::{
    CastingKind, CastingKinds, Castings, Keywords, PermitStatus, PlayerDesignation, PlayerRules,
};

use crate::effects::Permission;
use crate::event::{Event, EventKind};
use crate::ids::{LargeSlot, Seat, Slot, SlotId};
use crate::layout::{Large, Layout, Small};
use crate::memos::{Link, Memo, ObjectMarks, Remembered};
use crate::player_marks::{DayNight, PlayerMarks};
use crate::stack::TriggerInfo;
use crate::state::State;
use crate::table::{Capabilities, Capability};
use crate::trackers::TurnFlag;

/// The discriminant a derived `Hash` writes first: an enum's variant number.
fn variant(value: &impl Hash) -> isize {
    let bytes: [u8; size_of::<isize>()] = hashed(value)[..size_of::<isize>()]
        .try_into()
        .expect("a discriminant");
    isize::from_ne_bytes(bytes)
}

#[test]
fn layout_contract() {
    numbers();
    event_numbers();
    store_bits();
    casting_values();
    assert_eq!(size_of::<PlayerMarks>(), 8);
    assert_eq!(size_of::<CastingKinds>(), 2);
    assert!(size_of::<Remembered<Small>>() <= 4);
    assert_eq!(size_of::<Event<Small>>(), 56);
    assert_eq!(size_of::<TriggerInfo<Small>>(), 6);
    assert_eq!(size_of::<State<Small>>(), 20_640);
    seats();
}

/// How many players each layout seats, and where each seat's deck sits among its slots.
fn seats() {
    assert_eq!(Seat::MAX, 6);
    assert_eq!(
        (Slot::PLAYERS, Slot::DECK_SLOTS, Slot::COUNT),
        (2, 100, 255)
    );
    assert_eq!(
        (LargeSlot::PLAYERS, LargeSlot::DECK_SLOTS, LargeSlot::COUNT),
        (6, 256, 2048)
    );
    assert_eq!(LargeSlot::POOL, 1536);
    assert_eq!(size_of::<<Small as Layout>::Seating>(), 0);
    assert_eq!(size_of::<<Large as Layout>::PerPlayer<u8>>(), Seat::MAX);
    assert_eq!(size_of::<PlayerMarks<Large>>(), 40);
}

/// The capabilities, event kinds, casting kinds and memo variants, by number. The event
/// variants are [`event_numbers`].
fn numbers() {
    let capabilities = [
        (Capability::SkipsUntap, 106),
        (Capability::CounterReplacements, 107),
        (Capability::DamageKeywords, 108),
        (Capability::StackStatics, 109),
        (Capability::Splice, 110),
        (Capability::Echo, 111),
        (Capability::DealtDamageThisTurn, 112),
        (Capability::AttackChoices, 113),
        (Capability::DayNight, 114),
        (Capability::Battles, 115),
        (Capability::Speed, 116),
        (Capability::CounterAnnihilation, 117),
        (Capability::LibraryTop, 118),
    ];
    for (capability, bit) in capabilities {
        assert_eq!(capability as u32, bit, "{capability:?}");
    }
    assert!((Capability::LibraryTop as u32) < Capabilities::BITS);

    let kinds = [
        (EventKind::Blocked, 22),
        (EventKind::CountersRemoved, 23),
        (EventKind::DealtDamage, 24),
        (EventKind::Tapped, 25),
        (EventKind::Untapped, 26),
        (EventKind::LifeGained, 27),
        (EventKind::LifeLost, 28),
        (EventKind::Sacrificed, 29),
        (EventKind::Cycled, 30),
        (EventKind::CountersPut, 31),
        (EventKind::Crime, 32),
        (EventKind::SpellCopied, 33),
        (EventKind::Transformed, 34),
        (EventKind::RingTempted, 35),
    ];
    for (kind, bit) in kinds {
        assert_eq!(kind as u8, bit, "{kind:?}");
    }

    // Casting kinds: their places in the list, the first byte's alternative codes and the
    // second byte's bits.
    let casting = [
        (CastingKind::Madness, 14),
        (CastingKind::Blitz, 15),
        (CastingKind::Foretell, 16),
        (CastingKind::Bargain, 17),
        (CastingKind::Gift, 18),
    ];
    for (kind, index) in casting {
        assert_eq!(kind.index(), index, "{kind:?}");
        assert_eq!(CastingKinds::NONE.with(kind).bits(), 1 << index, "{kind:?}");
    }
    let code = |kind| CastingKinds::NONE.with(kind).packed() >> 3;
    assert_eq!(code(CastingKind::Flashback), 10);
    assert_eq!(code(CastingKind::Madness), 11);
    assert_eq!(code(CastingKind::Blitz), 12);
    assert_eq!(code(CastingKind::Foretell), 13);
    assert_eq!(CastingKinds::NONE.with(CastingKind::Bargain).packed(), 0);
    assert_eq!(CastingKinds::NONE.with(CastingKind::Gift).packed(), 0);

    // Memo variants, in the order their hashes number them.
    let link: Link<Small> = Link::to(crate::object::ObjectRef::default());
    let memos = [
        (Memo::AbilityUsedThisTurn(0), 29),
        (Memo::Marks(ObjectMarks::SKIPS_NEXT_UNTAP), 30),
        (Memo::PairedWith(link), 31),
        (Memo::RingBearer(Seat::P0), 32),
        (Memo::Protector(Seat::P0), 33),
        (Memo::Manifested, 34),
        (Memo::CastFrom(vellum_card::Zone::Hand), 35),
        (Memo::Spliced(crate::ids::CardIx::default()), 36),
        (Memo::Kicked(1), 37),
        (Memo::Devoured(1), 38),
        (Memo::GiftTo(Seat::P1), 39),
        (Memo::AbilityUsedOnce(0), 40),
        (Memo::EmergeWith(link), 41),
    ];
    for (memo, number) in memos {
        assert_eq!(variant(&memo), number, "{memo:?}");
    }
}

/// The event variants, in the order their hashes number them.
fn event_numbers() {
    let object = crate::object::ObjectRef::default();
    let events: [(Event<Small>, isize); 4] = [
        (
            Event::Cycled {
                player: Seat::P0,
                card: object,
                x: 0,
            },
            47,
        ),
        (Event::Crime { player: Seat::P0 }, 48),
        (
            Event::SpellCopied {
                copy: object,
                controller: Seat::P0,
            },
            49,
        ),
        (
            Event::LeftGame {
                player: Seat::P0,
                cause: crate::event::LossCause::Concede,
            },
            50,
        ),
    ];
    for (event, number) in events {
        assert_eq!(variant(&event), number, "{event:?}");
    }
}

/// The bits of the object marks, the turn flags, the player rules and the player marks.
fn store_bits() {
    let keywords = [
        (Keywords::DEFENDER, 38),
        (Keywords::FEAR, 39),
        (Keywords::INTIMIDATE, 40),
        (Keywords::SKULK, 41),
        (Keywords::HORSEMANSHIP, 42),
        (Keywords::FLANKING, 43),
        (Keywords::INFECT, 44),
        (Keywords::WITHER, 45),
    ];
    for (keyword, bit) in keywords {
        assert_eq!(keyword.0, 1 << bit, "{keyword:?}");
    }

    let marks = [
        (ObjectMarks::SKIPS_NEXT_UNTAP, 0),
        (ObjectMarks::RENOWNED, 1),
        (ObjectMarks::SADDLED, 2),
        (ObjectMarks::ECHO_DUE, 3),
        (ObjectMarks::EXERTED, 4),
    ];
    for (mark, bit) in marks {
        assert_eq!(mark.bits(), 1 << bit, "{mark:?}");
    }
    // Exert keeps the exerting player's seat in the three bits above `EXERTED`.
    for seat in Seat::ALL {
        let exerted = ObjectMarks::exerted_by(seat);
        assert!(ObjectMarks::EXERT.contains(exerted), "{seat:?}");
        assert_eq!(exerted.exerter(), Some(seat));
    }
    // The exert question names its attacker within the size the open questions already had.
    assert_eq!(size_of::<crate::pending::Pending<Small>>(), 424);

    let flags = [
        (TurnFlag::DealtDamage, 3, Capability::DealtDamageThisTurn),
        (TurnFlag::SpeedIncreased, 4, Capability::Speed),
    ];
    for (flag, bit, capability) in flags {
        assert_eq!(flag as u8, bit, "{flag:?}");
        assert_eq!(flag.capability(), capability, "{flag:?}");
    }

    assert_eq!(PlayerRules::CANT_GAIN_LIFE.bits(), 1 << 10);

    // PlayerMarks: `holders` then `game`.
    let bytes = |write: fn(&mut PlayerMarks)| {
        let mut marks = PlayerMarks::default();
        write(&mut marks);
        marks.bytes()
    };
    let monarch = |m: &mut PlayerMarks| m.set_holder(PlayerDesignation::Monarch, Some(Seat::P1));
    assert_eq!(bytes(monarch), [0b10, 0]);
    let initiative =
        |m: &mut PlayerMarks| m.set_holder(PlayerDesignation::Initiative, Some(Seat::P0));
    assert_eq!(bytes(initiative), [0b01 << 2, 0]);
    assert_eq!(bytes(|m| m.bless(Seat::P0)), [1 << 4, 0]);
    assert_eq!(bytes(|m| m.bless(Seat::P1)), [1 << 5, 0]);
    assert_eq!(bytes(|m| m.set_day_night(DayNight::Day)), [0, 1]);
    assert_eq!(bytes(|m| m.set_day_night(DayNight::Night)), [0, 2]);
    assert_eq!(bytes(|m| m.set_speed(Seat::P0, 4)), [0, 4 << 2]);
    assert_eq!(bytes(|m| m.set_speed(Seat::P1, 4)), [0, 4 << 5]);
}

/// The bytes a value's `Hash` writes.
fn hashed(value: &impl Hash) -> Vec<u8> {
    struct Bytes(Vec<u8>);
    impl Hasher for Bytes {
        fn finish(&self) -> u64 {
            0
        }
        fn write(&mut self, bytes: &[u8]) {
            self.0.extend_from_slice(bytes);
        }
    }
    let mut bytes = Bytes(Vec::new());
    value.hash(&mut bytes);
    bytes.0
}

/// The casting values M5's mechanisms share: granted retrace, the one cast with both the free
/// and the granted-escape bits, and a permission's plotted or foretold status, which a
/// permission without one doesn't hash.
fn casting_values() {
    let retrace = Castings::GRANTED_RETRACE;
    assert!(retrace.retraces() && !retrace.is_free() && !retrace.escapes());
    assert!(Castings::FREE.is_free() && !Castings::FREE.retraces());
    assert!(Castings::ESCAPE.escapes() && !Castings::ESCAPE.retraces());
    assert_eq!(
        retrace.bits(),
        Castings::FREE.bits() | Castings::ESCAPE.bits()
    );

    let plain = Permission::new(Seat::P1);
    assert_eq!(plain.status, PermitStatus::None);
    let before = (
        plain.player,
        plain.increase,
        plain.on_adventure,
        plain.replacement,
    );
    assert_eq!(hashed(&plain), hashed(&before));
    for status in [PermitStatus::Plotted, PermitStatus::Foretold] {
        assert_ne!(hashed(&Permission { status, ..plain }), hashed(&plain));
    }
}
