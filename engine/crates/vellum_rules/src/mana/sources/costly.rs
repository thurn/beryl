//! What a plan that taps costly sources costs its payer: the life the mana abilities of those
//! sources take, as "{T}: Add {C}{C}. This land deals 2 damage to you." takes 2.
//!
//! Implements: none. Ranks the mana solver's plans by the price of their sources.

use vellum_kernel::Number as _;

use crate::card::{Amount, Effect, Players, Recipients};
use crate::ids::Seat;
use crate::layout::Layout;
use crate::state::State;
use crate::table::{GameTable, is_costly};

use super::super::solver::PlanRef;
use super::{Class, Sources};

/// Of a payer whose sources include costly classes ([`Class::is_costly`]), the life they have
/// and what one tap of each costly class's source costs them in life. Found once as the
/// sources are, and only for a payer with a costly source.
#[derive(Clone, Debug, Default)]
pub(crate) struct LifePrices {
    life: i64,
    /// The index of each costly class, and the life one tap of its source costs.
    prices: Vec<(u8, u32)>,
}

impl LifePrices {
    /// The prices of the costly classes among `classes`, which `player` controls.
    #[cold]
    #[inline(never)]
    pub(super) fn of<L: Layout>(
        s: &State<L>,
        t: &GameTable,
        player: Seat,
        classes: &[Class<L>],
    ) -> LifePrices {
        let prices = (classes.iter().enumerate())
            .filter(|(_, c)| c.is_costly())
            .map(|(i, c)| {
                let member = c.members.min(|m| m).expect("a class has a member");
                let i = u8::try_from(i).expect("a class index fits in a byte");
                (i, source_price(s, t, member))
            })
            .collect();
        LifePrices {
            life: s.player(player).life().to_i64(),
            prices,
        }
    }
}

/// The most life one of the costly mana abilities of the permanent in `slot` costs its
/// controller: the damage it deals them and the life they lose, of fixed amounts. The source's
/// controller chooses which ability to activate for the kind of mana a plan taps it for, so
/// this is what it costs at most, which says no plan is safe that may not be.
fn source_price<L: Layout>(s: &State<L>, t: &GameTable, slot: L::Slot) -> u32 {
    s.abilities(t, slot)
        .filter(|(_, a)| is_costly(a))
        .map(|(_, a)| a.after_mana().iter().map(life_price).sum())
        .max()
        .unwrap_or(0)
}

/// The life one instruction after a mana ability's mana takes from the ability's controller:
/// "deals 2 damage to you" takes 2 (unless it is prevented, which the plan does not count on),
/// "you lose 1 life" takes 1.
fn life_price(effect: &Effect) -> u32 {
    if let Effect::DealDamage {
        to: Recipients::Players(Players::You),
        amount: Amount::Fixed(n),
    }
    | Effect::LoseLife {
        player: Players::You,
        amount: Amount::Fixed(n),
    } = *effect
    {
        u32::from(n)
    } else {
        0
    }
}

impl<L: Layout> Sources<L> {
    /// How many costly sources a plan taps ([`Class::is_costly`]), and whether the life their
    /// mana abilities take would bring its payer to 0 or less: `(false, 0)` where no source is
    /// costly. Plans are ranked by this before any other outcome: a plan taps a costly source
    /// only where every plan tapping fewer would cost the payer the game.
    #[inline]
    pub(in crate::mana) fn price(&self, plan: PlanRef<'_, L>) -> (bool, u16) {
        match &self.costly {
            None => (false, 0),
            Some(prices) => Self::costly_price(prices, plan),
        }
    }

    #[cold]
    #[inline(never)]
    fn costly_price(prices: &LifePrices, plan: PlanRef<'_, L>) -> (bool, u16) {
        let mut taps = 0_u16;
        let mut life = 0_i64;
        for &(i, price) in &prices.prices {
            let n = plan.taps[usize::from(i)];
            taps += u16::from(n);
            life += i64::from(n) * i64::from(price);
        }
        (life > 0 && prices.life - life <= 0, taps)
    }
}
