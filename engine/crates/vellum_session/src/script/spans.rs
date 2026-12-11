//! The arrows and lines of a script: which a table calls for, and the steps that
//! begin and end them as the builder plays its steps. The UI drew these afresh from every
//! view (`boardArrows` in `Board.tsx`), so an arrow could outlive what it pointed at; here
//! each is a span with a beginning and an end, held to the rule invariants (`check.rs`).
//!
//! An arrow ends in a beat of its own before the beat that moves either of its ends, and
//! begins with the step that calls for it, or in the first beat after one that moves an end.
//! What a table calls for ([`wanted`]) is settled when the script closes, so the spans a
//! screen holds between scripts are always its table's.

use super::build::Builder;
use super::{Act, Arrow, Fact, Open, Span, Step, Subject};
use super::{Entry, Table};
use crate::protocol::ObjectId;
use crate::protocol::{
    CardHandling, Combat, ObjectView, OutcomeView, PlayerView, Side, StackItem, Status, TargetRef,
    ZoneName,
};

/// The lift a view's `handling` calls for: the cards the opponent handles, drawn beside their
/// pile while they choose. Arena holds the opponent's scried cards beside their library (UI
/// Conventions, "Cards the opponent looks at"), but not the cards of another look at the top
/// of a library: while the opponent chooses among the top five for Stock Up, their library
/// lies as it was, and the two cards taken then fly from it to their hand (`3sEoP_s4DQE
/// 46:04.0`, `0VsYGs88NXA 1:13:06.3`, `WCknTZNbraE 1:22:28.2`). A search, which counts no
/// cards, and a look at a hand lift nothing that moves, as they did.
pub(super) fn lift_of(handling: Option<CardHandling>) -> Option<CardHandling> {
    handling.filter(|handling| match *handling {
        CardHandling::Library {
            count: Some(_),
            scry,
            ..
        } => scry == Some(true),
        _ => true,
    })
}

/// Whether the opponent handling `now` goes on with the look whose lift holds `held`: the
/// same player's same pile, and for a library no more of its cards. A look sends cards away
/// one choice at a time (Stock Up's two to the hand, then the rest to the bottom one by one),
/// and each view counts only the cards still held.
fn continues(held: CardHandling, now: CardHandling) -> bool {
    match (held, now) {
        (
            CardHandling::Library {
                side,
                count: Some(was),
                scry,
            },
            CardHandling::Library {
                side: next,
                count: Some(is),
                scry: still,
            },
        ) => side == next && scry == still && is <= was,
        _ => held == now,
    }
}

/// The arrows and lines `table` calls for, in the order they begin: each spell's and
/// ability's from the bottom of the stack, then combat's in the order of the battlefield.
/// `aimless`: the attackers whose line is not drawn, what they attack being not yet chosen
/// ([`crate::protocol::PlayerView::pending_attackers`]). `casting`: the card of the spell
/// or ability the viewer is still casting or activating ([`casting`]).
pub(super) fn wanted(table: &Table, aimless: &[ObjectId], casting: Option<ObjectId>) -> Vec<Open> {
    let mut spans = aimed(table, casting);
    spans.extend(combat(table, aimless));
    spans
}

/// The card of the spell the viewer is still casting, or of the source of the ability they
/// are still activating: the decision is part of it and can still take it back
/// (`DecisionView::cancellable`), and is not asked by something resolving. Its entry is on the
/// table's stack, but Arena holds such a card apart from the stack until its targets are
/// chosen, and the arrows of the item under it stay until then.
pub(super) fn casting(view: &PlayerView) -> Option<ObjectId> {
    match &view.status {
        Status::Deciding { decision } if decision.cancellable && decision.resolving.is_none() => {
            decision.source
        }
        _ => None,
    }
}

fn permanent(table: &Table, slot: ObjectId) -> Option<&ObjectView> {
    let object = table.objects.get(&slot);
    object.filter(|o| o.zone == ZoneName::Battlefield)
}

/// The arrows from the spells and abilities on `table`'s stack, whose abilities are numbered:
/// from each ability to its source, and from the top item alone to its targets. Arena draws
/// only the top item's target arrows: when a counterspell goes on the stack over a spell that
/// targets something, the lower spell's arrow goes and comes back only once the counterspell
/// has left (`3sEoP_s4DQE 46:55.5`, `EyXrltZ1IBE 34:26.5`, `IHPV6yRaFlk 56:44.3`). Two arrows
/// from overlapping cards at the same target read as one arc from the top card. A top entry
/// the viewer is still casting (`casting`) and has chosen no targets for yet does not count:
/// the item under it is the top.
fn aimed(table: &Table, casting: Option<ObjectId>) -> Vec<Open> {
    let mut spans = Vec::new();
    // A spell with two instances of the word "target" can aim both at one player or object
    // ([CR 115.3](https://yawgatog.com/resources/magic-rules/#R1153): "if the spell or
    // ability uses the word 'target' in multiple places, the same object, player, or zone
    // can be chosen once for each instance of the word 'target'"). Each target has an
    // arrow, and the second arrow to the same thing is in lane 1, so that the two can be
    // told apart.
    let mut want = |arrow, from, to| {
        let mut lane = 0;
        while spans.contains(&Open::Point {
            arrow,
            from,
            to,
            lane,
        }) {
            lane += 1;
        }
        // Only a target arrow repeats: the line to a source is one line.
        if lane == 0 || arrow != Arrow::Source {
            spans.push(Open::Point {
                arrow,
                from,
                to,
                lane,
            });
        }
    };
    let permanent = |slot: ObjectId| permanent(table, slot);
    let pending = |entry: &Entry| {
        casting.is_some_and(|card| match &entry.item {
            StackItem::Spell { slot, targets, .. } => *slot == card && targets.is_empty(),
            StackItem::Ability {
                source, targets, ..
            } => *source == Some(card) && targets.is_empty(),
        })
    };
    let top = table.stack.iter().rposition(|entry| !pending(entry));
    for (place, entry) in table.stack.iter().enumerate() {
        let from = entry.subject();
        let (targets, controller) = match &entry.item {
            StackItem::Spell { slot, targets, .. } => {
                (targets, table.objects.get(slot).map(|o| o.controller))
            }
            StackItem::Ability {
                source,
                targets,
                controller,
                ..
            } => {
                // Always shown while the ability is on the stack, thin and faint (UI
                // Conventions, "A line from an ability to its source"; Arena,
                // `IEXcjBn3BXk 20:39.3`).
                if let Some(source) = source.filter(|&slot| permanent(slot).is_some()) {
                    want(Arrow::Source, from, Subject::Object { slot: source });
                }
                (targets, Some(*controller))
            }
        };
        let Some(controller) = controller.filter(|_| Some(place) == top) else {
            continue;
        };
        for target in targets {
            let (to, theirs) = match *target {
                TargetRef::Player { player } => (Subject::Player { player }, player),
                // The ability's entry, which is below this one on the table's stack.
                TargetRef::Ability { place } => {
                    let Some(entry) = table.stack.get(usize::from(place)) else {
                        continue;
                    };
                    let theirs = match &entry.item {
                        StackItem::Ability { controller, .. } => *controller,
                        StackItem::Spell { .. } => continue,
                    };
                    (entry.subject(), theirs)
                }
                TargetRef::Object { slot } => {
                    // A card in a hand or a library is no longer what was aimed at.
                    let Some(object) = table
                        .objects
                        .get(&slot)
                        .filter(|o| !matches!(o.zone, ZoneName::Hand | ZoneName::Library))
                    else {
                        continue;
                    };
                    (Subject::Object { slot }, object.controller)
                }
            };
            // By relationship, the same from either seat (UI Conventions, exception 4).
            let arrow = if theirs == controller {
                Arrow::FriendlyTarget
            } else {
                Arrow::HostileTarget
            };
            want(arrow, from, to);
        }
    }
    spans
}

/// The lines of the combat `table` shows: each blocker's to its attacker, and each attacker's
/// to the planeswalker it attacks.
pub(super) fn combat(table: &Table, aimless: &[ObjectId]) -> Vec<Open> {
    let mut spans = Vec::new();
    let mut want = |arrow, from, to| {
        spans.push(Open::Point {
            arrow,
            from,
            to,
            lane: 0,
        })
    };
    let permanent = |slot: ObjectId| permanent(table, slot);
    for &slot in &table.battlefield {
        let Some(object) = permanent(slot).filter(|_| !aimless.contains(&slot)) else {
            continue;
        };
        let from = Subject::Object { slot };
        match object.combat {
            // A blocker's line to its attacker, until combat damage is done (Arena,
            // `IEXcjBn3BXk 22:21.5`).
            Some(Combat::Blocking {
                attacker: Some(attacker),
            }) if permanent(attacker)
                .is_some_and(|o| matches!(o.combat, Some(Combat::Attacking { .. }))) =>
            {
                want(Arrow::Block, from, Subject::Object { slot: attacker });
            }
            // An attacker's line only to the planeswalker it attacks: Arena draws a thin
            // red line to an attacked planeswalker (`UrGalw_f35w 48:56.6`) and none to an
            // attacked player, whose attacker has only its chevron (`IEXcjBn3BXk 22:16.53`).
            // A blocked attacker's line is its blocker's. One whose planeswalker left never
            // swings to the player (by-2wsl).
            Some(Combat::Attacking {
                planeswalker: Some(walker),
                target_departed,
                blocked: false,
            }) if target_departed != Some(true) && permanent(walker).is_some() => {
                want(Arrow::Attack, from, Subject::Object { slot: walker });
            }
            _ => {}
        }
    }
    spans
}

/// The one beat that shows `spans` at once: a reset's.
pub(super) fn shown(spans: &[Open]) -> Vec<Vec<Step>> {
    let begin = |span: &Open| Step {
        act: span.act(Span::Begin),
        cause: None,
    };
    let beat: Vec<Step> = spans.iter().map(begin).collect();
    if beat.is_empty() {
        Vec::new()
    } else {
        vec![beat]
    }
}

impl Builder<'_> {
    /// Writes a step that begins or ends `span`, which changes no table, into the open beat.
    fn span(&mut self, end: Span, span: Open) {
        let act = span.act(end);
        let beat = self.beat();
        self.beats[beat].push(Step { act, cause: None });
        match end {
            Span::Begin => {
                self.spans.push(span);
                self.begun.push(span);
            }
            Span::End => {
                self.spans.retain(|&open| open != span);
                self.ended.push(span);
            }
        }
    }

    /// Before a step moves `subject`: every span on it ends, in a beat of their own before
    /// the step's beat, and the step starts a new beat if this one has shown `subject` moving
    /// or a span on it beginning or ending. `gone`: the step takes `subject` to another
    /// zone, or is the doing (`cause`) of the spell or ability that aims at it. An arrow so
    /// ended is not drawn again: what moved zones is a new object
    /// ([CR 400.7](https://yawgatog.com/resources/magic-rules/#R4007): "An object that moves
    /// from one zone to another becomes a new object with no memory of, or relation to,
    /// its previous existence"), and a spell that has done its work on its target is done
    /// pointing at it.
    pub(super) fn part(&mut self, subject: Subject, gone: bool, cause: Option<Subject>) {
        let on = |spans: &[Open]| spans.iter().any(|span| span.touches(subject));
        if self.open && (self.moved.contains(&subject) || on(&self.begun) || on(&self.ended)) {
            self.open = false;
        }
        let beat = self.beat();
        let (touching, rest): (Vec<Open>, Vec<Open>) =
            self.spans.iter().partition(|span| span.touches(subject));
        self.spans = rest;
        for span in touching {
            self.ends[beat].push(Step {
                act: span.act(Span::End),
                cause: None,
            });
            if let Open::Point { from, to, .. } = span
                && to == subject
                && (gone || cause == Some(from))
            {
                self.broken.push((from, to));
            }
        }
    }

    /// The arrows and lines are the table's: one it no longer calls for ends, and one it
    /// calls for begins, unless an end of it moved in this beat (it then begins in a later
    /// one) or it was ended for good. A line of combat begins as its declaration's event
    /// sets the records it joins (`attack.rs`), so a combat that begins and ends in one
    /// script shows its lines.
    pub(super) fn sync(&mut self) {
        let wanted = wanted(&self.table, &self.aimless, self.casting);
        let arrow = |span: &&Open| matches!(span, Open::Point { .. });
        let stale: Vec<Open> = self.spans.iter().filter(arrow).copied().collect();
        for span in stale {
            if !wanted.contains(&span) {
                self.span(Span::End, span);
            }
        }
        for span in wanted {
            let Open::Point { from, to, .. } = span else {
                continue;
            };
            // A spell or ability going on the stack takes its arrows with it.
            let leaves = self.moved.contains(&from) && !self.landed.contains(&from);
            if !self.spans.contains(&span)
                && !self.broken.contains(&(from, to))
                && !leaves
                && !self.moved.contains(&to)
            {
                self.span(Span::Begin, span);
            }
        }
    }

    /// The opponent's handling of cards is the view's: a lift that is over ends as the script
    /// begins, before what the look did shows. A look that goes on with fewer of the same
    /// pile's cards keeps its lift ([`continues`]), so the cards it sends away leave from
    /// where they are held and the rest stay held, rather than all dropping onto the pile and
    /// lifting again. When a look at the top of a library ends, the library first takes its new order,
    /// and the lift ends only once the cards the look sends out of it have flown from where
    /// they are held ([`Builder::drop_lift`]): the cards still held then go from the lift
    /// straight to their places, the bottom of the pile for those put there, rather than
    /// back onto its top first.
    pub(super) fn lower(&mut self, handling: Option<CardHandling>) {
        let lifted = self.spans.iter().find_map(|span| match *span {
            Open::Lift { handling: held } if !handling.is_some_and(|now| continues(held, now)) => {
                Some(held)
            }
            _ => None,
        });
        let Some(held) = lifted else {
            return;
        };
        // A search handles the whole library, which it shuffles after: its lift ends at once.
        let CardHandling::Library {
            side,
            count: Some(_),
            ..
        } = held
        else {
            self.open = false;
            self.span(Span::End, Open::Lift { handling: held });
            self.open = false;
            return;
        };
        let order = self.library_ahead(side);
        if order != self.table.piles(side).library {
            self.open = false;
            let fact = Fact::Library {
                player: side,
                order,
            };
            self.emit(Act::Set { fact }, None);
        }
        self.lowering = Some(Open::Lift { handling: held });
    }

    /// Ends the lift of a look that is over ([`Builder::lower`]), in a beat of its own, before
    /// `act` unless `act` takes a card out of the library the lift holds cards of, by a
    /// flight or straight to its place: the cards a look sends away leave from where they
    /// are held. With no `act`, the script's steps are done and the lift ends now.
    pub(super) fn drop_lift(&mut self, act: Option<&Act>) {
        let Some(span) = self.lowering else {
            return;
        };
        let Open::Lift {
            handling: CardHandling::Library { side, .. },
        } = span
        else {
            return;
        };
        let leaves = |act: &Act| {
            matches!(act, Act::Fly { from: ZoneName::Library, object, .. }
                | Act::Appear { from: ZoneName::Library, object, .. }
                if self.table.piles(side).library.contains(&object.slot))
        };
        if act.is_some_and(leaves) {
            return;
        }
        self.lowering = None;
        self.open = false;
        self.span(Span::End, span);
        self.open = false;
    }

    /// Closes the script's spans, in a last beat: the arrows and lines its table calls for,
    /// and the lift of the cards the opponent is now handling. A view that ends the game
    /// then leaves the table to be seen, in a beat of its own, before the result covers it:
    /// a `dwell` on the player who lost, or on the viewer where no one did.
    pub(super) fn close(&mut self, view: &PlayerView) {
        self.open = false;
        // The records are the view's now: only its own aimless attackers have no line.
        self.aimless = self.pending.to_vec();
        self.sync();
        if let Some(handling) = lift_of(view.handling) {
            let held = self.spans.iter().any(
                |span| matches!(*span, Open::Lift { handling: held } if continues(held, handling)),
            );
            if !held {
                self.span(Span::Begin, Open::Lift { handling });
            }
        }
        let stack: Vec<Subject> = self.table.stack.iter().map(Entry::subject).collect();
        self.broken.retain(|(from, _)| stack.contains(from));
        if let Status::Over { outcome } = &view.status {
            // The loser is the last to lose: the one player besides the winner who never left
            // the game, which ended as they lost.
            let (player, loss) = match outcome {
                OutcomeView::Win { winner, reason, .. } => (
                    (view.players.sides())
                        .find(|(side, p)| side != winner && p.left.is_none())
                        .map_or(Side::OPPONENT, |(side, _)| side),
                    Some(*reason),
                ),
                _ => (Side::YOU, None),
            };
            // Arena keeps the spell or ability that ended the game on the stack while the
            // loser's avatar bursts, and it leaves only as the result covers the table
            // (`XQi0k3X_Zu0` 15:09.0 to 15:12.5, Thassa's Oracle's trigger). So the last
            // beats, when all they do is take things off the stack, play after the dwell.
            let leaving = self.stack_leaving();
            let (beats, ends) = (self.beats.split_off(leaving), self.ends.split_off(leaving));
            self.open = false;
            self.emit(
                Act::Dwell {
                    subject: Subject::Player { player },
                    loss,
                },
                None,
            );
            self.open = false;
            self.beats.extend(beats);
            self.ends.extend(ends);
        }
    }

    /// Where the script's last run of beats begins in which every step takes a spell or
    /// an ability off the stack: the number of beats, where the last beat does anything else.
    fn stack_leaving(&self) -> usize {
        let leaves = |step: &Step| {
            matches!(
                step.act,
                Act::Vanish {
                    from: ZoneName::Stack,
                    ..
                } | Act::Fly {
                    from: ZoneName::Stack,
                    ..
                }
            )
        };
        let run = self
            .beats
            .iter()
            .rev()
            .take_while(|beat| !beat.is_empty() && beat.iter().all(leaves))
            .count();
        self.beats.len() - run
    }

    /// The script's beats: each beat of steps after the beat of the spans that end before it.
    pub(super) fn beats(&mut self) -> Vec<Vec<Step>> {
        let ends = std::mem::take(&mut self.ends);
        let beats = std::mem::take(&mut self.beats);
        ends.into_iter()
            .zip(beats)
            .flat_map(|(ends, beat)| [ends, beat])
            .filter(|beat| !beat.is_empty())
            .collect()
    }
}
