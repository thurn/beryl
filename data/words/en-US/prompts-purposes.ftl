### Prompt wording for the arranging, paying, declaring, choosing and dividing purposes.
###
### The rules at the top of prompts.ftl hold here. Each message is one purpose, with an attribute
### for each string it shows. `$source`, `$cost`, `$what` and `$count` are text or numbers the
### session fills in; `$picked` is the number picked, which the client adds when it formats.

# Arena: WCknTZNbraE 1:25:28.5, krskVfn2v5Q 20:20.5 ("Assign Damage", over "Drag creatures to
# pre-assign damage.").
prompt-combat-damage =
    .title = Assign Damage

# Arena: UrGalw_f35w 56:30.5, iRr-GeSF0lI 1:01:01.0, rjPyWNcNT_Y 17:34.0 ("Order Triggers", over
# "Drag triggers to choose resolution order").
prompt-trigger-order =
    .title = Order Triggers
    .subtitle = Drag triggers to choose resolution order

# Arena: IHPV6yRaFlk 19:58.0 ("Scry"), a library sorting screen.
prompt-scry =
    .title = Scry

# Arena: 3SEgIYXJgdQ 7:04.7, 2VW6ZzmS8U4 12:47.0 (Undercity Sewers and Raucous Theater),
# iRr-GeSF0lI 1:01:36.5 and jD7VqaT8VC8 16:49.0 (Consider).
prompt-surveil =
    .title = Surveil
    .subtitle = Drag cards to put them on the top of your library or into your graveyard.

# Composed: from "Drag cards to order them on top of your library." (yvNZVakbnrQ 22:50.5,
# 32:32.0): only an opponent's is in the recordings (pE4XSNi-nZc 27:18.0).
prompt-put-back =
    .bottom = Put cards on the bottom.
    .top =
        { $most ->
            [0] Put a card on top.
            [1] Put a card on top.
           *[other] Put { prompt-number-word } cards on top.
        }

# Composed: no recording shows an optional repeat. Built as an optional question is, with the
# answers named for what they do.
prompt-repeat =
    .title = Repeat?
    .yes = Repeat
    .no = Stop

# Composed: a fateseal is not in the recordings but as an opponent's (pE4XSNi-nZc 34:55.0). Its
# answers are a scry's piles.
prompt-fateseal =
    .title = Top of Library

# Arena: IHPV6yRaFlk 19:58.0, jD7VqaT8VC8 29:41.5 ("TOP"), a scry's pile.
prompt-answer-top = TOP

# Arena: IHPV6yRaFlk 19:58.0, jD7VqaT8VC8 29:41.5 ("BOTTOM"), a scry's pile.
prompt-answer-bottom = BOTTOM

# Composed: a scry's browser under the asker's name, with its piles ("Subtlety"); `.unnamed`
# where no name is known.
prompt-top-or-bottom =
    .title = { $source }
    .unnamed = Top or Bottom?

# Composed: no recording shows a player mutating their own creature. Built as the top-or-bottom
# choice is, under the mutating card's name.
prompt-mutate =
    .title = { $source }
    .unnamed = Over or Under?
    .yes = OVER
    .no = UNDER

# Arena: HZqIS7wFshc 9:03.5 ("Fabricate 1" over the two choices). Composed: `.yes` and `.no`, the
# counters and the Servo tokens, cut to the noun of each. `$most` is N.
prompt-fabricate =
    .title = Fabricate { $most }
    .yes =
        { $most ->
            [1] +1/+1 Counter
           *[other] +1/+1 Counters
        }
    .no =
        { $most ->
            [1] Servo
           *[other] Servos
        }

# Arena: RwKoGGUmw2k 23:00.5, gIhJjyoJ0_M 27:44.0 ("Explore", over "Drag the card to put it on
# top of your library or into your graveyard.", its piles "Library" and "Graveyard").
prompt-explore =
    .title = Explore
    .yes = Graveyard
    .no = Library

# Arena: G-0349Izc0U 12:04.5 ("Pay {1}.") and 0VsYGs88NXA 56:48.5, 3sEoP_s4DQE 25:15.0,
# SswBO8aOOgc 23:48.5 ("Pay {2}{U}."). Decline and Auto Pay are shown in both cases.
# Composed: `.yes`, and `.unnamed`, the title of a cost with no mana.
# Counter payment is composed: 3SEgIYXJgdQ 10:57.0 shows the opponent's ability.
# The optional mana payment is composed from the same buttons and the life payment's question.
# Composed: `.and-life`, mana and life paid together so that an effect does not happen, as
# "Ward—{2}, Pay 2 life." asks.
prompt-pay-cost =
    .title = Pay { $cost }.
    .and-life = Pay { $cost } and { $count } life?
    .unnamed = Pay { "{0}" }.
    .optional = Pay { $cost }?
    .yes = Pay { $cost }

# Arena: WCknTZNbraE 27:25.5, XYkigNjhINU 1:02:46.0 ("Pay 2 life?", over "Select whether to pay 2
# life or to enter the battlefield tapped."; "Pay 2 Life", "Enters Tapped").
prompt-pay-life =
    .title = Pay { $count } life?
    .yes = Pay { $count } Life
    .no = Enters Tapped

# Composed: life paid so that an effect does not happen, as cumulative upkeep or Sylvan Library
# asks: the land's question with Decline for its no, since nothing enters tapped. Where the no
# puts the card asked about on an end of its library, as Sylvan Library's does, the no says so
# as the land's "Enters Tapped" says what its no does (`.top`, `.bottom`).
prompt-unless-pays-life =
    .title = Pay { $count } life?
    .yes = Pay { $count } Life
    .top = Put on Top
    .bottom = Put on Bottom

# Arena: 0VsYGs88NXA 55:32.0, 3sEoP_s4DQE 25:01.0 ("Select a value for X.", its button "Pay" over
# the value). Mockingbird: _IBqPx0gcag 20:07.0.
prompt-x =
    .title = Select a value for X.
    .confirm = Pay

# Arena: Ho50lkx10Zc 14:48.0, 40:49.5 ("Choose amount of {E} to pay.", "Pay 0", "Pay 1",
# "Pay 2"). `$cost` is one counter of the kind paid. Composed: `.unnamed` omits the kind.
prompt-pay-any-counters =
    .title = Choose amount of { $cost } to pay.
    .unnamed = Choose amount to pay.
    .confirm = Pay { $count }

# Arena: g_Oit-lEcs4 10:46.0 ("Select Cost", over "Φ represents a cost of 2 life.", with "Done"
# and "Cancel": Dismember cast).
prompt-phyrexian-cost =
    .title = Select Cost
    .subtitle = Φ represents a cost of 2 life.

# Arena: yvNZVakbnrQ 54:31.0, sMpAJ0HKDdg 30:21.0, and WCknTZNbraE 46:39.5
# ("Choose options.", "Replicate 0").
prompt-replicate =
    .title = Choose options.
    .confirm = Replicate { $count }

# Composed: modelled on replicate's prompt above, because no recording shows a multikicker
# spell cast.
prompt-multikicker =
    .title = Choose options.
    .confirm = Multikicker { $count }

# Composed: the recordings' games begin with the choice made ("You Go First", 0VsYGs88NXA
# 16:58.0).
prompt-play-or-draw =
    .title = Play or draw?

# Composed: Arena asks nothing, "Mulligan" and "Keep 7" stand under who goes first (0VsYGs88NXA
# 16:58.0, UrGalw_f35w 16:04.5). The buttons are the decision's candidates.
prompt-mulligan =
    .title = Keep or mulligan?

# Arena: jD7VqaT8VC8 49:52.0, 50:00.5 ("Cast that card?", under "Select Card to Cast"; "Cast that
# card without paying its mana cost?", XYkigNjhINU 19:07.5, I3Te0m1bBFw 26:15.0). The subtitle is
# the asking card's "you may cast" sentence as a question where its text has one
# (_R14oAqrau4 30:05.0, TbrYIs2juCw 54:45.5). Composed: `.confirm`, as Arena casts by a click
# on the card.
prompt-cast-offer =
    .title = Select Card to Cast
    .subtitle = Cast that card?
    .confirm = Cast

# Arena: _R14oAqrau4 30:05.0, TbrYIs2juCw 54:45.5. The cast offer's subtitle when the asking
# card's text has a "you may cast" sentence: that sentence as a question, from the card's text.
prompt-cast-offer-question = { $question }

# Arena: SN9QFe2kM4Y 28:26.0, jD7VqaT8VC8 41:50.0 ("Select Card to Cast" over "Play the exiled
# card without paying its mana cost?", with Decline): the offer to play the card hideaway
# exiled.
prompt-play-offer =
    .title = Select Card to Cast
    .subtitle = Play the exiled card without paying its mana cost?

# Arena: 0VsYGs88NXA 18:50.0, 3sEoP_s4DQE 17:48.0, TbrYIs2juCw 55:26.45 ("Choose One", over
# "Click an option below to select it.").
prompt-act =
    .title = Choose One
    .subtitle = Click an option below to select it.

# Arena: UrGalw_f35w 45:18.5 ("Choose Color", under "Choose One"). Arena takes a color at a
# click.
prompt-color =
    .title = Choose Color

# Composed: the wheel has no words or submit button (tovCPHl-gOM 44:03.17, IHPV6yRaFlk 23:04.40);
# Creature Type, which no card asks yet, is composed on "Choose Color".
prompt-creature-type =
    .title = Choose Creature Type

# Arena: xc8o0M3H124 8:47.0 (Pithing Needle), 4NAmeM3Eoj4 17:27.0 (Disruptor Flute). A
# name of a kind ("a nonland card name") has the same heading.
prompt-card-name =
    .title = Choose a card name.
    .named = ({ $source }) Choose a card name.

# Composed: no recording shows a wish's choice from outside the game.
prompt-wish =
    .title = Choose a Card

# Composed: Arena reveals a companion before the game without asking.
prompt-companion =
    .title = Choose Companion

# Arena: FHDdnadkX70 4:51.5, Jid9FrYiQSs 23:25.0 ("Opening Hand Actions", "Submit"). Every action
# is picked as the prompt opens, and "Submit" alone answers with those still picked, none or all.
prompt-opening-hand =
    .title = Opening Hand Actions
    .subtitle = You will take all available opening hand actions unless you deselect them.
    .submit = Submit

# Composed: on "Choose Color".
prompt-replace-word =
    .title = Choose Word to Replace

# Composed: on "Choose Color".
prompt-new-word =
    .title = Choose New Word

# Arena: 3sEoP_s4DQE 28:32.5, bJQDi6NIrZA 21:42.5 ("Distribute damage among any number of target
# creatures.", rjPyWNcNT_Y 17:40.0 "...and/or planeswalkers."). Composed: `.unnamed`.
prompt-divide-damage =
    .title = Distribute damage among { $what }.
    .unnamed = Distribute damage.

# Composed: as `prompt-divide-damage`.
prompt-distribute-counters =
    .title = Distribute counters.

# Arena: 3sEoP_s4DQE 28:32.5, bJQDi6NIrZA 21:42.5 ("Submit", with no count): the button that
# confirms a division.
prompt-submit-alone = Submit

# Arena: UrGalw_f35w 57:11.5, RwKoGGUmw2k 23:07.5 ("Tap any number of other creatures you control
# with total power 3 or more.", with Cancel and Submit; Submit counts the selected creatures'
# total power, RwKoGGUmw2k 23:09.0). Auto Pay follows UI Conventions, "Paying with permanents".
prompt-crew =
    .title = Tap any number of other creatures you control with total power { $count } or more.

# Composed: a placeholder in the crew prompt's wording for station's cost, "Tap another untapped
# creature you control". A saddle cost uses `prompt-crew`, whose words are saddle's too.
prompt-station =
    .title = Tap another creature you control.

# Arena: 0VsYGs88NXA 20:46.0, SswBO8aOOgc 23:48.5 ("Auto Pay", under a cost being paid).
prompt-auto-pay = Auto Pay

# Composed: no waterbend is in the recordings (UI Conventions, "Paying with permanents").
prompt-waterbend =
    .title = Tap permanents to Waterbend

# Composed: as `prompt-waterbend`: the recordings show no convoke or improvise payment.
prompt-convoke =
    .title = Tap creatures to Convoke

# Composed: as `prompt-waterbend`.
prompt-improvise =
    .title = Tap artifacts to Improvise

# Arena: 5UHzpVvUkfI 47:31.0, y1U1ASq94mY 17:45.0 ("Delve", over "Each card you exile from your
# graveyard pays for {1}", with "Submit 0" and "Cancel").
prompt-delve =
    .title = Delve
    .subtitle = Each card you exile from your graveyard pays for { "{1}" }

# Arena: 0VsYGs88NXA 27:29.0, 3sEoP_s4DQE 23:41.5 ("Choose attackers.", with "No Attacks" and "All
# Attack"); 0VsYGs88NXA 27:29.5, 37:14.0, IEXcjBn3BXk 38:13.0 ("1 Attacker", "2 Attackers").
# Arena aims an attacker with an arrow and no words (SswBO8aOOgc 33:30.5); `.aim` is composed.
# client: picked
prompt-attack =
    .title = Choose attackers.
    .aim = Choose attack target
    .picked =
        { $picked ->
            [1] 1 Attacker
           *[other] { $picked } Attackers
        }
    .decline = No Attacks
    .auto = All Attack

# Arena: 0VsYGs88NXA 18:12.0, 5UHzpVvUkfI 1:01:22.0 ("Choose blockers.", with "No Blocks");
# 0VsYGs88NXA 18:13.0, 53:45.0, IEXcjBn3BXk 24:05.0 ("1 Blocker", "2 Blockers"). `.aim` is
# composed.
# client: picked
prompt-block =
    .title = Choose blockers.
    .aim = Choose what to block
    .picked =
        { $picked ->
            [1] 1 Blocker
           *[other] { $picked } Blockers
        }
    .decline = No Blocks

# Arena: 0VsYGs88NXA 20:46.0, 3sEoP_s4DQE 39:01.5 ("Cancel", under what a cast asks and under a
# browser of ways to use a card; 0VsYGs88NXA 18:50.0).
prompt-cancel = Cancel

# Arena: 0VsYGs88NXA 27:29.5, 3sEoP_s4DQE 26:21.0 ("Cancel Attacks", once a creature is
# declared).
prompt-cancel-attacks = Cancel Attacks

# Arena: 0VsYGs88NXA 18:13.0, 5UHzpVvUkfI 22:53.5 ("Cancel Blocks", once a creature is declared).
prompt-cancel-blocks = Cancel Blocks

# Arena: 0VsYGs88NXA 25:33.5 ("Target a creature."); I3Te0m1bBFw 32:12.0, IEXcjBn3BXk 38:17.5
# ("Choose any target.", of a mode that names none). Composed: the `.numbered` forms, which say
# which of the targets it is where the spell asks more than one; iRr-GeSF0lI 1:04:37.5 shows
# "(1 of 2)".
prompt-modal-target =
    .title = Target { $what }.
    .any = Choose any target.
    .numbered = Target { $what }. ({ $pick } of { $total })
    .any-numbered = Choose any target. ({ $pick } of { $total })

# Arena: TbrYIs2juCw 55:26.45 ("Level 2", printed on each option of the Class chooser).
prompt-class-level = Level { $level }
