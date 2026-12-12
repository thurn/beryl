# Bug history

Rules engine bugs identified and fixed, kept to understand how to mitigate
similar classes of bugs in future (e.g. via the type system). AI, UI and tooling
bugs do not belong here. Each entry gives a short description of the bug, how a
similar bug could be prevented, and the fixing commit when it was not found and
fixed in the same session. Newest first.

- **Five trigger counts were wrong, four of them only in the large layout.**
  Reviewing the M3 trigger events found five places that miscounted triggers.
  Four of them only arise in the large layout, where alike tokens are one token
  stack and alike spell copies are one batched stack entry.

  - Three creatures dealing a player 381 combat damage at once triggered
    "whenever you're dealt damage" for 255. The per-recipient combat total in
    `stack/trigger/damage.rs` saturated the small layout's one-byte count,
    instead of returning `Full` so that the game is replayed in the large
    layout.
  - A stack of five tokens dealing damage to a player triggered "whenever you're
    dealt damage" five times. `stack/trigger/times.rs` scaled every
    player-recipient trigger by the source's multiplicity, which is right only
    for "whenever a creature deals damage to you".
  - Alike copies of a "deal damage" ability resolved as one batch dealt their
    damage and gained their lifelink life in one event. So "is dealt damage" and
    "whenever you gain life" triggered once instead of once per copy. The batch
    in `stack/batch/mod.rs` now takes copies one at a time when the game has
    such a listener.
  - A spell copied three times with the same new targets triggered magecraft
    once. `objects/copy.rs` added the second and third copies to the first
    copy's stack entry without raising `SpellCopied` for them.
  - Separately, in either layout, a "one or more" trigger matched across
    permanents (counters put on creatures, permanents put into a graveyard)
    ignored "This ability triggers only once each turn". The once-each-turn test
    lived only in the main trigger path, and
    `zone_batch::queue_batched_zone_trigger` now makes it too.

  The guards are
  `dealt_damage::a_combat_total_past_the_small_count_needs_the_large_layout`,
  `dealt_damage::a_token_stack_dealing_you_damage_triggers_you_are_dealt_damage_once`,
  `magecraft::each_copy_triggers_it_when_the_large_layout_holds_alike_copies_as_one_entry`
  and
  `counters_put::a_one_or_more_ability_on_several_creatures_triggers_only_once_each_turn`.
  The batched "deal damage" change has no test of its own: it takes the same
  copy-at-a-time path that games with a damage listener already take. The class
  of bug is a trigger path that the large layout, or the batched matching,
  reaches and the small-layout tests never do. The `discarded-push` check does
  not cover a saturating add, so prefer `checked_add` returning `Full` for any
  count a trigger reads.

- **A die roll whose result row asked a question rolled again.** While writing
  die rolls, a roll of 15 for Arcane Investigator paused to ask which of three
  cards to keep, and could then run the row for a different result. A resolution
  that pauses for a question runs its effect again from the start after the
  answer, so the roll drew a fresh number and a save recorded two rolls.
  `vellum_kernel::chance::roll` now notes its result in the paused resolution's
  record and a later run reads it back, as a random pick and a coin flip do, so
  the roll is drawn and recorded once. The guards are
  `dice::a_row_that_asks_is_asked_once_and_rolls_once` and
  `dice::a_recorded_roll_replays` in `vellum_rules`' tests.

- **Search answered a paused random pick as if it were another card.** A
  four-seat Commander game aborted with "entered unreachable code: mode" in
  `modal::answer` inside the hidden-information search. Crabomination's trigger
  had exiled a card at random from an opponent's hand (Lightning Bolt in the
  real game), its controller cast it, and the resolution paused at the spell's
  target question. A paused resolution runs its body again from the start for
  each answer, and the search's sampled game draws from random streams dealt
  anew, so the run there picked Mystic Confluence from the hand instead and read
  the recorded target answer as a mode answer. Separately, `keep_what_was_seen`
  treated any change to the random streams as identities being dealt anew, so a
  random pick made the picked card unknown to the searcher. A paused resolution
  now records each card picked at random and each coin flip before its question
  among its answers (`Resolving::random`), and later runs replay them through
  `Asking::random_outcome`. Random bottom orders now draw from the shuffle
  stream, so `State::keep_seen` treats only a change of that stream as
  identities dealt anew. The guard is
  `random_pick_replay::a_paused_resolution_replays_its_random_pick_in_every_determinization`.
  More generally, a run of a paused body must take every random outcome from its
  record, never from the state's streams.

- **A foretold spell was offered with no legal target.** In a four-seat
  Commander game a search's rollout aborted at an empty Target question:
  priority had offered a foretold Kaya's Onslaught whose only creature had
  protection from white. Whether a spell has a target is asked before its card
  leaves its zone, and protection read the source's colors from the card where
  it was (`replacement/protection.rs`). Face down in exile a foretold card has
  no color (CR 708.2), so protection from white let it through, though the white
  spell then had no target on the stack. Hexproof already read the face being
  cast (`SpellPreview::Cast`), and a card with another face cast from its zone
  had the same gap for protection. `targetable_by` now takes the face being cast
  and reads colors, types and subtypes from it. Prevention: the scenario "A
  foretold spell with no creature it can target is not offered" in Kaya's
  Onslaught's card file. The colors had two readers, one for hexproof and one
  for protection, and only one knew about the face being cast. Both now read the
  same preview.

- **A spell copied with new targets lost the choices made as it was cast.** A
  copy of a spell that its copier may give new targets (Twincast's "You may
  choose new targets for the copy") did not keep how many times the original was
  multikicked or the cards spliced onto it, and could read them from an
  unrelated object instead. `choose_new_targets` in
  `vellum_rules/src/objects/copy.rs` replaces the copy entry's object with
  `ObjectRef::default()` before the copy exists, and `put_copy` then read "the
  original spell" from that entry, so it looked at slot 0. `put_copy` now takes
  the original spell from its caller. Found while making copies keep the
  opponent a gift was promised to. Prevention:
  `gift::a_copy_of_a_promised_spell_gives_the_gift_again`, which copies with new
  targets.

- **Ward could counter the wrong ability on a tall stack.** In the `Large` state
  representation the stack has no fixed size. When a ward trigger named an
  activated or triggered ability at place 64 or higher on the stack,

- **Ward could counter the wrong ability on a tall stack.** In the `Large` state
  representation the stack has no fixed size. When a ward trigger named an
  activated or triggered ability at place 64 or higher on the stack,
  `Scene::abilities` in `vellum_rules/src/interpret/scene.rs` built its 64-bit
  mask with `1 << place`. That panicked in debug builds, and in release builds
  the shift wrapped onto a lower place, so ward countered a different ability.
  An ability target at such a place had the same fault. Both now use a checked
  shift and leave out a place the mask can't hold, so the effect does nothing to
  that ability. Prevention: the checked shift. No test builds a stack of 65
  entries, because only a `Large` game can hold one and no deck produces it.

- **Client tickets that changed a desktop profile could land only on a Mac.** A
  Linux worker finished a Commander desktop layout change to

- **Client tickets that changed a desktop profile could land only on a Mac.** A
  Linux worker finished a Commander desktop layout change to
  `data/client/profiles/desktop.json`, and its landing gate ended incomplete,
  asking for a cached macOS pass of each `client-interface` check whose digest
  the profile changed. The ticket waited hours for a Mac, and the Mac that took
  it was over its build-ticket limit and gave it back. The family listed Linux
  but deferred it, and the daemon's digest gate demanded a pass on every
  required platform other than the landing machine's own, so dispatch also kept
  such tickets for a Mac. The digest gate now trusts the landing machine's own
  run, since tip verification runs the other platforms before `master` moves,
  and dispatch no longer infers a system from those paths. The guard is
  `ignite manifest lint`, which fails a family that lists macOS or Linux but not
  both while requiring itself from its ordinary inputs
  (`a_family_tying_ordinary_inputs_to_one_system_fails_the_lint`). Fixed in
  `e65b84e042`.

- **A permanent with start your engines! crashed the state-based actions.**
  While speed was being built, a game in which Walking Sarcophagus was on the
  battlefield panicked with "derived read while dirty" in debug builds. The
  state-based action of CR 704.5aa (`game::speed::starts`) set the player's
  speed, which marks the layer results stale because a max speed ability and a
  static ability that reads a speed depend on it, and the next state-based
  action read the stale results. `starts` now refreshes the layers after it sets
  a speed. The guard is the kernel's debug assertion that no read sees stale
  layer results, which every scenario of Walking Sarcophagus and
  `vellum_rules/tests/all/speed.rs` runs through. An action performed before the
  other state-based actions must leave the layer results fresh, as the other
  such actions in `sba.rs` do.

- **Necrotic Ooze entering with other permanents ended the game with a panic.**
  A four-seat Commander game aborted with "the layers read the amounts of a part
  that has some" when an effect returned several permanents of one player to the
  battlefield at once, Necrotic Ooze among them. To decide whether to ask for
  the order of their timestamps, `parts` in
  `vellum_rules/src/continuous/layers/together.rs` turned every static ability
  part it could not settle into `LayerChange::Read`, the change for an amount
  the layers read as they apply. Necrotic Ooze's part lends abilities
  (`Modification::Lend`), which has no amount, so `amounts_of` panicked. `parts`
  now builds the unsettled change with `granted::unresolved_static_change`, as
  the layers do, which gives a lending part its own `LayerChange::Lend`. The
  guard is
  `entering_together::a_lending_creature_enters_together_with_another_static_ability`.
  The two functions that build a layer change from a static ability part could
  disagree because nothing made them share code. Now they share it.

- **Paying a cost with many mana sources took minutes.** In a four-seat
  Commander game, an Urza deck with dozens of mana artifacts made single
  decisions of the champion run for up to 12 minutes. The payment that keeps the
  most later costs payable (`Payment::KeepMostPayable`) rated every plan that
  paid the cost exactly, and with some forty different sources a cost of six has
  millions of plans. `plans_accepting` in `vellum_rules/src/mana/solver.rs` now
  stops after `MOST_PLANS_WEIGHED` plans once it has one to offer. Every plan it
  weighs is a legal payment, so a payable cost never looks unpayable. No check
  measures how much work one payment costs. `vellum_cli play --decisions` logs
  each decision's wall time and steps, which is how this one was found.

- **Delve's Submit did nothing with every graveyard card picked.** Casting
  Gurmag Angler with five lands and three cards in the graveyard, a player who
  picked all three cards and pressed "Submit 3" saw the prompt stay open. The
  engine takes a cost's graveyard cards from the bottom up, one pick at a time,
  and does not ask a pick that has one answer. `Pile::asked` in
  `vellum_session/src/prompt/pick/zone.rs` predicted which picks it would ask by
  assuming it offers only cards that leave room for every pick still planned,
  which holds for an exact count but not for delve, which offers any card that
  keeps the cost payable. It left out two picks the engine did ask, so the
  answers it sent never finished the cost. The plan is now every picked card's
  kind, lowest card first, and the run's `Step::Upward` in `prompt/held.rs`
  skips a planned card the engine took without asking, so the session no longer
  predicts the engine's offers. Prevention:
  `zone_picks::submit_delves_every_card_picked` compares the clicks with the
  engine's own picks, and the `client-completion` family finishes the Delve
  prompt of the Gurmag Angler spec moment through the UI.

- **Terminus's arrange prompt locked the game.** After Terminus put every
  creature on the bottom of its owner's library, each owner's "Order Cards"
  prompt opened with no cards in it, and its Done button answered nothing, so
  the game waited for ever. `arrange_in_place` in
  `vellum_rules/src/zones/library.rs` moves the cards to the bottom of the
  library before it asks their owner to arrange them there, but `Split::open` in
  `vellum_session/src/prompt/split.rs` read the cards to show from the top of
  the library down, where they did not lie. A prompt whose two places are both
  the bottom now reads its cards from the bottom (`Table::laid_at_bottom` in
  `vellum_session/src/prompt/held.rs`). The guard is
  `splits::cards_put_on_the_bottom_are_arranged_there`, which presses Done on
  the prompt and checks the library, and the `client-completion` check
  `completion/split/arrange/1/3`, which finishes the prompt through the UI. Like
  the Doomsday bug before it, no type yet ties a decision's offered cards to
  where the session looks for them.

- **Identical "whenever you gain life" triggers were asked about differently in
  the two layouts.** Two lifelinkers dealing combat damage gain life twice, so
  Ajani's Pridemate triggers twice with exactly the same waiting trigger. In
  `Small`, the controller was asked to put one of the two on the stack, then
  asked again for the second. `Large` merged the two into one waiting entry with
  a batch count of 2 (`State::queue_trigger` and
  `State::queue_trigger_coalescing` in `vellum_kernel/src/stacks.rs`) and put
  both on the stack after one question. The layout comparison runs its `Large`
  game on a table from `GameTable::without_batches`, but trigger merging never
  read that flag, so the two games reached different decisions. A table without
  batches now keeps each trigger apart in `Large` too: `fire_through` takes the
  `Small` path, and `trigger::queue` in `vellum_rules/src/stack/trigger/mod.rs`
  calls the new `State::queue_trigger_apart`. Widening a `Small` game still
  merges identical triggers, so `State::first_difference` merges both sides'
  waiting triggers before comparing them. The guard is the layout comparison in
  `every_card_has_scenarios_and_they_pass`, which plays the Pridemate scenario
  in `vellum_cards/src/library/life.rs`.

- **A random pick depended on how the deck's slots were numbered.**
  Crabomination's generated scenario exiled Sink into Stupor at random from the
  opponent's hand and then cast it. With the deck's slots numbered in reverse,
  the same seed exiled Oust instead, so the cast was not offered.
  `pick_at_random` in `vellum_kernel/src/chance.rs` indexed the candidates in
  slot order, and slots are handles that the deal fills at random. It now
  indexes them in `State::in_game_order`. The guard is
  `generated_scenarios_pass_in_every_slot_order`, which replays each generated
  scenario under every slot numbering. That check had been switched off, which
  is why the bug reached green. A type that keeps a `Bitboard` from being
  indexed by position would stop the class, but none exists yet.

- **A mutant that the definition check refuses reached the engine.** The
  mutation test in `vellum_cards` gave Jace, the Mind Sculptor a fateseal of 2
  cards, and the engine's debug assertion "the engine fateseals one card"
  panicked. That panic ended `every_card_has_scenarios_and_they_pass` before it
  reported anything else. `mutants` in `vellum_cards/src/mutation/neighbours.rs`
  now drops every mutant that `CardDef::check` refuses, since no card can be
  written that way. The guard is the same test, which now builds no ill-formed
  mutant for any card.

- **A four-seat Commander game hung on whether a spell could be cast.** With
  Phyrexian Altar and several creatures on the battlefield, the champion's third
  decision of a four-seat game ran for over 20 minutes. Its search asks at every
  position it visits whether each spell is castable, and
  `PermanentCost::payable` in `vellum_rules/src/casting/mana_payment.rs` tried
  every order of outlet activations, each sacrificing every permanent in every
  color, before it could answer no. It now asks `mana::payable` first, which
  counts the mana outlets can make and says no at once where no order of
  activations can pay. `takes_any` and `Found::First` in `outlets.rs` also stop
  at the first activation that keeps the cost payable. Prevention: two Natural
  Order scenarios with Phyrexian Altar check both answers: castable where the
  Altar's creatures can pay, and not where they are too few. No check measures
  how much work one payability question costs. `vellum_cli play --decisions`
  logs each decision's wall time and steps, which is how this one was found.

- **Convoke paid at most 255 creatures.** `convoke::payable_count` clamped the
  number of creatures that could pay a cost to 255, so Chord of Calling with an
  X in the hundreds left the rest of its cost to mana that the spell was never
  checked to have. Only a game in `Large` reaches such a count. The count is now
  a `u64`, and `step_count` in `vellum_rules/src/casting/parts.rs` reports
  `Full` where it is more than the step holds. Prevention: the `discarded-push`
  rule's reasoning applies to a count as well as a push, so a narrowing
  conversion in rules code reports `Full` rather than clamping.

- **Doomsday's "Order Cards" prompt locked the game.** After Doomsday's five
  cards were chosen, the order prompt showed the wrong cards, and its Done
  button did nothing, so the game could not go on. `put_in_any_order` in
  `vellum_rules/src/zones/library.rs` moved only the cards from outside the
  library to its top before asking their owner to arrange them. Cards chosen
  from the library itself stayed where they lay until after the arrangement. The
  session builds the order prompt from the top of the library down
  (`Split::open` in `vellum_session/src/prompt/split.rs`), so the row held the
  graveyard's cards and whatever lay under them, and its answer could not name
  the cards still deep in the library. `arrange_in_place` now puts every card at
  the arranged end of the library before the first question. The guard is
  `splits::doomsdays_order_shows_the_five_cards_chosen_and_its_button_answers`,
  which casts Doomsday, presses Done on the order prompt and checks the library.
  No type yet ties a decision's offered cards to where the session looks for
  them.

- **The power and toughness of a triggering creature that left read as 0.** An
  ability that reads "that creature's power" of the object it triggered on, as
  evolve's "if that creature's power is greater than this creature's power"
  does, read it in `Scene::value`
  (`vellum_rules/src/interpret/scene/amounts.rs`) only while the object was
  still the same permanent. Once it had left the battlefield before the ability
  resolved, the amount was 0, where CR 608.2h says to use its last known
  information, so evolve did nothing if the creature that entered died in
  response. `keep_triggering_objects` in
  `vellum_rules/src/stack/trigger/look_back.rs` now keeps the last-known row of
  such an object, as it already did for one whose controller the ability names,
  behind `Capability::ReadsTriggeringController`, and the scene reads power and
  toughness from that row. The guard is
  `counter_growth::evolve_uses_the_last_known_size_of_a_creature_that_left`; no
  type yet ties an amount about the triggering object to the row it needs.

- **One lifelink source dealing damage to several recipients gained life in
  several events.** A lifelink creature blocked by two creatures, or trampling
  over a blocker, gained life once for each recipient: `apply` in
  `vellum_rules/src/combat/damage.rs` called `life::gain` as each assignment's
  damage was dealt, and an instruction that dealt damage to several recipients
  did the same for each. The life total was right, but CR 702.15e makes each
  source one life gain event, so Heliod, Sun-Crowned or Ajani's Pridemate would
  have triggered twice. In a game with a "whenever you gain life" ability,
  combat damage (`deal_totalled` in `combat/assignment.rs`) now totals each
  lifelink source's damage and gains it once after the step's damage, and an
  instruction (`damage::OneGain`) gains once after all its recipients. The
  guards are the tests in `vellum_rules/tests/all/life_gain_triggers.rs`, which
  count a listener's triggers; no type stops a new damage path from gaining per
  recipient.

- **A dies trigger that asks whether a cost was paid always found it paid.** A
  trigger's "if its [kind] cost was paid" is read by `Scene::paid` in
  `vellum_rules/src/interpret/scene.rs`. For a trigger that did not keep its
  source's paid costs, it fell back to `entered_with`, which answers "yes" for a
  source that is no longer on the battlefield, as an evoke creature's enters
  trigger needs after the creature has left. A trigger of a permanent's own
  leaving, such as blitz's "When this permanent is put into a graveyard from the
  battlefield, draw a card" that it has only while its blitz cost was paid, is
  always asked after its source has left, so a creature cast for its mana cost
  would have drawn a card too. `look_back` in
  `vellum_rules/src/stack/trigger/look_back.rs` now copies the leaving
  permanent's `Memo::Paid` into the trigger's controller (`with_cast_costs`)
  while the permanent is still on the battlefield. The guard is
  `blitz::a_creature_cast_for_its_mana_cost_has_no_haste_and_draws_nothing`; no
  type yet stops a condition from being read through the fallback.

- **A shield counter's last counter let the second blocker's damage through.** A
  creature with one shield counter blocked by two creatures kept the first
  blocker's damage off and died to the second's. The combat damage step deals
  each assignment in turn and marks the recipient as shielded once its shield
  counter applied, but `shield_counters` in
  `vellum_rules/src/replacement/damage.rs` offered the prevention effect only
  while a counter was left, and the first assignment had removed the last one.
  CR 122.1c makes the counters one prevention effect over damage dealt at the
  same time, so it now also applies to a recipient already marked shielded. The
  guard is `two_blockers_damage_is_all_prevented_and_one_counter_is_removed` in
  `vellum_rules/tests/all/shield_counters.rs`, which uses one counter.

- **A shield counter and a regeneration shield never asked their controller.**
  "Destroy target creature" on a creature with both always removed the counter,
  because the spell resolved on the state itself, where a question takes its
  first answer without asking. `resolution_may_ask` in
  `vellum_rules/src/replacement/mod.rs` decides whether a resolution may stop
  for a replacement effect's choice, and it did not know this one. It now says
  yes in a game with shield counters while any regeneration shield exists. The
  guard is the pair of
  `a_shield_counter_and_a_regeneration_shield_let_the_controller_choose_*` tests
  in `vellum_rules/tests/all/regeneration.rs`. No check ties a new replacement
  choice to `resolution_may_ask`.

- **Splice text that creates a delayed ability or asks a question broke the
  spell.** Splicing Through the Breach onto Glacial Ray panicked on a missing
  ability when the spell resolved, and splicing a card whose text asks a
  question stopped resolution with "a body paused outside a scratch copy". A
  delayed trigger (`delayed_triggers::source`) looked its ability up on the face
  of the spell resolving, where the index named an ability of the spliced card
  instead, and `resolution_may_ask` decided whether a resolution may pause by
  looking only at the spell's own ability, so spliced text that asks ran on the
  committed state. `Resolution::text_of` now names the spliced card whose text
  is running, and `splice::text_may_ask` adds the spliced text to the question.
  The guards are `a_delayed_ability_in_spliced_text_is_the_spliced_cards` and
  `spliced_text_that_asks_a_question_pauses_the_resolution` in
  `vellum_rules/tests/all/splice.rs`. No type yet ties an ability index to the
  face it indexes.

- **A delayed ability that carried no object still triggered.** Through the
  Breach with no creature put onto the battlefield put a trigger on the stack at
  the end step that sacrificed nothing, which neither oracle does.
  `delayed_triggers::instruction` created the ability even when "those", the
  objects the instruction before acted on, was empty; it now creates none. A
  delay that names its object another way, as Animate Dead's does, still creates
  it. The guard is the Through the Breach scenario "may put no creature onto the
  battlefield", run against XMage and Forge by `just card check`.

- **Shuffling a token into a library duplicated one card and lost another.**
  When a token copy of Darksteel Colossus was put into a graveyard, it was
  shuffled into its owner's library, and after the shuffle the library held a
  second Darksteel Colossus and one land fewer. Any effect that shuffles a token
  into a library had the same result, because a token stays there until
  state-based actions remove it. `rebind` in `vellum_kernel/src/zone.rs` dealt
  the card identities of every slot in the library anew, including the token's
  slot. A token slot keeps its "is a token" flag, so a card's identity dealt to
  it vanished with the token, and the token's identity dealt to a card slot
  became a card. `rebind` now leaves token slots out of the dealing. The guard
  is `a_token_copy_ceases_to_exist_instead_of_shuffling_a_card` in
  `vellum_rules/tests/all/self_shuffle.rs`, which compares the library's card
  names before and after. No type separates token slots from card slots in a
  library.

- **Paying with more than 16 kinds of mana source panicked in `Large`.** The
  start screen still said "Dealing…" for good after choosing the Lands deck. The
  fair deal's playouts of that 61-card deck, which is dealt in `Large`, reached
  a payment where the payer controlled more than 16 classes of interchangeable
  source. `Sources::classes` holds any number of classes in `Large`, but `pay`
  in `vellum_rules/src/mana/rich/carry.rs` counted each class's taps in a
  `[usize; CLASSES]` array, sized for `Small`'s 16, and indexed it out of
  bounds. That count is now one entry per class. Every other `[_; CLASSES]`
  array in `mana/` counts extras (`Sources::extras`), which stay at 16 in every
  layout. Commit `b738a0ac25` exposed it by dealing 61-card decks in `Large`.
  The guard is `every_deck_on_the_start_screen_gets_a_fair_deal` in
  `vellum_session/tests/fair.rs`, which runs the fair deal's playouts for every
  deck the start screen offers. No type yet separates a per-class table from a
  per-extra one.

- **A devour creature entered without asking what to sacrifice.** In a game
  whose only card that asks as it enters was the devour creature, casting it put
  it onto the battlefield with no counters, and its controller was never asked
  which creatures to devour. Whether a resolving permanent spell may stop for a
  question is decided by `enters_choosing` in
  `vellum_rules/src/replacement/mod.rs`, which kept its own list of the entering
  rewrites that ask. `Rewrite::Devour` was added to the capability list in
  `vellum_kernel/src/table/capability/face.rs` but not to that list, so the
  resolution ran on the state itself and `answer` took the first option, "Done".
  The engine tests missed it because their table also had a counter replacement,
  which lets every resolution ask. The kernel and both rules lists now read one
  method, `Rewrite::asks_as_enters`, and
  `devour_asks_in_a_game_with_no_other_question` in
  `vellum_rules/tests/all/entry_choices.rs` plays devour in a table with no
  other card that asks.

- **Casting a spell with a stack of 1,000,000 Treasures never finished.**
  `pay_mana_with_stacked_treasure_tokens` in
  `vellum_rules/tests/all/stack_creation.rs` spun at full CPU until the tip
  rounds killed it. `Sources::of` splits a stack of more than 255 tokens into
  classes of at most 255 that hold the same slot (`push_split` in
  `vellum_rules/src/mana/sources/split.rs`), up to 2,048 of them in a `Large`
  game. The plan search (`walk` in `mana/solver.rs`) treated each part as a
  separate class, so it tried every spread of the cost's three taps over 2,048
  parts, about 1.4 billion plans of the same mana. A plan now taps a part only
  once the part before it is full (`Sources::waits_for_part`, used by `walk` and
  by the rich path's `walk_class`), so each number of tokens tapped from a stack
  is one plan. Commit `9f90f9da8f` introduced it. The guard is that test, which
  every landing runs; no type can bound a search's size.

- **Abilities of the third seat and later named the wrong player.** In a game of
  more than two players, a triggered or activated ability controlled by `P2` or
  a later seat read back as controlled by `P0` or `P1`. `AbilityController` kept
  the seat in one bit. `TriggerInfo::subject` read every value from 2 up as a
  carried group, so a trigger about `P2` to `P5` lost its player. Both were
  sized for two seats, and only a `debug_assert!` noticed. The seat now takes as
  many low bits as `SlotId::PLAYERS` needs (one in `Small`, three in `Large`).
  Group handles start after the layout's seats, and replicated-cast codes sit at
  the top of its index type. Relayout moves both between layouts, so `Small`'s
  bytes and hashes are unchanged. The guard is
  `stack_records_name_every_seat_of_a_large_game` and
  `a_carried_group_widened_from_small_keeps_its_objects` in
  `vellum_kernel/src/seating/tests.rs`. Both encodings are now derived from
  `SlotId::PLAYERS`, so a change to the seat count changes them too.

- **Ancient Tomb under Yavimaya could not pay beside a priced mana ability.**
  With Ancient Tomb, Talon Gates of Madara and Wastes under Yavimaya, Cradle of
  Growth, the player could not cast a {2}{U} spell, though tapping the Tomb for
  {C}{C}, Wastes for Talon Gates' {1} and Talon Gates for {U} pays it. Commit
  `b681db9f80` plans the Tomb as two twin classes, {G} and {C}{C}, but the
  payability check of the payment's rich path (`pays_from_units_with` in
  `vellum_rules/src/mana/rich/mod.rs`), which covers abilities with a mana
  price, still read the pair as one mana of either kind (`capacity`). It now
  divides the Tomb between its two amounts as it divides Cavern of Souls between
  its two abilities (`Split::either_pays_price`). The same commit made the rich
  plan search tap the Tomb for either amount, which switched off its pruning by
  recolored mana and cost the `legacy-lands` deck seven times the median
  instructions per step. The search now taps the Tomb for {G} and taps it for
  {C}{C} only where it finds no plan otherwise. The guard is
  `legacy_lands_tomb_and_talon_gates_pay_together_under_yavimaya` in
  `vellum_search/tests/all/legacy_lands.rs`, which fails without either change,
  and `counts:champion` for the cost.

- **A 61-card deck could not be dealt.** The session dealt every new game in the
  `Small` layout, which holds 60 cards per deck, and refused any deck that did
  not fit (`Misfit::DeckTooLarge`), though a game that outgrows `Small` later
  already goes on in `Large`. The Lands main deck has 61 cards, so choosing it
  on the start screen left the app on "Dealing…" for good. `perturb::new_game`
  in `vellum_session` now deals in `Large` when `Small` does not fit and returns
  the state in its layout (`Dealt`). The guard is
  `every_deck_on_the_start_screen_deals_and_reaches_a_view` in
  `vellum_session/tests/sessions.rs`, which deals each deck the start screen
  offers.

- **A stack of more than 255 lands under Mana Reflection stalled the game.**
  `real_big_mana_production_multicolor_payment_and_x_one_million_endless_one` in
  `vellum_cards` ended in `Stalled(Capacity)` with 500,000 Swamp tokens in one
  stack. The payment's rich path (`collect_extra` in
  `vellum_rules/src/mana/rich/terms.rs`), which reads sources whose mana an
  effect changes, had just begun counting a stack's tokens and returned `Full`
  for a stack whose count did not fit in the byte a plan counts with. A `Large`
  game cannot widen further, so it stalled. Such a stack now counts as 255,
  which never says it pays what it cannot, as a twin class's stack already did
  (`twin_count`). Commit `bfece76cf2` introduced it. The guard is that test,
  which a landing runs.

- **Ancient Tomb under Yavimaya, Cradle of Growth left a {C} floating after a
  payment.** Debug builds of legacy-eldrazi-aggro against legacy-lands panicked
  at the end of `pay_whole` (`vellum_rules/src/mana/pay.rs`) in 11 of 100 seeded
  games, because the payment left mana the plan had not expected. Release builds
  floated the {C}. Under Yavimaya every land is a Forest, so the Tomb taps for
  {G} with a Forest's intrinsic ability or for {C}{C} with its own.
  `read_source` (`mana/sources/production.rs`) read those two abilities as one
  source class, one mana of {G} or {C}. When a plan paid a {C} with the Tomb,
  the payment activated the only ability that makes {C}, which makes two. The
  same class also made the payability checks refuse costs that the Tomb's {C}{C}
  pays. `Sources::of` now plans such a source as two twin classes, one per
  amount (`amount_alternatives`, `CLASS_ALTERNATIVE`), which a plan taps for one
  or the other. The payment activates the ability of the amount its class makes,
  and the cached funds ask those classes (`Funds::pays_by_amounts`) where their
  single count says no. The guards are two Ancient Tomb scenarios under Yavimaya
  and the debug assertion in `pay_whole`, which seeded games of that pairing in
  `eldrazi_games_agree_with_the_references` reach. No type stops the class: a
  source class holds one amount by design.

- **+1/+1 and -1/-1 counters on one permanent did not cancel.** A permanent with
  both kinds kept both, because no state-based action implemented CR 704.5q ("N
  +1/+1 and N -1/-1 counters are removed from it"). No card in a deck placed
  -1/-1 counters until persist, which made the gap visible: a persist creature
  that returned with a -1/-1 counter and then got a +1/+1 counter still had a
  -1/-1 counter when it died, so persist wrongly did not return it again.
  `annihilate_counters` in `vellum_rules/src/sba.rs` now removes the pairs,
  checked only in a game whose cards place -1/-1 counters
  (`Capability::CounterAnnihilation`). The guard is the engine test
  `dies_keywords::persist_returns_again_once_its_counters_annihilate`. No check
  can find a state-based action that is missing everywhere;
  `just citations coverage` lists CR 704.5 subrules that no module declares, and
  CR 704.5q was among them.

- **Payability checks disagreed in games with Eldrazi Spawn tokens and Eldrazi
  Temple.** Debug builds of every legacy-eldrazi-aggro pairing panicked in
  `assert_sound` with "the payability prefilter disagrees with the reference"
  (or the sequence reference). Three bugs caused it. First,
  `reference_sequences` (`vellum_rules/src/reference/sequences.rs`) listed a
  stack of identical tokens, one slot standing for several permanents, as one
  permanent, so three Eldrazi Spawn tokens paid {1} there but {3} in the engine.
  It now lists each token of the stack, and `reference_outlets`, whose search
  taps one slot at a time, gives up on a stack. Second, the payment's rich path
  (`collect_extra` in `vellum_rules/src/mana/rich/terms.rs`), which reads
  sources under mana-change effects such as Badgermole Cub's, counted a stack as
  one source. It now counts the stack's multiplicity, as the payment that taps
  them (`mana_payment_sources`) already did. Third, under Yavimaya, Cradle of
  Growth, Eldrazi Temple taps for {G} or {C}, or for {C}{C} spent only on
  colorless Eldrazi. `capacity` counts a source whose two abilities differ in
  both kinds and amount as the smaller amount of either kind, so the prefilter
  and the cached funds said a Temple and a land could not pay Glaring
  Fleshraker's {2}{C}. `Sources::pays` and `Funds::pays_restricted_with` now try
  each way of tapping such sources (`Units::pays_with_either`). They were found
  by 100 seeded rollout games of each pairing with every reference check at
  every decision. The guards are the seeded test
  `eldrazi_games_agree_with_the_references` in `vellum_bench` and Eldrazi
  Temple's scenario under Yavimaya. No type stops the class: the references and
  the fast paths read the board separately by design.

- **A trigger whose source had phased out crashed the game as it resolved.**
  When Talon Gates of Madara phased out a Spirit token whose trigger was on the
  stack above an identical trigger, `same_trigger_again` compared the two
  sources' `State::signature`. `signature` read the derived characteristics of
  any object whose zone is the battlefield, but a phased-out permanent keeps
  that zone and has no derived characteristics, so `State::derived` panicked.
  `signature` now reads them only for an object that `Object::on_battlefield`
  says is phased in. The game was legacy-deadguy-ale against legacy-lands, found
  by 100 seeded rollout games of each Lucca deck pairing. No type stops the
  class: the zone and the battlefield index are separate fields. The guard is
  that games of the pairing now run, and `corpus_never_changes` in
  `vellum_bench` reaches positions of that pairing.

- **A shared-deck game rebuilt from a turn's beginning put cards in the wrong
  zones.** `Checkpoint::arrange` in `vellum_session/src/checkpoint.rs` rebuilt
  each side's graveyard and library on its own. In the shared-deck format both
  sides list the one shared graveyard and library, so the graveyard's cards were
  taken out of the library twice. The first library was also ordered before the
  second player's exile had been placed, and the cards put into the second
  player's hand, battlefield or exile went to the first player's, because a
  shared-library card that nobody has claimed belongs to the first seat. A
  Dandân save could not be rebuilt from any board after the first card reached
  the graveyard, and a rebuilt board gave the first player both hands. `arrange`
  now places the shared graveyard and orders the shared library once, after both
  sides' exiles, and claims each card a player takes out (`State::claim`). The
  guard is `every_shared_deck_board_rebuilds_as_it_was` in `vellum_session`,
  which rebuilds every board of a Dandân game and compares it with the record.

- **A card with no mana cost could be cast for {0}.** `option_sets` in
  `vellum_rules/src/casting/costs.rs` offered the plain cast of every face, so a
  face with `has_mana_cost: false` (Ancestral Vision, Living End, a suspend
  card) was offered from its owner's hand as if its cost were {0}. CR 118.6 says
  a missing mana cost is an unpayable cost, which only an alternative cost
  replaces (CR 118.6a). `option_sets` now refuses a set that pays no alternative
  cost for such a face unless the cast is already free, and a cast without
  paying the mana cost still works. The guard is the `no_mana_cost` engine
  tests, which check both the refused cast from hand and the free cast through
  an effect. Tests that build a spell face from `Face::EMPTY` must now say
  `has_mana_cost: true` (or use `Face::cost`) to be castable, as printed faces
  from the card store already do.

- **The payability reference check panicked on a stack of mana tokens.** In a
  `Large` game where a player controlled two identical Eldrazi Scion tokens held
  as one stack, the debug check `check_payments`
  (`vellum_rules/src/reference.rs`) failed with "the payability prefilter
  disagrees with the reference" for a `{2}{U}` cost. `reference_units` in
  `reference/payment.rs` counted one unit of mana per permanent and ignored the
  stack's multiplicity, so the reference saw two mana where the prefilter,
  correctly, saw three. The engine's payment was right; the checker was wrong.
  `reference_units` now pushes one unit per token in the stack. The guard is
  `every_lucca_pairing_finishes_a_seeded_game`, which plays every pair of the
  eight Lucca decks with invariants checked at every decision, and the reference
  check itself, which runs in every debug game.

- **A status the layers read did not refresh them when it joined another
  status.** `State::mark` and `State::unmark` in
  `vellum_kernel/src/memos/marks.rs` change a permanent's one `Memo::Marks` in
  place. Only `State::remember`, which writes a new memo, marked the layer
  results stale. So a creature that already had "doesn't untap during its
  controller's next untap step" and then became renowned or saddled kept its old
  layer results. A saddled Mount whose memo ended empty at end of turn kept them
  too, because the ended memo no longer held a status the layers read. Both now
  mark the layers stale when a status in `ObjectMarks::LAYER_INPUTS` is added or
  taken. No rule writes renowned or saddled yet, so no game reached the bug. The
  guard is the memo test
  `a_status_the_layers_read_makes_them_stale_as_it_joins_or_leaves_a_marks_memo`.
  A type cannot stop the class: any store that edits an entry in place must ask
  whether the layers read the entry.

- **A stack of 300 mana tokens paid for only 255 mana.** In a `Large` game,
  `Sources::of` in `vellum_rules/src/mana/sources.rs` gave a token stack's class
  a `u8` count, clamping the stack's multiplicity to 255, and merged a second
  stack into a class with a saturating add. A player with 300 Treasures in one
  stack, or two stacks of 200, could not cast a spell for X of 300. The
  payability prefilter in `mana/pool.rs` clamped the same way. A stack of more
  than 255 now forms several classes of at most 255 that hold the same slot and
  take no other source, `Class::has_room` takes the incoming count, and the
  prefilter counts the whole stack. The guard is the `mana_stacks` engine tests,
  which pay an X of 300 or 400 from one stack and from two stacks of rocks and
  of Treasures. A stack whose source also has a twin class (restricted mana or a
  sacrifice alternative) still counts as 255, which never says it pays what it
  cannot.

- **The cards a library look recorded depended on slot order.** When a look
  showed cards to a player without a pick (Flow State with only two cards left),
  `record_look` listed their faces in the bitboard's slot order, so the scenario
  trace differed when the deck's slots were numbered in reverse. The faces are
  now recorded top of the library first. The guard is the existing slot-order
  replay in `every_card_has_scenarios_and_they_pass`, whose Flow State scenario
  "takes the last two cards with both types" covers this case.

- **A player with 129 energy could not pay 33.** Variable counter payments
  sampled larger balances and truncated the maximum. The decision carries the
  whole range and the resolution checks the amount against the current balance.
  Rules tests exercise the boundary, full-width balances, and widening while a
  resolution still needs an earlier payment. The Wrath of the Skies scenario
  verifies that spending 33 of 129 leaves 96 energy.

- **Veil of Summer could not express both of its temporary game rules.** The
  card table gave each ability only one rule number. It now numbers each rule
  the ability can start. Veil's scenarios check that opposing counterspells and
  opposing blue or black targeting are restricted after it resolves.

- **An optional sacrifice asked for an answer even when no permanent could be
  sacrificed.** The interpreter now checks the same candidates it would offer
  for the sacrifice before it asks. Grist's scenario verifies that the ability
  returns to priority when only the opponent controls a creature.

- **A permanent could enter face down from the library despite Grafdigger's
  Cage.** The prohibition read the card's face-up characteristics before
  manifest turned it face down. Entry now checks the face-down card before
  applying enters replacements. The Abhorrent Oculus interaction also checks
  that manifest dread moves both looked-at cards to the graveyard when neither
  can enter.

- **The card table refused abilities that cost a chosen sacrifice.** Activation
  paid chosen parts before mana, which would remove a permanent that could
  produce mana for the ability. The mana planner now pays mana first and
  preserves a legal permanent to sacrifice afterward. The Elvish Reclaimer
  scenario uses one of two lands to pay both its mana and its sacrifice.

- **A permanent lost part of its mana payment when one color exceeded 255.** A
  spell that spent 256 red mana entered remembering only 255 red. The entry
  event narrowed the stored count to `u8`, and `Scene::spent_mana` also narrowed
  the counts before checking whether they could pay hybrid symbols. The entry
  event now uses the same count type as the memo, and the hybrid payment check
  uses the kernel memo API's `u32` counts. The test
  `mana_spent::a_permanent_remembers_256_red_mana_and_meets_its_hybrid_requirement`
  casts a creature in `Large` and checks both the permanent's mana memo and the
  resulting enters trigger.

- **A reflexive ability fired only once when two matching objects were
  created.** The trigger now counts each object affected by the preceding
  instruction, including tokens added by a replacement effect. Ajani's Doubling
  Season scenario checks that each token creates a separate damage trigger.

- **Replicate could offer payments the caster could not afford or omit payments
  they could afford.** The original mana cost and the replicate costs saturated
  when they shared a colored or hybrid symbol, and the cast stored its payment
  count in a byte. A rules test checks the offers, remaining mana and resolved
  copies around 255 and 256 payments, including a hybrid cost.

- **A spell on the stack lost its paid Replicate option.** The cast kept the
  count for the trigger but left the paid option out of the spell's stack entry.
  Casting records the option after payment, and cast triggers have space for the
  replicate bit in their copy of the paid costs. The session test plays the
  replicate scenario and checks the paid option in both players' stack views.

- **A delayed trigger could miss all combat damage batches.** Combat only
  produced batches when the game table advertised a listener, and the table
  omitted abilities that wait in the delayed-trigger store. The table now
  records their subscription when it is built. The Forth Eorlingas! scenarios
  exercise that subscription through a sorcery in both combat damage steps.

- **An ability could use its source's new-zone colors to bypass hexproof.**
  Moving the source ended the color effects that applied to it on the
  battlefield. The target check now reads the snapshot of that incarnation. The
  regression test changes the source to red, destroys it, and verifies that the
  pending ability still cannot target a creature with hexproof from red.

- **A permanent could not restrict its opponents' casting during its
  controller's turn.** The card table rejected conditional player rules, and the
  layer recompute did not read their conditions. The rules tests check priority
  on both turns and after the permanent leaves or loses its ability.

- **Tokens created together had to attack the same defender.** The engine asked
  one question for the batch. The rules tests give two tokens different targets
  and check the resulting damage to the player and planeswalker.

- **A delayed ability could remember a stack of identical tokens by one
  identity.** Large games now split the affected stacks when a delayed ability
  records its objects. The Mobilize rules test checks that the delayed sacrifice
  tracks both tokens after they entered attacking the same player.

- **A card with cycling that sacrifices a land could not be used in a game.**
  The card table rejected the chosen sacrifice even though the activation
  payment steps could pay it before discarding the card. The table now admits a
  mana-free cycling cost with one chosen sacrifice. The rules test
  `non_mana_cycling_requires_and_sacrifices_a_land_its_player_controls` builds
  the table and verifies that only the cycling player's lands can pay.

- **The interpreter offered optional discard with an empty hand.** It asked
  whether to discard before checking which cards the player could choose. An
  optional single-card discard now opens the chooser with a way to decline, and
  an empty hand skips the choice. Formidable Speaker's scenarios exercise the
  paths through the card and prompt checks.

- **A creature admitted by a free casting rule could be offered at instant speed
  for a different cost.** The casting scan could reuse its timing result for a
  paid cast, and the timing check treated any waived mana cost as the rule's
  cost. The scan now reuses only ordinary timing, and the flash permission
  requires `Castings::FREE` from the rule. The alternative-cost tests cover paid
  casts, printed alternative costs and free casts granted by another effect.

- **An optional sacrifice could take every token from a single stack.** When
  that stack is the only eligible choice, the payment now separates one token
  before moving it. The token-stack tests check that the rest stay on the
  battlefield and that paying prevents the effect.

- **Oubliette could move a chosen permanent before the other choices were
  made.** It now matches distinct permanents to the required types and
  sacrifices them together. The dungeon rules tests cover an artifact creature
  that can satisfy either requirement and a battlefield where only two types can
  be paid.

- **A mana-value casting restriction could omit lands represented by stacked
  tokens.** Large games can store several identical land tokens in one
  battlefield slot. Counting slots would lower the allowed mana value when a
  player controls those tokens. The casting check sums each slot's multiplicity
  and caches that total. The test
  `cast_limit_counts_each_land_in_a_large_token_stack` verifies the cast with
  70,000 lands in one slot.

- **Registering temporary attack prohibitions changed Dandân rollouts.** The
  combat requirements walker started running for the deck's printed attack
  restriction and added decisions. Temporary and printed prohibitions now share
  the attack restriction check. Dandân's `rollouts_never_change` test checks the
  complete decision count and outcomes.

- **An ability activated from hand could leave its source hidden.** The engine
  revealed the card only if the cost expressly required it. Activating the
  ability now reveals the card when it is announced. The hand-activation tests
  check the opponent's view while the ability is on the stack and verify that
  the ability cannot move the card after it is discarded.

- **The chooser could offer a costed mode that left too little mana for a
  required second mode.** Its search could count the first mode again on a spell
  that required distinct picks. The guard
  `costed_mode_offers_require_enough_mana_for_distinct_picks` checks that the
  cast is refused with insufficient mana and charges both mode costs on a legal
  cast.

- **The card table rejected hybrid convoke and spells that combine delve with
  convoke.** The casting steps could track generic and ordinary colored payments
  but had no record of the hybrid symbols creatures paid. They also checked
  delve and convoke independently. The guard
  `only_hybrid_choices_that_leave_the_spell_payable_are_offered` covers a
  payment in which an early tap can strand a later symbol.

- **A land played from a graveyard could panic during its entry choice or move
  within the graveyard when its entry cost went unpaid.** The choice looked up
  the land's owner, and the ownership invariant required an owner while the
  question was open. A land in a shared graveyard gains an owner when it leaves.
  The unpaid entry always moved the card to the graveyard, even if it was
  already there. The entry choice now asks the player playing the land, and a
  failed entry leaves a land in its graveyard in place. The land-play tests play
  a land that asks for a creature type from a shared graveyard and check that an
  unpaid land keeps its graveyard position and object identity.

- **A spell's announced X did not qualify it for mana-value cost changes.**
  Spell-cost filters read the printed mana cost with X set to zero. The X choice
  also stopped at the first unaffordable amount, so it could miss a larger X
  that unlocked a discount. The rules test
  `mana_value_discounts_can_make_x_payable_after_a_gap` checks that the discount
  uses the announced X and that the larger value can be chosen and paid for.

- **A cast trigger could run out of space remembering a spell's additional and
  alternative costs.** Adding replicate to the packed cost record moved the
  alternative costs into bits the trigger did not have. Replicate now checks the
  number of payments in `TriggerInfo.amount`, the same count the effect reads to
  make its copies. The packing of the other costs keeps its previous
  representation. The replicate tests cover the condition before the trigger is
  queued and after the original spell has left the stack.

- **Damage could panic while scanning shields in a game with 256 or more
  effects.** The shield scan counted every effect with a byte-sized index, even
  in `Large`, which can store more entries. The scan and the rules now keep the
  store's native index type. The guard is
  `a_shield_after_256_other_effects_still_prevents_damage`, which prevents
  damage with a shield beyond the byte-sized range.

- **Planning a creature spell could panic with Abundant Countryside untapped.**
  The mana planner counted the land's two mana abilities together when it built
  the supply, then subtracted one ability alone when it considered a token
  activation that would tap the land. It now uses the same `capacity`
  calculation to add and remove the land's contribution. The scenario “A
  creature payment can leave Abundant Countryside untapped” checks the payment
  plans with enough other lands to cast the creature.

- **A run of decisions the engine answered by itself had no bound.** In `next`
  (`vellum_rules`' `engine.rs`), a decision with one candidate, or a priority
  away from the player's stops, was performed before the check of
  `Limits::decisions_per_turn` and never counted, so a sequence of such
  decisions with nothing resolving between them could run without end: the
  mandatory-loop draw of rule 104.4b is checked only at resolutions. No game was
  seen doing this. Fixed: the budget check and `State::count_decision` come
  before the silent branch, so every decision counts. The guard is the rules
  test `silently_answered_decisions_count_toward_the_turn_budget`, which stalls
  a land-and-pass game on silent decisions alone.

- **Paying a spell's delve, convoke or improvise cost panicked with
  `derived read while dirty` when a cost-modifying permanent was on the
  battlefield.** Exiling cards for delve (`end_substitutes` in `vellum_rules`'
  `casting/parts.rs`) or activating a mana ability or tapping a creature during
  substitute payment dirtied the derived battlefield layer, and `pay_mana` or
  `substitute_options` then recomputed `total_cost` and read
  `permanents_with_derived` without refreshing layers first. Fixed:
  `end_substitutes` and `perform` refresh layers before calling `pay_mana` or
  `substitute_options`. The guard is the `derived read while dirty` assertion in
  `State::permanents_with_derived` exercised by `vellum_search`'s
  `a_sixty_card_game_round_trips_between_the_layouts`.

- **A permanent that names a card as it enters moved a game of large decks to
  the `Large` layout.** "As this enters, choose a card name" (Pithing Needle)
  built one decision holding every card name of the game (`catalog::decision`),
  so in a game whose decks hold more than 63 names the push past `OPTIONS`
  returned `Full` and the game went on in the slower `Large` representation.
  Only a resolving spell's choice of a name was asked in pages. Fixed: the
  choice made as a permanent enters is asked a page at a time through
  `catalog::entering_page`, both while a permanent spell resolves and while a
  land is played (`Pending::EnterChoosing` keeps the page), and
  `Rewrite::Choose` takes a filter of the names offered ("choose a nonland card
  name"). The guard is the engine tests in `vellum_rules`'
  `tests/named_entering.rs`, which name a card on the second page of an 81-name
  catalog in the `Small` layout, and the removal of `catalog::decision`, so no
  caller can build an unpaged catalog of names.

- **`Filter::ManaValueIs` in a target, effect or condition filter silently
  compared mana value against X (usually 0).** Only the cast-trigger matcher
  (`matches_cast` in `vellum_rules`' `stack/trigger/subject.rs`) evaluates the
  `Amount` inside `Filter::ManaValueIs`. Non-cast triggers, static `LayerSpec`s
  and `RuleChange`s already refused it, but nothing refused it in a
  `TargetSpec`, `Effect` or `Condition`, where `Evaluate::matches_x` read `x`
  instead of the amount. `CardDef::check` (`vellum_card`'s `check.rs`) now
  refuses `Filter::ManaValueIs` with `Malformed::ManaValueIs` (including in
  `TargetSpec` filters), and `GameTable` construction (`reads_mana_value_of` in
  `vellum_kernel`'s `filter.rs`) refuses any `Filter::ManaValueIs` that is not a
  single direct term of a cast trigger's subject with `TableError::ManaValue`.
  The guard is the refusal itself, tested by
  `mana_value_is_is_refused_outside_cast_trigger_subjects`.

- **A planeswalker that becomes a creature "during your turn" followed its
  owner's turns after another player gained control of it.** With Kaito, Bane of
  Nightmares under an opponent's control, Kaito was a creature on his owner's
  turn and a planeswalker on his controller's. A static ability whose condition
  compares "your" life total read its owner's life the same way.
  `vellum_kernel`'s `static_ability::holds` read "you" as `base_controller_at`,
  the controller before layer 2 (control-changing effects), because a condition
  on its own permanent that reads nothing of the layer results was settled
  before the layers ran. `reads_results` now says yes to `Condition::TurnOf` and
  to a comparison of `Amount::Life`, so such a condition is read as its effect's
  layer applies, and `holds` takes "you" from the new `LayerResults::you`, the
  controller after layer 2. The guard is the pair of tests
  `under_another_players_control_it_is_a_creature_on_that_players_turn` and
  `under_another_players_control_it_reads_that_players_life`, and the
  `LayerResults` trait itself: `NoResults`, passed for a condition settled
  before the layers, has no controller to give, so a new condition arm that
  reads "you" and is not routed to the layers panics in any test that reaches
  it.

- **A `PutIntoGraveyard` trigger did not fire in shared-deck games when a card
  entered the graveyard without a named taker.** In the shared-deck format,
  destroying or sacrificing a permanent, putting one into the graveyard as a
  state-based action, or moving a spell from the stack to the graveyard all ran
  `move_ordered` (`vellum_rules`' `replacement/event.rs`) with `SHARED = false`.
  Because `State::move_object` clears the owner of a card entering the shared
  graveyard before `trigger::match_event` runs, `graveyard::owner` returned
  `None` and the trigger never matched. `move_batch_with_reasons` now routes
  untaken moves through `shared::untaken` whenever the game listens for
  `EventKind::PutIntoGraveyard` and shares zones, and `shared::putters` records
  each moving object's `controller_or_owner` before the move. The guard is the
  engine test
  `in_the_shared_deck_format_non_taken_moves_into_graveyard_trigger_once`. No
  type can enforce that every zone-change entry point preserves a player for
  shared-graveyard triggers, so routing centrally in `move_batch_with_reasons`
  covers all untaken callers at once.

- **Nobody became the monarch when the creature that dealt the monarch combat
  damage died before the trigger resolved.** The monarch's ability "Whenever a
  creature deals combat damage to the monarch, its controller becomes the
  monarch" (`THE_MONARCH`, `vellum_card`'s `designations.rs`) names
  `Players::ControllerOf(Objects::TriggeredOn)`. `Scene::players` read that
  creature only where it was, so once it had died (a blocker's damage to a
  trampler, or a removal spell in response) the ability named no player. CR
  608.2h says the effect uses the creature's last-known information. A new
  capability, `Capability::ReadsTriggeringController`, is set for any ability
  that names the controller of what it triggered on; under it, a permanent that
  leaves the battlefield while such an ability waits or is on the stack keeps a
  last-known row (`keep_triggering_objects`, `vellum_rules`'
  `stack/trigger/look_back.rs`), and `Scene::players` reads the controller from
  that row. The guard is the test
  `a_creature_that_dies_before_the_monarchs_ability_resolves_still_makes_its_controller_the_monarch`.
  The class is any reference to an object an ability triggered on that is read
  after the object left. `Objects::TriggeredOn` has no type that separates "as
  it is now" from "as it last was", so each reader has to choose.

- **A permanent put onto the battlefield with a stun counter untapped as
  usual.** A card whose effect puts a permanent onto the battlefield "with a
  stun counter on it" (`PutOnto::counters` of `CounterKind::Stun`) did not set
  `Capability::Stun`, which `body_capabilities` (`vellum_kernel`'s
  `table/capability/body.rs`) set only for `Effect::AddCounters` and a granted
  keyword. In a game with no other stun card, the untap step never looked for
  the counter, so the permanent untapped on its controller's next turn. Counter
  capability discovery now runs through `vellum_card::walk`: exhaustive matches
  on `Effect` (`walk/effect.rs`) and `Rewrite` (`walk/ability.rs`) emit
  `Node::PlacedCounter(kind)` for every instruction or replacement that places
  counters, and `facts_read_by` (`vellum_kernel`'s `table/capability/facts.rs`)
  calls `counter_capabilities(kind)` in one place, so any new counter-placing
  variant must be classified at compile time. The tests
  `a_walk_meets_every_counter_kind_placed_by_effects_and_replacements`,
  `putting_a_permanent_onto_the_battlefield_with_a_stun_counter_enables_stun`
  and
  `putting_a_permanent_onto_the_battlefield_with_a_keyword_counter_enables_its_capabilities`
  verify both the walk and the resulting capabilities.

- **An emblem with a replacement effect, or with a rule that is not a player's,
  did nothing.** The card table checked an emblem's static layer effects
  (`check_emblem` in `vellum_kernel`'s `static_ability/emblems.rs`), but the
  game reads only an emblem's triggered abilities, layer effects and rules for
  players. A replacement effect on an emblem was never applied, and a combat
  rule such as "creatures you control can't attack" was added to the holder's
  player rules, where nothing reads it. The card table now refuses both, with
  `Unapplied::EmblemAbility`, so a card writer learns at once instead of seeing
  an emblem that does nothing. The guard is the refusal itself, tested by
  `a_table_refuses_an_emblem_static_the_layers_cannot_apply`.

- **A card chosen from a library to go on top in any order stayed where it
  was.** An effect that puts cards on top of (or on the bottom of) a library "in
  any order" (`LibraryPosition::TopAnyOrder`, used by Doomsday and Terminus)
  moves the cards that are elsewhere in one batch and leaves the owner to
  arrange the cards already in the library (`arrange_in_place`, `vellum_rules`'
  `zones/library.rs`). When those cards were one card or all alike, the function
  returned before moving anything, so a lone card chosen from deep in the
  library stayed at its depth. Doomsday hid this, because it exiles every other
  card afterwards. The function now asks nothing for such cards but still puts
  them at the top or bottom. The guard is the engine test
  `a_lone_card_chosen_from_deep_in_the_library_goes_on_top`. No type can catch
  the class, an early return that skips the move along with the question, so the
  guard is a test of the position the card ends at.

- **Sylvan Library did nothing when an opponent's Notion Thief replaced both
  extra draws.** With Notion Thief on the opponent's side, the Library's
  controller said yes to "you may draw two additional cards", both draws were
  replaced, and the rest of the ability was skipped: the one card drawn in the
  draw step was never chosen to be paid for or put back. "If you do" read
  `Condition::Did`, which is true only when the draw moved a card, but the
  ruling says that after a replaced draw "the rest of Sylvan Library's ability
  still happens". `may_instruction` (`vellum_rules`' `interpret/choices.rs`) now
  marks a may-draw the player agreed to as done. The scenarios
  `Sylvan Library under Notion Thief replaces both extra draws` and
  `Sylvan Library under Notion Thief puts back the one card drawn` guard it, and
  Forge plays both. No lint or type can state it: whether a replaced instruction
  counts as done is a rule of each card's wording, so the guard is a scenario.

- **Leyline of the Void exiled an opponent's token instead of letting it die.**
  The Leyline's replacement filter was "owned by an opponent", which matches a
  token as well as a card, so a token destroyed under the Leyline never reached
  the graveyard and Blood Artist and other "dies" triggers did not see it die.
  The card says "a card", and a token is not a card (CR 111.1). The filter now
  excludes tokens, and the renderer prints that filter as "a card". The scenario
  `a token still dies under Leyline of the Void and ceases to exist` guards it.
  No lint or type can catch it: a filter that is too wide still renders and
  plays, so the guard is a scenario that observes the token's death.

- **A room of a dungeon that put a card onto the battlefield panicked.** The
  Undercity's last room, Throne of the Dead Three, puts a creature card onto the
  battlefield. `put_onto_instruction` (`vellum_rules`' `zones/mod.rs`) read
  `Resolution::source` for every such instruction, but a room ability has the
  dungeon card for its card and no source object, so the game stopped with "an
  ability with a source". The instruction now reads the source only when it
  attacks or links the permanent, the two uses that need one. The guard is the
  type of `Resolution::source`, which now returns an `Option`, so every
  instruction has to say what it does without a source. Those that need one call
  `Resolution::needed_source`, which does nothing in a release build and stops a
  debug build at the instruction's line, and `CardDef::check`
  (`Malformed::NeedsSource`) now refuses those instructions at compile time in
  any dungeon room, emblem ability or designation ability. The integration tests
  in `engine/crates/vellum_cards/tests/sourceless.rs` also play every room of
  every dungeon, every emblem ability, and every player designation ability in
  `CARDS`, checking `vellum_exhaust::invariants` and ability coverage so any new
  sourceless ability exercises `Resolution::needed_source` in debug builds. The
  Undercity's scenario `Forge, Trap!, Archives and the Throne of the Dead Three`
  also plays the room.

- **A debug game stopped when a hand card supplied mana alongside sequential
  mana abilities.** The sequential payment reference counted only battlefield
  sources, so it disagreed with the solver when a card in hand supplied mana.
  Commit `93d37769ae` counted that mana for the final cost; the reference now
  also lets it pay the price of another mana ability.
  `sequence_reference_counts_mana_from_a_card_in_hand_once` guards the
  reference, and the recorded session replay checks it against the solver in a
  game with sequential mana abilities.
  `hand_mana_can_pay_the_price_of_a_mana_ability` guards payments that must
  activate a priced source first.

- **A land with two mana abilities of different amounts stopped a debug build.**
  The mana solver's `read_source` (`vellum_rules`' `mana/sources/production.rs`)
  asserted that every mana ability of a permanent makes the same amount. Ancient
  Tomb ({C}{C}) under Urborg, Tomb of Yawgmoth, which makes it a Swamp that also
  taps for {B}, made two amounts, so the asserting build panicked while the
  oracle scenarios were generated. The class now takes the smaller amount of the
  union of the kinds and is a class of its own, which never says a source pays
  what it cannot. The guard is the generated scenarios of Ancient Tomb played in
  `just card check`; the solver then pays at most one mana from such a land,
  which is safe but not exact.

- **Replacing Ancient Tomb's mana also removed its damage.** The mana solver
  added the replacement product directly and skipped the rest of the mana
  ability. The solver and manual activation now resolve the remaining
  instructions after adding the replacement mana. The Damping Sphere and Wild
  Growth scenario checks the mana payment and the life total against both
  oracles.

- **Doubling land mana could skip a replacement or remove the choice of order.**
  The engine checked the threshold against the original amount and folded all
  multipliers into one product. It now reevaluates the unused effects after each
  replacement and offers the affected player a choice when the order can change
  production. The Damping Sphere and Mana Reflection scenarios check a land that
  starts at one mana and both orders for a land that starts at two. The payment
  tests also check that the solver can use the larger outcome.

- **A delayed "whenever a creature enters" ability could trigger on a discarded
  creature card.** The delayed-trigger store is offered every event that has a
  kind, and the trigger matcher's arms for "enters" and "discards"
  (`vellum_rules`' `stack/trigger/mod.rs`, `fires`) matched any zone change: the
  table's listeners are indexed by kind, so a permanent's ability never saw the
  wrong event, but a delayed one did. A creature card discarded while "until end
  of turn, whenever a creature enters" waited triggered it. `Event::matched`
  (`vellum_kernel`'s `event/matched.rs`) now classifies each event once into a
  typed `MatchedEvent` carrying only the fields valid for its `EventKind`, and
  `ClassifiedTrigger::classify` (`vellum_kernel`'s `listener/classify.rs`)
  groups each `TriggerEvent` under the single `EventKind` that
  `listener::listens_to` indexes it under. `fires` matches `MatchedEvent`
  exhaustively and pairs each arm only with the `ClassifiedTrigger` variant for
  that kind, and `delayed::match_delayed` filters delayed triggers by
  `EventKind` before matching them. The tests
  `a_delayed_enters_ability_ignores_a_creature_card_put_into_a_graveyard` and
  `zone_change_classification_separates_enters_discard_and_graveyard` verify
  both the delayed-trigger behavior and zone-change classification.

- **A spell cast free under a rule paid an escape cost instead.** `Castings`
  (`vellum_card`'s `cost/casting.rs`) keeps the face's options in its low bits
  and the granted escape in a bit defined as `1 << Castings::MOST`. Lowering
  `MOST` to make room for the new `Castings::FREE` bit moved the escape bit onto
  it, so a free cast from hand asked for three cards to exile from the
  graveyard. Both bits are now written at fixed places, and a `const` assertion
  beside the type checks that the options, `FREE` and `ESCAPE` each have their
  own bits.

- **A fifth source of restricted mana stopped the game even in the large
  layout.** `restricted_classes` (`vellum_rules`' `mana/sources.rs`) counted the
  sources against the small layout's limit of four with a plain counter and
  returned `Full` past it in every layout, so the game switched to the large
  layout and failed there the same way. The count is now a queue of the layout's
  own kind, which grows in the large layout, as `discarded-push` expects of
  every bounded list. The guard is the engine test
  `a_fifth_restricted_source_is_full_in_small_and_pays_in_large`; no lint can
  tell a counter compared with a capacity from any other number.

- **Putting creatures on the bottom of their owners' libraries in an order the
  owners choose panicked in a debug build.** `Effect::asks` listed only
  `LibraryPosition::TopOrBottom` as a library placement that asks a question, so
  an ability with the new `TopAnyOrder` or `BottomAnyOrder` placement did not
  declare that it pauses. The debug assertion in `Resolution::answer` ("a body
  asked a question without declaring that it pauses") is the guard that caught
  it, and the engine tests in `tests/choose_cards.rs` play each placement
  through a real resolution.

- **A spell could fail while announcing divided damage to nine or more
  targets.** The target list grew when the engine switched to its large layout,
  but damage shares and target legality still used eight places. Per-target
  storage now follows the layout. The regression retries the ninth pick in the
  large layout, resolves nine and ten recipients, and checks that an illegal
  target loses only its own share. The class is also watched by the `crowded`
  tests in `vellum_search` (`tests/all/crowded.rs`), which play large-layout
  games that start with more than 255 permanents, so a fixed limit of the small
  layout that any of their cards reaches in the large layout stalls them.

- **A modal spell skipped independent instructions in a mode whose target was
  illegal.** Target legality determines whether the whole spell resolves. If it
  does, the interpreter runs each chosen mode with only its legal targets. The
  regression checks that a targeted mode still gains life after its target
  leaves, and that another mode can still affect its legal target.

- **A scenario reported no mana from activating a copy of Chrome Mox.** The
  scenario runner could pass priority into the next step and empty the pool
  after the ability resolved without a color choice. The runner now stops at the
  activating player's next priority. The Chrome Mox scenarios check that the
  original and its copy each make the color of the card they exiled.

- **A delayed trigger for the next turn's upkeep could fire in an extra upkeep
  of the current turn.** The trigger vocabulary now distinguishes the next step
  from that step on the next turn. The regression adds an upkeep to the turn
  that creates the trigger and checks that the effect waits for the next turn.

- **A combat damage trigger could not refer to the damaged player.** The card
  validator rejected `that_player()` even though the trigger stored the damage
  recipient. Ragavan's scenarios verify that the ability exiles the damaged
  player's top card and leaves its controller's library alone.

- **Players could not activate an ability by discarding a chosen hand card or
  exiling cards from their graveyard.** The card table rejected both costs on
  abilities even though the shared payment steps could choose and move the
  cards. The table now validates costs shared by spells and abilities through
  the same match in `payable::supports`. Rules tests check which cards can pay
  and where they go. The session test cancels an activation while its payment is
  pending and checks that the cards and replay return to the original priority.

- **A mana payability check could lose units above its bucket's capacity.** The
  solver clamped a bucket on the assumption that every generic cost fit in a
  byte. It now checks the plain supply bound against the layout capacities and
  counts combined rich supplies in wide buckets. The width regression checks a
  generic cost of 65,536 backed by floating and restricted mana.

- **A creature spell could fail its mana check when a source also made mana by
  sacrificing itself.** The cached restricted scan took the source's tap mana
  out of a bucket that held its tap and sacrifice options together. It now takes
  the unit from the bucket the cache used. The payment regression checks the
  same cost with the source included and excluded.

- **Reanimate returned a creature without costing its caster life.** The
  battlefield-entry instruction moved the target without saving its last-known
  information. It now records the target's characteristics before the move. The
  differential scenarios check picks from either graveyard and a creature that
  enters as a copy with a different mana value.

- **A mana ability could not charge mana and sacrifice its own source.** The
  table treated mana prices and self-sacrifice as separate cost shapes. The rich
  solver now pays the price from other sources or the pool, and standalone
  activation keeps the original source through the color choice. The payment
  tests compare spell payability against the reference solver and check that the
  sacrifice triggers a draw after the mana ability resolves.

- **A spell with several X symbols could pass a mana-value filter it should
  fail.** The stack query and printed-face filters used byte arithmetic. The
  queries now count all symbols in a wider integer and check capacity when an
  effect stores the result. The width regression checks a spell with mana value
  301 against a filter and an effect amount.

- **A rich mana payment could omit a plan that used more than 255 symbols of one
  color across the spell and its mana abilities.** The source walk used the
  clipped color counts to limit how many sources it tried. It now keeps the full
  mana total and checks every price against the pool in activation order.
  `WalkCost` updates the exact total and the representable symbols together from
  each cost. The source walk requires that value, so callers cannot supply a
  total computed from the clipped symbols. The payment regression compares
  positions with 256 and 257 blue mana available for a spell and the ability
  that makes its white mana.

- **A kicked spell could miss its cast trigger.** The trigger checked the paid
  costs of a permanent, but its source was still a spell. A trigger of the spell
  being cast now keeps the costs from the cast event and reads them again at
  resolution. The regression in `vellum_rules/tests/all/triggers.rs` checks
  kicked and unkicked casts and resolves the ability after the source spell is
  countered.

- **A stolen transforming Saga could return to the wrong player.** The only
  transformed return instruction put the new permanent under the card owner's
  control. `Effect::ReturnTransformed` carries the controller choice and uses
  the same validation and dispatch for either choice. The
  `return_transformed_under` builder names the player who will control the
  permanent. The Saga rules tests and the Era of Enlightenment scenarios check
  that a stolen Saga returns under its chapter ability's controller and that a
  single-faced copy stays in exile.

- **A copy could not inherit haste from a copy exception on a back face.** The
  exception path expected granted abilities to come from a front face. Keyword
  copy exceptions now add the keyword directly to the copiable values. The
  regression in `vellum_rules/tests/all/delayed.rs` creates a copy from a back
  face, removes the token's abilities, and checks that a further copy still has
  haste.

- **A delayed sacrifice could leave a token behind after a token doubler.** The
  delayed ability saved only the first token from the creation instruction. It
  now uses `State::delay_trigger`, which takes the full set, captures each
  incarnation and stores one trigger. The Kiki-Jiki scenario and the regression
  in `vellum_rules/tests/all/delayed.rs` check that the end step sacrifices both
  tokens.

- **An Eldrazi Spawn could not pay for a spell or ability.** The table required
  a tap cost on mana abilities that sacrificed their source, and the solver
  checked whether each source could tap. The engine now checks the actual cost
  and counts the source as spent. The regression in `tests/sacrifice_mana.rs`
  creates a Spawn token and spends or floats its colorless mana while the token
  is tapped or newly controlled.

- **A flying counter left a creature able to be blocked by a ground creature.**
  Counter placement recorded the marker, but layer 6 never applied its ability.
  Keyword counters participate in layer 6 at their own timestamps. The
  `continuous::layers::stored` module queues counter grants and resolved effects
  together, deriving the layer from each change. The combat regression in
  `tests/many_layers.rs` checks blocking after placement, ability removal,
  another placement of the same kind, and removal of the last counter.

- **A Scute Swarm landfall trigger lost Phantasmal Image's copy exceptions.**
  When the Image sacrificed itself before landfall resolved, the trigger copied
  the Swarm's printed definition. The engine now keeps the source's copiable
  values when it leaves with a copy ability pending. The Scute Swarm interaction
  scenario checks that the token is an Insect Illusion and sacrifices itself
  when targeted.

- **A colored activation could panic after losing permission to spend any
  color.** The engine converted its mana requirement to generic before the
  player chose mana abilities. An outlet could then sacrifice the only
  permission provider, or the activation could remove its qualifying counter
  before spending mana. Payment now keeps the printed symbols, checks permission
  after the chosen mana abilities run, and spends the mana before removing a
  counter required by the activation. The payment tests cover off-color funding,
  sacrifices with and without white mana, self-sacrificing mana sources, and
  removal of the last qualifying counter.
  [Fixing commit](https://github.com/thurn/vellum/commit/28c3b20a339f325bc5a02d08c00233cb5113434d).

- **Auto Tap stopped the client from building after it landed on staging.** The
  fixed-cost planner still passed a bare plan to `outlook` after the shared
  scorer changed to take a `PlanRef`. The planner now uses `PlanRef::plain` for
  these payments. A compiler check on the combined staging revision catches the
  mismatch. The earlier landing check ran before the two changes were combined.

- **A text change made granted abilities disagree on which land type they
  named.** Mana payment used the grantor's wording, while triggers and
  activations used the text of the permanent that gained the ability.
  `State::ability_words` now reads the grantor's wording for permanent grants,
  the wording captured when a resolved effect began for its grants, and the
  original card's printed wording for lent abilities. Activated and triggered
  abilities keep their wording for the stack. The regression in
  `tests/grants.rs` changes the same word on the grantor and on the holder,
  checks mana, targeting, and the static effect, and resolves a trigger after
  its grantor leaves. A second regression activates one of two versions of the
  same grant, removes its grantor, and checks that the resolving effect still
  finds the lands the selected version names. In checked games,
  `reference::grants` also compares each granted ability's wording with its
  source's wording, counting separately when two instances of the same grant
  have different wording.
  [Fixing commit](https://github.com/thurn/vellum/commit/bb270c2368175433d90033773c4df3cb9c6f6728).

- **A spell could be ruled unpayable when one mana ability made more than 255
  mana of a kind.** The rich mana solver treated overflow while combining the
  ability's product and triggered mana as the end of enumeration. The solver now
  returns `Full` and uses the layout's mana width for evaluated products and
  payment plans. A regression in `vellum_rules/tests/all/payment.rs` checks
  overflow from multiplication and from a triggered addition, then pays the cost
  after widening. The session regression in `vellum_session/tests/promotion.rs`
  activates Cabal Coffers at priority, checks that promotion preserves all 256
  black mana and reports the activation once, then casts a spell from that pool.
  [Fix](https://github.com/thurn/vellum/commit/bdf0961d75f377ccf0546453665294a64d577fee).

- **Wild Growth added mana when Reflecting Pool produced none.** The mana solver
  and priority activation counted fixed bonuses after a tap even when the
  activated ability made no mana. Both kinds of mana trigger now require
  production under CR 106.12a, and the independent payment reference checks the
  same rule. Wild Growth's rules-library scenario checks whether the Pool's
  controller can cast a spell that costs `{G}`. The priority activation test in
  `vellum_rules/tests/all/payment.rs` checks the mana pool after the tap.

- **Players could not choose which mana a filter land produced at priority.**
  The standalone activation took the first kind from each product term. The
  priority list also dropped a filter land's unpriced tap ability because the
  plain solver skips sources with priced abilities. Each tap ability is now
  offered separately on those sources, and the existing mana-choice prompt
  carries the rest of the product through each answer. The priority payment
  tests cover every split, single choices for uniform products, and the
  triggered mana that follows. The Reflecting Pool rules-library scenario
  verifies that a player can choose blue beside an Island and a Plains. The
  scenario runner stops at the priority that follows the mana choice so the
  assertion reads the pool before the step ends.

- **A payment could sacrifice a Treasure even when lands could pay.** When a
  mana effect changed the Treasure's output, the solver ignored its sacrifice
  when comparing plans and when checking whether the spell's other costs could
  still be paid. A replacement plan could also inherit the score of the plan it
  replaced. The solver counts sacrifices from both plain and rich sources.
  `RankedPlans` owns the rating cache and updates it with every replacement. The
  casting tests in `vellum_rules/tests/all/payment.rs` check that lands can pay
  without losing the Treasure, that it can only pay one part of a spell's cost,
  and that the solver uses the replacement plan's score to drop a redundant
  sacrifice.

- **A game could stall again after widening when it doubled counters.** A
  counter replacement still took a byte, so placing 432 counters returned `Full`
  in both layouts. Combat damage and trigger amounts also lost precision, and
  the mana solver read only the first 255 mana of each kind. Counter proposals,
  numeric triggers, combat damage and mana payments now keep the layout's widths
  from evaluation through application. The tests in
  `vellum_rules/tests/all/widths.rs` check the resulting quantities on both
  layouts. A seeded game attacks six times with Kalonian Hydra and Doubling
  Season in `vellum_search/tests/all/outgrow.rs`. The session test
  `combat_replays_wide_counter_replacements_after_promotion` starts in `Small`,
  widens during the first attack trigger, and checks that each attack adds
  counters once and deals its full damage.

- **A paid attack offered a band its controller could not afford, and wide
  boards could stall while attackers were being chosen.** Joining a band skipped
  the target choice that checks the cost of attacking a player. The search for
  legal attackers also treated more than twelve mana creatures as a capacity
  error. Joining a band now checks what its target would cost with the joiner
  included. The search counts interchangeable mana sources and bounds each
  branch by the most requirements it could obey. Regression tests in
  `vellum_rules/tests/all/combat/attack_cost.rs` play a band under an attack
  cost and finish a declaration with thirteen mana creatures available.

- **A text change to "Plains" rendered as "Plainses".** After Magical Hack
  changed Dandân's "Island" to "Plains", its trigger read "When you control no
  Plainses, sacrifice this creature." `render::words::plural` added "es" to
  every noun ending in "s", and the subtype "Plains" is its own plural. Fixed:
  "Plains" is listed with the other subtypes that take no plural ending. Guard:
  a render test in `vellum_card`'s `render/tests.rs` reads Dandân through the
  change. No type can say which nouns are their own plural, so the list is the
  guard, and `data/card-text-allowlist.json` shows any rendered text that
  changes.

- **Casting a spell asked how to pay when tapping lands covered the cost.** With
  an Island and Svyelunite Temple on the battlefield, casting Dandân (`{U}{U}`)
  under the smart stops showed the "Pay {U}{U}." prompt. The engine offered two
  plans, tapping both lands or sacrificing the Temple for `{U}{U}`, and
  `vellum_session` paid without asking only when no plan sacrificed a permanent,
  so the second plan forced the prompt. Fixed: the session pays with the first
  plan that keeps every permanent and the player's life, and asks only when
  every such plan costs life and another sacrifices a permanent. Guard:
  `vellum_session`'s `tests/payments.rs` replays the report's game to just
  before the cast and casts Dandân, and a scenario checks that exact stops still
  offer both plans.

- **An ability that sacrifices its own source was offered when its mana could be
  paid only before the sacrifice.** In a fuzz game, the player controlled The
  Surgical Bay (`{1}{U}`, `{T}`, sacrifice it: draw a card), Reflecting Pool and
  lands that make no blue mana. The ability was offered, and its payment
  panicked with "a spell offered is payable". Reflecting Pool can make `{U}`
  only while the Bay, a land that could produce it, is on the battlefield. The
  payability check reads the sources with the Bay still there, which matches the
  rules (CR 601.2g lets the player activate mana abilities before paying costs),
  but `parts::pay` paid an ability's tap and sacrifice before its mana, so the
  Bay was gone when the mana plans were made. Fixed: an activation pays its
  source's own sacrifice after its mana (`parts::pay_removing_source`), and
  every mana path for an ability, the outlet paths included, excludes the source
  its cost taps or sacrifices (`spent_by_entry`), as the payability check
  already did, so no outlet sacrifices the source before its cost does. A
  sacrifice of another chosen permanent is still paid before the mana. Guard:
  the scenario "Reflecting Pool pays The Surgical Bay's {U} before the Bay is
  sacrificed" in `the_surgical_bay.rs`. The scenario "Krark-Clan Ironworks
  cannot sacrifice the Wheel to pay the Wheel's {5}" in `flamecast_wheel.rs`
  guards the outlet paths. The debug assertion in `pay_mana` catches the class
  in `just fuzz`.

- **The ability payment reference used the plain funds in a game with priced
  mana.** With Agatha's Soul Cauldron (which makes `check_ability_payments` run)
  and an opponent's Mana Flare, `just fuzz` reported "the cached funds disagree
  with the reference for an ability" for a `{2}` cost the player's eleven
  untapped lands could pay. Under Mana Flare no land is a plain source, so
  `Funds::pays` saw only the pool. The engine offers abilities with
  `Funds::pays_for`, which falls back to the rich path, but the check compared
  `Funds::pays`. Fixed: the check compares `pays_for`, as the spell and sequence
  checks already did. Guard: the scenario "Lands under an opponent's Mana Flare
  pay a creature's ability" in `agathas_soul_cauldron.rs`, which fails with the
  old comparison; the three checks now call the same function.

- **The combat reference ignored Mana Reflection when it priced an attack.**
  Under Propaganda with Mana Reflection on the battlefield, one Island makes
  `{U}{U}`, which pays `{2}` for one attacker. The engine offered the attacker,
  but `just fuzz` reported "attack candidate disagrees with enumerating
  reference": `reference::combat` counted one unit of mana per untapped source
  (`reference_units`), which cannot say what a change to mana or a priced mana
  ability makes. Guard: combat, spell and convoke or improvise payments now use
  `reference_payment`. It selects the sequence reference in games with
  `PricedMana` or `ManaChanges` and keeps the source scan for the unit matcher
  private. The scenario "under Mana Reflection one Island pays for an attacker"
  in `propaganda.rs` exercises the combat caller.

- **The outlet search's quick bound counted a creature for one outlet only.**
  With Phyrexian Altar ("Sacrifice a creature: Add one mana of any color"),
  Springleaf Drum ("{T}, Tap an untapped creature you control: Add one mana of
  any color") and one creature, `{W}{W}` was reported unpayable, though the Drum
  can tap the creature for `{W}` and the Altar can then sacrifice it for another
  `{W}`. Before searching, `mana::rich::outlets::pays_through_outlets` gives up
  if the cost is unpayable even with every permanent an outlet could take turned
  into its outlet's mana. That bound counted each permanent for one outlet, but
  a permanent can be tapped by one outlet and then sacrificed to another. Fixed:
  the bound counts each permanent once for the best outlet that taps it and once
  for the best one that sacrifices it. Guard: the seeded test
  `outlet_payments_agree_with_the_reference_on_200_seeded_boards` in
  `tests/outlet_payment.rs`, which compares the search with the brute force
  `reference_outlets`.

- **A spell that costs nothing offered to sacrifice to an outlet.** With
  Krark-Clan Ironworks on the battlefield, casting Ornithopter (`{0}`) asked a
  payment question offering the empty plan or sacrificing an artifact to the
  Ironworks. The payment by plan with outlets (`casting::outlets::pay_mana`) was
  entered for every cost, and a cost of nothing is still payable after any
  outlet activation, so every outlet passed the test for being offered. Fixed:
  `casting::steps::pay_mana` takes the outlet path only for a cost that is not
  zero. Guard: the Krark-Clan Ironworks scenario "An artifact sacrificed to the
  Ironworks pays Mana Tithe's {1}", which casts Ornithopter with the Ironworks
  out and fails on a question it did not script.

- **Restricted mana abilities missed live mana changes under Mana Flare.** With
  Mana Flare, Cavern of Souls naming Elemental, and `{U}` in the pool,
  Flickerwisp (`{1}{W}{W}`) could not be cast and `just fuzz` reported "the
  payability prefilter disagrees with the reference for a spell". Where a spell
  could be cast, its payment ended with one more mana in the pool than its plan
  left, and the debug assertion after `mana::pay` failed in three fuzz tests,
  because Mana Flare's mana for the Cavern was never planned. When a permanent
  matched a live mana-changing effect (`has_extra_mana`), `Sources::of` still
  added its restricted mana ability to `classes` without applying the mana
  change, while `collect_extras` skipped restricted abilities
  (`a.spend().is_some()`) and put only the permanent's unrestricted abilities in
  `extras`. That both dropped Mana Flare's extra mana on the restricted ability
  and split one permanent across `classes` and `extras` without a twin link.
  Fixed: a permanent handled by `extras` is omitted from `restricted_slots` and
  its accepted restricted abilities are collected into `extras` with their own
  terms marked restricted (and carrying their rider) while triggered extra mana
  stays unrestricted; `reference_sequences_with` also keeps restricted mana out
  of the unrestricted pool that can pay priced mana abilities. Guard: the
  scenario "Cavern of Souls under Mana Flare makes two mana for the chosen type"
  in `mana_flare.rs`; the three scenarios in `cavern_of_souls.rs` that pay with
  the Cavern under Mana Flare beside Gold Myr, beside a Swamp and for a kicker,
  one for each payment path the fuzz positions took; and `check_spell_payments`
  in `just fuzz`. Fixed in `b1da719bb`.

- **A reflexive ability triggered when its intervening condition was false.**
  The interpreter checked what the resolving ability did but queued the
  reflexive trigger without checking the trigger's own condition. It now uses
  the ordinary trigger queue's condition check after refreshing the layers. The
  reflexive integration tests check that a false condition prevents the trigger
  and that sacrificing the qualifying permanent in response stops the ability
  from taking effect.

- **A reflexive trigger's condition read stale layer results.** In a fuzz game
  with Painter's Servant on the battlefield, a creature-card exile out of a
  graveyard that a permanent reads made the layer results stale. The reflexive
  condition "a creature card was exiled this way" then read a controller through
  `State::derived` and hit the debug assertion "derived read while dirty".
  `delayed_triggers::reflexive` now calls `layers::refresh` before it reads a
  condition. Guard: the existing debug assertion, which the search test
  `a_color_given_in_every_zone_shows_nothing_hidden` hit once Agatha's Soul
  Cauldron was in the fuzz pool. No lint can say it, because the stale read is a
  runtime ordering property of each instruction.

- **A free cast offer read stale rule changes.** In a fuzz game with Agatha's
  Soul Cauldron on the battlefield, Knowledge Pool exiled a spell "with this
  artifact". The Cauldron's static ability reads the cards exiled with an
  object, so that exile made the layer results stale, and the offer to cast one
  of the Pool's cards then checked the casting timing through `State::rules_for`
  and hit the debug assertion "rules read while dirty".
  `casting::start::offer_spell`, which every "you may cast" instruction goes
  through, now calls `layers::refresh` before it finds the options. Guard: the
  Knowledge Pool scenario "The offer follows an exile that the layers read", and
  the existing debug assertion. No lint can say it, for the same reason as the
  reflexive trigger's stale read above.

- **The sequence reference failed games with many lands under Mana Reflection or
  Mana Flare.** With Mana Reflection and seventeen lands, `just fuzz` reported
  "the cached funds disagree with the sequence reference" for a `{C}` probe that
  no permanent could pay. Under Mana Reflection every land is a source the
  solver's classes cannot describe, and with more of them than the `Small`
  layout holds, `Sources::of` is `Full` and `Funds::pays_for` answers yes on
  purpose, so that the payment's own scan moves the game to `Large`.
  `check_sequences` held that answer to the reference anyway. The layout filled
  because `collect_extra` merged lands of one card into one source only when
  `makes_card_mana` held, which no permanent does while a mana-changing effect
  or Urborg, Tomb of Yawgmoth is in play, so each land was a source of its own
  and seventeen were more than `Large` holds too: the game then stalled. Fixed:
  permanents of one card with the same activations merge, since each activation
  names the ability it activates and applies the effects that change its mana,
  and `check_sequences` skips a position where the prefilter finds the layout
  full, as the other payment checks already did. In the same games the reference
  listed one starting pool for every combination of each two-color land's output
  under Mana Flare, doubling with each such land, until a fuzz game ran for an
  hour. It now keeps each starting pool once, sorted. Guard: the scenario "Mana
  Reflection with seventeen lands of seven cards". No scenario reaches the skip
  on a full layout, which needs seventeen mana sources of different cards that
  the one-tap reference can read, and no check catches a slow reference except a
  fuzz run that does not finish.

- **A convoke spell that needed Mana Flare's extra mana was not offered.** With
  Mana Flare, one Mountain and two creatures, Stoke the Flames (`{2}{R}{R}`,
  convoke) could not be cast, though the Mountain makes `{R}{R}` and the
  creatures pay the `{2}`. Mana Flare makes every land a source that the
  solver's plain classes cannot describe, and `Funds::pays_with_objects`, which
  decides whether a convoke or improvise spell can be paid, counted only plain
  sources. Its reference (`reference_pays_with_objects`) was wrong the other
  way: it counted one mana per land and no extra mana, so the two disagreed in
  `just fuzz` whenever a player held such a spell under Mana Flare. Fixed: where
  the plain count says no in a game with priced mana abilities or mana changes,
  `mana::rich::pays_with_objects` tries the payment in sequence, with the tapped
  objects' units paying only the cost and never a price. In such games the
  reference tries every set of objects against every sequence of mana abilities
  (`reference_sequences_with`). Guard: the scenarios "Mana Flare's mana and two
  creatures pay for a convoke spell" and "A convoke spell under Mana Flare". The
  class is a fast path that a newer rich path did not reach; the references
  catch it only where a fuzzed game happens to hold both cards.

- **A mana ability lent by a lending card did not make its borrower a source of
  mana.** A creature with a +1/+1 counter beside a lending artifact such as
  Agatha's Soul Cauldron, with a creature card exiled whose only activated
  ability is "{T}: Add {G}", listed the lent ability (`ObjectAbility::Lent`)
  among its abilities, but no payment could tap it. A game with only a lending
  card never set `Capability::GrantsMana`, and the layers' test for a mana row
  (`Rederive::has_granted_mana`, `State::has_granted_mana_row`) read only rows
  granted from `Face::grants`, so `State::makes_card_mana` stayed true and the
  solver took the borrower's own face, which makes no mana. The activation in
  `mana/pay.rs` and the listing of instant-speed mana abilities also had a
  `Lent` arm that did nothing. Fixed: a `Modification::Lend` sets
  `Capability::GrantsMana`, a lent row counts as a row that may grant mana, so
  the borrower is read ability by ability, and the payment activates the lent
  ability as the lending card's own, as it does a merged permanent's. Guard: the
  engine test `a_lent_mana_ability_makes_the_borrower_a_mana_source`, and the
  payment reference (`reference_units`), which walks every ability
  `State::abilities` gives and so disagrees with the solver at any scenario
  position where a lent mana ability is skipped. No type forces a reader of
  `ObjectAbility` to do something in each arm.

- **Listing payment plans took minutes under an opponent's Mana Flare.** With
  the opponent's Mana Flare and a dozen untapped lands beside Azorius Signet and
  Skycloud Expanse, one call of `mana::plans` took up to 68 seconds in a release
  build. The fuzz's reference checks list the plans of several costs at every
  position, so `just fuzz` and the shrink tests ran for hours. Mana Flare makes
  every land a source that the solver's classes cannot describe
  (`Sources::extras`). `rich::plans` branched on each such land one at a time,
  so it tried every subset of the lands and every way to pay each priced
  ability's `{1}` with them, and asked of each result whether it was wasteful.
  Fixed: the search branches only on which priced activations a payment makes.
  For each choice, one walk picks the plain sources and the extra sources
  without a price for the cost and the prices together, as it does for a plain
  class, and stops adding sources once the chosen ones pay. Extra sources that
  make the same mana form one group whose members are always tapped in order.
  Then a short search finds the orders of the priced activations whose prices
  the pool pays. Guard: the scenario "Plans of a cost under an opponent's Mana
  Flare with many lands", whose reference checks now list every cost's plans in
  well under a second. No check fails on a slow search, though: a run that hangs
  is the only sign, and only a timeout in the scenario check would catch it.

- **Cavern of Souls' colored mana did not pay beside a priced mana ability.**
  With Mountain, Mountain, Azorius Signet and Cavern of Souls naming Elemental,
  Beza, the Bounding Spring (`{2}{W}{W}`) could not be cast, although one
  Mountain pays the Signet's `{1}` for `{W}{U}`, the other makes `{R}` and the
  Cavern makes `{W}` for an Elemental. The priced-mana path had two faults.
  `rich::pays_from_state` counted a source with an unrestricted and a restricted
  mana ability (the Cavern's `{C}` and its colored mana) as its unrestricted
  mana only, and `casting::legal::refused` asked that path with
  `Paying::NOTHING`, which reads no restriction. Fixed: `pays_from_state` tries
  every division of such sources between mana that may pay a price and mana that
  pays only the cost, and `refused` passes the spell's payment. Guard: the
  scenario "Azorius Signet and Cavern of Souls together pay for an Elemental",
  the sequence payment reference check (entry below), and `reference::refusal`,
  which checks at every priority decision that no offered card is refused.

- **The fuzz reported a false payment disagreement for spells beside Azorius
  Signet or Mana Flare.** In a game that also held a card making restricted mana
  (Cavern of Souls), `just fuzz` stopped with "the payability prefilter
  disagrees with the reference for a spell" once a player could pay for a spell
  only through Azorius Signet's `{1}, {T}` ability or Mana Flare's extra mana.
  The engine was right. `reference::check_payments` already switched to the
  sequence reference (`reference_sequences`, which activates mana abilities in
  every order) in games with priced or changed mana, but the per-spell check for
  restricted mana (`check_spell_payments`) and the spend-as-any-color check
  (`check_ability_payments`) still used the units reference, which counts one
  tap of each source and skips priced mana abilities. Fixed: both checks use the
  sequence reference in such games, and `reference_sequences_for` adds the
  restricted mana that the spell accepts. Guard: the scenarios "Azorius Signet's
  mana pays for a spell in a game with restricted mana" and "Mana Flare's mana
  pays for a spell in a game with restricted mana". No type ties the reference's
  choice of method to the capabilities that the solver branches on; one function
  that picks the reference for a cost and a payment, called by every check,
  would cover the class.

- **A cycling land could not be clicked once the turn's land was played.** In a
  Dandân game, Remote Isle in hand could be cycled only while a land play was
  left. The engine offered its cycling ability, but each priority view lists the
  cards of the hand the client should refuse a click on
  (`DecisionView::refused`), and `casting::refusal` asked only whether the card
  could be cast or played as a land, so it marked the land "land played" and the
  client swallowed the click. A spell with cycling that its owner could not
  afford to cast was refused the same way. Fixed: `casting::refusal` returns no
  refusal when the card has an ability its owner may activate now, checked with
  the same `activatable` test that builds the priority options. Guard:
  `vellum_session`'s
  `refused::a_cycling_land_may_still_be_cycled_once_a_land_is_played`, and
  `reference::refusal`, which checks at every priority and declare-attackers
  decision (in fuzzing, scenarios, and checked runs) that no offered card or
  creature is also reported as refused.

- **A fifth granted ability was silently dropped.** A permanent held its granted
  abilities in four slots of its layer result. When a fifth effect granted it
  one, as five Slivers that each grant an ability would, the layers found no
  free slot and left the ability out, so the permanent lacked an ability it had,
  and the game played on wrong instead of stalling into `Large`. Fixed: grants
  are rows of a table of the state (`State::grant_rows`), 16 in `Small`, and
  each permanent has a mask of the rows it has; a row with no place returns
  `Full`, which stalls the game into `Large`. Guard: the engine tests
  `five_grants_on_one_permanent_stay_in_small` and
  `seventeen_rows_are_full_in_small_and_fit_in_large`, and the reference
  `reference::grants` checks each permanent's granted abilities against the
  static abilities and effects that grant them at every fuzz and scenario
  decision.

- **A mandatory loop above a waiting trigger was never found, so the game
  stalled instead of ending in a draw.** In a shared-deck fuzz game of the
  identity keystone family (seed 1959), Worldgorger Dragon and Animate Dead
  looped with a triggered ability waiting under them on the stack. The game ran
  out of a capacity in the `Large` layout, because the looping card's
  `incarnation` counter overflowed after 65,535 zone changes. The loop check
  (`repeats.rs`, CR 104.4b) compares a canonical hash of the state, which reads
  each reference as how many zone changes ago its object was current. The
  waiting trigger named the looping card from before the loop, so that reference
  grew two changes staler each time round and no position ever repeated. Fixed:
  the canonical hash reads a reference more than `STALEST` (255) zone changes
  stale as `STALEST`. Guard: the kernel test
  `the_canonical_hash_reads_the_stalest_references_alike`, and
  `families::a_loop_above_a_waiting_trigger_is_a_draw`, which plays the game
  from its seed. The shared-deck fuzzers found it because a joined deck holds
  two copies of each keystone, where a per-player fuzz deck holds one.

- **A replay took a different copy of a card picked at random.** In a
  shared-deck game, Haunted Fengraf returned one of two Dandâns from the
  graveyard at random; the replay returned the other one, so the two cards
  traded places in the graveyard and the replayed game's last view differed from
  the game's. `pick_at_random` in `vellum_kernel/src/chance.rs`, replaying a
  recorded pick, took the first candidate by slot with the recorded owner and
  card, though the candidate it had just drawn from the same randomness matched
  too. Fixed: a replay keeps the drawn candidate where it matches the record.
  Guard: `vellum_session/tests/shared_deck.rs` replays whole shared-deck games
  and compares their last views; nothing stops another replay path from binding
  a record to a different but equal object.

- **The mana solver split the extra mana of several multi-mana sources without
  looking at their colors.** With Svyelunite Temple and Mana Crypt untapped, the
  solver found no way to pay {1}{U}{U}, though sacrificing the Temple for {U}{U}
  and tapping the Crypt for {C}{C} pays it; fuzzing reported "the payment solver
  disagrees with the reference". `spent_by_class` in `mana/solver.rs` gives each
  tapped source of several mana at least one of its mana and then hands the rest
  of the cost's total to those sources in class order, so the Crypt spent both
  its {C} and the Temple only one {U}. Before the Temple, every source of
  several mana made colorless mana, and the order never mattered. Fixed:
  `spent_by_class` takes the cost, and where the sources of several mana make
  different kinds and the first split does not pay, it tries the other splits
  until one does; the payment in `mana/pay.rs` spends the same split. Guard: the
  scenario "Svyelunite Temple and Mana Crypt pay for Dissolve", and the
  reference payability check (`reference::check_payments`), which compares the
  solver with a matching of symbols to units at every fuzzed position.

- **A land with both a {T} mana ability and a {T}, sacrifice mana ability was
  treated as making only the smaller amount.** Svyelunite Temple ("{T}: Add
  {U}." and "{T}, Sacrifice this land: Add {U}{U}.") alone could not pay for
  Lord of Atlantis. The mana solver's `read_source` in `mana/sources.rs`
  described each permanent as one source and looked at a sacrifice mana ability
  only when the permanent had no {T}-only one, as a Treasure has none. A
  scenario's `Activate` of the sacrifice ability also matched the {T}-only
  ability's `Opt::Mana`, which names only a color. Fixed: such a source gets a
  second, consumed class linked to its first as a twin (`Class::twin`), so a
  plan taps it for one ability or the other; the payment activates the sacrifice
  ability for the consumed class; and priority and manual payment offer that
  ability as `Opt::Activate`. Guard: the scenario "Svyelunite Temple alone pays
  for Lord of Atlantis" and the card's mutation test, and the reference
  payability check (`reference::check_payments`), which now counts such a source
  at its larger amount and so compares the solver against it on every scenario
  position. No type ties the solver's description of a source to the set of mana
  abilities the permanent has.

- **Ending the turn with a copy removed the copy before the abilities it
  exiled.** When a Forked Time Stop resolved with an ability on the stack, the
  session's script check failed: the ability's removal named the copy as its
  cause, but the copy had already ceased to exist. `turn::end::exile_stack`
  moved the stack's spells to exile, which ends a copy (CR 707.10a), and only
  then told of the abilities' stack entries leaving, all under the copy's
  resolution. Fixed: the entries' departures are told first, while the resolving
  spell is still on the stack, and the spells move after them. Guard: the
  scenario "A Forked Time Stop exiles an ability on the stack" in
  `engine/cards/cards_2004/chk/time_stop.rs`, whose spec moment fails
  `vellum_cli script-check` from both seats without the fix, and
  `the_game_that_forked_a_time_stop_replays` in `vellum_session/tests/fuzz.rs`.
  No type orders the events of one resolution, so an effect that removes the
  resolving object before other things it causes still relies on the script
  check to catch it.

- **Readers took one face's characteristics where the rules give an object
  another face or both.** The commonest class in this file: Tarmogoyf counted
  only the left half of a split card in a graveyard, a split card in a library
  had half its mana value, and Pithing Needle could not name a back face. Any
  rules function could call `CardDef::face`, `CardDef::front`,
  `Definition::face` or `Copiable::face` and read printed characteristics,
  instead of asking the `State` queries that handle split, fused, transformed,
  melded, face-down and prototyped objects. Two more readers were found and
  fixed this way: `State::abilities` and `State::keywords` gave a split card off
  the stack only its left half's abilities, where CR 709.4c gives it "each
  ability in the text box of each half" (now the right half's follow the left
  half's, numbered after them), and explore, the instant-or-sorcery test of a
  card put onto the battlefield, and the "mana cost could be paid by the mana
  spent on {X}" test read one face of a split card. Guard: clippy's
  `disallowed_methods` lint (`engine/clippy.toml`), denied in `vellum_rules` and
  `vellum_search`, refuses a new direct face read unless it carries an
  `#[allow]` with the reason it means one printed face. No printed split card
  yet has an ability that works off the stack other than fuse and aftermath,
  which the vocabulary models as casting options read per face, so
  `vellum_kernel/tests/queries.rs` holds the abilities and keywords of a test
  split card in a graveyard and on the stack.

- **Memos named another object by its bare slot.** Two earlier bugs had one
  cause: `Memo::ExiledWith` and `Memo::PutOntoBattlefieldWith` held only a slot,
  so once the object in it left and a new object took the slot, the memo named
  the new object. Two more memos still held a bare slot.
  `Memo::ExiledFromPileOf` named the card of a merged or melded permanent that
  went to exile with the cards under it, and `State::exiled_together` counted
  that card in the group whenever the slot held a card in exile, so a card that
  left exile and was exiled again rejoined a group it had left (CR 400.7).
  `Memo::ExiledUntil` named the permanent a card waits for, and would have named
  a new permanent in that slot if the card was ever not returned as the first
  one left (CR 610.3). Fixed: both hold a `Link` (the slot and the incarnation's
  low byte), their readers return the object only while the link is current, and
  `State::forget_links_to` ends them as `ExiledWith` links end. `Memo::PartOf`,
  `Memo::Prepared` and `Memo::CombatBand` keep a bare slot, and the kernel
  contract ("Object references") says why the object in each cannot change while
  the memo lasts. Guard: `Link`, the type a memo uses to name an object that can
  leave, and the slot-reuse tests
  `a_card_exiled_until_a_permanent_leaves_is_not_exiled_until_a_new_object_in_its_slot`
  and `cards_exiled_together_do_not_include_a_new_object_in_the_leaders_slot` in
  `vellum_kernel/src/memos/tests.rs`.

- **Haste and summoning sickness were read differently by the mana paths.** A
  creature with haste that came under its controller's control this turn could
  tap for an unrestricted mana ability, but not for a restricted one such as
  "Spend this mana only to cast a creature spell", and a summoning-sick creature
  without haste was offered its "Activate only as an instant" {T} mana ability
  at priority (CR 302.6, CR 702.10c). `mana::sources::source` made the
  summoning-sickness test with the haste exception, `can_tap` (read for
  restricted mana) made it without, and `instant_options` tested only whether
  the permanent was tapped. Fixed: all three ask `can_tap`, which now has the
  haste exception. Guard: the one query,
  `a_hasty_creature_taps_for_restricted_mana_the_turn_it_arrives` in
  `vellum_rules/tests/all/remembered_mana.rs` and
  `a_summoning_sick_creature_offers_no_instant_mana_ability` in
  `vellum_rules/tests/all/payment.rs`. A review found a fourth reader: the
  automatic payment's estimate of the costs a player may still pay this turn
  (`mana::lookahead`) counted a summoning-sick creature's {T} ability, so a
  payment kept mana open for an ability that could not be activated, and it
  skipped every ability of a tapped permanent, including those without {T}. Both
  estimates now read the same list, `lookahead::activations`, which asks
  `can_tap`. Guard:
  `a_payment_keeps_mana_only_for_a_tap_ability_that_can_be_activated` in
  `vellum_rules/tests/all/payment.rs`.

- **A search for any card let the player find nothing.** Searching a library
  with `Filter::Any` (no stated quality) offered `Opt::Done` on every pick, even
  while cards remained in the library, although CR 701.23b allows finding fewer
  cards only when searching a hidden zone for cards with a stated quality.
  `actions::search::search_library` and `search_with_casts` always called
  `choices::pick_up_to` and `choices::search_pick`, both of which always offered
  `Opt::Done`. `choices::pick_up_to` now takes a minimum count and asks a
  mandatory `choices::pick` while fewer than that minimum have been found, and
  `choices::search_pick` omits `Opt::Done` when a search with `Filter::Any` has
  matching cards left. Guard: the Demonic Tutor scenarios (a non-empty library
  offers only its cards; an empty library finds nothing),
  `search_for_any_card_cannot_end_early_while_cards_remain`, and the mutation
  check on Sylvan Scrying and Spellseeker (whose `Filter::Any` mutants are no
  longer in `ORACLE_BLIND`).

- **Automatic mana payment chose which copy of a source to tap by slot.** When a
  payment needed one of two copies of the same land or mana creature, the rules
  tapped the copy in the lower slot. Slots are assigned by the deal, so the same
  position could tap the enchanted copy in one game and the plain one in
  another, or tap a creature that could otherwise have attacked.
  `State::mana_payment_sources` now takes copies of one definition in the order
  they entered the battlefield, and it was the last walk in slot order that
  reached a mutation from outside the kernel. Guard: `Bitboard::iter` is private
  to the kernel, so a rules module can only walk a set in an order the state
  names; `a_payment_taps_copies_in_battlefield_order` covers this query.

- **A save with a wished card could not replay.** When Burning Wish brought a
  sorcery in from outside the game, the save recorded the card's name as a
  `Reveal` entry, as it does for every hidden card a player first learns. On
  replay, `Entry::random` (`vellum_session/src/replay.rs`) looked for that name
  only in the owner's main deck, so the save failed with "player 0's deck has no
  Relentless Assault to reveal". No save had hit it, because session games had
  no sideboards until the same change. The lookup now searches the owner's
  sideboard after their main deck. Guard: the Burning Wish and Lurrus of the
  Dream-Den games in `vellum_session/tests/card_shapes.rs` cut a save after the
  card is brought in and replay it under each perturbation.

- **Lurrus's graveyard permission worked on the opponent's turn.** "During each
  of your turns, you may cast one permanent spell with mana value 2 or less from
  your graveyard" let its controller cast a flash creature from their graveyard
  on the opponent's turn, which also used up that turn's permission.
  `casting/graveyard.rs` checked who controlled the permanent with the
  permission and whether it was used this turn, but never whose turn it was. The
  checks only showed up for a permanent spell with flash, and no scenario had
  one. `permitter` and `sources` now require the player to be the active player.
  Guard: the test
  `the_graveyard_permission_works_only_during_its_controllers_turn`. No check
  can tell that a permission's Oracle words name a turn its code ignores; a test
  with a flash card covers the timing words of a casting permission.

- **Two different game histories hashed alike.** The hash of a `State` added the
  turns played before a restart and the turns played in ended subgames only when
  each was nonzero, with nothing to say which was which. So a game five turns
  past a Karn Liberated restart and the same position five turns after a
  Shahrazad subgame had the same hash, although the turn limit
  (`State::turns_for_limit`) counts subgame turns and not turns before a
  restart. Each of these fields, and the suspended game, now hashes after a tag
  of its own, and an ordinary game's hash is unchanged. Guard: the tests in
  `vellum_kernel/src/subgame/tests.rs`. No check can tell that two optional
  fields share a hash prefix; a field added to the hash later needs a tag too.

- **An Aura that became a creature stayed attached.** An effect that made an
  Aura a creature left it on its permanent, although "an Aura that's also a
  creature can't enchant anything" (CR 303.4d). `attach::may_enchant` quoted the
  rule but checked only that the Aura was not enchanting itself, and the
  state-based action that puts an illegally attached Aura into the graveyard
  asks `may_enchant`. Both `may_enchant` and `may_enchant_player` now refuse an
  Aura that is a creature. Guard: the test
  `an_aura_that_becomes_a_creature_goes_to_the_graveyard`. No mechanical check
  can tell a quoted clause from an implemented one; the review of the module
  passes found it while declaring the rules `actions/attach.rs` implements.

- **A permanent an Aura put onto the battlefield stopped being linked to it when
  the Aura's card returned.** `Memo::PutOntoBattlefieldWith`, which Animate
  Dead's "enchant creature put onto the battlefield with this Aura" reads, named
  only the Aura's slot. The zone move ended the link when a new object arrived
  in that slot, so an ability of the old Aura still on the stack lost "that
  creature"; before the move, the Aura's card in the graveyard read as the same
  object. No implemented card reaches either case: Animate Dead's own leave
  trigger carries the creature. The memo now holds a `Link`, the slot and
  incarnation byte that `Memo::ExiledWith` already used, and `State::linked`
  takes an `ObjectRef`, so the type stops a caller from asking by slot alone.
  Guard: the type, and the test
  `a_permanent_put_onto_the_battlefield_with_an_object_is_not_linked_to_a_new_object`.

- **An ability lost the cards its source exiled once a new object entered the
  source's slot.** If Knowledge Pool left the battlefield and returned while one
  of its abilities was on the stack, that ability found none of the cards the
  old Pool had exiled. The same happened to a waiting ability of a token that
  had ceased to exist. `Memo::ExiledWith` named only the slot of the exiling
  object, so the zone move dropped every link to the slot when a new object
  arrived there, or else the new object would have read the old object's cards
  as its own. The memo now holds a `Link`: the slot and the low byte of the
  exiling object's incarnation. `State::linked` takes an `ObjectRef`, so the
  type stops any caller from asking by slot alone. Kernel and rules tests cover
  an ability whose source left and returned, a token that ceased to exist, and
  the 256th object in a slot.

- **The next-stop prediction could skip an extra combat.** The prediction
  excluded a creature with vigilance while it was still attacking in the current
  combat. It now checks whether the creature can attack after its current combat
  role expires. `a_vigilant_attacker_makes_each_combat_a_distinct_smart_stop`
  checks both combat occurrences.

- **An effect that moved a merged permanent lost track of the cards under it.**
  When Flickerwisp exiled a mutated creature, its "return that card" ability
  found only the permanent's own card, so the cards that had been under it
  stayed in exile. The rules say such an effect finds every card the permanent
  became (CR 731.3c, and CR 713.8c for melded permanents). The instructions that
  move permanents now add the cards under them to what they moved
  (`Run::with_piles`), and cards exiled together remember it, so a delayed
  ability that carries one returns all. Guard: Gisela, the Broken Blade's
  Flickerwisp scenario, which Forge plays the same way.

- **Flipping a permanent could make it appear attached to a player.** The flip
  flag overlapped the bits that record which player an Aura enchants. The flag
  now uses a separate bit, and a compile-time assertion checks that the two
  fields remain disjoint.

- **Narrowing a `Large` game into `Small` could panic instead of refusing it.**
  `State::try_relayout` promises a `Misfit` for a game the target layout cannot
  hold, but `State::fits` checked only the lists it named. It missed the steps
  left in the turn (extra steps and phases can push them past `Small`'s 24), the
  effects that reach other zones (four in `Small`) and each player's mana that
  remembers its source (four in `Small`). A game past one of those passed the
  check, and the copy that followed panicked on the full queue. `fits` now
  checks all three. Prevention: `fits` destructures every field of `State`, as
  `Layout::clone_state`, `State::hash_position` and `Relayout for State` already
  did, so a new field does not compile until it says whether it fits.
  `a_turn_past_small_does_not_narrow` in `vellum_search` covers the turn plan.

- **A restarted game could deal a different mulligan hand after its slots were
  renumbered.** The shuffle took the returned cards in slot order. Restart
  mulligans now shuffle from the same card definition order used to return the
  hand. The generated Karn Liberated scenarios compare the hands and bottom
  picks across slot permutations.
  [Fix](https://github.com/thurn/vellum/commit/0687a4112dbabc7edbc587bf46307499a4777f95).

- **Pithing Needle omitted the back name of a double-faced card.** The name
  catalog added a second name only for split cards. It now also records the back
  names of modal and transforming double-faced cards. A Pithing Needle scenario
  chooses Glasspool Mimic and Glasspool Shore in the same game.

- **Linked exile could leave a spell's entry on the stack.** Linked exile moved
  a card directly to exile without removing its spell. It now uses the same
  stack removal as other exile effects. The Knowledge Pool scenarios check that
  the exiled spell is gone and only the offered spell resolves.

- **A spell could use the same artifact for mana and for its sacrifice cost.**
  Casting checked the two costs independently, then offered a payment that spent
  all the available artifacts as mana sources. The casting check and mana
  options now test whether the rest of the cost is payable after consuming those
  sources. The Shrapnel Blast scenario checks that two Treasures cannot pay both
  costs, and that adding a land makes the cast possible.

- **A spell copy could target a creature without triggering its ability.**
  Copying a spell put its targets on the stack without announcing them to
  trigger listeners. Copies now use the same target announcement as spells that
  are cast. A scenario where Fork copies a spell targeting Bonecrusher Giant
  checks that the copy triggers the Giant again.

- **A front half of a split spell could show both colors.** The card store used
  the combined color field when Scryfall did not list a half's colors, and
  object queries read only one face off the stack. The store now derives missing
  split face colors from that face's mana cost. The Fire // Ice scenarios check
  that Fire is red on the stack and that both colors exist when the card is in a
  graveyard.

- **A subgame could offer the suspended game's sideboard.** Both games use the
  same card table. Sideboard choices now require the main game, while cards
  already in its library can enter a subgame from their pool slots.
  `a_subgame_carries_library_cards_from_the_pool_and_offers_no_wish` checks
  library transfer, determinization and wish resolution in the subgame.

- **A split card in a library reported only the mana value of its first half.**
  Cascade could stop at a split card whose combined mana value was too high. The
  mana-value query now reads both halves outside the stack.
  `cascade_uses_combined_split_cost_and_offers_each_half` checks the value of
  the card in exile and of the chosen half on the stack.

- **A compact enum tag changed the benchmark's position hashes.** Removing the
  old cast offer preserved the numbers of the remaining `Pending` variants. The
  new representation also changed the tag that Rust's derived hash wrote from a
  machine word to one byte. The benchmark pins then failed even though play was
  the same. `Pending` now hashes the original word-sized tags explicitly.
  `corpus_never_changes` and `rollouts_never_change` guard the hash of the
  benchmark's positions and results.

- **A creature blocking several attackers assigned all its damage to the first
  one.** The assignment step only asked about attacking creatures. It now asks
  the blocker's controller and keeps each pick with its source.
  `a_blocker_of_two_attacks_divides_for_its_controller` checks which player
  chooses and which attacker survives.

- **Returning a card transformed could put the wrong face on the battlefield.**
  The rule used the number of printed faces to identify double-faced cards. It
  now reads the generated card shape and checks that the back face can be on the
  battlefield. The regression
  `returning_transformed_keeps_a_flip_card_and_an_instant_back_face_in_exile`
  covers a flip card and a modal card whose back face is an instant.

- **A resolution that ran out of capacity could leave events from its scratch
  run.** The engine now truncates those events and restores the event scopes
  when it discards the run. This applies to costs paid while casting a spell
  during the resolution, including a mana ability that asks before the cast
  finishes. The replay tests check that only a completed run publishes its
  events.

- **Removing the final phase could still start its cleanup step.** An empty turn
  plan used cleanup as a fallback. It now advances to the next turn.
  `skipping_the_ending_phase_advances_to_the_next_turn` checks the turn number
  and its step events.

- **Advancing one step could pass through a repeated cleanup.** The engine
  compared the turn number and step name, which are the same in both cleanups.
  It now uses a position within the turn. The regression
  `an_ordinary_turn_distinguishes_repeated_cleanup_steps` covers the boundary,
  and the turn plan test checks that advancement stops for both upkeeps.

- **Checking whether a spell could pay its sacrifice or discard costs allocated
  on the heap.** The payability and choice checks built temporary vectors of
  ordered cost parts and their eligible objects. They now use the layout's
  queues, which store entries inline in the compact engine and return `Full`
  when the game needs to widen. The search allocation check plays fuzz decks
  that exercise this path and requires zero allocations.

- **Widening during a mandatory loop could delay the draw.** The loop detector
  stored a hash of the position using the current layout's storage, so it could
  miss a checkpoint made in the other layout. Both layouts now hash the position
  in `Large`. The regression `widening_preserves_a_mandatory_loop_checkpoint`
  checks that a widening game finds the draw on the same resolution, and the
  scenario and fuzz comparisons check the loop detector along with the rest of
  the state.

- **A draw could take a token or a spell copy into hand.** During a resolution,
  either object could sit above the top card until state-based actions ran. The
  draw used the last library slot, and dredge counted every slot toward its
  minimum. Draws, dredge and scry now use the same ordered card query. The rules
  report the slot the draw moved. The regressions
  `top_cards_and_draws_skip_objects_waiting_to_cease_to_exist` and
  `a_library_token_cannot_make_a_draw_eligible_for_dredge` cover draw events,
  empty libraries and the dredge threshold.
  [Fix](https://github.com/thurn/vellum/commit/15115883e5fddb1fc0342bfaf6016291982da3ef).

- **A permanent could phase in with damage from a previous turn.** Cleanup
  cleared damage from the battlefield list, which skips phased-out permanents.
  Cleanup now also clears damage from the phased-out set. The regression
  `cleanup_removes_damage_from_a_phased_out_permanent` checks that a damaged
  creature phases in with no marked damage after the previous turn's cleanup.

- **Quicksilver Gargantuan's copy of an animated artifact was reported as 7/7
  after Oko animated the copy.** The current engine applies the copy exception
  in layer 1, then applies Oko's 3/3 in layer 7b. The scenario
  `Oko makes the Gargantuan's artifact copy a 3/3` checks that the copy enters
  as a noncreature Portable Hole and becomes a 3/3 Elk after Oko's ability
  resolves.

- **Players could not activate abilities from the graveyard or exile.** The
  engine gathered candidates from the battlefield and hand, and the card table
  rejected activated abilities that declared any zone other than the
  battlefield. The engine now uses each ability's declared zones and looks for
  cards in the graveyard and exile when the game has abilities that work there.
  The Mister Immortal scenarios verify that its owner can return it tapped from
  each zone, and the Pithing Needle scenarios verify that naming it removes both
  activations.

- **Widening a game during Show and Tell could lose the nonactive player's hand
  pick.** The resolution record held the card's slot index from the smaller
  layout, which names a different slot in the larger layout. Relayout now
  converts hidden picks by the card's place in its owner's deck. The Show and
  Tell layout regression widens the game after both hand picks and compares the
  remaining choices and committed events.

- **Show and Tell asked the nonactive player where to attach their Aura first.**
  The engine gathered entry choices in the same card-name order it used to
  record the moves. It now gathers all entry choices in turn order before moving
  the cards together. The scenario
  `Show and Tell chooses both Auras before either attachment` checks the order
  of the hand picks and attachment choices, and checks that both Auras choose
  from the battlefield as it was before either entered.

- **Fork could not choose itself as the new target of a copied Counterspell.**
  Target selection looked at stack entries, and the engine had already set
  Fork's entry aside to run its effects. Spell targets now come from the stack
  zone, where the resolving card stays until it moves. Fork's regression
  scenario chooses Fork, checks that the copy leaves the stack by itself, and
  checks that the original Counterspell still counters Lightning Bolt.

- **Containment Priest exiled Clever Impersonator before it could copy an
  artifact.** The engine decided whether to redirect the move using the
  Impersonator's original type line. It now asks for the copy first and checks
  the remaining entry replacements against the resulting permanent. If a
  replacement redirects the move, the chosen copiable values are discarded.
  Containment Priest's scenarios check the copy choice and final zone when the
  Impersonator copies an artifact, copies a creature, or declines to copy.

- **Circle of Protection: Red skipped Lightning Bolt in a graveyard while
  Snapcaster Mage's trigger targeted it.** The choice looked only at permanents
  and spells, and a shield for a permanent spell lost track of its source as the
  spell resolved. The Circle now offers objects referred to by pending spells,
  abilities and effects when those references still name the current object. A
  shield follows its chosen permanent spell onto the battlefield. The Circle's
  Snapcaster Mage and Raging Goblin scenarios check the offered sources and the
  damage prevented after the spell resolves.

- **Quicksilver Gargantuan became 2/3 when it copied a 2/3 Tarmogoyf.** The 7/7
  copy exception set the copy's power and toughness. The copied
  characteristic-defining ability then overwrote both values. The exception now
  omits the ability from the copy's copiable values. The regression
  `a_power_toughness_copy_exception_omits_the_defining_ability_from_later_copies`
  checks that the Gargantuan and a Glasspool Mimic copying it are both 7/7 and
  have no copy of the ability.

- **A spell could not escape using the card sacrificed or discarded to cast
  it.** The cast check counted graveyard cards before paying any costs. The
  casting steps now pay sacrifices and discards first and check what actually
  reached the graveyard before offering the cast or a payment choice. The
  Underworld Breach scenarios verify that both kinds of cost can supply the
  third card before an opponent receives priority. They also cover tokens and
  sacrifice moves that Rest in Peace replaces with exile.

- **Phantasmal Image became an Illusion when it copied a land animated by Life
  and Limb.** The copy effect added a creature subtype to a land before the
  animation made it a creature. Copy exceptions now check the card types the
  copy has in layer 1. The scenario
  `an Image of an animated Forest gains no Illusion subtype` checks the copy
  while Life and Limb animates it.

- **A game could panic when Equipment became unattached as a creature took
  lethal damage.** The state-based check detached the Equipment before it
  classified lethal damage for regeneration. Detaching had invalidated the
  cached characteristics and could change toughness. The check now classifies
  lethal damage before applying any of its actions. The regression
  `regeneration_uses_toughness_before_equipment_detaches` checks that a creature
  regenerates when the damage is lethal at the start of the check and its
  toughness rises after detachment. The debug assertion on derived reads still
  catches attempts to use invalidated characteristics.

- **Vellum 3D drew no arrows, and attackers wore a dull salmon smear instead of
  a chevron.** The scene listed every target arrow, source line and line of
  combat (`just b3d tree` showed them), but `png` drew none. `light::arrows`
  wrote each ribbon and head as `Draw::glow(..., 1.0)`, and the glow material
  fades a glow out as its `progress` runs to 1, so every arrow was fully faded
  from the commit that added it (f558ef039). Separately, the `WEDGE` sprite was
  a 60° slice of a disc, which squashed into the chevron's thin quad came out as
  a flat trapezoid with no rim or halo, and the opponent's attackers sank out of
  sight: a battlefield row's plane rises from the near edge of an untapped card,
  the opponent's attacker moves toward the viewer, and both the card's foot and
  its mark (which lies past that edge, in the card's plane) went under the
  cloth. Fixed: arrows write `progress` 0; `WEDGE` and a new `WEDGE_HOT` draw
  the web's chevron from `glow.ts` in its glow and core colors; an attacker
  keeps its row height as it advances, and a fight mark past a card's near edge
  folds up to lie level. Prevention: the scene tests checked that an arrow
  element existed, never that its records gave light, and the text tools cannot
  see a record's `progress`. Guard: `each_case_of_point_plays_to_its_placement`
  now requires an arrow's glow records to have opacity and `progress` below 1. A
  renderer check that compares drawn pixels with the tree's elements would catch
  the rest of this class.

- **Every hub write failed with `database is locked` for minutes.** Claims,
  heartbeats and results were refused, so `ignite start` answered "Claim
  refused: no live reservation" and the pool froze. `POST /next` reserves a
  ticket inside an `IMMEDIATE` transaction, which holds the database's write
  lock, and in it `rules::backlog::ratios` summed last week's dollars with
  `json_extract` over the `metrics` table, which had grown to gigabytes. While
  rule evaluations read the same table, that scan took minutes. Hotfix 2ca7543c5
  ran one evaluation at a time; now `rules::backlog::refresh` takes last week's
  use during the hourly rule evaluation and keeps it in `meta`, so the dispatch
  transaction reads one row instead (d8cb347ea). Guards:
  `a_hand_off_reads_no_metrics_rows` renames `metrics` away and requires
  `POST /next` to still reserve a ticket, and
  `rule_evaluations_run_one_at_a_time_and_not_again_within_the_retry` covers the
  evaluation gate. Prevention in general: a write transaction reads only rows
  found through an index, and a read of a table that grows without bound is done
  outside it.
  [Fix](https://github.com/thurn/vellum/commit/d8cb347ea9d0676a817113b938a2872e74f24c18).

- **A face-down spell could expose the card that was cast.** A stack entry
  normally keeps the spell's card index. Face-down spells now record only their
  public characteristics.
  `morphs_hide_the_card_on_the_stack_and_in_saved_targets` checks that redealing
  preserves the visible stack and that a saved target identifies the face-down
  permanent by battlefield order.

- **Redealing a face-down copy could corrupt its copied values.** The hidden
  card was dealt into the field that holds the copied definition. Search now
  deals it into the memo that keeps the original card. The regression
  `redealing_the_card_under_a_face_down_copy_preserves_the_copy` checks that the
  original card can vary and the copy effect remains consistent.

- **Entering as a copy of a back face could panic.** The Aura attachment check
  looked up the copied face on the original card. It now reads the selected copy
  and applies its values in the preview used to choose a legal attachment.
  `a_copy_of_a_back_face_aura_enters_attached` covers a single-faced card
  entering as an Aura's back face and attaching to a land.

- **A draw replacement could read stale abilities during resolution.** The draw
  code consulted the battlefield after a layer input changed without refreshing
  the layer results. The replacement lookup now refreshes them before reading
  abilities or controllers. `a_draw_replacement_reads_the_current_controller`
  tests a draw immediately after a control change.

- **Seventeen damage prevention effects could stall a game.** The damage
  replacement code used the same fixed lists in both layouts, so retrying the
  event in `Large` still ran out of room. The candidate list and the list of
  effects already applied now grow in `Large`.
  `damage_uses_more_than_sixteen_shields_in_large` checks the retry and the
  amount of damage that gets through.

- **Scry could offer a token as a library card.** A token put into a library can
  still be there until state-based actions run. The top-card query now skips
  tokens and spell copies, and library reordering requires a `CardIn<Library>`.
  `top_cards_and_draws_skip_objects_waiting_to_cease_to_exist` covers the
  interval before the token disappears.

- **A spell could still affect a player who gained protection after it was
  cast.** Target selection checked protection from everything, but resolution
  only checked the target's player filter. Resolution now checks protection
  again. The Teferi's Protection scenario with Tendrils of Agony checks that
  gaining protection invalidates the spell's only target, so even the caster's
  life gain is skipped.

- **The fifth basic land text change could be dropped.** The text map stored
  only four subtype replacements, so a fifth could leave a printed Island
  reading Forest when it should read Swamp. `Words` now maps all five basic land
  types and applies each substitution without a capacity check.
  `five_land_word_changes_compose_in_live_and_captured_text` checks the live
  type line and the words abilities capture before and after the fifth change.
  [Fix](https://github.com/thurn/vellum/commit/a309fcfa5ec7f56c9db7e6f774d9a4e3ead7fb68).

- **Considering a payment could overflow a full mana pool.** The solver narrowed
  mana left over from tapped sources and added it to a byte without checking the
  sum. It now caps both the remainder and the sum at the pool's byte limit. The
  cast lint and
  `offering_payments_with_a_full_pool_does_not_wrap_remaining_mana` cover the
  conversion and the full-pool case.

- **Layer dependencies past the 256th effect could apply the wrong effect.** The
  pending list stored each effect's position in a byte. It now uses full slice
  indices, and the loop check sizes its visited set to the segment.
  `large_layer_orders_dependencies_above_the_byte_limit` covers a dependency on
  an effect beyond that boundary.

- **A permanent with 200 +1/+1 counters could shrink.** Layer 7c read each
  unsigned counter total as a signed byte before computing the difference. It
  adds the full signed difference and clamps the resulting power and toughness
  to their representation. The cast lint blocks the unchecked cast, and
  `large_counter_totals_saturate_power_and_toughness_with_the_right_sign` checks
  both signs.

- **Paying a cost with cards in a large graveyard could revisit earlier cards.**
  The casting cursor was a byte and wrapped after the 255th card. Casting now
  checks the conversion and reads the position from the chosen set when the
  cached cursor is full. The cast lint catches unchecked narrowing, and
  `graveyard_cursor_reaches_above_the_byte_limit` covers the fallback.

- **A nontoken copying Jace, Telepath Unbound had mana value 2.**
  `State::mana_value` used token status to recognize copied back faces (CR
  712.6d). The query now checks whether the effective face comes from a copy
  effect or from the permanent's own top component.
  `a_card_copying_a_transformed_back_face_has_mana_value_zero` compares the
  original and the nontoken copy and checks that merging a card underneath
  either keeps its mana value.

- **A granted ability could define both power and toughness.** The card table
  refused granted abilities that define power alone, but accepted the variant
  that defines both values. The layer reader requires an ability from the card's
  own face for those amounts. The table now rejects both variants, and
  `a_granted_ability_cannot_define_power_and_toughness` checks that it rejects a
  card definition with that grant.

- **Querying zone membership for merged components panicked.** The zone query
  indexed the owner's zone table with `Zone::Merged`, which is an internal
  location for a component of a permanent. The query now returns an empty set.
  `merged_components_have_no_zone_membership` covers the query, and the
  exhaustive zone match requires new locations to choose how membership works.

- **A permanent cast for impending kept its creature types while it was an
  enchantment.** The layer code removed the Creature card type without checking
  which subtypes the remaining card types could have. Both layer paths now
  filter subtypes after removing a card type, as they do when setting the card
  types. `impending_counters_and_type_changes_apply_in_layer_four` checks that
  the creature subtype goes away and comes back, and that the enchantment
  subtype stays.

- **Worldgorger Dragon exiled its controller's permanents in slot order.**
  `linked::exile_instruction` emitted a zone change for each permanent. It
  visited the set by slot number, which changed which land the player saw leave
  first when the same position used different slot numbers. Linked exile now
  follows battlefield order. The three-numbering scenario
  `linked_exile_reports_permanents_in_battlefield_order` checks the actual
  events. Making `State::in_candidate_order` kernel-private also prevents a
  rules function from using this traversal for a batch of mutations.

- **Some batches inherited slot order at another visible step.** Spell removal
  reported stack positions in slot order, and top-or-bottom effects asked about
  cards in slot order. These paths now use stack order and game order. The same
  traversal guard applies to them.

- **Payment substitution could treat a restricted mana source as spare.** The
  payability check ruled out unrestricted mana sources before choosing which
  objects could pay generic mana in their place. A restricted-only source
  counted as spare even when it could make colored mana for that spell. Which
  candidates were excluded from the mana check then depended on slot order.
  `Funds::sources_for` now includes the sources whose restrictions accept the
  spell, and the substitute check needs only the number of spare objects. The
  restricted-mana fixture checks both an eligible spell and an unrestricted
  payment.

- **Mutating over a face-down creature left the merged permanent unknown to the
  opponent.** The nightly fuzz panicked with "a public card unknown": a player
  cast Gemrazer for its mutate cost over a creature that Abhorrent Oculus had
  manifested, and put Gemrazer on top. The merged permanent stays the object in
  the face-down card's slot (CR 731.2c), and a copy effect gives it Gemrazer's
  face-up values. Knowledge is tracked per slot, though, and only the controller
  knew that slot, so the face-up Gemrazer on the battlefield was hidden from its
  opponent. Revealing the slot alone would have been wrong in the other
  direction: the manifested card underneath stays a face-down component, known
  only to its controller, until it leaves the battlefield (CR 731.2e, CR 708.9).
  Fixed: `State::merge` records who knew the face-down card in a new memo,
  `Memo::FaceDownUnder`, and then reveals the slot to every player.
  `State::knows_card_really_is` answers who knows the card behind it, the AI's
  dealt worlds (`Observation::determinize`) deal that card at random for a
  player who doesn't know it, and the session's view draws it face down with no
  name for that player. A Gemrazer scenario over a manifested card and tests in
  `vellum_cards` (`knowledge.rs`) and `vellum_session` (`object_states.rs`) hold
  it. Prevention: a slot can now carry two identities with different audiences,
  the permanent and the card behind it. Any reader of the card behind a slot
  (`State::really`, `State::card_really_is`) on behalf of a player must ask
  `knows_card_really_is`, not `knows`. No type enforces this yet, but the
  invariant check and the determinization tests catch the first misuse in a
  scenario.

- **Delve could exile the cards an escape cost needed.** The nightly fuzz
  panicked with "enough cards to pay the cost" in `casting::parts::choices`:
  Gurmag Angler, cast with the escape that Underworld Breach grants, reached the
  step that asks for escape's "exile three other cards from your graveyard" with
  an empty graveyard. A spell's delve exiles its cards while the mana is paid,
  before the spell's other cost parts, and both the legality check
  (`casting::delve::delve_pays`) and the delve step (`pay_substitutes`) let
  delve take every card in the graveyard. `spell_payable` counted the same cards
  again for escape, so a spell was offered whose total cost could not be paid
  (CR 601.2h). Fixed: `delve_most` caps delve at the graveyard's cards less
  those the spell's other graveyard parts take, in both places. Two Underworld
  Breach scenarios hold it. Prevention: when two parts of one cost draw on the
  same pool, the legality check must count the pool once for both. The fuzz
  caught this class, and no type can express a shared pool cheaply.

- **An additional cost and escape could count the same graveyard cards.** After
  the delve fix above, the nightly fuzz still panicked with "enough cards to pay
  the cost" in `casting::parts::choices`: Abhorrent Oculus, whose additional
  cost exiles six cards from its caster's graveyard, was offered with the escape
  that Underworld Breach grants, which exiles three other cards, though the
  graveyard held fewer than nine. `casting::parts::spell_payable` asked
  `payable` about each part alone, so each saw enough cards. The delve fix had
  counted the pool once only for delve against the other parts, not for two
  counted parts against each other. Fixed: `parts_share_enough` checks every set
  of the parts that take a number of objects from one zone against the objects
  any of them accepts (Hall's condition, exact for any filters). Two Underworld
  Breach scenarios hold it. Prevention: the same as the delve entry; the
  shared-pool check now covers every counted part of a spell's cost, and the
  fuzz's shrink test (`fuzz_games_keep_the_invariants`) found the case.

- **A prompt's lookahead could misread a paused resolution's answers.** The
  nightly's session fuzz (`session_games_keep_the_script_checks`) panicked with
  "an answer among the objects" in `choices::pick_about` while the session
  played a prompt's answers ahead on a copy of the game, to see which answer
  leaves more cards castable (`prompt::ahead`). `ahead::forced` switches the
  copy to forced stops, under which every question is asked, even one with a
  single answer. A paused resolution resumes by running its body again with the
  answers so far recorded in order, and under smart stops a question with one
  answer is answered silently and never recorded. Asked on the copy, such a
  question took the next question's recorded answer, here an index out of its
  range. Fixed: `forced` leaves the stops alone while a resolution or a step's
  actions are paused. A session test
  (`a_paused_resolution_keeps_its_stops_on_a_forced_copy`) holds it. Prevention:
  the record's meaning depends on the stops it was made under, and no type ties
  the two together yet; the session fuzz catches a misreading.

- **A spell's life payment ignored "your life total can't change".** Under
  Teferi's Protection or Platinum Emperion, a player was offered Force of Will
  for its alternative cost, and casting it exiled the blue card and paid no
  life, though no life can be paid while a player's life total can't change (CR
  119.8). An activated ability's life cost was already refused. Whether a
  spell's cost could be paid was decided by `casting::parts::spell_payable`,
  which asked the kernel's `State::can_pay_life`. That function only compared
  the amount with the life total, but its comment said every rule asked it. The
  check that also reads the rule change is `vellum_rules::game::life::can_pay`.
  Found by an adversarial review of the keystone cards. Fixed: `spell_payable`
  asks `life::can_pay`, and the kernel function is renamed
  `State::has_life_to_pay`, with a comment saying that it is only half the
  question. A Platinum Emperion scenario holds Force of Will under it.
  Prevention: when the kernel can answer only part of a rules question, its
  function should be named for that part, so that a caller can't mistake it for
  the whole answer. No check can stop the next such pair. Here the rename makes
  the mistake visible at the call site.

- **Painter's Servant entering with another permanent at once panicked.** When
  Worldgorger Dragon left and returned Painter's Servant together with another
  permanent that has a static ability, the engine panicked with "the layers read
  the amounts of a part that has some". Before asking a player to order the
  timestamps of permanents that entered together (CR 613.7m),
  `layers::together::parts` lists each static ability's parts. It resolved them
  with `LayerChange::resolve`, which cannot read "the chosen color", and took
  every part it left unresolved for a power or toughness amount to be read as
  the layer applies. The layers themselves resolve parts with
  `layers::elsewhere::resolve`, which reads the chosen color from the permanent.
  `parts` now uses `elsewhere::resolve` too, and a Worldgorger Dragon scenario
  returns Painter's Servant and Glorious Anthem together. Found by `just fuzz`.
  Prevention: `LayerChange::resolve` now takes the chosen color as an input, so
  every caller (the layers, the order of permanents entering together, and the
  kernel's reach into other zones) turns a part into a change with the one
  function, and `None` means only an amount read as the layer applies.
  `layers::elsewhere::resolve` is gone.

- **A merged permanent lost the replacement abilities and object rule changes of
  the cards under it.** Gemrazer cast for its mutate cost over Hullbreacher made
  no Treasure when an opponent drew an extra card, and over Bloodghast the
  merged creature could still block, though a mutated permanent has every
  ability of each card that represents it (CR 702.140e). `replacement::statics`
  dropped every ability other than `ObjectAbility::Own`, the per-permanent "may
  replace" tests read only the top face's mask, and the object rule change
  readers in `continuous/rule_change.rs` read only the top face's rules
  (`Definition::rules`), because each kept an `AbilityIx` on the permanent's own
  face as an ability's identity. Fixed: a replacement's source
  (`Source::Ability`, `Key::Ability`, `DrawReplacement::index`, `Sink::applied`)
  and a rule change's maker (`maker_of`) are named by `ObjectAbility`,
  `replacement::may_replace` and `continuous::rule_change::object_rules` add the
  faces under a merged permanent (`State::merged_faces_now`), and
  `static_condition_holds` reads a merged ability's condition as its own card's.
  Prevention: an ability's identity is `ObjectAbility`, never an `AbilityIx`; a
  reader that narrows it to `Own` with a `let ... else` should say in a comment
  which other kinds the card table refuses.

- **A merged permanent lost the activated, mana and static abilities of the
  cards under it.** Gemrazer cast for its mutate cost over Drudge Skeletons
  could not regenerate, over Gold Myr could not tap for {W}, and over Lord of
  Atlantis gave other Merfolk nothing, though a mutated permanent has every
  ability of each card that represents it (CR 702.140e). Only keywords and
  triggered abilities were read from the cards under it: `State::abilities`, the
  layers and the mana solver each read the top face's abilities directly. Fixed:
  `State::abilities` yields `ObjectAbility::Merged(place, index)` for each
  ability of a card under the permanent, activation and the mana solver take
  them, and the layers list their static abilities, masks and player rule
  changes (`continuous/layers/merged.rs`). Static replacement abilities and
  object rule changes from under a merged permanent are still not read: those
  readers name an ability by its index on the permanent's own face. Prevention:
  every reader of an object's abilities goes through `State::abilities`; a
  reader that walks a face itself, or keeps an `AbilityIx` as an ability's
  identity, misses each new place abilities come from.

- **Phasing out a permanent that entered this turn could panic.** The tracker
  check looked for the permanent in the battlefield zone set, which omits
  phased-out permanents even though they stay in the same zone (CR 702.26d).
  Fixed: the check includes phased-out permanents, and a regression test
  verifies that both turn trackers survive phasing out and in. Prevention:
  validate object lifetime against zone membership that includes phased-out
  permanents. Use the gameplay zone set when a rule needs to ignore them.

- **Reading the hidden picks of a long resolution in the `Large` layout panicked
  with a shift overflow.** `Resolving::hidden_picks` tested bit `i` of the
  32-bit `hidden` mask for every entry `i` of the answer record, and
  `State::record_answer` set bit `record.len()` for a hidden pick. A `Small`
  record holds at most 32 answers, but a `Large` record grows, so a resolution
  past 32 answers (the promotion test's) overflowed the shift as soon as a
  session view read its hidden picks, with or without any hidden pick in it.
  Fixed in the change that first read them from every view: the read looks at
  the first 32 entries only, and a hidden pick past them is refused as a full
  record is (commit 83aaebfc added the mask). Prevention: a bit mask indexed by
  a list position must be sized by the list's capacity in every layout, or
  stored in the list itself (a flag beside each entry), so that a `Large` list
  cannot outgrow it.

- **A save with a copy replayed a different attack once its cards were in other
  slots.** A Phantasmal Image copying Grizzly Bears and a real Grizzly Bears,
  both able to attack, were named alike in a save: an answer names an object by
  its name by the rules, "Grizzly Bears" for both. Attackers are asked one
  creature at a time, in slot order, so under the "other slot numbers"
  perturbation the recorded attack went to the other creature, and replay
  rebuilt the game from the turn's start. Two such objects were interchangeable
  before copies existed: the same card in the same state. Fixed: since save
  version 13 an object names the card it really is (`Obj::card`) and its copy
  exceptions (`Obj::excepts`), a spell copy on the stack is named as a token,
  and alike candidates on the stack are told apart by their places on it.
  Prevention: two objects a save names alike must do alike in every rule; a new
  characteristic a copy can carry goes into `Obj` in the change that adds it,
  and a save test with that card replays with `Game::replay_exactly` under each
  perturbation, since `Game::from_replay` hides a divergence by rebuilding.

- **A copy lost the subtype its copy exception added once a text change changed
  a land type word on it.** A token copy that is "an Illusion in addition to its
  other types", whose "Forest" a text change made "Island", was an Island Dryad
  and no longer an Illusion. Layer 3's `layers::text::type_line` rebuilt the
  permanent's subtypes from the copied face read through its words, overwriting
  the layer 1 subtypes that held the exception's addition (CR 707.9b). No card
  of the pool reached it, since Phantasmal Image sacrifices itself when Mind
  Bend or Crystal Spray targets it; the group 4 Warden found it in review.
  Fixed: `Copiable::with_excepted_subtypes` adds the exceptions over the
  subtypes read through the words. Prevention: a later layer step changes the
  value an earlier step computed rather than recomputing it from a narrower
  source, or the two share one function, so a part one of them adds cannot be
  forgotten.

- An Aura stayed on the battlefield attached to an object its enchant ability no
  longer allowed, and an Aura that became a creature stayed attached. The
  state-based action for Auras (CR 704.5m) asked only whether the enchanted
  permanent had protection from the Aura, because the only Aura then in the pool
  enchanted "creature or Vehicle" and made its creature a Vehicle. An Aura put
  onto the battlefield other than as a resolving Aura spell entered attached to
  nothing and died, where CR 303.4f lets its controller choose what it enchants.
  Found and fixed while adding Animate Dead, whose enchant ability changes on
  the battlefield: `attach::may_enchant` asks every enchant ability the Aura has
  now (CR 702.5c) and CR 303.4d, the state-based action and the attach
  instruction both ask it, and `replacement::enchants` makes the CR 303.4f
  choice. Prevention: a rule with a general condition ("an illegal object") is
  written in general and not narrowed to the cards of the day; a doc comment
  that says "the one implemented card does X, so" marks code to revisit when a
  second card arrives.

- **Storm copied nothing once its spell was countered.** With Brain Freeze or
  Tendrils of Agony on the stack, countering the spell in response to its storm
  trigger left the trigger with nothing to copy, though the rules copy it from
  its last known information (CR 113.7a, 608.2h). `actions::copy::instruction`
  copied only spells still on the stack, because the stack entry holds the
  targets, X and costs paid a copy takes, and `State::take_off_stack` dropped
  the entry. Fixed: `take_off_stack` keeps the entry and copiable values of a
  spell that an ability of its own still names (`State::departed_spell`), in
  games whose cards copy their own spells, and the copy reads it. Prevention: an
  effect that reads its source names, in its vocabulary entry, what it does when
  the source has left its zone, and each such entry gets a scenario that removes
  the source first.

- **A delve spell that needed restricted mana could not be cast.** With a Cavern
  of Souls that chose Zombie as the only land and six cards in the graveyard,
  Gurmag Angler was not offered: the six cards pay {6} and only the Cavern's
  colored mana can pay {B}. The legality check tries restricted mana and delve
  as two separate fallbacks (`casting::legal::pays_otherwise`), and the delve
  fallback (`casting::delve::delve_pays`) asked for a payment for no spell
  (`mana::Paying::NOTHING`), which restricted mana never pays. The casting
  machine itself passed the spell (`Paying::entry`), so only the check was
  wrong. Nothing caught it because the reference payability check
  (`reference.rs`) only checked payments for no spell, and no scenario combined
  delve with restricted mana. Fixed: `delve_pays` takes the face and pays for
  the spell (`Paying::casting`), and the reference now also checks each card in
  hand as a spell, counting the restricted mana it accepts. Prevention: a
  function that answers "can this spell be paid for" takes the spell, never a
  default `Paying`; a check of a new kind of payment adds the reference's
  version of it in the same change.

- A copy of an instant or sorcery that had resolved stayed in the stack zone
  with no stack entry, and a copy of a creature spell never reached the
  battlefield. Copies of spells are objects in the shared token pool marked as
  tokens, and `event::move_batch` skipped every token outside the battlefield,
  which CR 111.8 says can't change zones. Found and fixed in the change that
  added copies (Fork, storm). A token on the stack is a copy of a spell, which
  moves as a spell does: `move_batch` now lets it leave the stack, and the
  state-based check ends it in any zone but the stack (CR 704.5e). Prevention: a
  rule written for one kind of object ("a token") names in a comment the zones
  it was written for, and a new kind of object that shares the representation
  gets a test of each zone change it makes (`tests/spell_copies.rs`).

- A landwalk keyword that a static ability grants ignored text changes of the
  permanent with the ability. Lord of Atlantis whose "Island" Mind Bend changed
  to "Swamp" still gave other Merfolk islandwalk instead of swampwalk.
  `LayerChange::resolve` read the color words and subtypes of a modification
  through the source's `Words`, but passed `Modification::AddKeywords` through
  unchanged: landwalk keywords are plain bits in `Keywords`, not a word type, so
  the compiler did not ask for a reading. The layers read a permanent's own
  landwalk through its words, which is why the gap went unseen. Found and fixed
  in the change that added Lord of Atlantis: `resolve` reads granted keywords
  through `Words::landwalk`. Prevention: hold a landwalk's land type as a
  private word type, as filters hold subtypes, so that reading it without the
  source's words does not compile.

- Tarmogoyf in a graveyard, hand or library read as 0/1, its printed values,
  where CR 604.3 says its characteristic-defining ability works in every zone;
  Adeline, Resplendent Cathar off the battlefield had power 0. `State::power`
  and `State::toughness` answered an object off the battlefield with its
  copiable values, because only the rules could evaluate the ability's amount
  and the kernel cannot call the rules. A filter such as "power 2 or less" over
  cards in a graveyard would have accepted a large Tarmogoyf. Fixed by
  evaluating, in the kernel (`vellum_kernel::defined`), the amounts the card
  table admits in a characteristic-defining ability, behind one test of
  `Capability::DefinesPt`. Prevention: a kernel query that answers "elsewhere"
  with a fallback names in its doc comment which rules the fallback ignores, so
  a reader sees the gap; a card whose ability defines a characteristic gets a
  scenario that reads it off the battlefield (`Assertion::PtIn`,
  `Assertion::Colors`).

- An ability activated before any text change was in force read its source's
  text as it was when the ability resolved, not as it was when the ability went
  on the stack. Circle of Protection: Red's ability, with Mind Bend changing
  "red" to "white" on the Circle in response, offered white sources. A stack
  entry noted its source's words only while some text change was in force, and
  the value an entry starts with meant "read the source's words now", which was
  right only for a mana ability that never goes on the stack. Found and fixed in
  the change that added text changes: an entry starts as printed, and the
  resolution of a mana ability says "read now" itself. Prevention: the default
  of a field that records what was true at a moment is what a game without the
  mechanism records (here "as printed"), never "look it up later".

- An instruction that deals damage counted the damage it proposed as dealt, so a
  follow-up that reads "the damage dealt this way" (`Amount::ThatMany`,
  `Condition::Did`) would have seen 3 damage when a prevention shield let only 1
  through. `damage::deal` applied the replacement and prevention effects but
  returned nothing, and `damage::instruction` added the amount it had asked for.
  No card of the pool reads the outcome of damage yet, so no game was affected.
  Fixed by having `deal` return the damage it dealt and summing that. Found in
  review (commit c00e2222 introduced the damage proposal). Prevention: a
  function that applies replacement effects to a proposal returns what actually
  happened, and its callers report that, never the proposal.

- Jace, Wielder of Mysteries' +1 aimed at its controller milled Life from the
  Loam, and the draw that followed in the same resolution was not offered dredge
  3\. `replacement::may_ask`, read as a resolution or a step's turn-based actions
  begin, held only while a dredge card already sat in a graveyard. A run that
  began with it false ran on the committed state, which cannot pause, so the
  dredge choice it met later took its first candidate, declining. Fixed by
  making `may_ask` hold in every game that has a dredge card
  (`Capability::Dredge`), wherever the card is. Prevention: whether a run can
  pause is decided from what the run could reach, not from the state as it
  begins; a cheap test of the start state is only sound when no step of the run
  can change its answer.

- A dredge offered for the draw step's draw was first asked over the upkeep: the
  end of the upkeep and the whole draw step ran on a copy, and a pause discarded
  the copy, so the committed state was still in the upkeep while the question,
  replayed for the viewer, showed the draw step. The app would have shown a
  decision in a step that had never been shown to begin. A session test that
  plays fuzz decks found it before it landed. Fixed by beginning the step on the
  state itself and running only its turn-based actions on the copy
  (`Pending::StepActions`). Prevention: a run that can pause starts at the
  latest point that is the same for every answer, so the committed state shows
  everything the question is asked after; the session tests' check that each
  step is seen as it begins holds any new pause to that.

- A card manifested while a "nontoken creatures that weren't cast are exiled
  instead" replacement applied went to exile, but the opponent was made to
  forget it, so a card in a public zone was hidden from them and the engine's
  knowledge invariant failed. `actions::manifest::manifest` moved the card and
  then always made the players who had not seen it forget it, assuming it was
  now a face-down permanent; a replacement can put it anywhere. A fuzz game with
  Containment Priest and Abhorrent Oculus found it. Prevention: code that runs
  after a move reads where the object ended up (its zone and face) rather than
  where it asked to send it, since every move goes through the replacement
  pipeline.

- The test of whether the order of permanents entering the battlefield together
  could change the layer results (CR 613.7m, `layers::order_may_matter`) read
  what a static ability's filter reads only for a set "each X", not "each other
  X", so Opalescence's effect read no card types there while the dependency test
  (CR 613.8) said it read them. No game with the implemented cards showed it,
  because a dependency orders such effects before timestamps do. Found in
  review: the two tests had each written out what finding a static ability's
  existence and set reads. Prevention: one function, `apply::existence_reads`,
  answers it for both; a fact two tests need is computed in one place.

- A replacement of an opponent's draws ("If an opponent would draw a card, you
  win the game instead") would have made the drawing player win. What happens
  instead of a draw names players such as "you", and `drawing::draw` read them
  for the player drawing, which was right only while a draw replacement could
  replace nothing but its own controller's draws. Widening `Replaced::Draw` to
  name whose draws it replaces broke that unstated assumption; a unit test for
  the new case found it before it landed. Prevention: `replacement::draw`
  returns the replacement's controller beside what happens instead, so the
  reader of those players has the right player in hand and no other to choose. A
  function that reads `Players` should take the player they are read for from
  the source of the ability, never from the event it is about.

- Five card definitions did less than their Oracle text said, and every check
  passed. Thieving Skydiver stole an Equipment without attaching it to itself
  ([CR 701.3a](https://yawgatog.com/resources/magic-rules/#R7013a)): its comment
  said "No Equipment is among the cards", though Kaldra Compleat was in a
  decklist. Damn's creatures could have regenerated
  ([CR 701.19c](https://yawgatog.com/resources/magic-rules/#R70119c)), which
  nothing showed because no card regenerates yet. Currency Converter would have
  exiled a discarded card that a replacement effect had already sent to exile,
  because its definition said "that card", not "that card from your graveyard".
  Elite Spellbinder said "cast" for "play", and Subtlety's text rendered
  differently; those two behaved correctly. The XMage and Forge oracles only
  compare the two engines inside the scenarios the card's author wrote, and an
  author who skipped a clause also wrote no scenario that reached it. Found by
  the Oracle text diff (`just card render`) the day it landed. Prevention: the
  `card-text` check fails CI on any difference between a card's rendered text
  and its Oracle text that `data/card-text-allowlist.json` doesn't pin as
  wording or as a partial escalation, so a left-out clause can't land quietly.
  The test `every_mutant_of_a_card_is_killed_by_its_scenarios` changes each part
  of a card's effect data to a neighbouring value and fails when none of the
  card's scenarios tells the change from the card, so a clause can't be written
  and left untested; generated scenarios start from witnesses, positions such as
  a creature with a regeneration shield, under which a field of an entry
  matters. When a scenario needs a card nobody has implemented, implement one,
  even one in no deck: Leonin Scimitar exists so that the Skydiver's attach is
  tested in all three engines.

- A continuous effect on a locked-in set was applied to only some of its
  members, or to none, once the set was large (CR 611.2c, 613.7). The layers
  listed one entry for each permanent an effect changed, in a list of 192, and
  threw away the push that did not fit: three +1/+1 effects on 120 creatures
  left them 3/3 and 4/4 where each should be 5/5, with no stall into `Large`.
  The comment beside the push argued the list could not fill, which was true
  until an effect could change more than one object. Found by the milestone 4
  audit (by-w8gv.8.1) before any card made such a set; fixed in by-w8gv.8.3,
  where an effect is one entry whatever it changes and a full list stalls the
  game. Prevention: never bind a fallible push to `_`. A list whose bound is
  argued takes `Queue::push_bounded`, which checks the argument in debug builds,
  so the scenarios and `just fuzz` trip on a wrong one; any other propagates
  `Full`. The `discarded-push` check keeps `let _ = ....push(` out of the
  kernel, the rules and the cards.

- A continuous effect on a permanent past the 256th on the battlefield changed
  another permanent instead (CR 613.1). The layers kept an effect's battlefield
  position in a `u8` and narrowed it with `as`, and `Large` holds more
  permanents than a byte numbers: +3/+3 on the permanent at position 300 went to
  the one at position 44. Triggers that count attackers or created tokens
  narrowed the count the same way, so 300 attackers read as 44. Found by the
  milestone 4 audit (by-w8gv.8.1); fixed in by-w8gv.8.3. Prevention: a position
  or a count that grows with the layout has the layout's index type
  (`L::Index`), never a byte, and is converted with `index` or `try_from`, which
  cannot narrow in silence. A count that must fit a byte saturates and says so.
  `as` is for an enum's discriminant or a number a constant bounds.

- Two objects of one card were offered as one candidate when they differed only
  in what another record of the state said of them: a permanent that exiled a
  card until it leaves and its twin that exiled none
  ([CR 610.3](https://yawgatog.com/resources/magic-rules/#R6103): "Some one-shot
  effects cause an object to change zones 'until' a specified event occurs"), a
  permanent with a card exiled with it (CR 607.2a), a creature wearing an
  attachment that changes none of its layer results, a creature that a triggered
  ability on the stack, waiting or delayed will act on without targeting it, and
  two spells of one card on the stack with different targets. So a player
  bouncing one of two Portable Holes could not choose which, though one returns
  a card and the other does not, and one countering either of two removal spells
  was not asked which creature to save. `State::signature` compares what the
  state holds about an object itself; what holds a reference to it was a list
  the engine kept by hand (`cast::referenced`, `combat::related`: stack targets,
  the sources of abilities, combat), which each new reference had to be added to
  and four were not. Two waiting triggers of twins were compared by signature
  alone, with no list at all. Found by the audit after milestone 4
  (by-w8gv.8.1), the spells while fixing it; as old as each reference. The
  kernel now answers `State::named` beside the fields it reads, each store says
  which slots its own entries name (`Store::names`), and the engine's lists are
  gone. Prevention: one query, in the crate that owns the fields, for "what
  refers to this object"; a store cannot be written without answering it, and
  the Memos store's invariant holds a new kind of memo that names a slot to it.
  A field outside the stores that names a slot is still held to it by the
  query's rustdoc alone; renaming two slots through the `Relayout` walk and
  comparing the states would hold every field without a list, and was not built
  (by-w8gv.8.2 says why).

- Two objects of one card were offered as one candidate while different
  continuous effects were on them, whenever the effects came to the same layer
  results today: a creature with +1/+1 until end of turn and its twin with +1/+1
  for good, or a member of an effect's locked-in set and a creature the same
  size without it. `State::signature` compared a permanent's layer results,
  which say what its effects make of it now and not for how long, so the player
  could not choose between two objects that lead to different games
  (architecture §7.2). The rules kept a separate list of the objects an effect
  that shows nowhere is on (a permission to cast, a spell's terms) to cover the
  rest. Found by the review of the stores (by-w8gv.7.11); as old as continuous
  effects. The signature now compares the effects on each object (`EffectsOn`),
  behind the bit test it already paid, and the list is gone. Prevention: what
  makes two objects interchangeable is everything the state holds about them, so
  a store answers "what do you hold about this object" once, for the signature,
  and a test of a new store shows two objects that differ only in it are told
  apart.

- The lands one effect untapped came untapped in slot order
  (`EffectCtx::untap_up_to_lands`, Teferi, Hero of Dominaria's +1 and Time
  Spiral, walked the chosen set in candidate order), so the order of the untap
  events, which the UI animates and a "becomes untapped" trigger would follow,
  depended on slot numbers. The effect untaps them together
  ([CR 701.26b](https://yawgatog.com/resources/magic-rules/#R70126b): "To untap
  a permanent, rotate it back to the upright position from a sideways
  position"), so they now go in battlefield order (`State::in_game_order`).
  Found by the audit of every walk of a set (by-w8gv.5.6); no scenario caught
  it, because the three slot numberings compare positions, which are the same
  whichever land untaps first, and the one scenario untapped two Plains.
  Prevention: a set whose members an effect acts on one by one goes through
  `in_game_order`; and a test of an order that only events show watches the
  events under every numbering (`vellum_scenario::watch_with`), with cards that
  differ.

- Three reads answered one rules question differently, depending on who asked: a
  filter's mana value left out a spell's X where the interpreter's counted it
  ([CR 202.3e](https://yawgatog.com/resources/magic-rules/#R2023e): "X is
  treated as the number chosen for it while the object is on the stack"); a
  token that was 1/1 by a copy's exception read as its card's size once it left
  the battlefield (CR 707.9b); and last-known information of a face-down
  permanent named its hidden card, which a copy made from it would have been (CR
  707.2, 708.2). No card of the pool reached any of them. Found moving the reads
  into `vellum_kernel::query`. Prevention: one query per rules question, named
  for its rule, with the definition index private to the kernel, so a second
  answer cannot be written beside the first.

- Declared attackers tapped in slot order (`combat::finish_attack` walked the
  attackers' `Bitboard`), so the order of the tap events, which the UI animates
  and a "becomes tapped" trigger would follow, depended on slot numbers. The
  taps are simultaneous under
  [CR 508.1f](https://yawgatog.com/resources/magic-rules/#R5081f): "The active
  player taps the chosen creatures." They now go in battlefield order. Found by
  running Teferi, Time Raveler's scenarios with the decks' slots renumbered.
  Prevention: every card's scenarios now run under three slot numberings
  (`every_card_has_scenarios_and_they_pass`) and must trace the same; never let
  a `Bitboard`'s iteration order reach an event.

- Casting Abhorrent Oculus exiled graveyard cards before activating the mana
  abilities used to pay for it. This violated
  [CR 601.2g](https://yawgatog.com/resources/magic-rules/#R6012g): "Mana
  abilities must be activated before costs are paid." The freedom to order
  ordinary payments under
  [CR 601.2h](https://yawgatog.com/resources/magic-rules/#R6012h) applies to
  spending mana and exiling cards, not to activating mana abilities. The
  casting-order fix activates mana abilities and spends the mana before opening
  the exile-cost choice. Prevention: model mana production separately from cost
  payment, and test event order across automatic and manual payment, including
  sacrificed mana sources and cancellation. A visually late mana animation can
  expose an engine sequencing violation, not just a UI defect.

- Moving mana payment before exile selection changed the order of saved cast
  decisions. A historical explicit exile choice followed by a mana plan could no
  longer replay. Version 7 reorders completed costs with their undo boundaries;
  an interrupted cast without a payment choice resumes at that choice with
  unfinished exile picks restored. Prevention: test historical complete and
  partial cost sequences, alongside migration idempotence and current-save
  reloads, when changing decision order. Exact replay also counts a resumed
  checkpoint only once when the new log repeats its opening board.

- Exile costs counted a Treasure sacrificed for mana as a graveyard card while
  the cast was still pending. Moving mana payment before the exile chooser
  exposed the extra candidate and could let a token pay a card cost. Tokens are
  not cards (CR 111.6), even before state-based actions remove them. Prevention:
  check card identity when listing candidates and building the
  `Cards<Graveyard>` passed to the payment function. Its compile-fail doctest
  rejects a token's slot set. The Oculus Treasure scenario covers the interval
  between payment and state-based actions.

- A slot could reuse its first incarnation after 65,536 zone moves, library
  rebinds or token removals, so a stale reference could name the current object.
  Each increment now checks for exhaustion and stalls the game at the capacity
  limit. A kernel test exercises the last valid incarnation and checks that the
  original reference stays stale.

- A paused resolution's runs disagreed on what was known: each pause kept in the
  committed state what its run had shown, and the next run started from that, so
  a card shown after one question was known before it. When Thirst for
  Discovery's first discard went to the graveyard, the opponent knew that
  Plains, and the next run merged it with the Plains they had already seen; the
  first discard then had other candidates, its recorded index named another
  Plains, and the second discard's index was out of range (a panic in a live
  game). Prevention: answers recorded by index are only as stable as the
  candidates they index, so every run of a paused body must start from the same
  state (`Resolving::knowledge` holds what was known as it began); a test that
  pauses over copies known to different players holds it. Rules knowledge and
  chance's "first time anyone learns it" then differ inside a run, so the sink
  carries what earlier runs revealed and chance counts each once; the frozen
  corpus caught the double reveals.

- More slot-order ties, found by replaying 68 saves under another seed: a
  floating effect named its source by slot, so once the source was shuffled into
  a library and its slot rebound, `State::off_board` (and the grant source the
  layers read) named whatever card the slot then held; combat damage left over
  after a division went to the chosen or remaining blockers in slot order;
  `collapse` merged a copy in hand the opponent had seen with one they hadn't,
  so which one was played, and what they still knew, followed slots; and a
  save's object description lacked the owner, so of two Mana Crypts one player
  controlled, a replay targeted the one in the lowest slot. Prevention: an
  effect keeps its source's card, not its slot (CR 113.7a); order by battlefield
  order, never by slot; a candidate signature and a save's description must
  cover everything that can make two choices lead to different games (owner, who
  knows it); the ignored sweep in `vellum_session/tests/chance.rs` replays 68
  games under another seed.

- Choices the engine and session make for a player depended on slot numbers,
  which the deck deal and every shuffle choose at random: mana sources of one
  rank sorted by lowest slot (`mana::Sources::of`), a class's members tapped in
  slot order, the human's look-ahead met hand costs in slot order before its
  bounded search gave up, and an answer inside a paused resolution was described
  in the committed position, where `collapse`'s lowest-slot pick among
  interchangeable cards could be the copy just drawn (still in the library
  there) or the one already in hand. So the same game dealt by another seed
  tapped other lands, and a save replayed under another seed went elsewhere.
  Found by replaying saves under another seed. Prevention: never let a slot
  number, or a list built in slot order, break a tie: order by card, then by
  battlefield order; test every behavior that must not depend on randomness by
  replaying under another seed.

- Knowledge of hidden cards is kept per slot, so a card a player saw in the
  opponent's hand (fatesealed, then drawn) stayed known after the opponent
  brainstormed, though nothing shows which hand cards went back on the library
  (CR 400.2, 402.3); the UI kept showing it face up in their hand.
  `zone::move_to_place` now makes the other player forget the moved card and the
  whole hand when a card goes from a hand to a library. Prevention: treat every
  move between hidden zones as a question of what each viewer can still tell
  apart, in the one zone-move chokepoint, and test knowledge after each such
  move, not just after reveals.

- Decisions collapsed an activated ability's source with an interchangeable twin
  (`engine::collapse`, which keeps only the objects `cast::referenced` names
  apart), so with two Strip Mines the target decision offered one, and taking it
  aimed the ability at its own source, sacrificed as its cost, rather than the
  twin (CR 601.2c, 601.2h, 602.2b). Found by a generated oracle scenario, where
  XMage destroyed the twin. Prevention: derive "interchangeable" from everything
  a pending object refers to, the stack entries' sources as much as their
  targets, in one place both the stack and collapse read; generated scenarios
  check name-equal candidates against the oracles.

- The battlefield's cached trigger listeners (`State::listening`, found by the
  layer recompute) counted face-down permanents by their hidden card, so masking
  or determinizing that identity for a viewer left the cache describing cards no
  longer there while the layer results stayed clean. A face-down permanent has
  no abilities (CR 708.2a), so no trigger was lost, but the cache was wrong; its
  debug assertion caught it in the expert's combat simulation. Prevention: cache
  only what the layer results themselves depend on, so any change that leaves
  them clean leaves the cache right too, and check every cache against a fresh
  computation in debug builds.

- After a mulligan the engine asked for the cards to put on the bottom before
  the keep decision, so a player chose what to bottom from a hand they might
  then shuffle away, and "keep" described a bottom already done (CR 103.5).
  Prevention: derive the bottom count from the keep itself (`start::keep`), the
  one place a hand becomes the opening hand, so no other step can create it.

- The payment solver ignored Treasures, so under auto and greedy payment a
  spell, ability or "unless pays" cost payable only with one was not offered;
  the Treasure was instead offered as five standalone activations at every
  priority, to float mana first (CR 111.10a, 605.3a, 601.2g). Prevention: feed
  every mana ability into one source list the solver, the prefilter and manual
  payment all read, marking a source's cost (sacrifice, life) as an attribute of
  the plan rather than keeping a second, parallel path for the abilities that
  cost more than {T}.

- Taking back an unpaid cast (`vellum_session`'s `Game::cancel`) judged "still
  casting" by `Pending::Casting`, which the engine also uses to choose a
  triggered ability's targets once a cast is complete (CR 603.3d), so a cast
  trigger's target prompt would have offered to rewind a paid spell. Found in
  review. Prevention: give a trigger's targeting its own pending variant, or a
  query such as "a cast awaits payment", so no caller has to know the flag.

- A token copying a face-down permanent still held the original's hidden card,
  masked only by knowledge, so `Observation::determinize`, which redeals unknown
  deck slots alone, handed it to the searching agent unchanged, and every
  face-down rule needed a token exemption (CR 707.2, 708.2). Prevention: a copy
  is a token of its copiable values, never of a hidden card; the face-down copy
  is a token of the public synthetic card `FACE_DOWN_COPY`, so no hidden
  identity exists outside the deck slots that determinization redeals.

- Fractured Identity's copy of a face-down permanent kept the original's card
  and face down, so the copy's controller knew the hidden card, could turn the
  copy face up for that card's cost, and both players saw it as the copy left
  (CR 708.2, 701.40b, 708.9). Prevention: treat "the card behind a permanent" as
  its own query that tokens answer with none, rather than reading `card` and
  `face` directly wherever a face-down rule applies.

- A token copy of a transformed double-faced permanent (Fractured Identity on
  Jace, Telepath Unbound) took its front face's mana value, as the original
  does, where CR 712.6d makes a copy of a back face 0, so mana value filters
  such as Portable Hole's misjudged it. Found in review of b2d02dd. Prevention:
  derive a characteristic from one function of the object's copiable values
  (card, face up, token), not from the face alone, so each new way of creating
  an object meets every rule keyed on how it was made.

- A token copy of Currency Converter (from Fractured Identity) exiled cards
  "with" itself, then left the battlefield and ceased to exist.
  `zone::cease_to_exist` reset the slot without unlinking those cards, so they
  named an empty slot, which the next token to take it would have inherited (CR
  607.2a, 400.7). Prevention: route every change of a slot's object through one
  function that clears the links into it, rather than repeating the clean-up at
  each site; the fuzz invariant on links found it once a token could carry a
  linked ability.

- Winds of Abandon counted each exiled creature for its controller but, when a
  replacement kept one from exile, took the correction from its owner's count,
  so a stolen creature could cost the wrong player a basic. Prevention: split
  the objects by the player that matters once, before they move, and derive
  every count from that one split rather than recomputing who it was.

- Saves still depended on slot numbers and candidate order, found by the save
  format's perturbation tests: a batch of objects moved in slot order, so cards
  put into a graveyard together (a wrath, combat deaths, a mill) lay in an order
  the seed chose, and Abhorrent Oculus's exile cost, which counts from the
  bottom of the graveyard, offered other cards; mana sources of one class (an
  Island and Sink into Stupor's land face) sorted by the card in their lowest
  slot, so the payment tapped other lands; and an answer named a permanent too
  loosely to tell a token copy from its card, a summoning-sick creature from
  another, or an attacker of a planeswalker from one of the player, nor which of
  a permanent's two triggers it ordered. Prevention: no engine ordering may come
  from a `Bitboard`'s iteration where the order outlives the call; key it on
  something the rules see (battlefield order, library order, name). Run the
  perturbation tests over freshly frozen saves after any change to how answers
  are described.

- A triggered ability with no targets went on the stack (CR 603.3) without
  emitting the stack announcement. If it resolved before the next view, the UI
  could show its effect without animating the ability from its source.
  Prevention: finish putting abilities on the stack through a shared
  announcement path, regardless of whether they ask for targets.

- The effect interpreter counted a target twice when an instruction set out to
  move it and could not, as when "exile target ... until this leaves the
  battlefield" resolves after its source has left (CR 610.3b): the target was
  marked moved before the move, so a later "its power" or "its mana value" added
  the last known value to the one it still had. Prevention: do not keep a flag
  for what the state already says. Whether an object moved is whether its
  reference is still current, so the register now only says that its last known
  information was noted.

- "Their controllers", said of what an instruction had just moved
  (`ControllerOf(Objects::Those)`), named each card's owner: the interpreter
  read the controller of a card where it now was, a graveyard or exile, where a
  card has none (CR 108.4a), though it kept who controlled each as it left for
  counting them (CR 608.2h). A permanent controlled by another player than its
  owner charged the wrong player. No card said it yet. Beside it, "if it was a
  [filter]" of a target the effect had moved was held only by a debug assertion,
  so a release build answered no. Prevention: one rule for what a moved object
  was. Each expression that needs last known information either reads a register
  the interpreter keeps, or the definition check refuses it as the card compiles
  (`Malformed::LastKnown`); a comment promising a value is no guard, and neither
  is an assertion a release build drops.

- A counted cost's cards (Abhorrent Oculus exiling six from a graveyard) and the
  cards of a put-back (Brainstorm) each moved as its own event, one per pick,
  though CR 601.2h pays a cost whole and CR 401.4 puts the cards in the library
  at the same time. Scripts read simultaneity from the engine's groups, so they
  showed one beat per card. The move came where the pick was answered, and a
  group cannot stay open across a decision. Prevention: when the rules do one
  thing to cards chosen one at a time, keep the picks (`Casting::chosen`, or a
  set in the resolution as `dig` does) and move the cards in one batch after the
  last; never move a card where its pick is answered.

- A permanent that had lost all its abilities in a `Small` game was widened into
  `Large` with only its first sixteen abilities lost: "all lost" is every bit of
  the layout's mask (`AbilityMask::ALL`), and widening copied the bits, so a
  `u16` of ones became a `u64` with sixteen. The widened game differed from one
  played wide all along (`a_widened_game_plays_on_as_the_small_one`), and a face
  of more than sixteen abilities would have kept the rest. Found and fixed in
  the change that added the mask. Prevention: a value that means "everything" is
  relayouted as that meaning (`widen_mask` maps `ALL` to `ALL`), never as its
  bits; a flag or an enum for "all" would make the copy impossible to get wrong.

- A static ability whose permanent lost it to another effect of the same layer
  still applied. The recompute asked whether each permanent still had its
  ability at the head of the layer, before any of the layer's effects applied,
  so Urborg, Tomb of Yawgmoth entering after Blood Moon still made every land a
  Swamp, and a creature's own layer 6 ability still applied under a "creatures
  lose all abilities" with an earlier timestamp. CR 613.8a makes such an effect
  depend on the one that removes its ability, and CR 613.8b applies it after;
  with no dependencies the head-of-layer check was the closest approximation.
  Found and fixed in the change that added dependencies: the existence of a
  static ability is asked as its effect comes up, after the effects it depends
  on. Prevention: a fact that an effect of the same layer can change is read
  where the effect applies, never cached at the layer's head; each effect's
  declared reads and writes (`LayerChange::writes`, `dependency::reads`) say
  which facts those are.

- A static ability that reads whether a permanent is tapped went stale when the
  permanent tapped. Builder's Blessing ("untapped creatures you control get
  +0/+2") kept its bonus on a creature that had tapped to attack, because
  `State::set_tapped` never marked the layer results stale, and the layers read
  `Filter::Tapped`. The test of the filter marked the results stale by hand
  (`forget_derived`), so it passed. Found by the card's scenario, which the
  layer reference check failed ("layer results differ from a fresh recompute").
  Fixed in the change that added the card: `Inputs::TAPPED` says that a
  permanent on the battlefield asks, and `set_tapped` marks the results stale
  only then. Prevention: every field a filter or condition can read has an
  `Inputs` bit and a mutator that checks it, and a test of such a read changes
  the field through the mutator the rules use, never an arranger that marks the
  results stale itself.

- **Choosing a creature type as a permanent entered allocated on the heap.** The
  allocation test (`vellum_search/tests/allocations.rs`), which plays random
  games from fuzz decks, counted four allocations once Cavern of Souls joined
  the card pool: it was the first card to choose a creature type as it enters.
  Two places added for chosen values allocated: `ChosenValue::candidates` boxed
  the iterator of each kind (`Box<dyn Iterator>`), and `Sink::chosen`, the
  values a batch of entering permanents chose, was a `Vec`. No test reached
  either with a card that chooses a creature type, so the allocation-free hot
  path (§18) silently broke. Fixed: the candidates chain one iterator of each
  kind, all but one empty, and `Sink::chosen` is a fixed queue of four, `Full`
  past it. Prevention: a new kind of choice gets a card in the fuzz pool in the
  change that adds it, so the allocation test plays it; and lists on the event
  sink are fixed-capacity queues, as the kernel's other lists are.

- **A copy of a spell that resolved before the next view was never put on the
  stack in the script.** `vellum_cli script-check` failed every Fork and Brain
  Freeze moment: the copy's effects named it as their cause, but no step put it
  on the stack. The script builder takes the record of an object moving to a
  zone from the view, or from the table before it. A copy has no card, so once
  it has ceased to exist neither one has a record of it, and the builder left
  out its arrival on the stack and, with that, its departure. Fixed: the session
  records each copy's record and stack item from the engine's stack arrival
  (`Heard::copies`), and the builder uses it when no view has the copy.
  Prevention: any object that can come and go within one view (copies, tokens)
  needs a record from the event that makes it, not from the view after it; the
  script checks catch the gap only when a spec moment plays it, so a new kind of
  object gets a spec moment in the change that adds it.

- **Fork's copy stayed red when a text change made Fork's "red" read "blue".**
  Crystal Spray on Fork, changing "red" to "blue", should make Fork's copy blue,
  since "except that the copy is red" is a color word of Fork's text (CR 612.1,
  CR 707.9b). Vellum made it red: `CopyChange::Colors` held a plain `Colors`,
  and a copy's exceptions are read lazily from the card, so nothing read them
  through the copier's text changes. Fixed: `CopyChange::Colors` holds
  `ColorWords`, which can only be read through an object's `Words`, and the
  copiers make copies with `Copiable::with_addition_read`, which records the
  colors as the copier's words read them when they differ from the printed ones.
  Prevention: every value in the card vocabulary that a card's text names as a
  color word or subtype is a word type from `vellum_card::words`, so a reader
  that skips the text changes does not compile.

- **Thespian's Stage copying itself stalled the game after a few turns.** Each
  time Thespian's Stage became a copy of itself (or two Stages copied each
  other), its copiable values gained its copy exception, "except it has this
  ability", once more. The list of exceptions holds three in the `Small` layout
  and eight in `Large`, so a few activations moved the game to `Large` and the
  ninth ended it `Stalled(Capacity)`, on a line any rollout or fuzzer can play
  for {2} a turn. Fixed: `Copiable::with_addition_read` does not add an
  exception the values already carry when carrying it twice would change
  nothing. A repeated `Has` is collapsed only for an ability whose instances
  can't be told apart (activated and mana abilities, CR 113.2c), and a repeated
  value-setting exception only when it is the last one (CR 707.9b). Prevention:
  any list that grows each time a repeatable action resolves needs a test that
  repeats the action past the list's capacity; the fuzzer reaches such lines
  only by chance.

- **A static ability that changes a rule for players did nothing until its kind
  was listed twice.** Platinum Emperion's "Your life total can't change" let
  Lightning Bolt lower its controller's life, while the same change made by
  Teferi's Protection's resolved effect worked. The layers collect a static
  ability's rule change for players only when the card table's set of such
  changes holds it, and `RuleChanges::of_players` built that set from a
  hand-written list of three kinds, separate from `RuleKind::of_players`, which
  already named the new `RuleKind::Player`. Found by the card's scenarios and
  fixed in the change that added the kind: `RuleChanges::number` now adds each
  change whose kind `RuleKind::of_players` names to the set, so the two can't
  disagree. Prevention: derive a set from the one predicate that defines it,
  never from a second list of variants.

- **A turn-start checkpoint with a merged permanent claimed to be complete.** A
  checkpoint records each permanent by its own card, and `State::off_board` says
  what a rebuild from it would lose. A mutated permanent's other cards (CR
  731.2) sit in `Zone::Merged`, which no checkpoint lists, but `off_board` did
  not mention them, so the save offered a board that could not be rebuilt with
  Gemrazer's card under its creature: the rebuild lost the card or failed on the
  library's count. Fixed: `off_board` reports a battlefield permanent with a
  non-empty pile, as it already reported a phased-out one. Prevention: a new
  zone or a new store entry that outlasts a turn needs a line in `off_board` or
  in the checkpoint; a check that every scenario's turn-start checkpoint either
  rebuilds to the same board or says why not would find the next one.

- **Ignite's build repair cleared the binary that failed to link, not the
  damaged library it linked.** In a landing tree, the Vellum 3D product failed
  five times in twelve hours, and tip verification held `master` back for over
  two hours: the binary `record` failed to link for `.llvm.<n>` symbols that
  `libvellum_inspect-<hash>.rlib` referenced but no longer held, because that
  library held objects from two compiles. The build manager clears and rebuilds
  a crate whose failure looks like damage to the tree's build, but it read the
  crates only from Cargo's `could not compile` lines, which name the binary.
  Each repair rebuilt `record` and failed again in about a second. Fixed:
  `compile_failure` in `ignite_daemon`'s `build/repair.rs` also names each crate
  whose library the linker reports an object of, and the repair clears those
  too. Seeding a new tree from another tree's build did not cause the damage
  (only ticket trees are seeded, and this was a landing tree), but it copied the
  damaged library to the ticket tree it seeded. Prevention: the guard is the
  test `a_link_failure_in_a_dependency_clears_the_dependency`; a repair that
  reads a failure's output should be tested against a real output, not one
  written for the test.

- **The gate reused a pytest pass after the data file the test reads changed.**
  A landing that taught Vellum 3D's `Style` to draw box shadows also edited
  `data/vellum3d/match/supported.json`, which lists the style shapes Vellum 3D
  can express. Its gate took 19 seconds because every pytest check was a cache
  hit, and tip verification then failed four tests in `test_vellum3d_match.py`
  and `test_vellum3d_match_styles.py`, which held `master` back for over an
  hour. A pytest check's input hash covered the test's file, the modules it
  imports and its conftest files, but `vellum_tools.vellum3d.match.support`
  opens `supported.json` at run time, which no import names. Fixed:
  `data/pytest-reads.json` records the tracked files each module reads at run
  time, and the adapter adds a module's entries to the inputs of every test that
  imports it. Prevention: the guard is the pytest plugin
  `vellum_tools.ignite.pytest_reads`, which the adapter loads for every pytest
  check. Its audit hook sees every file a test's code opens and fails the test
  when the record does not list the file for the module that opened it. The same
  gap remains for check families whose run-time reads happen in a subprocess
  (node, a browser, a Rust binary), which a Python audit hook cannot see. The
  first run with the record found two more stale passes of the same kind:
  `test_ignite_rest.py` reads `ignite/checks/rest.toml` and `test_changes.py`
  reads `data/efficiency-changes.json`, and changes to those files had broken
  both tests without the gate noticing.

- **The UI checks could reuse a pass after a data file they read changed.** An
  audit of every check family's declared inputs, made after the gate reused a
  pytest pass whose data file had changed, found three UI families in
  `ignite/checks/ui.toml` with the same gap. `ui-types` runs `tsc -b`, which
  follows `src/stage/timing.ts` and `src/table/commands.ts` into
  `data/ui-conventions.json` and `data/table-commands.json`, but the family
  listed only `ui/` files. `ui-unit` gave each test's check the data paths named
  in the test's own source, so the 17 stage tests and four table tests that
  reach those JSON files through `src/` modules did not declare them.
  `ui-format` runs prettier, which honors the root `.editorconfig`, outside
  `ui/**`. Fixed: `ui-types` and `ui-format` list those files, and
  `ui/scripts/test-inputs.mjs` follows each unit test's relative imports
  transitively and lists every file it reaches outside `ui/`. Prevention: the
  import walk keeps `ui-unit` right as tests and modules change, and its test,
  `ui/scripts/test-inputs.test.mjs`, checks that a stage test declares
  `data/ui-conventions.json`. No guard sees what `tsc` or prettier read, since
  they run as subprocesses that a Python audit hook cannot watch, so their
  inputs stay a hand-kept list.

- **The search dealt any card into a face-down creature cast through Illusionary
  Mask.** An opponent's face-down permanent that Illusionary Mask cast must be a
  creature card, which every player knows, but the determinization the hidden
  search plays its worlds from (`Observation::determinize`) dealt it any card of
  the opponent's remaining deck, often a land or an instant. It also took the
  spell on the stack for a morph and looked for a card with a morph ability.
  Fixed: `observation.rs` reads what the way a card was cast face down shows of
  it (`FaceDownEvidence`): a card that remembers it turns face up as it is used
  is dealt from the creature cards, and a morph from the cards with morph.
  Prevention: `vellum_session/tests/face_down.rs` deals the opponent's view of a
  Mask-cast creature on the stack and on the battlefield and holds every deal to
  a creature card. No type ties a face-down cast to its evidence, so a new way
  of casting face down must add its own case.

- **The greedy agent activated Illusionary Mask for X = 0 until the turn ran
  out.** With its lands tapped, the rollout policy scored the Mask's activation
  like any other, and with no mana for X the activation asks no question, so the
  agent activated it again at every priority and the game stalled on the
  per-turn decision limit. Fixed: the policy does not activate an ability with
  {X} in its cost while it has no untapped mana source to spare beyond the rest
  of the cost. Prevention: `vellum_search/tests/all/card_shapes.rs` plays the
  game that stalled, and every agent plays a game of each card-shape keystone
  family in `ignite check`.

- **Tarmogoyf counted only the left half of a split card in a graveyard.** A
  split card has each card type of either half in every zone but the stack (CR
  709.4c), so an instant // sorcery split card in a graveyard counts as two
  types. `State::card_types_in_graveyards` read the face that is up from the
  object's definition (`State::definition`), which for a split card is its left
  half alone, and so counted one. Fixed: in a game with a split card it reads
  the card's copiable values (`State::copiable`), which combine both halves off
  the stack. Prevention: `vellum_kernel/tests/queries.rs` holds the count of a
  split card with an instant half and a sorcery half to two. No type stops a
  reader from taking one face's characteristics directly; the review of the card
  shapes found this one by searching for readers of `definition(..).face(..)`.

- **Controller queries and `defined_pt` read `Seat::P0` for cards in a shared
  library or graveyard.** A card in a shared library or graveyard has no owner
  (`!State::has_owner(slot)`) and stores `Seat::P0` as a placeholder in `owner`
  and `base_controller`. `Players::ControllerOf`, `Run::remember`,
  `Scene::controller`, `Scene::known`, and `State::defined_pt` read
  `State::controller(slot)` without checking `State::has_owner(slot)`, so
  `Seat::P1` resolving an effect on a card in or moved from a shared zone saw
  `Seat::P0` as its controller, and a characteristic-defining ability counting
  "creatures you control" off the battlefield counted `Seat::P0`'s creatures.
  Also, `Run::you()` ignored `Registers::that_player` inside
  `Effect::ForEachPlayer`, so instructions taking cards from a shared zone
  credited the spell's controller instead of `that_player`. Fixed: `Scene` and
  `Run` check `State::has_owner(slot)` and fall back to `taker()`
  (`that_player`, else `you()`), instructions that take cards from a shared zone
  use `Run::taker()`, and `State::defined_pt` treats an ownerless card's "you"
  counts as zero. Prevention: `vellum_cards/tests/shared_zones.rs` covers
  `Players::ControllerOf` before and after a move from a shared zone,
  `Effect::ForEachPlayer` taking from a shared zone, and `State::defined_pt` in
  a shared graveyard and library. `Object::owner` now returns `Option<Seat>`,
  `None` for a card in a shared zone that no player has claimed, so every reader
  of an owner must say what "its owner" means for such a card.
  `State::base_controller_at` takes a battlefield position, where every object
  has a controller. Its compile-fail doctest rejects a library card's slot.
  `State::controller_or_owner` returns `None` for an unclaimed shared card,
  which the kernel's power query, effect resolution and off-battlefield triggers
  handle according to their rules. The trigger matcher constructs each
  off-battlefield ability with the player it is checking as its controller.
  `Observation::controller_or_owner` exposes the same query to the rollout
  policy. When scoring a target in a shared zone, the policy can treat the card
  as belonging to either side. `vellum_kernel/tests/queries.rs` checks that the
  observation reports `Seat::P1` after a claim and no player again on return to
  the shared graveyard. `State::controller` (and `Observation::controller`,
  which calls it) panics in debug builds when asked about an object off the
  battlefield with no owner, so a caller that can reach an unclaimed shared card
  must use `State::controller_or_owner` and say what it wants instead. Every
  shared-deck game in the debug test suite now checks this. Adding the assertion
  found one such caller: the save format's object description,
  `vellum_session::save::Obj::of`, which now records player 0 explicitly as it
  always had.

- **`without_floating` panicked on a source that can sacrifice itself for
  mana.** `vellum_session::game::playing::without_floating` asserts that every
  candidate after the first `Opt::Mana` is also an `Opt::Mana`. A source with
  both a `{T}` and a `{T}`-and-sacrifice mana ability (Svyelunite Temple) lists
  its sacrifice as an `Opt::Activate` after its `Opt::Mana`, so recording any
  spec moment of the Temple panicked with "mana activations come last". Fixed:
  the assertion accepts `Opt::Activate` there, and the function drops every
  candidate from the first `Opt::Mana` on. Prevention: the `svyelunite-temple`
  spec moments (`just client spec svyelunite-temple`) now play the Temple's
  scenarios through this function from both seats. No type states the list's
  order.

- **`State::words_by` panicked on a popped stack entry after `captured_words`
  cleared.** When an ability whose source had an active text change finished
  resolving and emptied the stack, `State::settle_captured_words` cleared
  `captured_words` while a text-changing effect remained active on the table.
  Building the resolving stack view in `vellum_session` then passed that popped
  `StackEntry` to `State::words_by`, which indexed `captured_words` out of
  bounds. Fixed: `State::words_by` uses `.get(...)` on `captured_words` and
  falls back to the source object's current changed words when the captured
  entry is no longer present. Prevention: `vellum_session`'s
  `undo::each_undo_in_a_shared_game_takes_back_one_answer_and_replays` builds
  resolving views after a text-changed Dandân trigger empties the stack.

- **An outlet's mana made a cost payable in payments that cannot activate an
  outlet.** An outlet is a mana ability whose cost sacrifices or taps another
  permanent the player chooses (Krark-Clan Ironworks). `Funds::pays_for` and
  `mana::payable` count what outlets could add, but only the casting steps and a
  cost paid during a resolution offer an outlet. Paying to attack under a cost
  such as Propaganda's, turning a face-down permanent face up, and paying an
  Azorius Signet's price at priority pay only from plans of plain sources, or by
  hand. So a second attacker, a face-up cost or a Signet whose cost only an
  outlet could pay was offered, and then its payment had no plan: a debug build
  panicked on "an attack offered is paid for", and a release build asked a
  decision with no options. Fixed: those three use `Funds::pays_without_outlets`
  and `mana::payable_without_outlets`, which skip the outlet search. Prevention:
  the engine test `an_outlet_does_not_pay_a_cost_to_attack`. No type ties a
  payability check to the payment that follows it, so a new kind of payment must
  still choose between the two checks.

- **Surveil, optional discard, and library search stalled when a dynamic amount
  reached 256.** Each instruction converted its `Amount` through
  `Scene::byte_amount`, which returns `Full` above 255 in both `Small` and
  `Large` before checking how many cards exist in the eligible zone. On a full
  256-card zone in `Large`, `Prompt` counters, `choices::pick_up_to`,
  `library::top`, `scry::order_on_top`, and `Event::Surveil`/`Event::Scry` were
  also narrowed to `u8`. Fixed: those instructions read the non-negative count
  through `Scene::count_amount` (`u32`) and bound it by the eligible zone,
  `Prompt::count` and `Prompt::most` widened to `u16` (keeping `Decision<Small>`
  at 312 bytes by storing `FilterIx` in `NonZeroU8`), and `Event::Surveil` and
  `Event::Scry` use `L::Count`. Prevention: `Large`-layout unit tests in
  `vellum_rules::tests::{surveil,discard,search}` resolve dynamic amounts of 256
  on both two-card zones and full 256-card zones and check the resulting events
  and subsequent instructions. The interpreter's direct static comparison also
  keeps the full zone count. The test
  `a_static_rule_does_not_treat_a_hand_of_256_cards_as_empty` checks the
  resulting loyalty permission. The class is also watched by the `crowded` tests
  in `vellum_search` (`tests/all/crowded.rs`), which play large-layout games
  that start with more than 255 permanents, so a fixed limit of the small layout
  that any of their cards reaches in the large layout stalls them.

- **One upkeep pass filed 811 regression tickets.** At 03:31 UTC on 2026-12-02,
  minutes after the hub took up a new upkeep step, `ignite-upkeep` filed one P1
  regression ticket for every switched-off regression check. Each ticket counted
  as holding `master` back, and the pool would have handed them all out. The hub
  already grouped regressions onto at most three open tickets, but only inside
  its regression filer (`upkeep::regressions::file`). The new step built its own
  creates and called `batch::apply_automatic_in` once per check, and its tests
  switched off only a few checks. The step was reverted in f4cfe646b.
  Prevention: the store refuses any automatic create labeled `regression` while
  three tickets hold open regressions, and any other automatic root ticket past
  20 in an hour (`ignite_store`'s `batch/automatic.rs`). While that hourly limit
  is reached, upkeep files one incident ticket for a person
  (`upkeep/filing_limit.rs`), added in 54cbf7315. The guard is the test
  `a_step_that_skips_the_regression_filer_gets_three_tickets_not_one_per_check`.

- **Living weapon under Doubling Season left no Equipment attached and two dead
  Germs.** A Batterskull scenario with Doubling Season on the battlefield showed
  no Germ left: the Equipment was not attached to either. Living weapon creates
  the Germs and then attaches to "those", and `actions::attach::instruction`
  attached only when the instruction named exactly one object to attach to, so
  with two Germs it did nothing and both died as 0/0 creatures. Batterskull's
  ruling says the Equipment becomes attached to one of them. Fixed: with several
  objects named, the attachment goes to the one in the lowest slot. Prevention:
  the Batterskull scenario "Batterskull under Doubling Season attaches to one of
  two Germs", which Forge also plays. No lint can state this class, since the
  instruction's object lists come from card data.

- **Ability- and player-targeting spells could not be cast while stacked tokens
  were on the battlefield.** With any stacked token (`multiplicity > 1`) on the
  battlefield, casting a spell like Stifle whose target requirement was already
  satisfied by stack abilities or players (`need == 0`) was refused. In
  `vellum_rules/src/casting/targets.rs::enough_candidates`, the `s.has_stacks()`
  branch looped over `objects` (empty for ability/player targets) and returned
  `false` instead of checking `need == 0` first. Fixed by returning `true`
  immediately when `need == 0` (original bug introduced in 82e47a26a).
  Prevention:
  `batched_triggers::stifling_one_copy_of_batched_trigger_leaves_count_minus_one`
  and
  `batched_triggers::one_million_prowess_monks_get_plus_one_once_and_stifle_splits_one`
  cast Stifle while stacked tokens are on the battlefield.

- **Scenario snapshots and assertions counted stacked tokens as one permanent.**
  In `State<Large>` scenarios (including generated oracle scenarios),
  `tokens::create` stacks identical tokens into one pool slot with
  `multiplicity > 1`, so `vellum_scenario`'s `snapshot.rs`, `assertion.rs`, and
  `Position.creatures` counted each slot as 1 instead of summing
  `s.multiplicity(slot)`. Fixed by summing `s.multiplicity(slot)` when counting
  permanents, tapped/attacking/face-down permanents, tapped mana sources, zone
  counts, creature counts, and `SnapshotRef` indices. Prevention:
  `snapshot::tests::stacked_tokens_count_by_multiplicity_in_snapshots_and_assertions`
  and `oracle:Generated/Generated+79/forge`.

- **A spell cap with any filter but "noncreature" capped the wrong spells.**
  `Governed::SpellCap { spells, limit }` reads as "at most `limit` `spells` each
  turn", but `prohibits_cast_at_x` in
  `vellum_rules/src/continuous/rule_change/cast_limit.rs` counted only all
  spells (`Filter::Any`) or, for every other filter, whether the player had cast
  a noncreature spell, and treated any limit above zero as one. A cap of one
  instant would have stopped an instant after a sorcery, and a cap of two
  noncreature spells would have stopped the second. Only Deafening Silence used
  the entry, and its shape is one the engine counts. Prevention: the card check
  refuses any other shape with `Malformed::SpellCap`
  (`check::tests::a_spell_cap_the_engine_cannot_count_is_refused`), so such a
  card fails to build and is escalated instead.

- **Saved games wrote number answers above 255 as 255.** `Act::number` in
  `vellum_session/src/save.rs` saturated every number answer except a counter
  payment to a byte, so a `Large` game's replicate count or X of 256 or more was
  saved as 255 and replayed only through the recorded index. It now writes the
  full number. No guard stops the class beyond review: a save names an answer
  through `Act`, and `Act::Number` already holds a `u64`.

- **Mana replacement outcomes remembered visited states in a `HashSet`.**
  `product_outcomes` in `vellum_rules/src/mana/changes.rs` used
  `std::collections::HashSet`, which the engine crates may not use because its
  hashing is randomly seeded. It now uses a list. The guard already exists:
  `banned::the_engine_crates_use_no_banned_types` failed on it.

- **Dungeon cards lost their generated scenarios.** `derive::walk` in
  `vellum_cards/src/derive/play.rs` kept a generated run only if one of the
  card's abilities was on the stack when a player was asked to act. A room
  ability that is alone on the stack resolves without giving anyone priority, so
  the walk of a venture never saw it, and Dungeon of the Mad Mage and Tomb of
  Annihilation (ventured into only by Acererak the Archlich) got no scenario.
  The walk now also counts a venture marker on one of the dungeon's rooms.
  Prevention: `derive::tests::generated_scenarios_pass_in_every_slot_order`
  fails for any non-meld card with no generated scenario.

- **A stack of phased-out tokens failed the invariant check.** In a four-seat
  Commander game of greedy agents, a player cast Teferi's Protection while
  controlling stacked Human tokens, and the next `check_stacks` in
  `vellum_kernel/src/invariants.rs` panicked with "a stacked token is not on the
  battlefield". A permanent that phases out keeps its zone but is no longer "on"
  the battlefield, and the check required both. The check now accepts a
  phased-out stack. Prevention:
  `multiplayer::a_four_seat_tournament_reports_wins_per_agent` in
  `vellum_cli/tests/all/multiplayer.rs` plays that game, since a rules test of
  phasing out a token stack needs the stack-creation setup of
  `stack_creation.rs`.

- **A token made by a modal spell's mode escaped the card table's token check.**
  `CardDef::creates` in `vellum_card/src/walk.rs` read only an ability's own
  effect, but a modal spell (Kozilek's Command, Warping Wail) keeps each mode's
  effect in its `Modal`. A modal card that forgot to list a mode's token in
  `tokens` passed `GameTable`'s check and then panicked with "a token missing
  from its card's tokens" when the mode resolved; the mutation test hit this
  with Eldrazi Scion and Spawn token mutants, whose maker still created the
  original token. `creates` and `gives` now read every mode through
  `Ability::data_effects`, and the mutation code swaps a token inside modes.
  Prevention: `walk::tests::what_a_card_creates_includes_what_its_modes_create`.

- **A face that taps for different amounts was cached as one plain amount.**
  `ManaFace::of` in `vellum_kernel/src/table.rs` took the amount of a face's
  last plain mana ability, so "{T}: Add {U}" beside "{T}: Add {U}{U}" was a
  plain source of {U}{U}, while the solver's read of the face found {U}, and a
  debug assertion in `vellum_rules/src/mana/sources/production.rs` fired. Such a
  face is now read ability by ability. Prevention:
  `table::tests::a_face_whose_plain_abilities_make_different_amounts_is_read`.

- **A copy of Thespian's Stage offered the same ability twice.** A Stage that
  became a copy of another Stage was offered the copied "{2}, {T}" ability and
  the one its copy exception gives, so the card's prompt showed two buttons
  named "Thespian's Stage: {2}, {T}" (the client's duplicate check failed on
  autoplay seeds 21 and 85 with `legacy-lands`). The two instances are one
  ability ([CR 113.2c](https://yawgatog.com/resources/magic-rules/#R1132c)), so
  `extra_activation_options` in `vellum_rules/src/casting/legal/activation.rs`
  now skips a grant that `Ability::repeats` an activated ability of the face.
  Prevention:
  `ability_choices::two_alike_activations_of_a_copied_stage_are_one_way`.

- **A phased-out Saga panicked the view builder.** In an autoplay game
  (`client-autoplay:21/legacy-lands/0`) pressing "Decline" while a Saga was
  phased out crashed with "derived characteristics of a permanent". The view
  builder in `vellum_session/src/protocol/build.rs` asked for the Saga's
  chapters of every permanent whose zone is the battlefield, but a phased-out
  permanent has no layer results, and `saga_chapters` reads its subtypes from
  them. The view now asks only for permanents that are phased in. Prevention:
  `object_states::a_phased_out_saga_still_has_a_view`.

- **Power Artifact didn't reduce a mana ability's cost while paying.** With
  Power Artifact on Celestial Prism, the Prism's "{2}, {T}: Add one mana of any
  color." still cost {2} whenever the payment solver found the mana for a spell,
  because the solver (`mana/priority.rs`, `mana/rich/terms.rs`,
  `mana/lookahead.rs`) and the reference payment read the printed
  `a.cost().mana`, while only casting's activation path applied the reductions
  of `continuous/ability_cost.rs`. Those reads now go through
  `ability_cost::reduced_mana`. Prevention: the mutation neighbour that toggles
  `AbilityCost::mana_abilities`, which the rules library's scenario "Power
  Artifact makes the enchanted artifact's mana ability cost less" kills.

- **Stomp's Oracle text rendered with a "choose any target" lead-in.** The
  lead-in `choose_unmentioned_target` (`render/joins.rs`) fired whenever a later
  instruction named the ability's first target, so Bonecrusher Giant's Stomp
  ("Damage can't be prevented this turn. Stomp deals 2 damage to any target.")
  rendered as "choose any target. ... deals 2 damage to it" and the `card-text`
  check failed. Only a later fight says "that creature", so the lead-in now
  fires only for a fight. Prevention: the `card-text` check compares every
  card's rendered text with its Oracle text, and covers Stomp, Kraul Harpooner
  and Subtlety.
