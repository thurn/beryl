//! The parts of a recording that affect interface coverage.

mod table;
mod words;

use std::collections::BTreeMap;

use game_hud::hud::log::Logged;
use game_hud::prompts::prompt_title;
use game_play::hud::counts::incoming;
use game_table::table::Window;
use game_table::table::badges::name_style;
use kit_base::data::Data;
use serde::Deserialize;
use serde_json::{Value, json};
use vellum_protocol::GameUpdate;
use vellum_protocol::ipc::{CLICK, FixtureMessage, GAME_UPDATE};
use vellum_protocol::prompt::{ClickReply, PromptView, ShapeBody, shape_name};
use vellum_protocol::protocol::{
    DesignationView, ObjectView, PlayerState, PlayerView, Side, StackItem, Status, ZoneName,
};
use vellum_protocol::script::{Act, Fact, Notice, Script, Subject};

use self::table::{CardGroup, zone_groups};
use self::words::Words;
use game_table::words::Words as Formatter;

/// The ordered layout, motion and text shapes of one seat's recording.
#[derive(Debug, PartialEq, Eq, Hash)]
pub struct Signature(Vec<u8>);

impl Signature {
    /// The exact encoded shape, for comparing independently built recording packs.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.0
    }
}

/// Measures the shapes in a recording's messages for the given desktop and phone windows.
/// The measurement cache is reused between recordings, but each recording starts a new log.
pub struct Measure {
    words: Words,
    /// Words the view's messages in English, whatever the player's language: a signature
    /// compares recordings, which hold English.
    english: Formatter,
}

impl Measure {
    /// A measure of `data`'s layout profiles at `windows`, which shapes named counters' labels
    /// in the style the badges draw them in at `data`'s badge sizes.
    #[must_use]
    pub fn new(data: &Data, windows: &[Window]) -> Self {
        Self {
            words: Words::new(&data.profiles, windows, name_style(&data.badges)),
            english: Formatter::english(),
        }
    }

    /// The signature of one seat, in message order.
    ///
    /// # Errors
    ///
    /// When an update or click reply cannot be decoded.
    pub fn recording(&mut self, messages: &[FixtureMessage]) -> Result<Signature, String> {
        let mut bytes = Vec::new();
        let mut log = Logged::default();
        let mut acting_for = false;
        for (index, message) in messages.iter().enumerate() {
            let shape = match message {
                FixtureMessage::Event { event, payload } if event == GAME_UPDATE => {
                    let update = GameUpdate::deserialize(payload)
                        .map_err(|error| format!("view message {index}: {error}"))?;
                    acting_for = matches!(&update.view.status,
                        Status::Deciding { decision } if decision.acting_for.is_some());
                    self.view(&update.view, &mut log)
                }
                FixtureMessage::Response { command, value, .. } if command == CLICK => {
                    match ClickReply::deserialize(value)
                        .map_err(|error| format!("click reply {index}: {error}"))?
                    {
                        ClickReply::Open { prompt } => {
                            json!(["click", self.prompt(&prompt, acting_for)])
                        }
                        ClickReply::Answered => json!(["answered"]),
                    }
                }
                _ => continue,
            };
            serde_json::to_writer(&mut bytes, &shape).expect("a shape serializes");
            bytes.push(b'\n');
        }
        self.words.end_recording();
        Ok(Signature(bytes))
    }

    fn view(&mut self, view: &PlayerView, log: &mut Logged) -> Value {
        log.take(view, &self.english);
        let zones: Vec<_> = zone_groups(view)
            .iter()
            .map(|groups| {
                groups
                    .iter()
                    .map(|group| card_group(group, &mut self.words))
                    .collect::<Vec<_>>()
            })
            .collect();
        let sideboards = [Side::YOU, Side::OPPONENT].map(|side| {
            view.objects
                .iter()
                .filter(|object| {
                    object.zone == ZoneName::Sideboard
                        && object.zone_side.unwrap_or(object.owner) == side
                })
                .map(|object| object_shape(object, &mut self.words))
                .collect::<Vec<_>>()
        });
        let stack: Vec<_> = view.stack.iter().map(stack_item).collect();
        let inspector: Vec<_> = view
            .objects
            .iter()
            .filter_map(|object| {
                let name = object.name.as_deref()?;
                let mut lines = vec![
                    Some(self.words.inspector(name)),
                    object
                        .note
                        .as_deref()
                        .map(|note| self.words.inspector(note)),
                    object
                        .chosen
                        .as_ref()
                        .map(|chosen| self.words.inspector(&format!("Chosen: {chosen}"))),
                    object
                        .really
                        .as_ref()
                        .map(|name| self.words.inspector(&format!("Copy. Card: {name}"))),
                ];
                for fact in &object.condition_progress {
                    let label = self.english.format(&fact.label);
                    lines.push(Some(self.words.inspector(&fact.heading(&label))));
                    if !fact.description.is_empty() {
                        let description = self.english.format(&fact.description);
                        lines.push(Some(self.words.inspector(&description)));
                    }
                    if !fact.items.is_empty() {
                        let items: Vec<String> = fact
                            .items
                            .iter()
                            .map(|item| self.english.format(item))
                            .collect();
                        lines.push(Some(self.words.inspector(&items.join(", "))));
                    }
                }
                Some(lines)
            })
            .collect();
        let log_lines: Vec<_> = log
            .entries()
            .iter()
            .map(|entry| self.words.log(&entry.line, &self.english))
            .collect();
        let manual_log: Vec<_> = view
            .table
            .iter()
            .flat_map(|table| &table.log)
            .map(|line| {
                json!([
                    line.struck,
                    line.undoable,
                    self.words.manual_log(&line.by),
                    self.words.manual_log(&self.english.format(&line.text))
                ])
            })
            .collect();
        let players = [Side::YOU, Side::OPPONENT]
            .map(|side| player_shape(view.players.at(side), incoming(view, side), &mut self.words));
        json!([
            self.status(&view.status),
            view.turn.number == 0,
            view.turn.step,
            view.turn.active,
            view.handling,
            view.pending_attackers.as_ref().map(Vec::len),
            view.undone,
            zones,
            sideboards,
            stack,
            players,
            inspector,
            log_lines,
            manual_log,
            view.script
                .as_ref()
                .map(|script| script_shape(script, &mut self.words)),
        ])
    }

    fn status(&mut self, status: &Status) -> Value {
        match status {
            Status::Deciding { decision } => {
                let mut candidates = BTreeMap::<String, usize>::new();
                for candidate in &decision.candidates {
                    let wire =
                        serde_json::to_value(&candidate.option).expect("candidate serializes");
                    let kind = wire["kind"].as_str().expect("candidate has a kind");
                    *candidates.entry(kind.to_owned()).or_default() += 1;
                }
                json!([
                    "deciding",
                    candidates,
                    self.prompt(&decision.prompt, decision.acting_for.is_some()),
                    decision.halt,
                    decision.cancellable,
                    decision.undo > 0,
                    decision.acting_for
                ])
            }
            Status::Thinking => json!("thinking"),
            Status::Free => json!("free"),
            Status::Playing => json!("playing"),
            Status::Stopped => json!("stopped"),
            Status::Over { .. } => json!("over"),
        }
    }

    fn prompt(&mut self, prompt: &PromptView, acting_for: bool) -> Value {
        let purpose =
            match prompt.purpose.name() {
                name @ ("act" | "mana" | "mulligan" | "play-or-draw" | "priority"
                | "put-on-bottom") => Some(name),
                _ => None,
            };
        let buttons: Vec<_> = prompt
            .buttons
            .iter()
            .map(|button| {
                let id = serde_json::to_value(button.id).expect("button id serializes");
                json!([
                    id["kind"],
                    button.enabled,
                    button.primary,
                    self.words.prompt(&self.english.format(&button.label)),
                    self.words.prompt(&self.english.format(&button.caption))
                ])
            })
            .collect();
        let body = self.prompt_body(&prompt.body);
        let mut marks = BTreeMap::<String, usize>::new();
        for marked in &prompt.marks {
            let key = json!([subject_kind(marked.on), marked.mark]).to_string();
            *marks.entry(key).or_default() += 1;
        }
        let previews: Vec<_> = prompt
            .previews
            .iter()
            .map(|preview| preview.taps.len())
            .collect();
        json!([
            shape_name(prompt.shape()),
            purpose,
            prompt.part,
            prompt.count,
            prompt.about.len(),
            prompt.from,
            marks,
            previews,
            buttons,
            prompt.body.shape().map(shape_name),
            body,
            self.words
                .prompt(&prompt_title(prompt, &self.english, acting_for)),
        ])
    }

    /// A number's body: how many values it offers, what the value means, and how many symbols
    /// its cost is drawn as, where it is drawn symbol by symbol.
    fn number_body(&mut self, body: &ShapeBody) -> Value {
        let ShapeBody::Number {
            values,
            detail,
            symbols,
            ..
        } = body
        else {
            return Value::Null;
        };
        json!([
            values.len(),
            (detail.as_ref()).map(|words| self.words.prompt(&self.english.format(words))),
            symbols.len()
        ])
    }

    fn prompt_body(&mut self, body: &ShapeBody) -> Value {
        match body {
            ShapeBody::Pick {
                tray,
                least,
                most,
                picked,
                warned,
                blocked,
            } => {
                let mut pick = json!([tray.len(), least, most, picked.len(), warned.len()]);
                if !blocked.is_empty() {
                    pick.as_array_mut()
                        .expect("pick signature is an array")
                        .push(json!(blocked.len()));
                }
                pick
            }
            ShapeBody::Order { items } => json!(items.len()),
            ShapeBody::Split { piles } => json!(
                piles
                    .iter()
                    .map(|pile| json!([
                        pile.place,
                        pile.cards.len(),
                        pile.exactly,
                        pile.closed,
                        self.words.prompt(&self.english.format(&pile.label))
                    ]))
                    .collect::<Vec<_>>()
            ),
            ShapeBody::YesNo { about, places } => json!([about.len(), places]),
            ShapeBody::Number { .. } => self.number_body(body),
            ShapeBody::Mode {
                about,
                displays,
                selection,
            } => {
                if let Some(selection) = selection.as_ref().filter(|s| !s.options.is_empty()) {
                    let enabled: Vec<_> = selection
                        .options
                        .iter()
                        .map(|option| option.candidate.is_some())
                        .collect();
                    json!([about.len(), enabled, selection.picked])
                } else if displays.is_empty() {
                    json!(about.len())
                } else {
                    let captions: Vec<_> = displays
                        .iter()
                        .map(|display| {
                            (
                                display.level,
                                display
                                    .captions
                                    .iter()
                                    .map(|caption| {
                                        json!([
                                            self.words
                                                .prompt(&self.english.format(&caption.heading)),
                                            self.words.prompt(&self.english.format(&caption.name)),
                                            caption
                                                .casting
                                                .as_ref()
                                                .map(|cost| self.words.prompt(&cost.mana))
                                        ])
                                    })
                                    .collect::<Vec<_>>(),
                            )
                        })
                        .collect();
                    json!([about.len(), captions])
                }
            }
            ShapeBody::Catalog {
                mana: Some(mana), ..
            } => json!(mana),
            ShapeBody::Catalog {
                entries, chosen, ..
            } => json!([entries.len(), chosen.is_some()]),
            ShapeBody::Divide {
                total,
                left,
                shares,
            } => json!([total, left, shares.len()]),
            ShapeBody::Pay { cost, left } => json!([
                cost == left,
                self.words.prompt(&self.english.format(cost)),
                self.words.prompt(&self.english.format(left))
            ]),
            ShapeBody::Declare {
                arrow,
                pairs,
                lined,
                aiming,
            } => json!([arrow, pairs.len(), lined, aiming.len()]),
            ShapeBody::Candidates => Value::Null,
        }
    }
}

fn card_group(group: &CardGroup<'_>, words: &mut Words) -> [Vec<(Value, usize)>; 3] {
    [&group.pile, &group.held, &group.attachments].map(|cards| {
        let mut runs: Vec<(Value, usize)> = Vec::new();
        for &card in cards {
            let shape = object_shape(card, words);
            if let Some((previous, count)) = runs.last_mut()
                && *previous == shape
            {
                *count += 1;
            } else {
                runs.push((shape, 1));
            }
        }
        runs
    })
}

fn object_shape(object: &ObjectView, words: &mut Words) -> Value {
    use vellum_protocol::protocol::Combat;
    let combat = match &object.combat {
        Some(Combat::Attacking {
            planeswalker,
            target_departed,
            blocked,
        }) => json!([
            "attacking",
            planeswalker.is_some(),
            target_departed,
            blocked
        ]),
        Some(Combat::Blocking { attacker }) => json!(["blocking", attacker.is_some()]),
        None => Value::Null,
    };
    let named_badges: Vec<_> = object
        .named_counters
        .iter()
        .filter(|counter| counter.count != 0)
        .map(|counter| (words.counter_label_shape(&counter.name), counter.count))
        .collect();
    let flags = [
        object.name.is_some(),
        object.tapped,
        object.token,
        object.summoning_sick,
        object.damage != 0,
        object.phased_out,
        object.doesnt_untap,
        object.skips_next_untap,
        object.hidden_pick,
        object
            .really
            .as_deref()
            .is_some_and(|name| !name.is_empty()),
        object
            .chosen
            .as_deref()
            .is_some_and(|name| !name.is_empty()),
        object.note.as_deref().is_some_and(|note| !note.is_empty()),
        object.owner != object.controller,
        object.pt.is_some(),
        object.controller == Side::OPPONENT,
        // The corner marks of the designations a permanent wears (`table::badges`).
        object.designations.contains(&DesignationView::Earthbent),
        object.designations.contains(&DesignationView::Monstrous),
    ];
    let bits = flags
        .iter()
        .rev()
        .fold(0_u16, |bits, &flag| (bits << 1) | u16::from(flag));
    json!([
        bits,
        object.facing,
        object.face,
        combat,
        object.pt.map(|pt| {
            (
                pt.power < 0,
                pt.power.unsigned_abs().checked_ilog10(),
                pt.toughness < 0,
                pt.toughness.unsigned_abs().checked_ilog10(),
            )
        }),
        object
            .counters
            .iter()
            .map(|counter| (&counter.kind, counter.count))
            .collect::<Vec<_>>(),
        named_badges,
        object.keywords.len(),
        object.saga_chapters,
        object.class_level()
    ])
}

/// The row can lay out a symbol or the first six characters of a counter's name and its count.
fn player_counter_shape(counters: &[vellum_protocol::protocol::NamedCounter<i64>]) -> Value {
    let mut row: Vec<_> = counters
        .iter()
        .filter(|counter| counter.count != 0)
        .map(|counter| {
            (
                counter.name != "energy",
                counter.name.chars().count().min(6),
                counter.count.unsigned_abs().ilog10(),
            )
        })
        .collect();
    row.sort_by_key(|&(named, _, _)| named);
    json!(row)
}

fn player_shape(player: &PlayerState, damage: Option<i64>, words: &mut Words) -> Value {
    let mana = player.mana;
    let floating = [
        mana.white,
        mana.blue,
        mana.black,
        mana.red,
        mana.green,
        mana.colorless,
    ]
    .map(|count| count > 0);
    json!([
        player.mulligan,
        player.emblems.len(),
        player_counter_shape(&player.named_counters),
        player.designations,
        player
            .companion
            .as_ref()
            .map(|c| (words.inspector(&c.name), c.can_pay)),
        floating,
        // The badge adds a minus sign for positive damage and a glow for lethal damage.
        damage.map(|damage| (damage.checked_ilog10(), damage > 0 && damage >= player.life)),
    ])
}

fn stack_item(item: &StackItem) -> Value {
    match item {
        StackItem::Spell {
            targets, x, paid, ..
        } => json!(["spell", targets.len(), *x > 0, paid.len()]),
        StackItem::Ability {
            controller,
            triggered,
            source,
            targets,
            x,
            manual,
            chapter,
            ..
        } => json!([
            "ability",
            controller,
            triggered,
            source.is_some(),
            targets.len(),
            *x > 0,
            manual.is_some(),
            chapter
        ]),
    }
}

fn subject_kind(subject: Subject) -> &'static str {
    match subject {
        Subject::Object { .. } => "object",
        Subject::Ability { .. } => "ability",
        Subject::Player { player: Side::YOU } => "you",
        // Every opponent of a game of more than two players is the same kind of subject.
        Subject::Player { .. } => "opponent",
    }
}

fn notice_shape(notice: &Notice) -> Value {
    match notice {
        Notice::Turn { active } => json!(["turn", active]),
        Notice::Scry {
            player,
            top,
            bottom,
        } => json!(["scry", player, top, bottom]),
        Notice::Surveil {
            player,
            top,
            graveyard,
        } => json!(["surveil", player, top, graveyard]),
        Notice::TopOrBottom { player, top } => json!(["topOrBottom", player, top]),
        Notice::Chosen { player, value } => json!(["chosen", player, value]),
        Notice::Coin { player, won, .. } => json!(["coin", player, won]),
        Notice::Roll { sides, outcomes } => json!(["roll", sides, outcomes.len()]),
        Notice::DieRoll { player, sides, .. } => json!(["dieRoll", player, sides]),
        Notice::Shuffle => json!("shuffle"),
        Notice::Rewind { .. } => json!("rewind"),
        Notice::Phase { phase } => json!(["phase", phase]),
        Notice::TableTurn { .. } => json!("tableTurn"),
        Notice::Game { .. } => json!("game"),
    }
}

fn act_shape(act: &Act) -> Value {
    match act {
        Act::Fly {
            from, why, object, ..
        }
        | Act::Appear {
            from, why, object, ..
        } => json!([from, why, object.zone]),
        Act::Vanish {
            from, why, subject, ..
        } => json!([from, why, subject_kind(*subject)]),
        Act::Emerge {
            item:
                StackItem::Ability {
                    chapter: Some(chapter),
                    ..
                },
            ..
        } => json!(chapter),
        Act::Strike { to, .. } => json!(subject_kind(*to)),
        Act::Streak {
            from, to, stream, ..
        } => json!([from.map(subject_kind), subject_kind(*to), stream]),
        Act::Point {
            span,
            arrow,
            from,
            to,
            lane,
        } => json!([span, arrow, subject_kind(*from), subject_kind(*to), lane]),
        Act::Mark { span, mark, on } => json!([span, mark, subject_kind(*on)]),
        Act::Lift { span, handling } => json!([span, handling]),
        Act::Announce { notice } => notice_shape(notice),
        Act::Set {
            fact: Fact::SeenCards { look },
        } => json!(["seenCards", look.cards.len()]),
        Act::Count {
            tally: vellum_protocol::script::Tally::PlayerCounters { player, counters },
        } => json!([player, player_counter_shape(counters)]),
        _ => Value::Null,
    }
}

fn script_shape(script: &Script, words: &mut Words) -> Value {
    let beats: Vec<_> = script
        .beats
        .iter()
        .map(|beat| {
            beat.iter()
                .map(|step| {
                    json!([
                        step.act.verb(),
                        step.cause.map(subject_kind),
                        act_shape(&step.act),
                        step.act.object().map(|object| object_shape(object, words))
                    ])
                })
                .collect::<Vec<_>>()
        })
        .collect();
    let timing: Vec<_> = script
        .timing
        .iter()
        .map(|timing| {
            let effects: Vec<_> = timing
                .effects
                .iter()
                .map(|effect| {
                    json!([
                        effect.name,
                        effect.when,
                        effect.on.map(subject_kind),
                        effect.into,
                        effect.duration,
                        effect.delay,
                        effect.curve
                    ])
                })
                .collect();
            json!([
                timing.case,
                timing.duration,
                timing.delay,
                timing.stagger,
                timing.curve,
                timing.each,
                timing.with,
                timing.after.len(),
                timing.hold,
                timing.leads,
                timing.passes,
                timing.alone,
                timing.opens,
                timing.ahead,
                timing.closes,
                timing.room,
                timing.phases,
                effects
            ])
        })
        .collect();
    json!([
        script.reset.as_ref().map(|reset| reset.abilities.len()),
        beats,
        timing
    ])
}
