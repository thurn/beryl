//! The words of the arranging, paying, declaring and choosing purposes, as messages.
//!
//! These are the purposes that [`Holes::said`] words after the picks and looks of `said.rs`.
//! Each string is an entry of `data/words/en-US/prompts-purposes.ftl`, whose comment above it
//! holds the recording it comes from or says it is composed.

use vellum_engine::card::{Part, Place, Prompt, Purpose};
use vellum_messages::Msg;

use super::said::Said;
use super::{Does, Holes};

impl Holes<'_> {
    /// The words of a purpose that `moved` does not word. The mana wheel has no words.
    #[allow(clippy::too_many_lines)]
    pub(super) fn said_purposes(&self, prompt: &Prompt) -> Said {
        let Prompt {
            purpose,
            part,
            most,
            places: [to, rest],
            ..
        } = *prompt;
        let count = i64::from(self.count);
        // The title of a payment of mana, which has none to name where the cost is no mana.
        let pay_title = || {
            self.cost
                .map_or_else(Msg::prompt_pay_cost_unnamed, Msg::prompt_pay_cost_title)
        };
        match purpose {
            Purpose::CombatDamage => Said {
                decline: Msg::prompt_done(),
                counted: Msg::prompt_done(),
                ..Said::arranges(Msg::prompt_combat_damage_title())
            },
            Purpose::TriggerOrder => Said {
                subtitle: Msg::prompt_trigger_order_subtitle(),
                ..Said::arranges(Msg::prompt_trigger_order_title())
            },
            Purpose::Scry => Said::arranges(Msg::prompt_scry_title()),
            Purpose::Surveil => Said {
                subtitle: Msg::prompt_surveil_subtitle(),
                ..Said::arranges(Msg::prompt_surveil_title())
            },
            Purpose::PutBack if matches!(to, Place::Bottom) => {
                Said::arranges(Msg::prompt_put_back_bottom())
            }
            Purpose::PutBack => Said::arranges(Msg::prompt_put_back_top(i64::from(most))),
            Purpose::Repeat => Said {
                title: Msg::prompt_repeat_title(),
                yes: Msg::prompt_repeat_yes(),
                no: Msg::prompt_repeat_no(),
                ..Said::default()
            },
            Purpose::Fateseal => Said {
                title: Msg::prompt_fateseal_title(),
                yes: Msg::prompt_answer_bottom(),
                no: Msg::prompt_answer_top(),
                ..Said::default()
            },
            Purpose::TopOrBottom => Said {
                title: self.source.map_or_else(
                    Msg::prompt_top_or_bottom_unnamed,
                    Msg::prompt_top_or_bottom_title,
                ),
                yes: Msg::prompt_answer_top(),
                no: Msg::prompt_answer_bottom(),
                ..Said::default()
            },
            Purpose::Mutate => Said {
                title: self
                    .source
                    .map_or_else(Msg::prompt_mutate_unnamed, Msg::prompt_mutate_title),
                yes: Msg::prompt_mutate_yes(),
                no: Msg::prompt_mutate_no(),
                ..Said::default()
            },
            // Arena titles the choice with the keyword and its number (`HZqIS7wFshc` 9:03.5);
            // the two answers are composed.
            Purpose::Fabricate => Said {
                title: Msg::prompt_fabricate_title(i64::from(most)),
                yes: Msg::prompt_fabricate_yes(i64::from(most)),
                no: Msg::prompt_fabricate_no(i64::from(most)),
                ..Said::default()
            },
            Purpose::Explore => Said {
                title: Msg::prompt_explore_title(),
                yes: Msg::prompt_explore_yes(),
                no: Msg::prompt_explore_no(),
                ..Said::default()
            },
            // Paying a counterspell's tax uses the suggested mana (G-0349Izc0U 12:04.5). Mana
            // and life paid together, as "Ward—{2}, Pay 2 life." asks, name both.
            Purpose::UnlessPays => Said {
                title: match self.cost {
                    Some(cost) if count > 0 => Msg::prompt_pay_cost_and_life(cost, count),
                    _ => pay_title(),
                },
                yes: Msg::prompt_auto_pay(),
                no: Msg::prompt_decline(),
                ..Said::default()
            },
            Purpose::PayCounters | Purpose::MayPay => Said {
                title: if purpose == Purpose::MayPay {
                    Msg::prompt_pay_cost_optional(self.cost.unwrap_or("{0}"))
                } else {
                    pay_title()
                },
                yes: self.cost.map(Msg::prompt_pay_cost_yes).unwrap_or_default(),
                no: Msg::prompt_decline(),
                ..Said::default()
            },
            Purpose::PayLife => Said {
                title: Msg::prompt_pay_life_title(count),
                yes: Msg::prompt_pay_life_yes(count),
                no: Msg::prompt_pay_life_no(),
                ..Said::default()
            },
            // The no names the end of the library it puts the card asked about on, where it
            // puts one there.
            Purpose::UnlessPaysLife => Said {
                title: Msg::prompt_unless_pays_life_title(count),
                yes: Msg::prompt_unless_pays_life_yes(count),
                no: match rest {
                    Place::Top | Place::OnTop => Msg::prompt_unless_pays_life_top(),
                    Place::Bottom => Msg::prompt_unless_pays_life_bottom(),
                    _ => Msg::prompt_decline(),
                },
                ..Said::default()
            },
            Purpose::X => Said {
                title: Msg::prompt_x_title(),
                confirm: Msg::prompt_x_confirm(),
                ..Said::default()
            },
            Purpose::PayAnyCounters => Said {
                title: self.cost.map_or_else(
                    Msg::prompt_pay_any_counters_unnamed,
                    Msg::prompt_pay_any_counters_title,
                ),
                confirm: Msg::prompt_pay_any_counters_confirm(0),
                ..Said::default()
            },
            Purpose::PhyrexianCost => Said {
                title: Msg::prompt_phyrexian_cost_title(),
                subtitle: Msg::prompt_phyrexian_cost_subtitle(),
                confirm: Msg::prompt_done(),
                ..Said::default()
            },
            Purpose::Replicate => Said {
                title: Msg::prompt_replicate_title(),
                confirm: Msg::prompt_replicate_confirm(0),
                ..Said::default()
            },
            Purpose::Multikicker => Said {
                title: Msg::prompt_multikicker_title(),
                confirm: Msg::prompt_multikicker_confirm(0),
                ..Said::default()
            },
            Purpose::PlayOrDraw => Said {
                title: Msg::prompt_play_or_draw_title(),
                ..Said::default()
            },
            Purpose::Mulligan => Said {
                title: Msg::prompt_mulligan_title(),
                ..Said::default()
            },
            // The play of a card hideaway exiled (`SN9QFe2kM4Y 28:26.0`, `jD7VqaT8VC8 41:50.0`).
            Purpose::CastOffer if self.does == Does::PlayCard => Said {
                title: Msg::prompt_play_offer_title(),
                subtitle: Msg::prompt_play_offer_subtitle(),
                confirm: Msg::prompt_cast_offer_confirm(),
                decline: Msg::prompt_decline(),
                ..Said::default()
            },
            // The subtitle is the asker's own sentence where its text has one (`decide.rs`).
            Purpose::CastOffer => Said {
                title: Msg::prompt_cast_offer_title(),
                subtitle: Msg::prompt_cast_offer_subtitle(),
                confirm: Msg::prompt_cast_offer_confirm(),
                decline: Msg::prompt_decline(),
                ..Said::default()
            },
            Purpose::Act => Said {
                title: Msg::prompt_act_title(),
                subtitle: Msg::prompt_act_subtitle(),
                ..Said::default()
            },
            Purpose::Color => Said::picks(Msg::prompt_color_title()),
            Purpose::CreatureType => Said::picks(Msg::prompt_creature_type_title()),
            Purpose::CardName | Purpose::CardNameOfKind => Said::arranges(
                self.source
                    .map_or_else(Msg::prompt_card_name_title, Msg::prompt_card_name_named),
            ),
            Purpose::Wish => Said::picks(Msg::prompt_wish_title()),
            Purpose::Companion => Said::picks(Msg::prompt_companion_title()),
            Purpose::OpeningHand => Said {
                title: Msg::prompt_opening_hand_title(),
                subtitle: Msg::prompt_opening_hand_subtitle(),
                confirm: Msg::prompt_opening_hand_submit(),
                counted: Msg::prompt_opening_hand_submit(),
                decline: Msg::prompt_opening_hand_submit(),
                ..Said::default()
            },
            Purpose::ReplaceWord => Said::picks(Msg::prompt_replace_word_title()),
            Purpose::NewWord => Said::picks(Msg::prompt_new_word_title()),
            Purpose::DivideDamage => Said {
                title: self.what.map_or_else(
                    Msg::prompt_divide_damage_unnamed,
                    Msg::prompt_divide_damage_title,
                ),
                confirm: Msg::prompt_submit_alone(),
                ..Said::default()
            },
            Purpose::DistributeCounters => Said {
                title: Msg::prompt_distribute_counters_title(),
                confirm: Msg::prompt_submit_alone(),
                ..Said::default()
            },
            Purpose::Mana => Said {
                title: pay_title(),
                auto: Msg::prompt_auto_pay(),
                ..Said::default()
            },
            // Saddle's cost is crew's, in the same words (see CR 702.171a).
            Purpose::Crew | Purpose::Saddle => Said {
                auto: Msg::prompt_auto_pay(),
                ..Said::picks(Msg::prompt_crew_title(count))
            },
            Purpose::Station => Said::picks(Msg::prompt_station_title()),
            Purpose::Waterbend => Said {
                title: Msg::prompt_waterbend_title(),
                auto: Msg::prompt_auto_pay(),
                ..Said::default()
            },
            Purpose::Convoke => Said {
                title: Msg::prompt_convoke_title(),
                auto: Msg::prompt_auto_pay(),
                ..Said::default()
            },
            Purpose::Improvise => Said {
                title: Msg::prompt_improvise_title(),
                auto: Msg::prompt_auto_pay(),
                ..Said::default()
            },
            Purpose::Delve => Said {
                subtitle: Msg::prompt_delve_subtitle(),
                ..Said::picks(Msg::prompt_delve_title())
            },
            Purpose::Attack => Said {
                title: match part {
                    Part::Aim => Msg::prompt_attack_aim(),
                    _ => Msg::prompt_attack_title(),
                },
                confirm: Msg::prompt_attack_picked(),
                counted: Msg::prompt_attack_picked(),
                decline: Msg::prompt_attack_decline(),
                auto: Msg::prompt_attack_auto(),
                ..Said::default()
            },
            Purpose::Block => Said {
                title: match part {
                    Part::Aim => Msg::prompt_block_aim(),
                    _ => Msg::prompt_block_title(),
                },
                confirm: Msg::prompt_block_picked(),
                counted: Msg::prompt_block_picked(),
                decline: Msg::prompt_block_decline(),
                ..Said::default()
            },
            // The mana wheel has no words.
            _ => Said::default(),
        }
    }
}
