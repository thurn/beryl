//! The browser for a target choice spanning both players' graveyards.

use beryl_card::Subtype;
use beryl_card::render::render_card_filter;
use beryl_engine::Layout;
use beryl_engine::state::Pending;

use super::super::held::{Clicked, Table, button};
use super::super::wording::{
    GRAVEYARD_AURA_TARGET, GRAVEYARD_TABS, GRAVEYARD_TARGET, Holes, SUBMIT_NONE,
};
use super::super::{ButtonId, Lies, PromptView};
use super::{ObjectId, Side, Subject, ZoneName, card};

const SIDES: [Side; 2] = [Side::You, Side::Opponent];

#[derive(Clone, Debug)]
pub(super) struct Graveyards {
    active: Side,
    cards: [Vec<ObjectId>; 2],
    subtitle: String,
}

impl Graveyards {
    pub(super) fn open<L: Layout>(table: &Table<'_, L>, eligible: &[ObjectId]) -> Option<Self> {
        let players = &table.view.players;
        let piles = [&players.you.graveyard, &players.opponent.graveyard];
        if piles
            .iter()
            .any(|pile| !eligible.iter().any(|slot| pile.contains(slot)))
            || !eligible
                .iter()
                .all(|slot| piles.iter().any(|pile| pile.contains(slot)))
        {
            return None;
        }
        Some(Self {
            // Arena opens the far graveyard first (WQiYBv23buw 35:54.3, 2VW6ZzmS8U4 6:13.7).
            active: Side::Opponent,
            cards: piles.map(Clone::clone),
            subtitle: instruction(table),
        })
    }

    pub(super) fn cards(&self) -> &[ObjectId] {
        match self.active {
            Side::You => &self.cards[0],
            Side::Opponent => &self.cards[1],
        }
    }

    pub(super) fn shows(&self, on: Subject) -> bool {
        self.cards().iter().any(|&slot| card(slot) == on)
    }

    pub(super) fn switch(&mut self, player: Side) -> Clicked {
        if self.active == player {
            return Clicked::Same;
        }
        self.active = player;
        Clicked::Changed
    }

    pub(super) fn show(&self, view: &mut PromptView, answers_by_click: bool) {
        view.from = Some(Lies {
            player: self.active,
            zone: ZoneName::Graveyard,
        });
        GRAVEYARD_TARGET.title.text.clone_into(&mut view.title);
        view.subtitle.clone_from(&self.subtitle);
        if answers_by_click {
            // With one target, selecting a card closes the chooser immediately.
            view.buttons
                .push(button(ButtonId::Confirm, SUBMIT_NONE.text, false, false));
        }
        for (player, label) in SIDES.into_iter().zip(GRAVEYARD_TABS) {
            view.buttons.push(button(
                ButtonId::ShowGraveyard { player },
                label.text,
                true,
                false,
            ));
        }
    }
}

/// The target's filter supplies the instruction, including any current text changes.
fn instruction<L: Layout>(table: &Table<'_, L>) -> String {
    let subject = (|| {
        let Pending::Casting(casting) = *table.shown.pending() else {
            return None;
        };
        let entry = table.shown.stack().last()?;
        let ability = entry.ability_in(table.t)?;
        let spec = match ability.targets_or_modes() {
            Ok(specs) => specs.get(casting.spec.index())?,
            Err(modal) => {
                let picks = table.shown.spell_modes(entry.spell()?.slot);
                let (mode, spec) = modal.target(picks, casting.spec)?;
                mode.targets.get(spec.index())?
            }
        };
        let words = table.shown.entry_words(entry);
        let face = table.t.def(entry.card()).face(entry.face());
        let template =
            if entry.spell().is_some() && face.subtypes.read(&words).contains(Subtype::Aura) {
                GRAVEYARD_AURA_TARGET
            } else {
                GRAVEYARD_TARGET.subtitle
            };
        Some((render_card_filter(spec.filter, &words), template))
    })();
    subject.map_or_else(String::new, |(what, template)| {
        Holes {
            what: Some(&what),
            ..Holes::default()
        }
        .label(template)
    })
}
