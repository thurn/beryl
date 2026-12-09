use vellum_card::prelude::*;

pub const PAYER_NAME: &str = "Test Counter Payer";

pub static PAYER: CardDef = Face::EMPTY
    .cost(vellum_card::ManaCost::NONE)
    .named(PAYER_NAME)
    .types(Types::CREATURE)
    .power_toughness(2, 2)
    .abilities(&[
        Ability::triggered(&Trigger::attack(you())).effect(&sequence(&[
            may_pay_counters(you(), CounterKind::Energy, 3),
            reflexive(Condition::Did, 1),
        ])),
        Ability::triggered(&Trigger::REFLEXIVE)
            .target(&TargetSpec::creature())
            .effect(&add_counters(target(), CounterKind::PlusOne, 1)),
    ])
    .card();
