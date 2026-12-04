//! A priority as a prompt: a pick of what to play, cast or activate, with passing its button.

use beryl_engine::card::Purpose;
use beryl_engine::{Layout, Scratch, SlotId as _, observe};
use beryl_messages::Msg;

use crate::prompt::held::{Clicked, Run, Step, Table, labelled};
use crate::prompt::mode::{Chosen, Mode, Offered, Way};
use crate::prompt::open::act_prompt;
use crate::prompt::wording::{PassLeads, pass_words};
use crate::prompt::{ButtonId, Click, Marked, PromptButton, PromptView, ShapeBody, TapPreview};
use crate::protocol::ObjectId;
use crate::protocol::{
    Candidate, CastingCost, CastingName, DecisionView, ObjectView, PassTo, Side, hand_face,
    own_activated,
};
use crate::script::{Mark, Subject};

/// What the player may do with their priority, or at a halt, where passing is all.
#[derive(Clone, Debug)]
pub(crate) struct Priority {
    /// Each card a click uses, in the order the decision offers them, then the cards that
    /// stand for one of those.
    cards: Vec<Used>,
    /// The candidate that passes.
    pass: Option<u16>,
    /// The candidate that puts the revealed companion into hand.
    companion: Option<u16>,
    /// Whether the turn is the viewer's.
    yours: bool,
    /// Whether the turn after this one is the viewer's.
    next_yours: bool,
    /// The pass button's word where the view does not say where passing leads.
    word: Msg,
    buttons: Vec<PromptButton>,
    /// The priority's prompt as it opened, which the choice among a card's ways lies over.
    base: PromptView,
    /// The candidates' display information, by index.
    offered: Vec<Offered>,
    /// The choice open among the ways to use a card with several.
    acting: Option<Acting>,
}

/// The open choice among a card's ways, and the stand-in/offered pair if it stands for a twin.
#[derive(Clone, Debug)]
struct Acting {
    prompt: PromptView,
    mode: Mode,
    trade: Option<(ObjectId, ObjectId)>,
}

/// A card a click on uses.
#[derive(Clone, Debug)]
struct Used {
    slot: ObjectId,
    /// The slot the engine offered for this card's ways (equal to `slot` unless this card
    /// stands for an interchangeable twin).
    offered: ObjectId,
    name: Option<String>,
    /// The ways to use it, in the order the choice among them shows them.
    ways: Vec<Way>,
    /// Whether a way does more than tap it for mana
    /// ([CR 605.3a](https://yawgatog.com/resources/magic-rules/#R6053a): "A player may
    /// activate an activated mana ability whenever they have priority"): every untapped
    /// source can, which no mark need say.
    plays: bool,
    /// The permanents the payment a click on it makes taps: that of the first of its ways
    /// that pays mana, at its least X, in the engine's default plan.
    taps: Vec<ObjectId>,
}

/// The card a candidate of a priority uses, and whether it does more than make mana.
fn used(option: &Candidate) -> Option<(ObjectId, bool)> {
    match *option {
        Candidate::PlayLand { slot }
        | Candidate::Cast { slot, .. }
        | Candidate::Activate { slot, .. }
        | Candidate::TurnFaceUp { slot } => Some((slot, true)),
        Candidate::Mana { slot, .. } => Some((slot, false)),
        _ => None,
    }
}

/// The ways without a cast that pays the mana cost where a free cast of the same face,
/// options and card is offered whose payment would change nothing
/// ([`Candidate::Cast::pays_nothing_more`]), so a card whose only other way was that one is
/// used by a click with no choice, as Omniscience's free cast is.
fn without_redundant_payment(decision: &DecisionView, ways: &[Way]) -> Vec<Way> {
    let cast = |way: &Way| match *way {
        Way::Offered { index, .. } => match &decision.candidates[usize::from(index)].option {
            Candidate::Cast {
                slot,
                face,
                costs,
                casting_costs,
                pays_nothing_more,
            } => Some((*slot, *face, costs, casting_costs, *pays_nothing_more)),
            _ => None,
        },
        _ => None,
    };
    let free = |costs: &[CastingCost]| costs.iter().any(|c| c.kind == CastingName::WithoutPaying);
    ways.iter()
        .filter(|way| {
            let Some((slot, face, costs, casting, _)) = cast(way) else {
                return true;
            };
            free(casting)
                || !ways
                    .iter()
                    .filter_map(cast)
                    .any(|(s, f, c, other, settled)| {
                        settled && free(other) && s == slot && f == face && c == costs
                    })
        })
        .cloned()
        .collect()
}

impl Priority {
    pub(super) fn open<L: Layout>(table: &Table<'_, L>, decision: &DecisionView) -> Priority {
        let name = |slot: ObjectId| {
            (table.view.objects.iter())
                .find(|o| o.slot == slot)
                .and_then(|o| o.name.clone())
        };
        let mut cards: Vec<Used> = Vec::new();
        let mut pass = None;
        let mut companion = None;
        for (i, candidate) in decision.candidates.iter().enumerate() {
            let i = u16::try_from(i).expect("at most 64 candidates");
            match candidate.option {
                Candidate::Pass => pass = Some(i),
                Candidate::Companion => companion = Some(i),
                _ => {}
            }
            let Some((slot, plays)) = used(&candidate.option) else {
                continue;
            };
            match cards.iter_mut().find(|card| card.slot == slot) {
                Some(card) => {
                    card.ways.push(Way::Offered {
                        index: i,
                        level: None,
                    });
                    card.plays |= plays;
                }
                None => cards.push(Used {
                    slot,
                    offered: slot,
                    name: name(slot),
                    ways: vec![Way::Offered {
                        index: i,
                        level: None,
                    }],
                    plays,
                    taps: Vec::new(),
                }),
            }
        }
        for card in &mut cards {
            card.ways = without_redundant_payment(decision, &card.ways);
            card.ways = in_face_order(table, decision, card.slot, std::mem::take(&mut card.ways));
            card.taps = default_taps(decision, &card.ways);
        }
        // Either of two interchangeable cards uses the one the engine offers for both.
        let offered: Vec<ObjectId> = cards.iter().map(|card| card.slot).collect();
        for (stand_in, offered) in table.stand_ins(&offered) {
            let of = (cards.iter())
                .find(|card| card.slot == offered)
                .expect("a card offered");
            cards.push(Used {
                slot: stand_in,
                offered,
                name: name(stand_in),
                ..of.clone()
            });
        }
        let mut priority = Priority {
            cards,
            pass,
            companion,
            yours: table.view.turn.active == Side::You,
            // A view that does not say has turns that alternate.
            next_yours: table
                .view
                .turn
                .next_active
                .map_or(table.view.turn.active != Side::You, |next| {
                    next == Side::You
                }),
            word: decision.prompt.words.decline.clone(),
            buttons: Vec::new(),
            base: (*decision.prompt).clone(),
            offered: decision.candidates.iter().map(Offered::from).collect(),
            acting: None,
        };
        priority.reword(decision);
        priority
    }

    /// Words the buttons for `decision`: the pass, by where it leads, and the pass on to the
    /// viewer's next stop where passing would stop them again in this step.
    pub(super) fn reword(&mut self, decision: &DecisionView) {
        let leads = |to: &PassTo| match *to {
            PassTo::Resolve => PassLeads::Resolve,
            PassTo::CombatDamage => PassLeads::CombatDamage,
            PassTo::Step { step } => PassLeads::Step(step),
            PassTo::NextTurn => PassLeads::NextTurn,
        };
        let words = |leads| {
            let (label, caption) = pass_words(leads, self.yours, self.next_yours);
            (label, caption)
        };
        let (label, caption) = match (&decision.pass_to, decision.halt) {
            (_, true) => words(PassLeads::Halt),
            (Some(to), false) => words(leads(to)),
            (None, false) => (self.word.clone(), Msg::default()),
        };
        let pass = PromptButton {
            caption,
            ..labelled(ButtonId::Decline, label, self.pass.is_some(), true)
        };
        let on = (decision.pass_on.as_ref())
            .map(|to| labelled(ButtonId::PassOn, words(leads(to)).1, true, false));
        self.buttons = std::iter::once(pass).chain(on).collect();
    }

    pub(super) fn click(&mut self, click: Click) -> Clicked {
        let answers =
            |index: u16| Clicked::Answers(Run::new(Purpose::Priority, [Step::Index(index)]));
        // The choice among a card's ways takes every click while it is open.
        if let Some(acting) = &self.acting {
            return match acting.mode.click(click) {
                Chosen::Answers(run) => Clicked::Answers(match acting.trade {
                    Some((first, second)) => run.trading(first, second),
                    None => run,
                }),
                Chosen::Closes => {
                    self.acting = None;
                    Clicked::Changed
                }
                Chosen::Same => Clicked::Same,
            };
        }
        match click {
            Click::On {
                on: Subject::Object { slot },
            } => match self.cards.iter().find(|card| card.slot == slot) {
                Some(Used {
                    slot,
                    offered,
                    ways,
                    ..
                }) if let [Way::Offered { index: way, .. }] = ways[..] => Clicked::Answers(
                    Run::new(Purpose::Priority, [Step::Index(way)]).trading(*slot, *offered),
                ),
                // Several ways to use it: the choice among them opens over the priority.
                Some(card) => {
                    let prompt = act_prompt(slot, card.name.as_deref());
                    let mode = Mode::act(&self.offered, slot, &card.ways, &prompt.words.cancel);
                    let trade = (card.slot != card.offered).then_some((card.slot, card.offered));
                    self.acting = Some(Acting {
                        prompt,
                        mode,
                        trade,
                    });
                    Clicked::Changed
                }
                None => Clicked::Same,
            },
            Click::Button {
                button: ButtonId::Option { index },
            } if self.companion == Some(index) => answers(index),
            Click::Button {
                button: ButtonId::Decline,
            } => self.pass.map_or(Clicked::Same, answers),
            Click::Button {
                button: ButtonId::PassOn,
            } if self.buttons.iter().any(|b| b.id == ButtonId::PassOn) => Clicked::PassesOn,
            _ => Clicked::Same,
        }
    }

    /// What paying for each card `of` takes taps, for those whose payment taps anything.
    fn previews(&self, of: impl Fn(ObjectId) -> bool) -> Vec<TapPreview> {
        (self.cards.iter())
            .filter(|card| of(card.slot) && !card.taps.is_empty())
            .map(|card| TapPreview {
                card: card.slot,
                taps: card.taps.clone(),
            })
            .collect()
    }

    /// Writes into `view` the state of the choice among a card's ways while it is open, and
    /// the priority's own otherwise: one prompt lies over the other, and they count their
    /// states as one.
    pub(super) fn show(&self, view: &mut PromptView) {
        let prompt = match &self.acting {
            Some(acting) => &acting.prompt,
            None => &self.base,
        };
        if view.purpose != prompt.purpose {
            *view = PromptView {
                revision: view.revision,
                ..prompt.clone()
            };
        }
        if let Some(acting) = &self.acting {
            // The card dropped stays outlined with what its first way taps while its ways are
            // chosen among, as Arena keeps the lands lit under its Choose One
            // (`iRr-GeSF0lI 21:26.0`).
            view.previews = self.previews(|slot| acting.prompt.about.contains(&slot));
            return acting.mode.show(view);
        }
        view.marks = (self.cards.iter())
            .filter(|card| card.plays)
            .map(|card| Marked {
                on: Subject::Object { slot: card.slot },
                mark: Mark::Eligible,
            })
            .collect();
        view.unmarked_clicks = self
            .cards
            .iter()
            .filter(|card| !card.plays)
            .map(|card| card.slot)
            .collect();
        view.previews = self.previews(|_| true);
        view.buttons.clone_from(&self.buttons);
        view.body = ShapeBody::Pick {
            tray: Vec::new(),
            least: 0,
            most: 1,
            picked: Vec::new(),
            warned: Vec::new(),
            blocked: Vec::new(),
        };
    }
}

/// The permanents that paying for a card with `ways` taps, by the engine's default plan at the
/// least X. A card with one way is cast or played by a click. A card with several opens the
/// choice among them, and its first way that taps anything stands for them: Arena outlines
/// the lands of the default way while that choice is still to come (`iRr-GeSF0lI 21:25.25`).
fn default_taps(decision: &DecisionView, ways: &[Way]) -> Vec<ObjectId> {
    (ways.iter())
        .filter_map(|way| match *way {
            Way::Offered { index: i, .. } => Some(&decision.candidates[usize::from(i)]),
            Way::Unusable { .. } | Way::UnusableFace { .. } => None,
        })
        .filter_map(|candidate| candidate.payments.iter().min_by_key(|p| p.x.unwrap_or(0)))
        .map(|payment| payment.taps.clone())
        .find(|taps| !taps.is_empty())
        .unwrap_or_default()
}

/// The ways to use the card in `slot` that the priority `decision` offers, `offered`, as the
/// choice among them shows them. A card in hand with a hand-activated ability (such as cycling
/// or channel) always shows its cast or land face beside its hand-activated abilities, dimming
/// whichever is unavailable now (`9-iWvWANENU 42:50.37–42:50.90`, `3sEoP_s4DQE 28:16.00`,
/// `5UHzpVvUkfI 42:18.75`, `bJQDi6NIrZA 26:12.50`). A permanent with two or more activated
/// abilities that are not mana abilities shows each of those in the order its face lists them,
/// those it cannot activate now among them, and then its other ways: Arena's "Choose One" for
/// a planeswalker has a frame for every loyalty ability, one its loyalty cannot pay dimmed
/// (`2VW6ZzmS8U4 6:24.5`), so that a click on such a permanent always opens the choice. Any
/// other card shows what is offered.
fn in_face_order<L: Layout>(
    table: &Table<'_, L>,
    decision: &DecisionView,
    slot: ObjectId,
    offered: Vec<Way>,
) -> Vec<Way> {
    let activates = |way: &Way, ability: u8| match *way {
        Way::Offered { index: i, .. } => {
            decision.candidates[usize::from(i)].option
                == Candidate::Activate {
                    slot,
                    ability,
                    granted: false,
                    merged: None,
                }
        }
        Way::Unusable { .. } | Way::UnusableFace { .. } => false,
    };
    let is_play_or_cast = |way: &Way| match *way {
        Way::Offered { index: i, .. } => matches!(
            decision.candidates[usize::from(i)].option,
            Candidate::Cast { .. } | Candidate::PlayLand { .. }
        ),
        Way::Unusable { .. } | Way::UnusableFace { .. } => false,
    };
    let own = |way: &Way| match *way {
        Way::Offered { index: i, .. } => matches!(
            decision.candidates[usize::from(i)].option,
            Candidate::Activate {
                granted: false,
                merged: None,
                ..
            }
        ),
        Way::Unusable { .. } | Way::UnusableFace { .. } => false,
    };
    let (Some(d), Some(object)) = (table.d, L::Slot::from_num(slot.0)) else {
        return offered;
    };
    let mut scratch = Scratch::new();
    let obs = observe(table.shown, table.t, &mut scratch, d.decider);
    let mut abilities = own_activated(table.t, obs, object);
    // A Class's past levels leave the choices. At level 2, clicking the Class
    // activates its only remaining level directly (3sEoP_s4DQE 26:32).
    if let Some(current) = table
        .view
        .objects
        .iter()
        .find(|card| card.slot == slot)
        .and_then(ObjectView::class_level)
    {
        abilities.retain(|ability| ability.level.is_none_or(|level| level > current));
    }
    let primary = hand_face(table.t, obs, object).filter(|_| !abilities.is_empty());
    if primary.is_none() && (!offered.iter().any(own) || abilities.len() < 2) {
        return offered;
    }
    let has_primary = primary.is_some();
    let mut ways = Vec::with_capacity(usize::from(has_primary) + abilities.len() + offered.len());
    if let Some(primary) = primary {
        if offered.iter().any(is_play_or_cast) {
            ways.extend(offered.iter().filter(|way| is_play_or_cast(way)).cloned());
        } else {
            ways.push(Way::UnusableFace {
                face: primary.face,
                label: primary.label,
            });
        }
    }
    for ability in &abilities {
        let before = ways.len();
        ways.extend(offered.iter().filter_map(|way| match *way {
            Way::Offered { index, .. } if activates(way, ability.ability) => Some(Way::Offered {
                index,
                level: ability.level,
            }),
            _ => None,
        }));
        if ways.len() == before {
            ways.push(Way::Unusable {
                nth: ability.nth,
                label: ability.label.clone(),
                level: ability.level,
            });
        }
    }
    let shown = |way: &Way| {
        (has_primary && is_play_or_cast(way)) || abilities.iter().any(|a| activates(way, a.ability))
    };
    ways.extend(offered.into_iter().filter(|way| !shown(way)));
    ways
}
