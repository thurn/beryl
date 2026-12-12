//! [`Malformed`]: what the definition check refuses, and how its build failure says it.

// Named only by the rustdoc links below.
#[cfg(doc)]
use crate::{
    ability::Ability,
    continuous::{MODIFY_PARTS, Modification},
    definition::Face,
    effect::{Amount, Condition, Effect, Objects, Players},
    filter::Filter,
};

/// What is wrong with a definition.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Malformed {
    /// An [`Amount::DividedBy`] has a zero divisor.
    ZeroDivisor,
    /// A single-faced card or meld component defines a different number of faces.
    ExpectedOneFace,
    /// A card with an alternate set of printed characteristics lacks exactly two faces.
    ExpectedTwoFaces,
    /// A split card with fuse must define its combined spell after its printed halves.
    ExpectedFusedFace,
    /// A face's generated use does not agree with its definition.
    FaceUse,
    /// [`Objects::Target`] or [`Players::Target`] of a target its ability does not have, or
    /// of the other kind: an object where the ability targets a player, or a player where it
    /// targets an object ([CR 115.1](https://yawgatog.com/resources/magic-rules/#R1151)).
    Target,
    /// [`Players::ThatPlayer`] outside an [`Effect::ForEachPlayer`] and the body (not the
    /// condition) of a replacement of draws or an event that names a player: no player the
    /// instruction can refer to. In a mana-value casting prohibition it refers to the caster.
    ThatPlayer,
    /// [`Objects::Each`] outside an [`Effect::ForEachObject`]: no object it can refer to.
    Each,
    /// [`Players::DefendingPlayer`] outside a triggered ability on its creature's attack
    /// ("Whenever this creature attacks", "Whenever equipped creature attacks"): the only
    /// abilities that record which player the creature attacks.
    DefendingPlayer,
    /// [`Condition::Paid`] of a kind of cost its face has no [`crate::CastingOption`] for
    /// (including [`crate::CastingKind::SecondKicker`] without two kicker options), a face
    /// with more than two [`crate::CastingOption::Kicker`] entries, or [`Amount::TimesKicked`]
    /// on a face without [`crate::CastingOption::Multikicker`], or madness's discard
    /// ([`crate::Ability::madness`]) on a face without [`crate::CastingOption::Madness`] or
    /// outside the hand.
    Paid,
    /// [`Modification::Grant`] of an ability past the end of its face's [`Face::grants`].
    Grant,
    /// [`Modification::LoseAbility`] of an ability past the end of its face's abilities, or
    /// said by anything but a static ability of the permanent about itself: the index names
    /// an ability of the face it is printed on.
    Lost,
    /// A battlefield entry under the control of players that may be several ("each player",
    /// "each opponent"): a permanent has one controller.
    Under,
    /// A continuous effect that does nothing: no modification.
    NoModification,
    /// A resolving continuous effect of more parts than [`MODIFY_PARTS`].
    Parts,
    /// An [`Effect::CreateCopies`], an [`Effect::BecomeCopy`], an [`Effect::CopySpell`] or an enter-as-a-copy
    /// replacement naming a copy exception its face does not list ([`Face::excepts`]), or an
    /// exception giving an ability the face does not list in [`Face::grants`].
    Copy,
    /// [`Effect::AddMana`] or [`Effect::AddProduct`] outside a mana ability, whose activator
    /// chooses the kind
    /// ([CR 605.1a](https://yawgatog.com/resources/magic-rules/#R6051a)). Other effects use
    /// [`Effect::AddManaOfKind`] or ask on resolution with [`Effect::AddManaInAnyCombination`].
    AddMana,
    /// [`Effect::EndTurn`] in a replacement ability, where no spell or ability is resolving.
    EndTurn,
    /// [`Effect::RestartGame`] or [`Effect::Subgame`] outside a spell or nonmana ability.
    NewGame,
    /// [`Effect::CounterInto`] a zone other than exile or the top of its owner's library, which
    /// are the places the engine puts a countered spell instead of its owner's graveyard.
    Countered,
    /// [`Effect::Delay`] of an ability its face does not have, or of one that is not a
    /// delayed triggered ability ([`crate::Trigger::next`]): nothing would wait for it. Or
    /// one carrying a set named by what is in it ([`Objects::All`] and the like), where it
    /// carries one object. Or [`Effect::Reflexive`] of an ability that is not written with
    /// [`crate::Trigger::REFLEXIVE`], or an [`Effect::Delay`] of one that is. Or
    /// [`Effect::GrantTrigger`] of an ability whose trigger states no duration
    /// ([`crate::Trigger::until`]), or an [`Effect::Delay`] of one that does.
    Delayed,
    /// A batched trigger must listen for a supported zone change with a plural subject, or for
    /// counters put.
    BatchedTrigger,
    /// [`Amount::Carried`] or [`Objects::Carried`] in an ability that is not a delayed
    /// triggered ability: no effect made it, so it carries nothing.
    Carried,
    /// [`Amount::SpellsCastBefore`] outside a "when you cast this spell" triggered ability,
    /// the one ability that keeps it as it triggers.
    CastBefore,
    /// [`Objects::TriggeredOn`] in an ability that is not triggered: no event was about anything.
    TriggeredOn,
    /// [`Effect::Choose`] with a prompt that is not a pick of one object, which is the one
    /// choice the interpreter asks; or a hidden pick that is not optional, or not among the
    /// cards of a hand or library each player has ([`Objects::InZoneOf`]), the one kind of
    /// candidates whose filter determinization deals a hidden pick's card from.
    Chosen,
    /// [`Objects::InZoneOf`] a zone the players share: each has a library, a hand and a graveyard
    /// of their own, and no other ([CR 400.1](https://yawgatog.com/resources/magic-rules/#R4001)).
    ZoneOf,
    /// [`Effect::PermitCast`] for a duration other than this turn or for as long as the card
    /// stays where it is, which are the two a permission lasts.
    Permitted,
    /// A cast offer names multiple players. Use [`Effect::ForEachPlayer`] to give each
    /// player a separate offer in turn order.
    CastPlayer,
    /// A mana-value limit requires a cast without paying its mana cost.
    CastLimit,
    /// Exiling or revealing from the top until a match only reads one library.
    ExilePlayer,
    /// [`Effect::Unless`] or [`Effect::CumulativeUpkeep`] with a cost the engine cannot take
    /// as an effect resolves. It can take mana alone, life alone, the discard of one card
    /// from a hand, or the sacrifice of one permanent.
    Cost,
    /// [`Effect::Fateseal`] of a number of cards other than one, which is all the engine fateseals.
    Fateseal,
    /// A [`crate::Governed::SpellCap`] the engine cannot count. The engine counts every spell
    /// a player cast this turn, so it can cap all spells at any number, and it notes whether
    /// the player cast a noncreature spell, so it can cap noncreature spells at one.
    SpellCap,
    /// A prohibition on casting from a zone or entering from one lacks a valid source zone
    /// or uses permissive timing.
    Rules,
    /// What an object was, asked after an instruction of the same effect moved it, where the
    /// interpreter keeps no such answer
    /// ([CR 608.2h](https://yawgatog.com/resources/magic-rules/#R6082h)): "the effect uses
    /// the object's last known information." It keeps a moved target's controller, power,
    /// toughness, mana value and counters, and who controlled each of [`Objects::Those`].
    /// So this is [`Condition::Is`], [`Condition::EnteredThisTurn`] or [`Condition::Token`]
    /// of a target, the ability's source, what that is attached to or what it triggered on,
    /// once moved, and the controller, the owner or a number of any of those but a target.
    LastKnown,
    /// [`Objects::Everywhere`] anywhere but a static ability's continuous effect with no "as
    /// long as", whose parts change only card types, subtypes and colors (layers 4 and 5) or
    /// grant escape. Those are what the kernel's query applies to an object off the
    /// battlefield, which has no layer results to hold any other change, and escape, which
    /// the casting rules ask of a card in a graveyard.
    Everywhere,
    /// An off-battlefield self-static ability that changes something outside the supported
    /// card types, subtypes, colors, and base power and toughness.
    OffBattlefieldSelfStatic,
    /// [`Modification::AddChosenColor`] in a resolving effect: the chosen color is one the
    /// permanent with a static ability remembers, and a resolving effect has no such
    /// permanent.
    ChosenColor,
    /// An [`Ability::room`] that leads to a room its face does not have, or on a face that is
    /// no dungeon.
    Room,
    /// A [`crate::Rewrite::EntersWithCounters`] of an amount other than a number, X, or a
    /// count of the cards exiled with the permanent (those exiled to pay its spell's cost),
    /// which is all the engine reads as a permanent enters.
    EntersWith,
    /// [`Filter::ManaValueIs`] anywhere outside a cast trigger's subject (`Trigger::casts`):
    /// only the cast-trigger matcher evaluates its [`Amount`].
    ManaValueIs,
    /// A comparison reserved for an upper limit on the mana value of a spell being cast.
    ManaValueGreaterThan,
    /// An instruction that needs its ability's source object (`Effect::DealDamage`,
    /// `Effect::FlipCoin`, `Effect::ExileLinked`, `Effect::ExileUntilThisLeaves`,
    /// `Effect::Mutate`, or `Effect::PutOntoBattlefield` with `attacking` or `linked`) in an
    /// ability that has no source: a dungeon room (CR 309.4c), an emblem's ability, or a
    /// designation's ability.
    NeedsSource,
    /// A face with [`crate::Keywords::FLANKING`] that lists no [`Ability::flanking`], or one
    /// that lists the ability without the bit: "a creature without flanking" asks the bit,
    /// and the ability is what flanking does, so a face with flanking has both.
    Flanking,
    /// A continuous effect that adds [`crate::Keywords::FLANKING`] without granting an
    /// [`Ability::flanking`] of its face's [`Face::grants`], or grants that ability without
    /// adding the bit.
    FlankingGrant,
    /// An [`crate::Effect::CreateSizedTokens`] whose token has no [`Ability::sized_by_x`] on its
    /// one face: the size would make no token X/X.
    SizedToken,
    /// A vocabulary entry that is declared so that the tickets building its mechanism can
    /// work in parallel, but that no game carries out yet: the name of the entry. The
    /// mechanism's change removes the refusal.
    NotYet(&'static str),
    /// A [`crate::StackEffect::Ward`] outside an ability whose trigger is
    /// [`crate::TriggerEvent::BecomesTargetOfSpellOrAbility`], or with a cost the engine
    /// cannot ask for as it resolves. It can take {N}, N life, {N} and N life, the discard of
    /// one card, or the sacrifice of one or more permanents, with no X.
    WardCost,
    /// A [`crate::StackEffect::ChangeTargets`] whose spell or ability is not one of its
    /// ability's targets on the stack, or "change the target" of a target without
    /// [`crate::TargetSpec::single_target`].
    ChangeTargets,
    /// [`crate::Duration::WhileControlled`] or [`crate::Duration::WhileAttached`] on an
    /// instruction that affects no object whose controller or attachment it could follow: only
    /// [`Effect::Modify`] and [`Effect::ChangeText`] take them.
    WhileControlled,
    /// A face lists [`Ability::suspend`] without [`crate::SUSPEND_UPKEEP`] and
    /// [`crate::SUSPEND_CAST`] right after it, or one of those two without suspend before it.
    Suspend,
    /// A craft ability ([`Ability::craft`]) of another shape than the rules give it, or
    /// [`crate::CostPart::Materials`] in the cost of any other ability.
    Craft,
    /// An [`Effect::RollDie`] whose die has no sides, or whose results table has rows that
    /// overlap, leave a result between 1 and the die's sides out, or name a result outside it.
    /// An empty table is allowed: a roll whose result only a later instruction reads.
    DieTable,
    /// A face with the subtype Siege does not list [`Ability::siege`] exactly once, or a face
    /// without it lists it (see CR 310.12b).
    Siege,
    /// A face with [`crate::CastingOption::Megamorph`] or [`crate::CastingOption::Disguise`]
    /// that is no creature card: the face-down routes turn up only a creature card.
    FaceDownCost,
}

impl Malformed {
    /// What is wrong and what to change in the card file, as the build failure says it. A
    /// card writer reads it with the card file open, so it names the builder, the entry or
    /// the field to change.
    #[allow(clippy::too_many_lines)] // One exhaustive match, a message per variant.
    pub const fn says(self) -> &'static str {
        match self {
            Malformed::Flanking => {
                "a face with flanking has both halves: add `Keywords::FLANKING` to `.keywords(...)` and `Ability::flanking()` to `.abilities(...)`, or neither"
            }
            Malformed::FlankingGrant => {
                "a grant of flanking has both halves: list `Modification::AddKeywords(Keywords::FLANKING)` beside a `Modification::grant(n)` of an `Ability::flanking()` in the face's `.grants(...)`, or neither"
            }
            Malformed::ZeroDivisor => "`Amount::DividedBy` requires a positive divisor in `by`",
            Malformed::ExpectedOneFace => {
                "this card's shape takes exactly one `Face`: remove the extra faces from `card(...)`, or pass the card's printed shape to `card_with_shape`"
            }
            Malformed::ExpectedTwoFaces => {
                "this card's shape takes two faces: list the back face after the front face in `card_with_shape`"
            }
            Malformed::ExpectedFusedFace => {
                "a split card with fuse takes three faces: its two halves, then `Face::fused(...)` for the combined spell"
            }
            Malformed::FaceUse => {
                "the faces are out of order: list the card's generated printed faces front first, then any `Face::prototyped()`, `Face::bestowed()` or `Face::fused(...)` face"
            }
            Malformed::Target => {
                "an `Objects::Target(n)` or `Players::Target(n)` has no matching target: give the ability a `TargetSpec` at index n in `.targeting(...)`, of a player kind for `Players::Target` and an object kind for `Objects::Target`, with `count` at least the number required; an ability target's filter is `Filter::Any`, and divided damage needs a `TargetSpec` ranging from zero or one to the fixed damage total"
            }
            Malformed::ThatPlayer => {
                "`Players::ThatPlayer` names no player here: use it only inside `for_each_player(...)`, in the effect of a replacement of draws or in a cast, discard or combat damage to a player trigger, and otherwise name the player (`you()`, `Players::Target(n)`, `Players::ControllerOf(...)`)"
            }
            Malformed::Each => {
                "`Objects::Each` names no object here: use it only inside `for_each_object(...)`, and otherwise name the objects (`those()`, `Objects::Target(n)`)"
            }
            Malformed::DefendingPlayer => {
                "`Players::DefendingPlayer` names no player here: use it only in a triggered ability on this creature's or the equipped or enchanted creature's attack (`Trigger::ATTACKS`), which records the player that creature attacks"
            }
            Malformed::Paid => {
                "`Condition::Paid` (or `Amount::TimesKicked`) asks about a cost the face cannot be cast with, or the face lists more than two `CastingOption::Kicker` entries: add the matching `CastingOption` to the face's `.casting(...)` (two kickers for `CastingKind::SecondKicker`, `CastingOption::Multikicker` for `Amount::TimesKicked`), or remove the condition"
            }
            Malformed::Grant => {
                "`Modification::Grant(ix)` points past the face's `.grants(...)`: add the granted ability to `.grants(...)`, or fix the index"
            }
            Malformed::Lost => {
                "`Modification::LoseAbility(ix)` belongs in a static ability whose `LayerSpec` affects `Objects::This`, and its index must name one of the face's own `.abilities(...)`"
            }
            Malformed::Under => {
                "the controller named by `PutOnto::under` or `return_transformed_under(...)` may be several players: name one player, or wrap the instruction in `for_each_player(...)` and put it under `Players::ThatPlayer`"
            }
            Malformed::NoModification => {
                "a `LayerSpec` or an `Effect::Modify` lists no `Modification`: add what it changes, or remove it"
            }
            Malformed::Parts => {
                "an `Effect::Modify` lists more modifications than `MODIFY_PARTS`: split it into two `Effect::Modify` instructions in a `sequence(...)`"
            }
            Malformed::Copy => {
                "a copy names a `CopyException` past the face's `.excepts(...)`, or a `CopyChange::Has(ix)` names an ability past its `.grants(...)`: add the exception or the ability to the face, or fix the index"
            }
            Malformed::AddMana => {
                "`Effect::AddMana` and `Effect::AddProduct` let the activator choose the kind, which only a mana ability (`Ability::mana`, `Ability::mana_of`) can do: use `Effect::AddManaOfKind` for a fixed kind or `Effect::AddManaOfOneColor` or `Effect::AddManaInAnyCombination` to ask on resolution"
            }
            Malformed::NewGame => {
                "`Effect::RestartGame` and `Effect::Subgame` belong in a spell or an activated or triggered ability: move them out of the replacement or mana ability"
            }
            Malformed::EndTurn => {
                "`Effect::EndTurn` cannot be in a replacement ability: move it to a spell, or an activated or triggered ability"
            }
            Malformed::Countered => {
                "`Effect::CounterInto` takes only `Zone::Exile` or `Zone::Library`: escalate any other zone in `data/card-escalations.json`"
            }
            Malformed::Cost => {
                "an `Effect::Unless` or cumulative upkeep cost must be mana alone, life alone, the discard of one card from hand, or the sacrifice of one permanent: escalate any other cost in `data/card-escalations.json`"
            }
            Malformed::Fateseal => {
                "`Effect::Fateseal` takes only `Amount::Fixed(1)`: escalate any other count in `data/card-escalations.json`"
            }
            Malformed::SpellCap => {
                "`Governed::SpellCap` caps either `Filter::Any` at any limit or noncreature spells (`Filter::Not(&Filter::Types(Types::CREATURE))`) at one: escalate any other cap in `data/card-escalations.json`"
            }
            Malformed::Rules => {
                "a prohibition on casting or entering from a zone needs valid source zones and `When::Never`"
            }
            Malformed::LastKnown => {
                "a condition or amount reads an object that an earlier instruction of the same effect moved: read it before the move, or read it of a target or `Objects::Those`, whose controller and numbers are kept"
            }
            Malformed::Delayed => {
                "`Effect::Delay` or `Effect::ExtraTurn` must name, by index, one of the face's own abilities whose trigger is delayed (`Trigger::next()`; for an extra turn, a step trigger of that turn), and a delay carries one object, not a set such as `Objects::All`. `Effect::Reflexive` must name one whose trigger is `Trigger::REFLEXIVE`, which no `Effect::Delay` may name. `Effect::GrantTrigger` must name one whose trigger states a duration (`Trigger::until`), which no `Effect::Delay` may name"
            }
            Malformed::Carried => {
                "`Objects::Carried` and `Amount::Carried` work only in a delayed triggered ability (`Trigger::next()`), and `Amount::Carried` also in a damage or life-gain trigger: name the object or the amount directly here"
            }
            Malformed::CastBefore => {
                "`Amount::SpellsCastBefore` works only in a \"when you cast this spell\" trigger (`TriggerEvent::Casts` with `Subject::This`): move the instruction there"
            }
            Malformed::BatchedTrigger => {
                "a batched trigger needs a filtered subject and a supported zone-change event"
            }
            Malformed::TriggeredOn => {
                "`Objects::TriggeredOn` needs a triggered ability, and `ExileMatch::SharesTypeWithTriggeringSpell` a cast trigger: move the instruction into one"
            }
            Malformed::Chosen => {
                "`Effect::Choose` must pick exactly one object (a pick prompt with `most` 1), and a hidden pick must be optional and among the cards of a hand or library (`Objects::InZoneOf`)"
            }
            Malformed::ZoneOf => {
                "`Objects::InZoneOf` takes only `Zone::Battlefield`, `Zone::Library`, `Zone::Hand` or `Zone::Graveyard`: for exile or the stack, use `Objects::All`"
            }
            Malformed::Permitted => {
                "`Effect::PermitCast` takes `Duration::EndOfTurn`, or `Duration::Indefinite` for as long as the card stays exiled: change the duration, or escalate the card in `data/card-escalations.json`"
            }
            Malformed::CastPlayer => {
                "`Effect::MayCast` names one player: wrap it in `for_each_player(...)` with `Players::ThatPlayer` to give each player an offer in turn order"
            }
            Malformed::CastLimit => {
                "an `Effect::MayCast` with `free_below` must also set `free: true`"
            }
            Malformed::ExilePlayer => {
                "`Effect::ExileUntil` and `Effect::RevealUntil` read one library: name one player, or wrap it in `for_each_player(...)` with `Players::ThatPlayer`"
            }
            Malformed::ChosenColor => {
                "`Modification::AddChosenColor` works only in a static ability: in a resolving `Effect::Modify`, name the color with `Modification::AddColorWords`"
            }
            Malformed::Room => {
                "an `Ability::room` belongs on a face of type Dungeon, and each name in its `leads_to` must be the name of another `Ability::room` of the same face, as the card prints it"
            }
            Malformed::EntersWith => {
                "`Replacement::enters_with_counters` takes `&Amount::Fixed(n)`, `&Amount::X`, `&Amount::TimesKicked` on a face with multikicker, or `&Amount::Count` of `Objects::ExiledWithThis` (or of `Objects::Matching` over it): escalate any other amount in `data/card-escalations.json`"
            }
            Malformed::OffBattlefieldSelfStatic => {
                "an off-battlefield self-static ability can add card types, subtypes, or colors, or set base power and toughness"
            }
            Malformed::Everywhere => {
                "`Objects::Everywhere` works only as what a static ability's `LayerSpec` affects, with no condition and with modifications that change only types, subtypes or colors, or grant escape: elsewhere, use `Objects::All` with a zone"
            }
            Malformed::ManaValueGreaterThan => {
                "`Filter::ManaValueGreaterThan` works only in a rule that prohibits casting spells"
            }
            Malformed::ManaValueIs => {
                "`Filter::ManaValueIs` works only as the subject filter of a cast trigger (`Trigger::casts`): elsewhere, use `Filter::ManaValueAtMost` or `Filter::ManaValueAtMostX`, or escalate the card in `data/card-escalations.json`"
            }
            Malformed::NeedsSource => {
                "a dungeon room, an emblem's ability or a designation's ability has no source object, so it cannot use `Effect::DealDamage`, `Effect::FlipCoin`, `Effect::ExileLinked`, `Effect::ExileUntilThisLeaves`, `Effect::Mutate`, or `Effect::PutOntoBattlefield` with `attacking` or `linked`: use an instruction that needs no source, or escalate the card in `data/card-escalations.json`"
            }
            Malformed::WardCost => {
                "`Ability::ward` takes `Cost::mana` of fixed mana, `CostPart::Life(n)` alone or with fixed mana, one `CostPart::discard`, or one `CostPart::sacrifice` or `CostPart::sacrifice_n`, and `Effect::OnStack(StackEffect::Ward)` belongs only in `Ability::ward`: escalate any other ward cost in `data/card-escalations.json`"
            }
            Malformed::ChangeTargets => {
                "`StackEffect::ChangeTargets` changes the targets of its ability's target spell or ability (`Objects::Target` of a spec that can choose a spell or an ability on the stack), and `TargetChange::ChangeTheTarget` needs that spec to be `with_a_single_target()`"
            }
            Malformed::WhileControlled => {
                "`Duration::WhileControlled` (\"until you lose control of the spell or the permanent it becomes\") and `Duration::WhileAttached` (\"until it becomes unattached\") work only with `Effect::Modify` and `Effect::ChangeText`"
            }
            Malformed::Suspend => {
                "`Ability::suspend(n, cost)` is followed by `SUSPEND_UPKEEP` and `SUSPEND_CAST`, in that order, and neither appears without it"
            }
            Malformed::Craft => {
                "craft is `Ability::craft(Cost::of(mana, &CostPart::craft(Chosen::materials(filter, measure))))` as written, and `CostPart::Materials` belongs only in it"
            }
            Malformed::DieTable => {
                "`Effect::RollDie` rolls a die of at least one side, and its rows (`row(low, high, ...)`), in order, cover 1 to the die's sides once each, with \"N+\" written last as `row_up(N, ...)`: fix the row bounds"
            }
            Malformed::SizedToken => {
                "`Effect::CreateSizedTokens` creates a token of one face that has `Ability::sized_by_x()` and `*`/`*` power and toughness"
            }
            Malformed::Siege => {
                "every face with the subtype Siege lists `Ability::siege()` once, its intrinsic ability, and no other face lists it"
            }
            Malformed::FaceDownCost => {
                "`CastingOption::Megamorph` and `CastingOption::Disguise` belong on a creature card's face: a card cast face down with them turns face up as a creature"
            }
            Malformed::NotYet(_) => {
                "this vocabulary entry is declared, but no game carries it out until its mechanism is built (the entry is named in the error): build the mechanism and remove its refusal from `check`, or escalate the card in `data/card-escalations.json`"
            }
        }
    }
}
