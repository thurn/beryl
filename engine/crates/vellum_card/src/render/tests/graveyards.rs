use crate::ids::Zone;
use crate::phrases::instant_or_sorcery;
use crate::prelude::{Ability, Effect, Filter, Players, gain_life, you};
use crate::render::render_ability;
use crate::trigger::{Subject, Trigger, TriggerEvent};

static GAIN: Effect = gain_life(you(), 1);

/// Narcomoeba's "When this card is put into your graveyard from your library", and Emrakul,
/// the Aeons Torn's "is put into a graveyard from anywhere", each said by an ability that
/// works from a graveyard.
#[test]
fn a_card_put_into_a_graveyard_renders_with_whose_graveyard_and_where_from() {
    static LIBRARY: Trigger = Trigger::put_into_graveyard(Players::You, Some(Zone::Library));
    static ANYWHERE: Trigger = Trigger::put_into_graveyard(Players::EachPlayer, None);
    assert_eq!(
        render_ability(&Ability::triggered(&LIBRARY).in_graveyard().effect(&GAIN)),
        "When this card is put into your graveyard from your library, you gain 1 life."
    );
    assert_eq!(
        render_ability(&Ability::triggered(&ANYWHERE).in_graveyard().effect(&GAIN)),
        "When this card is put into a graveyard from anywhere, you gain 1 life."
    );
}

/// Planar Void's "Whenever another card is put into a graveyard from anywhere".
#[test]
fn another_card_put_into_a_graveyard_renders_as_its_oracle_trigger() {
    static ANOTHER: Trigger = Trigger::of(
        TriggerEvent::PutIntoGraveyard { from: None },
        Subject::Another(Filter::Any),
    );
    assert_eq!(
        render_ability(&Ability::triggered(&ANOTHER).effect(&GAIN)),
        "Whenever another card is put into a graveyard from anywhere, you gain 1 life."
    );
}

/// Murktide Regent's "Whenever an instant or sorcery card leaves your graveyard".
#[test]
fn a_card_leaving_a_graveyard_renders_as_its_oracle_trigger() {
    static LEAVES: Trigger = Trigger::leaves_graveyard(Players::You, instant_or_sorcery());
    assert_eq!(
        render_ability(&Ability::triggered(&LEAVES).effect(&GAIN)),
        "Whenever an instant or sorcery card leaves your graveyard, you gain 1 life."
    );
}

/// Six's "During your turn, nonland permanent cards in your graveyard have retrace."
#[test]
fn granted_retrace_during_your_turn_renders_as_its_oracle_sentence() {
    use crate::characteristics::Types;
    use crate::continuous::{LayerSpec, Modification};
    use crate::effect::{Condition, Objects};

    static GRANT: LayerSpec = LayerSpec {
        affected: Objects::Everywhere(Filter::All(&[
            Filter::Whose(&Players::You),
            Filter::InZone(Zone::Graveyard),
            Filter::Types(Types::NONLAND_PERMANENT),
        ])),
        condition: Some(Condition::TurnOf(Players::You)),
        modifications: &[Modification::GrantRetrace],
    };
    assert_eq!(
        render_ability(&Ability::static_ability(&GRANT)),
        "During your turn, nonland permanent cards in your graveyard have retrace."
    );
}
