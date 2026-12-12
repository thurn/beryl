//! A game's transcript: omniscient text for a human reader. Each turn opens with both
//! players' life, library size, hand and board (power and toughness, counters, tapped); every
//! decision the engine asked follows on one line, with who decided, its kind, the candidates
//! in short labels and the choice. What happened in between, as the engine's events tell it
//! (spells resolving or countered, creatures dying, damage, life gained), comes before the
//! decision it led to, on lines that start with `*`.

use std::collections::HashMap;
use std::fmt::Write;

use vellum_engine::card::{CastingOption, ObjectAbility, Types};
use vellum_engine::event::{Event, Reason, Recipient};
use vellum_engine::state::ObjectRef;
use vellum_engine::{
    Candidates, Choice, Decision, GameTable, Layout, Opt, Outcome, Seat, SlotId, State, Zone,
    ZoneKey,
};

pub struct Transcript {
    names: Vec<String>,
    text: String,
    turn: Option<u16>,
    /// The name of each object seen at a decision, by slot, with its incarnation: events
    /// name objects by slot, and a token that has left the battlefield is gone by the time
    /// its events are written. Keyed by the slot's index, which a game widened from `Small`
    /// into `Large` keeps.
    seen: HashMap<usize, (u16, String, Option<Seat>)>,
}

/// Each candidate of `d` in `s` as a transcript labels it, in the decision's order.
pub fn labels<L: Layout>(t: &GameTable, s: &State<L>, d: &Decision<L>) -> Vec<String> {
    match &d.candidates {
        Candidates::Objects(_) => (d.object_candidates())
            .map(|slot| candidate(t, s, slot))
            .collect(),
        Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => {
            d.candidates.options().map(|o| option(t, s, o)).collect()
        }
    }
}

/// The same label for just the chosen candidate.
pub fn label<L: Layout>(t: &GameTable, s: &State<L>, d: &Decision<L>, c: Choice) -> String {
    match &d.candidates {
        Candidates::Objects(_) => candidate(t, s, d.candidates.object(c).unwrap()),
        Candidates::Options(_) | Candidates::Catalog(_) | Candidates::NumberRange(_) => {
            option(t, s, d.candidates.option(c).unwrap())
        }
    }
}

impl Transcript {
    /// A transcript of a game between the agents named for each seat.
    pub fn new<S: AsRef<str>>(names: impl IntoIterator<Item = S>) -> Transcript {
        Transcript {
            names: names.into_iter().map(|n| n.as_ref().to_owned()).collect(),
            text: String::new(),
            turn: None,
            seen: HashMap::new(),
        }
    }

    /// Adds a line of the reader's own.
    pub fn note(&mut self, line: &str) {
        let _ = writeln!(self.text, "{line}");
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    fn who(&self, p: Seat) -> String {
        format!("P{} {}", p.get(), self.names[p.index()])
    }

    /// Records decision `d` and its answer `c`, after what `happened` since the previous
    /// decision, opening a new turn first if one began. Returns the answer's label.
    pub fn decision<L: Layout>(
        &mut self,
        t: &GameTable,
        s: &State<L>,
        d: &Decision<L>,
        c: Choice,
        happened: &[Event<L>],
    ) -> String {
        // Events before the first step of a new turn belong to the preceding turn.
        let split = happened
            .iter()
            .position(|e| matches!(e, Event::StepBegins { turn, .. } if Some(*turn) != self.turn))
            .unwrap_or(happened.len());
        self.events(t, s, &happened[..split]);
        let turn = s.turn();
        if self.turn != Some(turn.number()) {
            self.turn = Some(turn.number());
            self.board(t, s);
        }
        self.events(t, s, &happened[split..]);
        self.remember(t, s);
        let labels = labels(t, s, d);
        let chosen = label(t, s, d, c);
        let _ = writeln!(
            self.text,
            "  {:<9} {:<14} {}  -> {}",
            self.who(d.player),
            format!("{:?}", d.kind),
            labels.join(" | "),
            chosen,
        );
        chosen
    }

    /// Both players at the start of a turn.
    fn board<L: Layout>(&mut self, t: &GameTable, s: &State<L>) {
        let turn = s.turn();
        let _ = writeln!(
            self.text,
            "\n== Turn {}, {} active, {:?} ==",
            turn.number(),
            self.who(turn.active()),
            turn.step()
        );
        for p in [Seat::P0, Seat::P1] {
            let player = s.player(p);
            // A hand has no order; a transcript lists it in the candidate order.
            let hand: Vec<String> = L::Slot::all()
                .filter(|&slot| (s.zone(ZoneKey::Of(p, Zone::Hand))).contains(slot))
                .map(|slot| name(t, s, slot))
                .collect();
            let board: Vec<String> = s
                .battlefield()
                .iter()
                .filter(|&&slot| s.controller(slot) == p)
                .map(|&slot| permanent(t, s, slot))
                .collect();
            let _ = writeln!(
                self.text,
                "{}: life {}, library {}, graveyard {}\n  hand: {}\n  board: {}",
                self.who(p),
                player.life(),
                s.library(p).len(),
                s.graveyard(p).len(),
                list(&hand),
                list(&board),
            );
        }
    }

    /// Remembers the name and owner of every object on the battlefield or the stack.
    fn remember<L: Layout>(&mut self, t: &GameTable, s: &State<L>) {
        let stack = s.stack().iter().filter_map(|e| e.spell().map(|r| r.slot));
        for slot in s.battlefield().iter().copied().chain(stack) {
            let o = s.object(slot);
            self.seen
                .insert(slot.index(), (o.incarnation(), name(t, s, slot), o.owner()));
        }
    }

    /// The name of an object an event refers to: as it is now if it is still that object,
    /// else as it was last seen, for one that has since changed zones or ceased to exist.
    fn called<L: Layout>(&self, t: &GameTable, s: &State<L>, r: ObjectRef<L>) -> String {
        let o = s.object(r.slot);
        if o.zone() != Zone::Nowhere && o.incarnation() == r.incarnation {
            return name(t, s, r.slot);
        }
        match self.last_seen(r) {
            Some((n, _)) => n.clone(),
            None => name(t, s, r.slot),
        }
    }

    /// The owner of an object an event refers to, as for [`Transcript::called`]: a token
    /// that has ceased to exist has none now, and a card in a shared library or graveyard has
    /// none at all.
    fn owner<L: Layout>(&self, s: &State<L>, r: ObjectRef<L>) -> Option<Seat> {
        let o = s.object(r.slot);
        if o.zone() != Zone::Nowhere && o.incarnation() == r.incarnation {
            return o.owner();
        }
        self.last_seen(r).map_or(o.owner(), |(_, &owner)| owner)
    }

    /// How the object was last seen at a decision, if it was that object or the one it
    /// became by changing zones.
    fn last_seen<L: Layout>(&self, r: ObjectRef<L>) -> Option<(&String, &Option<Seat>)> {
        self.seen
            .get(&r.slot.index())
            .filter(|(incarnation, _, _)| {
                *incarnation == r.incarnation || incarnation.wrapping_add(1) == r.incarnation
            })
            .map(|(_, n, owner)| (n, owner))
    }

    /// One line for each event a reader needs to follow the game.
    fn events<L: Layout>(&mut self, t: &GameTable, s: &State<L>, happened: &[Event<L>]) {
        for e in happened {
            let line = match *e {
                Event::ZoneChange {
                    object,
                    from,
                    to,
                    reason,
                    ..
                } => zone_change(
                    &self.called(t, s, object),
                    self.owner(s, object),
                    from,
                    to,
                    reason,
                ),
                Event::Damage {
                    source, to, amount, ..
                } => {
                    let to = match to {
                        Recipient::Player(p) => format!("P{}", p.get()),
                        Recipient::Permanent(r) => self.called(t, s, r),
                    };
                    Some(format!(
                        "{} deals {amount} damage to {to}",
                        self.called(t, s, source)
                    ))
                }
                Event::LifeGain { player, amount } => {
                    Some(format!("P{} gains {amount} life", player.get()))
                }
                Event::Attack { player, attackers } => {
                    // Attackers are declared together; listed in the candidate order.
                    let names: Vec<String> = L::Slot::all()
                        .filter(|&slot| (attackers).contains(slot))
                        .map(|a| self.called(t, s, s.object_ref(a)))
                        .collect();
                    Some(format!(
                        "P{} attacks with {}",
                        player.get(),
                        names.join(", ")
                    ))
                }
                Event::GainControl { object, player } => Some(format!(
                    "P{} gains control of {}",
                    player.get(),
                    self.called(t, s, object)
                )),
                Event::CoinFlip { player, won, .. } => Some(format!(
                    "P{} {} a coin flip",
                    player.get(),
                    if won { "wins" } else { "loses" }
                )),
                Event::DieRolled {
                    player,
                    sides,
                    result,
                    ..
                } => Some(format!("P{} rolled {result} on a d{sides}", player.get())),
                _ => None,
            };
            if let Some(line) = line {
                let _ = writeln!(self.text, "    * {line}");
            }
        }
    }

    /// Records how the game ended.
    pub fn end<L: Layout>(
        &mut self,
        t: &GameTable,
        s: &State<L>,
        outcome: Outcome,
        happened: &[Event<L>],
    ) {
        self.events(t, s, happened);
        let result = match outcome {
            Outcome::Win(p) => format!("{} wins", self.who(p)),
            Outcome::Draw => "a draw".to_owned(),
            Outcome::Stalled(reason) => format!("stalled ({reason:?})"),
        };
        let _ = writeln!(
            self.text,
            "\n== {result} on turn {}; life {} to {} ==",
            s.turn().number(),
            s.player(Seat::P0).life(),
            s.player(Seat::P1).life()
        );
    }
}

/// A zone change worth a line: spells resolving or countered, permanents leaving the
/// battlefield, tokens created, cards discarded or exiled. Draws, shuffles and lands played
/// are left out; the decisions and each turn's hands show them.
fn zone_change(
    n: &str,
    owner: Option<Seat>,
    from: Zone,
    to: Zone,
    reason: Reason,
) -> Option<String> {
    // A card in a shared library or graveyard has no owner.
    let whose = owner.map_or_else(|| "the shared".to_owned(), |o| format!("P{}'s", o.get()));
    Some(match (from, to, reason) {
        (_, _, Reason::Counter) => format!("{n} is countered"),
        (Zone::Stack, Zone::Battlefield, _) | (Zone::Stack, _, Reason::Resolve) => {
            format!("{n} resolves")
        }
        (Zone::Stack | Zone::Battlefield, Zone::Hand, _) => {
            format!("{n} is returned to {whose} hand")
        }
        (_, Zone::Battlefield, Reason::Created) => format!("{n} is created"),
        (_, Zone::Battlefield, Reason::Return) => format!("{n} returns to the battlefield"),
        (Zone::Battlefield, Zone::Graveyard, Reason::Destroy) => format!("{n} is destroyed"),
        (Zone::Battlefield, Zone::Graveyard, Reason::Sacrifice) => format!("{n} is sacrificed"),
        (Zone::Battlefield, Zone::Graveyard, _) => format!("{n} dies"),
        (Zone::Battlefield, Zone::Library, _) => format!("{n} is put into {whose} library"),
        (Zone::Battlefield, Zone::Exile, _) => format!("{n} is exiled"),
        (Zone::Hand, Zone::Graveyard, Reason::Discard | Reason::RandomDiscard) => match owner {
            Some(owner) => format!("P{} discards {n}", owner.get()),
            None => format!("{n} is discarded"),
        },
        (Zone::Hand, Zone::Exile, _) => format!("{n} is exiled from {whose} hand"),
        _ => return None,
    })
}

fn list(items: &[String]) -> String {
    if items.is_empty() {
        "-".to_owned()
    } else {
        items.join(", ")
    }
}

/// The name of the card in a slot, by the face it has up; a face-down permanent, which has no
/// name, by its card's, and a copy of one, a token with no name (CR 708.2), as such.
fn name<L: Layout>(t: &GameTable, s: &State<L>, slot: L::Slot) -> String {
    match s.object(slot).face() {
        face if face.is_face_down() => format!("face-down {}", s.definition_name(t, slot)),
        _ => match s.definition(slot).name(t) {
            "" => "nameless token".to_owned(),
            name => name.to_owned(),
        },
    }
}

/// An object among a decision's candidates: a permanent or a spell with its controller, so
/// that a reader can tell whose it is.
fn candidate<L: Layout>(t: &GameTable, s: &State<L>, slot: L::Slot) -> String {
    let n = name(t, s, slot);
    match s.object(slot).zone() {
        Zone::Battlefield | Zone::Stack => format!("{n} (P{})", s.controller(slot).get()),
        _ => n,
    }
}

/// A permanent with its power and toughness, counters and status.
fn permanent<L: Layout>(t: &GameTable, s: &State<L>, slot: L::Slot) -> String {
    let o = s.object(slot);
    let d = s.derived(slot);
    let mut text = name(t, s, slot);
    if d.types.intersects(Types::CREATURE) {
        let (power, toughness) = (d.power, d.toughness);
        let _ = write!(text, " {power}/{toughness}");
    }
    for (kind, n) in s.counters(slot).iter() {
        let _ = write!(text, " [{n} {}]", kind.name());
    }
    if o.damage() != Default::default() {
        let _ = write!(text, " ({} damage)", o.damage());
    }
    if o.is_tapped() {
        text.push_str(" (tapped)");
    }
    if let Some(host) = o.attached_to() {
        let _ = write!(text, " (on {})", name(t, s, host));
    }
    text
}

/// A short label for one option.
fn option<L: Layout>(t: &GameTable, s: &State<L>, o: Opt<L>) -> String {
    let named = |slot| name(t, s, slot);
    match o {
        Opt::Pass => "pass".to_owned(),
        Opt::PlayLand(slot) => format!("play {}", named(slot)),
        Opt::Play => "play first".to_owned(),
        Opt::Draw => "draw first".to_owned(),
        Opt::Keep => "keep".to_owned(),
        Opt::Mulligan => "mulligan".to_owned(),
        Opt::FreeMulligan => "free mulligan".to_owned(),
        Opt::Trigger(i) => {
            let trigger = s.triggers()[Into::<usize>::into(i)];
            format!(
                "{} trigger",
                t.def(trigger.of.card).face_name(trigger.of.face)
            )
        }
        Opt::Yes => "yes".to_owned(),
        Opt::No => "no".to_owned(),
        Opt::Done => "done".to_owned(),
        Opt::Attack { slot, band: None } => format!("attack with {}", named(slot)),
        Opt::Attack {
            slot,
            band: Some(first),
        } if slot == first => {
            format!("start a band with {}", named(slot))
        }
        Opt::Attack {
            slot,
            band: Some(first),
        } => {
            format!("attack with {} in {}’s band", named(slot), named(first))
        }
        Opt::AttackAll(slot) => format!("attack with every {}", named(slot)),
        Opt::Defender(None) => "the player".to_owned(),
        Opt::AttackPlayer(player) => format!("player {}", player.index() + 1),
        Opt::Defender(Some(slot)) | Opt::Object(slot) => named(slot),
        Opt::Block(slot) => format!("block with {}", named(slot)),
        Opt::Lethal(slot) => format!("lethal to {}", named(slot)),
        Opt::Cast { slot, face, costs } => {
            if face.is_face_down() {
                return "cast a face-down spell".to_owned();
            }
            let spell = s.copiable(slot).turned(t, face);
            let mut text = format!("cast {}", spell.name(t));
            for option in costs.paid(spell.face(t)) {
                text.push_str(option_words(option));
            }
            text
        }
        Opt::Activate { slot, ability } => match ability {
            ObjectAbility::Own(i) => {
                let a = &s.definition(slot).face(t).abilities[i.index()];
                match a.cost().loyalty_change() {
                    Some(l) => format!("{} {l:+}", named(slot)),
                    None => format!("activate {} #{i}", named(slot)),
                }
            }
            ObjectAbility::Granted(k) => format!("activate {} granted #{k}", named(slot)),
            ObjectAbility::Merged(place, i) => {
                format!("activate {} merged {place} #{i}", named(slot))
            }
            ObjectAbility::Lent(row, k) => {
                format!("activate {} lent {row} #{k}", named(slot))
            }
        },
        Opt::Mana { slot, color } => format!("tap {} for {}", named(slot), color.index()),
        Opt::ConvokeHybrid { slot, pair } => {
            format!("convoke {} for hybrid mask {pair}", named(slot))
        }
        Opt::Pool(color) => format!("spend pool {}", color.index()),
        Opt::Number(n) => n.to_string(),
        Opt::Plan(i) => format!("plan {}", Into::<usize>::into(i) + 1),
        Opt::Player(p) => format!("P{}", p.get()),
        Opt::Ability(_) => match o.object_named(s) {
            Some(source) => format!("{}'s ability", named(source)),
            None => "an ability".to_owned(),
        },
        Opt::TurnFaceUp(slot) => format!("turn {} face up", named(slot)),
        Opt::Companion => "put their companion into their hand".to_owned(),
    }
}

/// How a cast that pays `option` reads after "cast <name>": " kicked", " for dash".
fn option_words(option: CastingOption) -> &'static str {
    match option {
        CastingOption::Kicker { .. } => " kicked",
        CastingOption::Offspring(_) => " with offspring",
        CastingOption::Replicate(_) => " replicated",
        CastingOption::Impending { .. } => " for impending",
        CastingOption::Overload { .. } => " overloaded",
        CastingOption::Evoke { .. } => " for evoke",
        CastingOption::Dash(_) => " for dash",
        CastingOption::Warp(_) => " for warp",
        CastingOption::Alternative { .. } => " for its alternative cost",
        CastingOption::Escape { .. } => " with escape",
        CastingOption::Flashback { .. } => " with flashback",
        CastingOption::Mutate { .. } => " for mutate",
        CastingOption::Morph(_) | CastingOption::Megamorph(_) | CastingOption::Disguise(_) => {
            " face down"
        }
        CastingOption::Fuse => " fused",
        CastingOption::Prototype { .. } => " prototyped",
        CastingOption::Miracle(_) => " for miracle",
        CastingOption::Madness(_) => " for madness",
        CastingOption::Foretell(_) => " for foretell",
        CastingOption::Blitz { .. } => " for blitz",
        CastingOption::Emerge { .. } => " for emerge",
        CastingOption::Bestow(_) => " bestowed",
        CastingOption::Disturb(_) => " for disturb",
        CastingOption::Retrace => " with retrace",
        CastingOption::Bargain => " bargained",
        CastingOption::Gift => " with the gift promised",
        CastingOption::Casualty(_) => " with casualty",
        CastingOption::Buyback(_) => " with buyback",
        CastingOption::Entwine { .. } => " entwined",
        CastingOption::Multikicker(_) => " multikicked",
        CastingOption::Aftermath => " with aftermath",
    }
}
