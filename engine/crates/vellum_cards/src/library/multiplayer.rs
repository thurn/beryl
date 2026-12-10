//! Multiplayer games ([CR 800]), attacking several players ([CR 802]) and the Commander
//! variant ([CR 903]). Every scenario is a three-seat Commander game whose commanders start in
//! the command zone, because the `XMage` test setup can put a commander nowhere else and can't
//! start a game with commander casts or commander damage already counted. P0's turn is
//! followed by P1's, then P2's.
//!
//! [CR 800]: https://yawgatog.com/resources/magic-rules/#R800
//! [CR 802]: https://yawgatog.com/resources/magic-rules/#R802
//! [CR 903]: https://yawgatog.com/resources/magic-rules/#R903

use vellum_engine::{DecisionKind, TurnStep, Zone};
use vellum_scenario::{Action, Assertion, GameFormat, P0, P1, P2, Pick, Scenario};
use vellum_scenario_types::{Player, Resolve, advance_to};

use crate::names;

const ADELINE: &str = names::ADELINE_RESPLENDENT_CATHAR;
const URZA: &str = names::URZA_LORD_HIGH_ARTIFICER;
const REKI: &str = names::REKI_THE_HISTORY_OF_KAMIGAWA;
const GRISELBRAND: &str = names::GRISELBRAND;
const BOLT: &str = names::LIGHTNING_BOLT;

/// A three-seat Commander game in its first turn, with each test-bed commander in its owner's
/// command zone.
const POD: Scenario = Scenario::new("pod")
    .seats(3)
    .format(GameFormat::Commander)
    .at(1, P0, TurnStep::PrecombatMain)
    .command_zone(P0, &[ADELINE])
    .command_zone(P1, &[URZA])
    .command_zone(P2, &[REKI]);

const fn attacks(attacker: Player, defender: Player) -> Action {
    attacker.answers(
        DecisionKind::AttackTarget,
        Pick::Player {
            player: defender.seat(),
        },
    )
}

/// As [CR 800.4a] says, "When a player leaves the game, all objects (see rule 109) owned by that
/// player leave the game and any effects which give that player control of any objects or players
/// end." P1 steals P2's Colossal Dreadmaw with Control Magic and then loses to Lightning Bolt.
/// Control Magic leaves the game with its owner, so Dreadmaw goes back to P2, and the game goes on
/// between P0 and P2.
///
/// [CR 800.4a]: https://yawgatog.com/resources/magic-rules/#R8004a
pub const LEAVE: &[Scenario] = &[POD
    .titled("a player who leaves the game takes their control effects with them")
    .interaction(&[names::COLOSSAL_DREADMAW, BOLT, ADELINE, URZA, REKI])
    .at(2, P1, TurnStep::PrecombatMain)
    .life(P1, 3)
    .hand(P1, &[names::CONTROL_MAGIC])
    .battlefield(
        P1,
        &[names::ISLAND, names::ISLAND, names::ISLAND, names::ISLAND],
    )
    .battlefield(P2, &[names::COLOSSAL_DREADMAW])
    .hand(P0, &[BOLT])
    .battlefield(P0, &[names::MOUNTAIN])
    .library(P2, &[names::FOREST])
    .actions(&[
        Player(P1).casts(names::CONTROL_MAGIC),
        Resolve,
        Player(P1).controls(names::COLOSSAL_DREADMAW, 1),
        Player(P1).passes(),
        Player(P0).casts(BOLT),
        Player(P0).targets_player(Player(P1)),
        Player(P2).controls(names::COLOSSAL_DREADMAW, 1),
        Player(P1).controls(names::COLOSSAL_DREADMAW, 0),
        advance_to(3, TurnStep::PrecombatMain),
        Player(P2).controls(names::COLOSSAL_DREADMAW, 1),
        Player(P0).life(40),
        Player(P2).life(40),
    ])];

/// As [CR 802.3] says, "As the attacking player declares each attacking creature, they choose a
/// defending player, a planeswalker controlled by a defending player, or a battle protected by a
/// defending player for it to attack." And [CR 802.4a]: "A defending player can block only with
/// creatures they control. Those creatures can block only creatures attacking that player, a
/// planeswalker that player controls, or a battle that player protects." P0 attacks P1 with Grizzly
/// Bears and P2 with Savannah Lions, and each of them blocks the attacker coming at them, P1 first
/// (CR 802.4).
///
/// [CR 802.3]: https://yawgatog.com/resources/magic-rules/#R8023
/// [CR 802.4a]: https://yawgatog.com/resources/magic-rules/#R8024a
pub const ATTACK_TWO_PLAYERS: &[Scenario] = &[POD
    .titled("two attackers attack two players, and each player blocks its own attacker")
    .interaction(&[
        ADELINE,
        URZA,
        REKI,
        names::SAVANNAH_LIONS,
        names::WHITE_KNIGHT,
        names::COLOSSAL_DREADMAW,
    ])
    .battlefield(P0, &[names::GRIZZLY_BEARS, names::SAVANNAH_LIONS])
    .battlefield(P1, &[names::WHITE_KNIGHT])
    .battlefield(P2, &[names::COLOSSAL_DREADMAW])
    .actions(&[
        advance_to(1, TurnStep::BeginningOfCombat),
        Player(P0).passes(),
        Player(P0).attacks_with(names::GRIZZLY_BEARS),
        attacks(Player(P0), Player(P1)),
        Player(P0).attacks_with(names::SAVANNAH_LIONS),
        attacks(Player(P0), Player(P2)),
        Player(P1).chooses(DecisionKind::Blocker, names::WHITE_KNIGHT),
        Player(P2).chooses(DecisionKind::Blocker, names::COLOSSAL_DREADMAW),
        advance_to(1, TurnStep::EndOfCombat),
        Player(P0).has(Zone::Graveyard, names::GRIZZLY_BEARS, 1),
        Player(P0).has(Zone::Graveyard, names::SAVANNAH_LIONS, 1),
        Player(P1).controls(names::WHITE_KNIGHT, 1),
        Player(P2).controls(names::COLOSSAL_DREADMAW, 1),
        Player(P1).life(40),
        Player(P2).life(40),
    ])];

/// As [CR 903.8] says, "A player may cast a commander they own from the command zone. A commander
/// cast from the command zone costs an additional {2} for each previous time the player casting it
/// has cast it from the command zone that game." P0 casts Reki for {2}{G}, then for {4}{G} and then
/// for {6}{G}, putting it back into the command zone each time P1's Lightning Bolt kills it:
/// fifteen lands pay for all three casts, Command Tower making Reki's green.
///
/// [CR 903.8]: https://yawgatog.com/resources/magic-rules/#R9038
pub const COMMANDER_TAX: &[Scenario] = &[POD
    .titled("a commander costs {2} more for each earlier cast from the command zone")
    .interaction(&[BOLT, ADELINE, URZA, REKI])
    .command_zone(P0, &[REKI])
    .command_zone(P2, &[ADELINE])
    .battlefield(
        P0,
        &[
            names::COMMAND_TOWER,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
            names::FOREST,
        ],
    )
    .hand(P1, &[BOLT, BOLT])
    .battlefield(P1, &[names::MOUNTAIN, names::MOUNTAIN])
    .actions(&[
        Player(P0).casts(REKI),
        Resolve,
        Player(P0).passes(),
        Player(P1).casts(BOLT),
        Player(P1).targets(REKI),
        Resolve,
        Player(P0).yes(),
        Player(P0).has(Zone::Command, REKI, 1),
        Player(P0).casts(REKI),
        Resolve,
        Player(P0).passes(),
        Player(P1).casts(BOLT),
        Player(P1).targets(REKI),
        Player(P0).yes(),
        Player(P0).casts(REKI),
        Resolve,
        Player(P0).controls(REKI, 1),
        Action::assert(Assertion::TappedMana {
            player: P0,
            count: 15,
        }),
    ])];

/// As [CR 903.9b] says, "If a commander would be put into its owner's hand or library from
/// anywhere, its owner may put it into the command zone instead." P1 returns P0's Adeline to its
/// owner's hand with Unsubstantiate, and P0 puts it into the command zone instead. Arcane Signet
/// makes one of Adeline's white mana.
///
/// [CR 903.9b]: https://yawgatog.com/resources/magic-rules/#R9039b
pub const BOUNCED_COMMANDER: &[Scenario] = &[POD
    .titled("a commander that would go to its owner's hand goes to the command zone")
    .interaction(&[names::UNSUBSTANTIATE, ADELINE, URZA, REKI])
    .battlefield(P0, &[names::PLAINS, names::PLAINS, names::ARCANE_SIGNET])
    .hand(P1, &[names::UNSUBSTANTIATE])
    .battlefield(P1, &[names::ISLAND, names::ISLAND])
    .actions(&[
        Player(P0).casts(ADELINE),
        Resolve,
        Player(P0).controls(ADELINE, 1),
        Player(P0).passes(),
        Player(P1).casts(names::UNSUBSTANTIATE),
        Player(P0).yes(),
        Player(P0).has(Zone::Command, ADELINE, 1),
        Player(P0).has(Zone::Hand, ADELINE, 0),
    ])];

/// As [CR 903.9a] says, "If a commander is in a graveyard or in exile and that object was put into
/// that zone since the last time state-based actions were checked, its owner may put it into the
/// command zone. This is a state-based action." P2's Lightning Bolt kills P0's Reki, and P0 moves
/// it from the graveyard to the command zone.
///
/// [CR 903.9a]: https://yawgatog.com/resources/magic-rules/#R9039a
pub const DEAD_COMMANDER: &[Scenario] = &[POD
    .titled("a commander put into a graveyard may go to the command zone")
    .interaction(&[BOLT, ADELINE, URZA])
    .command_zone(P0, &[REKI])
    .command_zone(P2, &[ADELINE])
    .battlefield(P0, &[names::FOREST, names::FOREST, names::FOREST])
    .hand(P2, &[BOLT])
    .battlefield(P2, &[names::MOUNTAIN])
    .actions(&[
        Player(P0).casts(REKI),
        Resolve,
        Player(P0).passes(),
        Player(P2).casts(BOLT),
        Player(P2).targets(REKI),
        Player(P0).yes(),
        Player(P0).has(Zone::Command, REKI, 1),
        Player(P0).has(Zone::Graveyard, REKI, 0),
    ])];

const SWAMPS: &[&str] = &[names::SWAMP; 8];
const DRAWS: &[&str] = &[names::SWAMP; 3];

/// As [CR 704.6c] says, "In a Commander game, a player who's been dealt 21 or more combat damage by
/// the same commander over the course of the game loses the game." P0 casts Griselbrand and attacks
/// P1 with it on three turns: the third 7 damage is the 21st, so P1 loses with 19 life left, and
/// the game goes on between P0 and P2.
///
/// [CR 704.6c]: https://yawgatog.com/resources/magic-rules/#R7046c
pub const COMMANDER_DAMAGE: &[Scenario] = &[POD
    .titled("21 combat damage from one commander loses the game")
    .interaction(&[URZA, REKI])
    .command_zone(P0, &[GRISELBRAND])
    .battlefield(P0, SWAMPS)
    .library(P0, DRAWS)
    .library(P1, DRAWS)
    .library(P2, DRAWS)
    .actions(&[
        Player(P0).casts(GRISELBRAND),
        Resolve,
        advance_to(4, TurnStep::BeginningOfCombat),
        Player(P0).passes(),
        Player(P0).attacks_with(GRISELBRAND),
        attacks(Player(P0), Player(P1)),
        advance_to(4, TurnStep::EndOfCombat),
        Player(P0).commander_damage_to(P1, 7),
        advance_to(7, TurnStep::BeginningOfCombat),
        Player(P0).passes(),
        Player(P0).attacks_with(GRISELBRAND),
        attacks(Player(P0), Player(P1)),
        advance_to(7, TurnStep::EndOfCombat),
        Player(P0).commander_damage_to(P1, 14),
        Player(P1).life(26),
        advance_to(10, TurnStep::BeginningOfCombat),
        Player(P0).passes(),
        Player(P0).attacks_with(GRISELBRAND),
        attacks(Player(P0), Player(P1)),
        advance_to(10, TurnStep::EndOfCombat),
        Player(P0).commander_damage_to(P1, 21),
        Player(P2).life(40),
    ])];
