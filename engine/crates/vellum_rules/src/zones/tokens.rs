//! Tokens ([CR 111]).
//!
//! [CR 111]: https://yawgatog.com/resources/magic-rules/#R111
//!
//! Implements: CR 111, CR 506.3b, CR 506.3c, CR 508.4, CR 701.7a, CR 707.8a

pub(crate) mod stack;

use vellum_card::{Amount, ExceptIx, Objects, Players};

use vellum_kernel::Number as _;

use crate::PlayerSet;
use crate::additions::Addition;
use crate::bitboard::Bitboard;
use crate::card::{CardDef, FaceIx, Part, Prompt, Purpose, Stop};
use crate::combat;
use crate::decision::Opt;
use crate::fixed::Full;
use crate::game::Game;
use crate::ids::{Seat, SlotId};
use crate::interpret::choices;
use crate::interpret::{Outcome, Run};
use crate::layout::{Layout, Queue};
use crate::query::Copiable;
use crate::replacement::event::{self, Entry, Event, Reason};
use crate::resolution::Resolution;
use crate::state::{AttackTarget, TARGETS, Zone};
use crate::table::GameTable;

/// How a token is created.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct TokenEntry {
    pub tapped: bool,
    /// Created attacking this player (CR 508.4): never declared, so no attack triggers.
    pub attacking: Option<Seat>,
}

/// The copiable values of a predefined token ([CR 111.10]), which the game's table holds as it
/// holds a card.
///
/// # Panics
///
/// If the table lacks it: a card's tokens must be listed in its `tokens`.
///
/// [CR 111.10]: https://yawgatog.com/resources/magic-rules/#R11110
pub fn predefined<L: Layout>(t: &GameTable, def: &'static CardDef) -> Copiable<L> {
    let card = t.index_of(def);
    Copiable::of_card(card.expect("a token missing from its card's tokens"))
}

/// Creates `count` tokens with the copiable values `what` under `controller`'s control: a
/// predefined token's ([`predefined`]), or those of what the tokens copy. Returns the tokens.
///
/// [CR 111.1](https://yawgatog.com/resources/magic-rules/#R1111): "Some effects put tokens onto the
/// battlefield." [CR 111.2]: "The player who creates a token is its owner."
/// See [CR 707.2]: "the copy acquires the copiable values of the original object's characteristics".
///
/// The tokens take free slots from the shared pool (architecture §4.2) and enter as one
/// event; then one `TokensCreated` event follows for "whenever you create one or more".
///
/// [CR 111.2]: https://yawgatog.com/resources/magic-rules/#R1112
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
#[inline]
pub fn create<L: Layout>(
    game: &mut Game<'_, L>,
    controller: Seat,
    what: Copiable<L>,
    count: L::Count,
    how: TokenEntry,
) -> Result<Bitboard<L::Slot>, Full> {
    create_batch(game, controller, what, count, how.entry(), true)
}

/// Creates `count` tokens with the copiable values `what` under `controller`'s control, each
/// in its own slot, entering as `entry` says: with counters on them (as incubate's Incubator
/// enters, see CR 122.6) or attached to an object (as a Role is created, see CR 303.4f).
/// Returns the tokens, which are fewer than `count` where an Aura could not enter
/// (see CR 303.4i).
pub(crate) fn create_entering<L: Layout>(
    game: &mut Game<'_, L>,
    controller: Seat,
    what: Copiable<L>,
    count: L::Count,
    entry: Entry<L>,
) -> Result<Bitboard<L::Slot>, Full> {
    create_batch(game, controller, what, count, entry, false)
}

impl TokenEntry {
    /// How tokens created so enter the battlefield.
    fn entry<L: Layout>(self) -> Entry<L> {
        Entry {
            tapped: self.tapped,
            attacking: self.attacking.map(AttackTarget::Player),
            ..Entry::default()
        }
    }
}

fn create_batch<L: Layout>(
    game: &mut Game<'_, L>,
    controller: Seat,
    what: Copiable<L>,
    count: L::Count,
    entry: Entry<L>,
    may_stack: bool,
) -> Result<Bitboard<L::Slot>, Full> {
    // See CR 800.4b: "If a token would be created under the control of a player who has left
    // the game, no token is created."
    if game.state.has_departures() && !game.state.players().contains(controller) {
        return Ok(Bitboard::EMPTY);
    }
    // Every caller creates tokens from an effect, so `by_effect` is true.
    let count = crate::replacement::tokens(
        game,
        crate::replacement::Tokens {
            controller,
            count,
            by_effect: true,
        },
    )?;
    let (s, t) = (&mut *game.state, game.table);
    let count_u64 = vellum_kernel::UnsignedNumber::to_u64(count);
    let mut tokens = Bitboard::EMPTY;
    // A copy of a double-faced permanent enters with the same face up (CR 707.8a).
    let mut face = FaceIx::FRONT;
    if may_stack && count_u64 > 1 && stack::can_stack(t, &what) {
        let slot = L::Slot::pool()
            .find(|&slot| s.object(slot).zone() == Zone::Nowhere)
            .ok_or(Full::here())?;
        tokens.insert(slot);
        face = what.record(t).1;
        s.make_token_stack(t, slot, controller, what, count_u64)?;
    } else {
        let mut free = L::Slot::pool().filter(|&slot| s.object(slot).zone() == Zone::Nowhere);
        for _ in 0..vellum_kernel::UnsignedNumber::to_usize(count) {
            let slot = free.next().ok_or(Full::here())?;
            tokens.insert(slot);
        }
        // Each token is made in its own slot, with no event; they enter together below, in the
        // batch's order. They are the first `count` free slots of the pool, so the walk stops at
        // the last of them rather than looking at every slot of the pool.
        let made = L::Slot::pool().filter(|&slot| tokens.contains(slot));
        for slot in made.take(vellum_kernel::UnsignedNumber::to_usize(count)) {
            face = s.make_token(t, slot, controller, what)?;
        }
    }
    let entry = Entry { face, ..entry };
    let (to, reason) = (Zone::Battlefield, Reason::Created);
    event::move_batch(s, t, game.sink, tokens, to, reason, entry)?;
    // An Aura token that could not enter attached was never created (see CR 303.4i).
    let tokens = if entry.attach.is_some() {
        tokens.filter(|slot| s.object(slot).zone() == Zone::Battlefield)
    } else {
        tokens
    };
    game.settle(Event::TokensCreated { controller, tokens })?;
    Ok(tokens)
}

/// Creates `count` tokens with the copiable values `what` under `controller`'s control, tapped and
/// attacking one of `defending`, or a planeswalker one of them controls. As they enter, their
/// controller chooses which ([CR 508.4]): "If a creature is put onto the battlefield attacking, its
/// controller chooses which defending player, planeswalker a defending player controls, or battle a
/// defending player protects it's attacking as it enters the battlefield". Only the attacking
/// player's creatures can be ([CR 506.3b]): "If an effect would put a creature onto the battlefield
/// attacking under the control of any player except an attacking player, that creature does enter
/// the battlefield, but it's never considered to be an attacking creature."
/// See [CR 506.2]: "During the combat phase, the active player is the attacking player". Nor can they attack a player who is
/// not a defending player ([CR 506.3c]): the creature "does enter the battlefield, but it's never
/// considered to be an attacking creature."
///
/// The controller chooses for each token from the defending players it may attack and the
/// planeswalkers of the defending players ([`combat::attack_targets`]). Returns the tokens.
///
/// [CR 508.4]: https://yawgatog.com/resources/magic-rules/#R5084
/// [CR 506.3b]: https://yawgatog.com/resources/magic-rules/#R5063b
/// [CR 506.2]: https://yawgatog.com/resources/magic-rules/#R5062
/// [CR 506.3c]: https://yawgatog.com/resources/magic-rules/#R5063c
pub fn create_attacking<L: Layout>(
    game: &mut Game<'_, L>,
    resolution: &mut Resolution<'_, L>,
    controller: Seat,
    what: Copiable<L>,
    count: L::Count,
    defending: PlayerSet,
) -> Result<Bitboard<L::Slot>, Stop> {
    let s = &*game.state;
    let attacking = (combat::in_combat(s.turn().step()) && s.turn().active() == controller)
        .then(|| {
            let attackable = defending.filter(|player| s.defending_players().contains(player));
            s.players_in_turn_order(attackable).next()
        })
        .flatten();
    let how = TokenEntry {
        tapped: true,
        attacking,
    };
    let opts = attacking
        .map(|_| {
            let mut opts = combat::attack_targets(game.state)?;
            opts.retain(|opt| !matches!(opt, Opt::AttackPlayer(p) if !defending.contains(*p)));
            Ok::<_, Full>(opts)
        })
        .transpose()?;
    let choices = opts.as_ref().filter(|opts| opts.len() > 1);
    // With several defenders, each token needs its own slot so it can attack independently.
    let tokens = create_batch(
        game,
        controller,
        what,
        count,
        how.entry(),
        choices.is_none(),
    )?;
    if let Some(opts) = choices {
        // Show the tokens while their controller chooses. As with other choices during
        // resolution, the engine replays the instruction with each answer as it arrives.
        let aim = Prompt::new(Purpose::Attack).part(Part::Aim);
        for &slot in game.state.in_game_order(game.table, tokens)?.iter() {
            let aimed = Bitboard::single(slot);
            let chosen = choices::aim(game, resolution, controller, aimed, opts.as_slice(), aim)?;
            let target = if let Opt::AttackPlayer(player) = chosen {
                AttackTarget::Player(player)
            } else {
                let Opt::Defender(walker) = chosen else {
                    unreachable!("a defender")
                };
                // The player it was created attacking.
                let Some(walker) = walker else {
                    continue;
                };
                combat::battles::attacked(game.state, walker)
            };
            let token = game
                .state
                .permanent_at(slot)
                .expect("a token created attacking");
            game.state.choose_attacked(token, target);
        }
    }
    Ok(tokens)
}

/// [`Effect::CreateTokens`](vellum_card::Effect::CreateTokens): "[Player] creates [count] [token]
/// tokens" ([CR 701.7a]): "To create one or more tokens with certain characteristics, put the
/// specified number of tokens with the specified characteristics onto the battlefield." The outcome
/// is the tokens.
///
/// [CR 701.7a]: https://yawgatog.com/resources/magic-rules/#R7017a
pub(crate) fn create_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    token: &'static CardDef,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    create_entering_instruction(run, players, token, count, TokenEntry::default())
}

/// [`Effect::CreateTappedTokens`](vellum_card::Effect::CreateTappedTokens): "[Player] creates
/// [count] tapped [token] tokens". The tokens enter the battlefield tapped, so no permanent
/// becomes tapped (see [CR 603.2e]): "An ability that triggers when a permanent “becomes
/// tapped” or “becomes untapped” doesn't trigger if the permanent enters the battlefield in
/// that state." The outcome is the tokens.
///
/// [CR 603.2e]: https://yawgatog.com/resources/magic-rules/#R6032e
pub(crate) fn create_tapped_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    token: &'static CardDef,
    count: Amount,
) -> Result<Outcome<L>, Full> {
    let how = TokenEntry {
        tapped: true,
        attacking: None,
    };
    create_entering_instruction(run, players, token, count, how)
}

/// [`Effect::CreateSizedTokens`](vellum_card::Effect::CreateSizedTokens): "[Player] creates
/// [count] X/X [token] tokens, where X is [size]". The size is read once, as the instruction
/// begins, and each token remembers it as its X, which its characteristic-defining ability
/// makes its power and toughness (see [CR 111.3]): "The spell or ability that creates a token
/// may define the values of any number of characteristics for the token." The outcome is the
/// tokens.
///
/// [CR 111.3]: https://yawgatog.com/resources/magic-rules/#R1113
pub(crate) fn create_sized_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    sized: &vellum_card::SizedTokens,
) -> Result<Outcome<L>, Full> {
    let count = run.scene().amount(sized.count)?;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let size = run.scene().amount(sized.size)?;
    let mut tokens = Bitboard::EMPTY;
    for player in run.in_turn_order(sized.player) {
        let game = run.game();
        let what = predefined(game.table, sized.token);
        tokens |= create_sized(game, player, what, count, size)?;
    }
    Ok(Outcome::acted_on(run.state(), tokens))
}

/// Creates `count` tokens with the copiable values `what`, each remembering `x` as the X its
/// characteristic-defining ability reads (`Ability::sized_by_x`). With no X, the tokens are
/// created as any are.
fn create_sized<L: Layout>(
    game: &mut Game<'_, L>,
    controller: Seat,
    what: Copiable<L>,
    count: L::Count,
    x: L::Count,
) -> Result<Bitboard<L::Slot>, Full> {
    let entry = Entry {
        x,
        ..Entry::default()
    };
    create_batch(game, controller, what, count, entry, x.is_zero())
}

/// Each of `players`, in turn order, creates `count` tokens of `token`, entering as `how` says.
fn create_entering_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    token: &'static CardDef,
    count: Amount,
    how: TokenEntry,
) -> Result<Outcome<L>, Full> {
    let count = run.scene().amount(count)?;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let mut tokens = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let game = run.game();
        let what = predefined(game.table, token);
        tokens |= create(game, player, what, count, how)?;
    }
    Ok(Outcome::acted_on(run.state(), tokens))
}

/// [`Effect::CreateCopies`](vellum_card::Effect::CreateCopies): "[Player] creates [count] tokens
/// that are copies of [object]" (see [CR 707.2]): "the copy acquires the copiable values of the
/// original object's characteristics". Once the ability's source leaves or the effect
/// moves a target, the copy uses last-known information (see CR 608.2h). An exiled token
/// has ceased to exist ([CR 111.7]) and is copied all the same. The outcome is the tokens.
///
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
/// [CR 111.7]: https://yawgatog.com/resources/magic-rules/#R1117
pub(crate) fn create_copies_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    of: Objects,
    count: Amount,
    except: Option<ExceptIx>,
) -> Result<Outcome<L>, Full> {
    // See CR 707.9b: "The final set of values for that characteristic becomes part of the
    // copiable values of the copy." The exception is one the ability's own face lists, and
    // the copy takes it after those of what it copies (see CR 707.9b).
    let entry = &run.resolution().entry;
    let addition = except.map(|ix| Addition::new(entry.card(), entry.face(), ix));
    // Its color words read through the text changes of the spell or ability (see CR 612.1).
    let words = run.state().entry_words(entry);
    let table = run.game().table;
    let excepted = |what: Copiable<L>| match addition {
        Some(addition) => what.with_addition_read(addition, table, &words),
        None => Ok(what),
    };
    let count = run.scene().amount(count)?;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let who = run.scene().players(players);
    let mut created = Bitboard::EMPTY;
    let mut copy =
        |game: &mut Game<'_, L>, what: Copiable<L>, copies: L::Count, x| -> Result<(), Full> {
            let what = what.with_flipped_status(game.table, false);
            for player in game.state.players_in_turn_order(who) {
                created |= create_sized(game, player, excepted(what)?, copies, x)?;
            }
            Ok(())
        };
    let mut originals = run.permanents(of);
    if originals.is_empty() && matches!(of, Objects::This) {
        let what = run
            .scene()
            .departed_source_copiable()
            .unwrap_or_else(|| Copiable::of_card(run.resolution().entry.card()));
        copy(run.game(), what, count, L::Count::ZERO)?;
    }
    let scale_by_stack = !matches!(of, Objects::This);
    while let Some(object) = run.state().next_permanent(&mut originals) {
        let what = run.state().copiable(object.slot());
        let copies = if scale_by_stack {
            let mult = run.state().multiplicity(object.slot());
            if mult > 1 {
                let total = vellum_kernel::UnsignedNumber::to_u64(count)
                    .saturating_mul(mult)
                    .min(vellum_kernel::stacks::MAX_MULTIPLICITY);
                L::Count::try_from_u64(total).ok_or(Full::here())?
            } else {
                count
            }
        } else {
            count
        };
        let x = sized_x(table, what, run.state().x_of(object.slot()));
        copy(run.game(), what, copies, x)?;
    }
    // A target for each place at most, in the order they were chosen.
    let mut moved: L::Queue<_, TARGETS> = Default::default();
    for known in run.scene().moved(of) {
        if let Some(what) = known.copiable {
            moved.push_bounded((what, sized_x(table, what, known.x)));
        }
    }
    for &(what, x) in moved.as_slice() {
        copy(run.game(), what, count, x)?;
    }
    Ok(Outcome::acted_on(run.state(), created))
}

/// [`Effect::CreateAttackingTokens`](vellum_card::Effect::CreateAttackingTokens): "[Player]
/// creates [count] [token] tokens that are tapped and attacking [players] or a planeswalker
/// they control" (CR 508.4): [`create_attacking`]. The outcome is the tokens.
pub(crate) fn create_attacking_instruction<L: Layout>(
    run: &mut Run<'_, '_, L>,
    players: Players,
    token: &'static CardDef,
    count: Amount,
    attacking: Players,
) -> Result<Outcome<L>, Stop> {
    let count = run.scene().amount(count)?;
    if count.is_zero() {
        return Ok(Outcome::NOTHING);
    }
    let defending = run.scene().players(attacking);
    let mut tokens = Bitboard::EMPTY;
    for player in run.in_turn_order(players) {
        let (game, resolution) = run.resolving();
        let what = predefined(game.table, token);
        tokens |= create_attacking(game, resolution, player, what, count, defending)?;
    }
    Ok(Outcome::acted_on(run.state(), tokens))
}

/// The X a copy of a permanent whose copiable values are `what` and which remembers `x`
/// keeps: that of an X/X token (`Ability::sized_by_x`), whose size its creator defined as a
/// copiable value (see [CR 707.2]): "When copying an object, the copy acquires the copiable
/// values of the original object's characteristics". Any other permanent's X is its spell's,
/// which a copy does not have.
///
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
#[allow(
    clippy::disallowed_methods,
    reason = "whether the copiable values define their size by X is printed on their face"
)]
fn sized_x<L: Layout>(t: &GameTable, what: Copiable<L>, x: L::Count) -> L::Count {
    let sized = (what.face(t).abilities.iter()).any(vellum_card::Ability::is_sized_by_x);
    if sized { x } else { L::Count::ZERO }
}
