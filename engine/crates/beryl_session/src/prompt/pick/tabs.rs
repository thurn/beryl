//! The browsers that show one zone at a time behind a tab for each: a target choice spanning
//! both players' graveyards, and a choice of cards from two zones of one player, as Doomsday's
//! search of its caster's library and graveyard.

use beryl_card::Subtype;
use beryl_card::render::render_card_filter;
use beryl_engine::Layout;
use beryl_engine::state::Pending;
use beryl_messages::Msg;

use super::super::held::{Clicked, Table, button};
use super::super::wording::{
    GRAVEYARD_AURA_TARGET, GRAVEYARD_TARGET, Holes, SUBMIT_NONE, ZONES_BROWSER, zone_tab,
};
use super::super::{ButtonId, Lies, PromptView};
use super::{ObjectId, Side, Subject, ZoneName, card};

/// What the browser is for, which says its words.
#[derive(Clone, Debug)]
enum Kind {
    /// Targets in either graveyard, under the instruction the target's filter gives.
    Graveyards { subtitle: String },
    /// Cards from two or more zones of the player who chooses.
    Zones,
}

#[derive(Clone, Debug)]
pub(super) struct Tabs {
    kind: Kind,
    /// The tab shown, an index into `piles`.
    active: usize,
    /// Each tab's zone and the cards it shows, in the order the tabs are listed.
    piles: Vec<(Lies, Vec<ObjectId>)>,
}

impl Tabs {
    /// The browser of targets in both graveyards, where `eligible` has cards in each and
    /// nowhere else.
    pub(super) fn graveyards<L: Layout>(
        table: &Table<'_, L>,
        eligible: &[ObjectId],
    ) -> Option<Self> {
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
        let lies = |player| Lies {
            player,
            zone: ZoneName::Graveyard,
        };
        Some(Self {
            kind: Kind::Graveyards {
                subtitle: instruction(table),
            },
            // Arena opens the far graveyard first (WQiYBv23buw 35:54.3, 2VW6ZzmS8U4 6:13.7).
            active: 1,
            piles: vec![
                (lies(Side::You), piles[0].clone()),
                (lies(Side::Opponent), piles[1].clone()),
            ],
        })
    }

    /// The browser of `tray`, the cards a choice can take in the order it lays them out,
    /// where they lie in two or more zones that each have a tab's words: Arena's "Choose
    /// Cards", with "Your Library" and "Your Graveyard" at its left (`XQi0k3X_Zu0 4:39.0`).
    /// The library's tab comes first and opens shown.
    pub(super) fn zones<L: Layout>(table: &Table<'_, L>, tray: &[ObjectId]) -> Option<Self> {
        const ORDER: [ZoneName; 4] = [
            ZoneName::Library,
            ZoneName::Graveyard,
            ZoneName::Hand,
            ZoneName::Exile,
        ];
        let mut piles: Vec<(Lies, Vec<ObjectId>)> = Vec::new();
        for &slot in tray {
            let object = table.object(slot)?;
            let lies = Lies {
                player: object.owner,
                zone: object.zone,
            };
            zone_tab(lies)?;
            match piles.iter_mut().find(|(at, _)| *at == lies) {
                Some((_, cards)) => cards.push(slot),
                None => piles.push((lies, vec![slot])),
            }
        }
        if piles.len() < 2 {
            return None;
        }
        let rank = |lies: &Lies| {
            let zone = ORDER.iter().position(|&z| z == lies.zone);
            (lies.player != Side::You, zone)
        };
        piles.sort_by_key(|(lies, _)| rank(lies));
        Some(Self {
            kind: Kind::Zones,
            active: 0,
            piles,
        })
    }

    pub(super) fn cards(&self) -> &[ObjectId] {
        &self.piles[self.active].1
    }

    pub(super) fn shows(&self, on: Subject) -> bool {
        self.cards().iter().any(|&slot| card(slot) == on)
    }

    /// Whether a pick may be made only among the cards of the tab shown: a target, which
    /// Arena takes from the graveyard on view. Cards chosen from several zones are kept
    /// across tabs.
    pub(super) fn picks_shown_only(&self) -> bool {
        matches!(self.kind, Kind::Graveyards { .. })
    }

    /// The words the prompt confirms with, where the browser has its own: "Done", with no
    /// count, under "Choose Cards".
    pub(super) fn confirm(&self) -> Option<&'static str> {
        match self.kind {
            Kind::Graveyards { .. } => None,
            Kind::Zones => Some(ZONES_BROWSER.confirm.text),
        }
    }

    pub(super) fn switch(&mut self, to: Lies) -> Clicked {
        let Some(at) = self.piles.iter().position(|(lies, _)| *lies == to) else {
            return Clicked::Same;
        };
        if self.active == at {
            return Clicked::Same;
        }
        self.active = at;
        Clicked::Changed
    }

    pub(super) fn show(&self, view: &mut PromptView, answers_by_click: bool) {
        view.from = Some(self.piles[self.active].0);
        match &self.kind {
            Kind::Graveyards { subtitle } => {
                view.title = Msg::literal(GRAVEYARD_TARGET.title.text);
                view.subtitle = Msg::literal(subtitle.as_str());
                if answers_by_click {
                    // With one target, selecting a card closes the chooser immediately.
                    view.buttons
                        .push(button(ButtonId::Confirm, SUBMIT_NONE.text, false, false));
                }
            }
            Kind::Zones => {
                view.title = Msg::literal(ZONES_BROWSER.title.text);
                view.subtitle = Msg::literal(ZONES_BROWSER.subtitle.text);
            }
        }
        for &(lies, _) in &self.piles {
            let label = zone_tab(lies).map_or("", |worded| worded.text);
            view.buttons.push(button(
                ButtonId::ShowZone {
                    player: lies.player,
                    zone: lies.zone,
                },
                label,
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
