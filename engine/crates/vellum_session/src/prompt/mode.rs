//! The mode shape: one of a few answers, each a button, about the cards it shows.
//!
//! A decision can ask who plays first, whether to keep a hand, whether to cast a card an
//! effect offers, or what to do in a library search that offers both finding and casting.
//! Each candidate has a button that answers the decision.
//!
//! The session also asks its own ([`Mode::act`]): the ways to use a card clicked at a
//! priority, when it has several
//! ([CR 601.2b](https://yawgatog.com/resources/magic-rules/#R6012b): "If the spell has
//! alternative or additional costs that will be paid as it's being cast ... the player
//! announces their intentions to pay any or all of those costs"; the engine offers each as a
//! candidate of the priority, architecture §7.2). It lies over the priority's own prompt: a
//! button answers the priority with that way, and its cancel button goes back to the
//! priority.

use vellum_card::mana::parse_mana;
use vellum_engine::card::{ManaCost, Part, Purpose};
use vellum_messages::Msg;

use super::held::{Clicked, Run, Step, Want, labelled};
use super::wording::{cast_caption, counted, improvise_caption, keyword_caption};
use super::{ButtonId, ButtonKind, Click, PromptButton, PromptView, ShapeBody};
use crate::protocol::{Candidate, CandidateView, CastingCost, CastingName, DecisionView};
use crate::protocol::{HandKeyword, ObjectId, mana_text};
use vellum_protocol::prompt::{ModeSelection, WayDisplay};

/// The state of a prompt of the mode shape.
#[derive(Clone, Debug)]
pub(crate) struct Mode {
    /// The purpose of the decision a button answers: the prompt's own, or the priority's
    /// under a choice of ways.
    answers: Purpose,
    /// The cards the choice is about.
    about: Vec<ObjectId>,
    buttons: Vec<PromptButton>,
    confirm: Option<u16>,
    /// A single costed choice waits for confirmation before the engine advances the cast.
    stage_pick: bool,
    /// A spree spell's chooser holds every mode picked, each press toggling one, and answers
    /// them all with its Pay button.
    spree: bool,
    selection: Option<ModeSelection>,
    displays: Vec<WayDisplay>,
}

/// The projection of a candidate needed when the player asks how to use a card.
#[derive(Clone, Debug)]
pub(super) struct Offered {
    label: Msg,
    casting: Option<Vec<CastingCost>>,
    land: bool,
}

impl From<&CandidateView> for Offered {
    fn from(candidate: &CandidateView) -> Self {
        Self {
            label: candidate.label.clone(),
            land: matches!(candidate.option, Candidate::PlayLand { .. }),
            casting: match &candidate.option {
                Candidate::Cast { casting_costs, .. } => Some(casting_costs.clone()),
                _ => None,
            },
        }
    }
}

/// A way to use a card, on the choice among them.
#[derive(Clone, Debug)]
pub(crate) enum Way {
    /// A candidate of the priority, by index.
    Offered {
        index: u16,
        level: Option<u8>,
        keyword: Option<HandKeyword>,
    },
    /// An activated ability of the card that the priority does not offer, as a planeswalker's
    /// loyalty ability that would take more loyalty than it has
    /// ([CR 606.6](https://yawgatog.com/resources/magic-rules/#R6066): "A loyalty ability
    /// with a negative loyalty cost ... can't be activated unless the permanent has at least
    /// that many loyalty counters on it"), by its
    /// [`CandidateView::nth`](crate::protocol::CandidateView::nth) and what an activation of
    /// it is called.
    Unusable {
        nth: u8,
        label: Msg,
        level: Option<u8>,
        keyword: Option<HandKeyword>,
    },
    /// A spell or land face of the card that the priority does not offer now, such as a
    /// creature with cycling selected on the opponent's turn or without enough mana to cast
    /// it (`9-iWvWANENU 42:50.37–42:50.90`).
    UnusableFace { face: u8, label: Msg },
}

impl Way {
    /// The keyword the chooser captions the way with: channel, plot, foretell or suspend.
    fn keyword(&self) -> Option<HandKeyword> {
        match *self {
            Self::Offered { keyword, .. } | Self::Unusable { keyword, .. } => keyword,
            Self::UnusableFace { .. } => None,
        }
    }
}

/// What a click on a mode prompt did.
pub(crate) enum Chosen {
    /// Nothing.
    Same,
    /// It answers with these picks.
    Answers(Run),
    /// It closes the prompt, where it lies over another.
    Closes,
}

impl Mode {
    /// The state the mode prompt for `purpose` of `decision` opens in: a button for each
    /// candidate, in the decision's words where the table has them (the pass that declines an
    /// offer, the one cast it offers) and the candidate's own otherwise. The first that is
    /// not a pass is put forward.
    pub(crate) fn open(purpose: Purpose, decision: &DecisionView) -> Mode {
        let words = &decision.prompt.words;
        let cast = |option: &Candidate| matches!(option, Candidate::Cast { .. });
        let casts = (decision.candidates.iter())
            .filter(|c| cast(&c.option))
            .count();
        let first = (decision.candidates.iter()).position(|c| c.option != Candidate::Pass);
        let pass = (purpose == Purpose::Modes)
            .then(|| {
                decision
                    .candidates
                    .iter()
                    .position(|c| c.option == Candidate::Pass)
                    .map(|i| u16::try_from(i).expect("at most 64 candidates"))
            })
            .flatten();
        let mut buttons: Vec<_> = (decision.candidates.iter().enumerate())
            .filter(|(_, candidate)| {
                !(purpose == Purpose::Modes && candidate.option == Candidate::Pass)
            })
            .map(|(i, candidate)| {
                let label = match &candidate.option {
                    Candidate::Pass if !words.decline.is_empty() => &words.decline,
                    option
                        if purpose == Purpose::CastOffer
                            && cast(option)
                            && casts == 1
                            && !words.confirm.is_empty() =>
                    {
                        &words.confirm
                    }
                    _ => &candidate.label,
                };
                let index = u16::try_from(i).expect("at most 64 candidates");
                let mut button = labelled(
                    ButtonId::Option { index },
                    label.clone(),
                    true,
                    purpose != Purpose::Modes && first == Some(i),
                );
                button.kind = match candidate.option {
                    Candidate::Mulligan => ButtonKind::Mulligan,
                    Candidate::FreeMulligan => ButtonKind::FreeMulligan,
                    _ => ButtonKind::Other,
                };
                button
            })
            .collect();
        let selection = match &decision.prompt.body {
            ShapeBody::Mode { selection, .. } => selection.clone(),
            _ => None,
        };
        let displays = if purpose == Purpose::CastOffer {
            cast_offer_displays(decision, &buttons)
        } else {
            Vec::new()
        };
        let stage_pick = purpose == Purpose::Modes
            && decision.prompt.count == Some(1)
            && selection.as_ref().is_some_and(|selection| {
                selection
                    .options
                    .iter()
                    .any(|option| option.additional_cost.is_some())
            });
        let spree = purpose == Purpose::Modes
            && selection
                .as_ref()
                .is_some_and(|selection| selection.spree.is_some());
        let confirm = if spree {
            push_spree_actions(
                &mut buttons,
                selection.as_ref(),
                decision.cancellable,
                words,
            );
            None
        } else if purpose == Purpose::Modes {
            if stage_pick {
                buttons.push(staged_submit(false));
            }
            push_mode_actions(&mut buttons, pass, decision.cancellable, words)
        } else {
            None
        };
        Mode {
            answers: purpose,
            about: decision.prompt.about.clone(),
            buttons,
            confirm,
            stage_pick,
            spree,
            selection,
            displays,
        }
    }

    /// The choice among the ways to use a card at priority. When each way is to cast, the
    /// face can stand on its own or carry the caption of the cost it will pay.
    pub(super) fn act(offered: &[Offered], slot: ObjectId, ways: &[Way], cancel: &Msg) -> Mode {
        let buttons: Vec<_> = ways
            .iter()
            .map(|way| {
                let (id, label, level) = match *way {
                    Way::Offered { index, level, .. } => (
                        ButtonId::Option { index },
                        &offered[usize::from(index)].label,
                        level,
                    ),
                    Way::Unusable {
                        nth,
                        ref label,
                        level,
                        ..
                    } => (ButtonId::Ability { nth }, label, level),
                    Way::UnusableFace { face, ref label } => (ButtonId::Face { face }, label, None),
                };
                let label = level.map_or_else(|| label.clone(), super::wording::class_level);
                labelled(id, label, matches!(id, ButtonId::Option { .. }), false)
            })
            .collect();
        let casts_only = ways.iter().all(|way| {
            matches!(*way, Way::Offered { index, .. } if offered[usize::from(index)].casting.is_some())
        });
        let keywords: Vec<_> = ways.iter().filter_map(Way::keyword).collect();
        let has_keyword = !keywords.is_empty();
        // A card with a special action (plot, foretell, suspend) shows its plain cast face as a
        // card beside the action's, as a card with two ways to cast does; a cast with a named
        // cost shows that cost's caption below.
        let has_special = keywords.iter().any(|keyword| keyword.is_special_action());
        let displays = ways
            .iter()
            .zip(&buttons)
            .filter_map(|(way, button)| {
                let level = match *way {
                    Way::Offered { level, .. } | Way::Unusable { level, .. } => level,
                    Way::UnusableFace { .. } => None,
                };
                let face = match *way {
                    Way::Offered { index, .. } => {
                        let offered = &offered[usize::from(index)];
                        offered.land
                            || (has_special && offered.casting.as_ref().is_some_and(Vec::is_empty))
                    }
                    Way::UnusableFace { .. } => has_keyword,
                    Way::Unusable { .. } => false,
                };
                if level.is_some() || way.keyword().is_some() || (has_keyword && face) {
                    return Some(WayDisplay {
                        button: button.id,
                        captions: way.keyword().map(keyword_caption).into_iter().collect(),
                        level,
                    });
                }
                let Way::Offered { index, .. } = *way else {
                    return None;
                };
                let costs = offered[usize::from(index)].casting.as_ref()?;
                let captions: Vec<_> = costs.iter().filter_map(cast_caption).collect();
                // An option without a known caption still needs its ordinary label when the
                // cost is the only way to tell it apart.
                (if costs.is_empty() {
                    casts_only
                } else {
                    !captions.is_empty()
                })
                .then_some(WayDisplay {
                    button: button.id,
                    captions,
                    level,
                })
            })
            .collect();
        Mode {
            answers: Purpose::Priority,
            about: vec![slot],
            confirm: None,
            stage_pick: false,
            spree: false,
            selection: None,
            displays,
            buttons: buttons
                .into_iter()
                .chain([labelled(ButtonId::Decline, cancel.clone(), true, false)])
                .collect(),
        }
    }

    /// A payment choice returns to the cost with one of the permanent's roles selected.
    pub(super) fn improvise(slot: ObjectId, mana: Msg, cancel: &Msg) -> Mode {
        let improvise = ButtonId::Option { index: 0 };
        let mana_option = ButtonId::Option { index: 1 };
        Mode {
            answers: Purpose::Improvise,
            about: vec![slot],
            confirm: None,
            stage_pick: false,
            spree: false,
            selection: None,
            displays: vec![WayDisplay {
                button: improvise,
                captions: vec![improvise_caption()],
                level: None,
            }],
            buttons: vec![
                labelled(improvise, Msg::prompt_way_tap_for_improvise(), true, false),
                labelled(mana_option, mana, true, false),
                labelled(ButtonId::Decline, cancel.clone(), true, false),
            ],
        }
    }

    pub(crate) fn click(&self, click: Click) -> Chosen {
        let Click::Button { button: id } = click else {
            return Chosen::Same;
        };
        if !self.buttons.iter().any(|b| b.id == id) {
            return Chosen::Same;
        }
        match id {
            ButtonId::Option { index } => {
                Chosen::Answers(Run::new(self.answers, [Step::Index(index)]))
            }
            ButtonId::Confirm => self.confirm.map_or(Chosen::Same, |index| {
                Chosen::Answers(Run::new(self.answers, [Step::Index(index)]))
            }),
            ButtonId::Decline => Chosen::Closes,
            _ => Chosen::Same,
        }
    }

    /// What a click did to a mode prompt that lies over no other.
    pub(crate) fn clicked(&mut self, click: Click) -> Clicked {
        if self.spree
            && let Some(selection) = &mut self.selection
            && let Click::Button { button } = click
        {
            return spree_clicked(selection, &mut self.buttons, button);
        }
        if self.stage_pick
            && let Click::Button {
                button: ButtonId::Option { index },
            } = click
            && let Some(selection) = &mut self.selection
            && let Some(mode) = selection
                .options
                .iter()
                .position(|o| o.candidate == Some(index))
        {
            self.confirm = (self.confirm != Some(index)).then_some(index);
            selection.picked.fill(0);
            selection.picked[mode] = u8::from(self.confirm.is_some());
            if let Some(submit) = self.buttons.iter_mut().find(|b| b.id == ButtonId::Confirm) {
                *submit = staged_submit(self.confirm.is_some());
            }
            return Clicked::Changed;
        }
        match self.click(click) {
            Chosen::Answers(run) => Clicked::Answers(run),
            Chosen::Same | Chosen::Closes => Clicked::Same,
        }
    }

    /// Writes the state into `view`. Nothing is marked: the answers are buttons.
    pub(crate) fn show(&self, view: &mut PromptView) {
        view.marks = Vec::new();
        view.buttons.clone_from(&self.buttons);
        if self
            .displays
            .iter()
            .flat_map(|way| &way.captions)
            .any(|caption| {
                caption
                    .casting
                    .as_ref()
                    .is_some_and(|cost| cost.kind == CastingName::Kicker)
            })
        {
            view.subtitle = Msg::prompt_way_options();
        }
        view.body = ShapeBody::Mode {
            about: self.about.clone(),
            selection: self.selection.clone(),
            displays: self.displays.clone(),
        };
    }
}

/// A press on a spree spell's chooser: a mode's toggles it, and Pay answers with every mode
/// picked, in printed order, and then the pass that ends the choice
/// ([CR 702.172a](https://yawgatog.com/resources/magic-rules/#R702172a): "Spree means 'Choose
/// one or more modes. As an additional cost to cast this spell, pay the costs associated with
/// those modes.'").
fn spree_clicked(
    selection: &mut ModeSelection,
    buttons: &mut [PromptButton],
    button: ButtonId,
) -> Clicked {
    match button {
        ButtonId::Option { index } => {
            let Some(mode) = (selection.options.iter()).position(|o| o.candidate == Some(index))
            else {
                return Clicked::Same;
            };
            selection.picked[mode] = u8::from(selection.picked[mode] == 0);
            if let Some(pay) = buttons.iter_mut().find(|b| b.id == ButtonId::Confirm) {
                *pay = spree_pay(Some(selection));
            }
            Clicked::Changed
        }
        ButtonId::Confirm if selection.picked.iter().any(|&n| n > 0) => {
            let modes = (0u64..).zip(&selection.picked).filter(|&(_, &n)| n > 0);
            let steps = modes
                .map(|(mode, _)| Step::One(Part::CostedMode, Want::Number(mode)))
                .chain([Step::One(Part::CostedMode, Want::Pass)]);
            Clicked::Answers(Run::new(Purpose::Modes, steps))
        }
        _ => Clicked::Same,
    }
}

/// An offered cast that pays a named way, such as a miracle trigger's cast for the miracle
/// cost, shows the way's caption over the card as the chooser at priority does: "Cast With"
/// over "Miracle {W}".
fn cast_offer_displays(decision: &DecisionView, buttons: &[PromptButton]) -> Vec<WayDisplay> {
    (decision.candidates.iter().zip(buttons))
        .filter_map(|(candidate, button)| {
            let Candidate::Cast { casting_costs, .. } = &candidate.option else {
                return None;
            };
            let captions: Vec<_> = casting_costs.iter().filter_map(cast_caption).collect();
            (!captions.is_empty()).then_some(WayDisplay {
                button: button.id,
                captions,
                level: None,
            })
        })
        .collect()
}

/// Appends a spree chooser's Pay button and, where the cast can be taken back, its Cancel.
fn push_spree_actions(
    buttons: &mut Vec<PromptButton>,
    selection: Option<&ModeSelection>,
    cancellable: bool,
    words: &super::Words,
) {
    buttons.push(spree_pay(selection));
    if cancellable {
        buttons.push(labelled(
            ButtonId::Cancel,
            words.cancel.clone(),
            true,
            false,
        ));
    }
}

/// A spree chooser's Pay button: the spell's cost plus each picked mode's, as Arena's "Pay
/// {1}{U}{U}" (`iRr-GeSF0lI 24:14.0`), dimmed until a mode is picked.
fn spree_pay(selection: Option<&ModeSelection>) -> PromptButton {
    let parse = |cost: &str| parse_mana(cost).unwrap_or_default();
    let (total, picked) = selection.map_or((ManaCost::default(), false), |selection| {
        let base = selection
            .spree
            .as_deref()
            .map_or_else(ManaCost::default, parse);
        let modes = (selection.options.iter().zip(&selection.picked))
            .filter(|&(_, &n)| n > 0)
            .filter_map(|(option, _)| option.additional_cost.as_deref());
        let picked = selection.picked.iter().any(|&n| n > 0);
        (
            modes.fold(base, |total, cost| total.plus(parse(cost))),
            picked,
        )
    });
    labelled(
        ButtonId::Confirm,
        Msg::prompt_pay_cost_yes(mana_text(total)),
        picked,
        true,
    )
}

fn staged_submit(picked: bool) -> PromptButton {
    labelled(
        ButtonId::Confirm,
        counted(&Msg::prompt_submit(), usize::from(picked), 1),
        picked,
        true,
    )
}

/// Appends the confirm and cancel actions for a modal spell chooser, returning the candidate
/// index that `ButtonId::Confirm` answers when passing stops optional extra mode picks.
fn push_mode_actions(
    buttons: &mut Vec<PromptButton>,
    pass: Option<u16>,
    cancellable: bool,
    words: &super::Words,
) -> Option<u16> {
    let confirm = if let Some(index) = pass {
        let label = if words.confirm.is_empty() {
            Msg::prompt_done()
        } else {
            words.confirm.clone()
        };
        buttons.push(labelled(ButtonId::Confirm, label, true, true));
        Some(index)
    } else {
        if !words.confirm.is_empty() {
            buttons.push(labelled(
                ButtonId::Confirm,
                words.confirm.clone(),
                false,
                false,
            ));
        }
        None
    };
    if cancellable {
        buttons.push(labelled(
            ButtonId::Cancel,
            words.cancel.clone(),
            true,
            false,
        ));
    }
    confirm
}
