### Prompt wording for the picks, looks, discards, "may" questions and the shared fragments.
###
### The rules at the top of prompts.ftl hold here. Each message is one purpose, with an attribute
### for each string it shows: `.title`, `.subtitle`, and where the purpose needs one, `.unnamed`,
### the title or subtitle used when no card filter or name is known to fill `$what` or `$name`.

# Composed: a number as rules text writes it, "one" to "ten", and digits above. Nested by the
# messages that name how many cards a prompt takes.
prompt-number-word =
    { $most ->
        [0] zero
        [1] one
        [2] two
        [3] three
        [4] four
        [5] five
        [6] six
        [7] seven
        [8] eight
        [9] nine
        [10] ten
       *[other] { $most }
    }

# Composed: where the card a question is about lies, said of a card not on the battlefield.
# The words begin with a space, which the quoted text keeps. A card on the battlefield has no
# such words, and the caller passes an empty text.
prompt-from-graveyard = { " from your graveyard" }
# Composed: as `prompt-from-graveyard`.
prompt-from-hand = { " from your hand" }
# Composed: as `prompt-from-graveyard`.
prompt-from-library = { " from your library" }
# Composed: as `prompt-from-graveyard`.
prompt-from-exile = { " from your exile" }
# Composed: as `prompt-from-graveyard`.
prompt-from-stack = { " from your stack" }

# Arena: 0VsYGs88NXA 18:50.0, 3sEoP_s4DQE 17:48.0 (an arranging browser);
# 4NAmeM3Eoj4 17:31.5 (the card-name catalog).
prompt-done = Done

# Arena: SswBO8aOOgc 42:37.0, pE4XSNi-nZc 34:00.5 ("Decline").
prompt-decline = Decline

# Arena: 3sEoP_s4DQE 17:44.0, 5UHzpVvUkfI 25:00.5 ("Take Action", the button of a "may").
prompt-take-action = Take Action

# Arena: 3SEgIYXJgdQ 44:52.0, tovCPHl-gOM 15:37.0 ("Choose One"... "Decline" keeps the
# target); the title is composed from "Target a creature." (0VsYGs88NXA 25:33.5, 30:48.0) and
# "Choose any target." (I3Te0m1bBFw 32:12.0). The named title can ask for one permanent
# (UrGalw_f35w 44:59.0, iRr-GeSF0lI 28:50.0) or several targets (3sEoP_s4DQE 28:30.0,
# TbrYIs2juCw 26:58.5, rjPyWNcNT_Y 17:37.5). Earthbend's land reads "Target a land you
# control." (IACoyoys7w8 6:43.5). `.unnamed` is composed. `.up-to-one` is a pick that may take
# no target, over "Submit 0" (Arena: FGsR_FGChOU 7:26.5, "Target up to one player.";
# IHPV6yRaFlk 35:30.0, "Target up to one nonland permanent you control."). "Up to that many
# target creatures" names its number in figures as `.title`'s `what` (Arena: SswBO8aOOgc
# 36:55.5, "Target up to 2 creatures.").
prompt-target =
    .title = Target { $what }.
    .unnamed = Choose a target.
    .up-to-one = Target up to one { $what }.

# Composed: as the target prompt's `.unnamed`.
prompt-retarget =
    .title = Choose a target.

# Arena: vh8OpGnYC1U 35:12.0 ("Choose a creature to be your Ring-bearer.", asked as the Ring
# tempts a player who controls one creature too).
prompt-ring-bearer =
    .title = Choose a creature to be your Ring-bearer.

# Arena: gIhJjyoJ0_M 25:26.5 ("Choose One", over "Choose options."); iRr-GeSF0lI 1:04:35.5
# ("Choose 3"). The line under a chooser that takes several is composed from the repeated
# chooser's "You may choose the same option more than once, N options remaining".
prompt-modes =
    .title =
        { $count ->
            [1] Choose One
           *[other] Choose { $count }
        }
    .single = Choose options.
    .remaining = { $most } options remaining
    .repeat = You may choose the same option more than once, { $most } options remaining

# Arena: iRr-GeSF0lI 24:13.0, 36:28.5 (the heading and instruction over a spree spell's modes).
prompt-spree =
    .title = Spree
    .subtitle = Choose one or more additional costs

# Composed: Tiered chooses one additional cost. Arena's Spree uses "Choose one or more
# additional costs" (iRr-GeSF0lI 24:13.0, 36:28.5).
prompt-tiered =
    .title = Tiered
    .subtitle = Choose one additional cost

# Composed: the recordings show no dungeon.
prompt-dungeon =
    .title = Choose a dungeon
# Composed: an option of `prompt-dungeon`, the dungeon's name and how many rooms its venture
# marker passes through to complete it.
prompt-dungeon-option =
    { $name } ({ $count ->
        [one] { $count } room
       *[other] { $count } rooms
    })
# Composed: as `prompt-dungeon-option`, for a dungeon whose paths differ in length.
prompt-dungeon-option-range = { $name } ({ $fewest }–{ $most } rooms)

# Composed: the recordings show no dungeon, so no venture into one of its rooms.
prompt-room =
    .title = Choose a room

# Composed: as the Phyrexian cost's "Select Cost", which of a cost's alternatives to pay.
prompt-cost-choice =
    .title = Select Cost
# Composed: an option of `prompt-cost-choice`, the alternative's cost as Oracle text writes it.
prompt-cost-choice-option = { $cost }

# Composed: the creature that gets a blight's -1/-1 counters.
prompt-blight =
    .title = Choose a creature to blight.

# Composed: the recordings show no learn. Its actions are a modal spell's modes, each cut to half
# the words of the action: reveal a Lesson card, discard a card to draw one, or do nothing.
prompt-learn =
    .title = Learn
    .lesson = Lesson
    .redraw = Discard, draw
    .nothing = Nothing

# Arena: 5UHzpVvUkfI 25:17.0, 3sEoP_s4DQE 27:04.5 ("Choose One"); I3Te0m1bBFw 29:36.5,
# SN9QFe2kM4Y 27:05.0 ("Choose Two"); 9-iWvWANENU 34:25.7, XYkigNjhINU 29:38.0,
# T83EnnSBzLA 8:58.1 ("Choose 3", "Choose 5").
prompt-choose =
    .title =
        { $most ->
            [1] Choose One
            [2] Choose Two
           *[other] Choose { $most }
        }

# Arena: RwKoGGUmw2k 32:13.5, bJQDi6NIrZA 31:03.5, 42:14.5, 61:07.5.
# The ability names the eligible exiled cards below Choose One.
prompt-choose-from-exile = ({ $source }) Choose { $what }.

# Arena: _IBqPx0gcag 20:12.0, 26:31.0 ("(Mockingbird) Select object to copy.").
# Composed: the same instruction when the entering card's name is unavailable.
prompt-enter-as-copy =
    .title = ({ $source }) Select object to copy.
    .unnamed = Select object to copy.

# Arena: GMOLhMTuijg 6:26.0 ("Discard up to one card?", with "Decline").
prompt-discard-up-to =
    .title =
        { $most ->
            [1] Discard up to one card?
           *[other] Discard up to { prompt-number-word } cards?
        }

# Arena: 3sEoP_s4DQE 39:01.5 ("Discard a card.", "Discard two cards."), 5UHzpVvUkfI 27:36.5
# ("Discard two cards.", the discard of Seasoned Cryomancer's enters ability). Composed:
# `.instead`, which folds Arena's two screens into one (UrGalw_f35w 21:13.5).
# Arena: bJQDi6NIrZA 23:29.0, 57:20.5 ("(Mox Diamond) Discard a land card?", over Decline and
# Submit 0): `.whether`, the question a card asks as it enters; `.whether-unnamed` is composed.
# Arena: _IBqPx0gcag 7:59.5 ("Discard a card. (If you discard a nonland card, put a +1/+1
# counter on the conniving creature.)", over Submit 0): `.connive`, connive's discard.
prompt-discard =
    .title =
        { $most ->
            [1] Discard a card.
           *[other] Discard { prompt-number-word } cards.
        }
    .instead = Discard a basic land card or { prompt-number-word } cards.
    .whether = ({ $source }) Discard { $what }?
    .whether-unnamed = Discard a card?
    .connive = Discard a card. (If you discard a nonland card, put a +1/+1 counter on the conniving creature.)

# Composed: no cleanup discard is recorded. Arena uses figures for calculated counts
# (WCknTZNbraE 24:09.0 "Discard 2 cards.", sMpAJ0HKDdg 36:38.5 "Discard 3 cards."). One card is
# Arena's "Discard a card." (3sEoP_s4DQE 39:01.5).
prompt-cleanup =
    .title =
        { $most ->
            [1] Discard a card.
           *[other] Discard { $most } cards.
        }

# Arena: 0VsYGs88NXA 54:21.5, MnhyzykajXw 32:10.0 ("Return 1 Card", over "Drag 1 card to the
# bottom of your library."). Composed: "Return 3 Cards".
prompt-put-on-bottom =
    .title =
        { $most ->
            [1] Return 1 Card
           *[other] Return { $most } Cards
        }

# Arena: krskVfn2v5Q 27:53.0, the one time the recordings show it.
prompt-legend-rule =
    .title = Choose the legendary permanent that you wish to keep. All others will go to their owner's graveyard.

# Composed: Arena orders permanents that enter together itself.
prompt-enter-order =
    .title = Choose which enters first.

# Composed: each pick goes under the cards left, so the first is the bottom card.
prompt-pile-order =
    .title = Choose the bottom card.

# Composed: Arena has no card with dredge.
prompt-replace =
    .title = Choose an effect to apply.

# Arena: 6aai5sMxV1o 4:29.6, G-0349Izc0U 1:18.0 ("Choose One" over "Return a non-Avatar
# creature card or a planeswalker card to your hand?"). `.unnamed` is composed.
prompt-look-graveyard =
    .title = Choose One
    .subtitle = Return { $what } to your hand?
    .unnamed = Return a card to your hand?

# Arena: FGsR_FGChOU 37:08.0 ("Choose One" over "Put a permanent card into your hand?"), a look
# at revealed cards; yvNZVakbnrQ 26:06.0, 34:29.0 ("Choose One" over "Reveal a noncreature,
# nonland card?", `.reveal`), a private look whose card taken is revealed.
prompt-look-reveal =
    .title = Choose One
    .subtitle = Put { $what } into your hand?
    .reveal = Reveal { $what }?

# Arena: 3SEgIYXJgdQ 6:33.0, 8:39.0 ("Choose a nonland card."); WCknTZNbraE 26:03.5,
# 46:59.5 ("Choose a noncreature, nonland card."). Both appear under "Choose One" on an
# opponent's hand.
prompt-choose-from-hand = Choose { $what }.

# Arena: 5UHzpVvUkfI 25:17.0, IHPV6yRaFlk 28:19.5 ("Choose One"), a look that sends its cards
# nowhere.
prompt-look-none =
    .title = Choose One

# Arena: SN9QFe2kM4Y 54:07.5 ("Put one of them into your hand."), 27:05.0 and
# y1U1ASq94mY 18:59.0 ("Put two of them into your hand."). Composed: the question form
# `.whether` and the forms that name what the decision's filter describes, `.named` and
# `.named-whether`.
prompt-look-hand =
    .title = Put { prompt-number-word } of them into your hand.
    .whether = Put { prompt-number-word } of them into your hand?
    .named = Put { $what } into your hand.
    .named-whether = Put { $what } into your hand?

# Arena: 3sEoP_s4DQE 1:03:15.5, jD7VqaT8VC8 37:36.5 ("Exile one of them."); qF4GF-vfc8Y 30:13.0,
# 3SEgIYXJgdQ 15:20.8 ("Exile a nonland card?", `.named-whether`). Composed: the others.
prompt-look-exile =
    .title = Exile { prompt-number-word } of them.
    .whether = Exile { prompt-number-word } of them?
    .named = Exile { $what }.
    .named-whether = Exile { $what }?

# Composed: Arena's "Put one of them into your library." (qF4GF-vfc8Y 40:12.5) names no end,
# and a look that sends one card to each end would ask the same sentence twice.
prompt-look-top =
    .title = Put { prompt-number-word } of them on top of your library.
    .whether = Put { prompt-number-word } of them on top of your library?
    .named = Put { $what } on top of your library.
    .named-whether = Put { $what } on top of your library?

# Composed: as `prompt-look-top`.
prompt-look-bottom =
    .title = Put { prompt-number-word } of them on the bottom of your library.
    .whether = Put { prompt-number-word } of them on the bottom of your library?
    .named = Put { $what } on the bottom of your library.
    .named-whether = Put { $what } on the bottom of your library?

# Composed: Arena has no look that sends cards to the graveyard.
prompt-look-graveyard-to =
    .title = Put { prompt-number-word } of them into your graveyard.
    .whether = Put { prompt-number-word } of them into your graveyard?
    .named = Put { $what } into your graveyard.
    .named-whether = Put { $what } into your graveyard?

# Arena: sybcO8S7x6A 26:33.5, nBj2ikeYCtk 17:02.5 ("Put an artifact, creature, enchantment, or
# land card onto the battlefield?", `.named-whether`). Composed: the others.
prompt-look-battlefield =
    .title = Put { prompt-number-word } of them onto the battlefield.
    .whether = Put { prompt-number-word } of them onto the battlefield?
    .named = Put { $what } onto the battlefield.
    .named-whether = Put { $what } onto the battlefield?

# Arena: krskVfn2v5Q 23:44.5, AhTcvQ-lQQQ 12:51.5 ("Choose Up To 4" over "Choose up to one card
# of each type.", with "Decline").
prompt-take-by-type =
    .title = Choose Up To { $most }
    .subtitle = Choose up to one card of each type.

# Arena: SswBO8aOOgc 42:37.0, pE4XSNi-nZc 34:00.5 ("Search for an artifact card with mana value
# 1 or less."); 0VsYGs88NXA 26:43.0, TbrYIs2juCw 33:40.5 ("Search for a card.", `.unnamed`).
# s8bAMcK1U9c 6:48.0 (Prismatic Vista) and 9-iWvWANENU 6:41.0 (Flooded Strand) show
# "Choose Up To One" over the instruction headed by the source's name. Decline is available
# before picking, as in AhTcvQ-lQQQ 12:31.5 and 2VW6ZzmS8U4 9:38.5.
# 1y3mXeCC8tw 17:47.0 and 3SEgIYXJgdQ 29:19.0 show "Choose Up To One" over
# "(Marsh Flats) Search for a Plains or Swamp card." 4NAmeM3Eoj4 4:14.0 shows the same
# heading over "(Scalding Tarn) Search for an Island or Mountain card." Both offer Decline.
prompt-search =
    .title = Search for { $what }.
    .unnamed = Search for a card.
    .up-to-one = Choose Up To One
    .with-source = ({ $source }) Search for { $what }.

# Arena: tovCPHl-gOM 40:24.0 ("Exile" over one fan of the cards searched, with "Done" alone:
# Surgical Extraction's search of a graveyard, a hand and a library).
prompt-search-exile =
    .title = Exile

# Arena: gIhJjyoJ0_M 20:07.0, iRr-GeSF0lI 25:17.5, yvNZVakbnrQ 21:53.5 ("Untap up to two
# lands."). The one asker untaps lands.
prompt-untap =
    .title = Untap up to { prompt-number-word } lands.

# Composed: as "Exile one of them." is said of cards looked at. Only an opponent's manifest
# dread is in the recordings (pE4XSNi-nZc 28:43.5).
prompt-manifest-dread =
    .title = Manifest one of them.

# Arena: sybcO8S7x6A 3:46.5, NTZ5XGRUVmg 2:20.5 ("Return an Island you control to its owner's
# hand."). Composed: the plural title and both unnamed titles.
prompt-return-to-hand-cost =
    .title =
        { $most ->
            [1] Return { $what } you control to its owner's hand.
           *[other] Return { $what } you control to their owners' hands.
        }
    .unnamed =
        { $most ->
            [1] Return a permanent you control to its owner's hand.
           *[other] Return { prompt-number-word } permanents you control to their owners' hands.
        }

# Arena: IT6nwh6HtYk 14:59.5 ("Sacrifice a nontoken creature."); FGsR_FGChOU 39:33.0
# ("Sacrifice 6 permanents." for annihilator 6, a digit, not a word). Composed: the single
# permanent. Arena: XYkigNjhINU 33:11.0 ("Sacrifice a creature?" over Decline and Submit 0,
# Grist's "you may sacrifice a creature"): `.whether`; also kQSea5k5YQs 9:56.0 ("Sacrifice two
# permanents?" over Decline and Submit 0, a ward sacrifice paid). `.whether-unnamed` is composed.
# Composed from `.whether`: `.up-to-one`, exploit's pick of at most one creature, and
# `.any-number`, devour's picks, each ended by Submit 0. `$kind` is the card type the prompt's
# count names: 1 for creatures, 2 for artifacts, 0 for any other.
prompt-sacrifice =
    .title = Sacrifice { $what }.
    .unnamed =
        { $most ->
            [1] Sacrifice a permanent.
           *[other] Sacrifice { $most } permanents.
        }
    .whether = Sacrifice { $what }?
    .whether-unnamed = Sacrifice a permanent?
    .up-to-one =
        { $kind ->
            [1] Sacrifice a creature?
            [2] Sacrifice an artifact?
           *[other] Sacrifice a permanent?
        }
    .any-number =
        { $kind ->
            [1] Sacrifice any number of creatures
            [2] Sacrifice any number of artifacts
           *[other] Sacrifice any number of permanents
        }

# Composed: from the heading of a sorting tray, which names the action ("Surveil",
# iRr-GeSF0lI 1:01:36.5), over the players and permanents a proliferate may choose, answered by
# "Submit" and the number picked or by Submit 0.
prompt-proliferate =
    .title = Proliferate
    .subtitle = Choose players and permanents

# Composed: from battlefield picks. The player confirms one permanent for each available type.
prompt-keep-by-type =
    .title = Choose { $what } to keep.
    .artifact = an artifact
    .battle = a battle
    .creature = a creature
    .enchantment = an enchantment
    .kindred = a kindred permanent
    .land = a land
    .planeswalker = a planeswalker
    .permanent = a permanent
    .or = { $left } or { $right }

# Arena: TbrYIs2juCw 32:00.5, 9-iWvWANENU 38:08.5, EyXrltZ1IBE 14:06.5 ("Exile a blue card.");
# 9-iWvWANENU 34:25.7 ("Exile three cards."); Jid9FrYiQSs 23:28.0, 29:17.5 ("(Gemstone Caverns)
# Exile a card.", a choice from the chooser's hand). Composed: the single card of a graveyard.
prompt-exile-cost =
    .title = Exile { $what }.
    .unnamed = Exile a card.
    .many = Exile { prompt-number-word } cards.

# Arena: T83EnnSBzLA 8:58.1, XYkigNjhINU 29:38.0 ("Exile five other cards.", "Exile three other
# cards."). Composed: one other card.
prompt-exile-other-cost =
    .title =
        { $most ->
            [1] Exile another card.
           *[other] Exile { prompt-number-word } other cards.
        }

# Composed: a graveyard cost that asks for card types among the cards exiled, as Nethergoyf's
# escape does; no recording shows it, and Uro's escape (`krskVfn2v5Q 40:37`) is the nearest.
# `.title` is the prompt's heading, `.progress` the types the cards picked have so far over the
# types the cost asks for, written as the inspector's "Delirium 3/4" is.
prompt-exile-card-types =
    .title = Choose Cards
    .progress = Card types { $have }/{ $need }

# Arena: SN9QFe2kM4Y 29:52.0, yvNZVakbnrQ 22:50.5 ("Order Cards" over "Drag cards to order them
# on the bottom of your library."); XQi0k3X_Zu0 5:48.0, AhTcvQ-lQQQ 1:12.5 (`.top`).
prompt-arrange =
    .title = Order Cards
    .bottom = Drag cards to order them on the bottom of your library.
    .top = Drag cards to order them on top of your library.

# Composed: Arena asks a "may" in its card's words, which the record does not carry, so the
# title is the asker's name (`$source`); with none known, `.unnamed`.
prompt-may =
    .title = { $source }
    .unnamed = Take Action?

# Arena: fCpA9w_6hI0 3:40.5 ("(Arcbound Ravager) Put +1/+1 counters on target creature?", over
# Decline and Take Action): the "may" of modular's dies trigger.
prompt-may-modular =
    .title = ({ $source }) Put +1/+1 counters on target creature?

# Arena: AhTcvQ-lQQQ 2:04.0 ("Shuffle?").
prompt-may-shuffle =
    .title = Shuffle?

# Arena: UrGalw_f35w 57:17.0, XYkigNjhINU 1:17:11.0 ("Draw a card?").
prompt-may-draw =
    .title = Draw a card?

# Arena: kvVLJ_cS_KE 1:56.0 ("Have Kraul Harpooner fight that creature?", buttons "Take Action" and "Decline").
# Composed: the unnamed form. `$card` is the deciding player's creature.
prompt-may-fight =
    .title = Have { $card } fight that creature?
    .unnamed = Have your creature fight that creature?

# Arena: MnhyzykajXw 28:13.5, I3Te0m1bBFw 19:13.0 ("Search your library for a basic land
# card?"). Composed: `.unnamed`. `.with-source` is asked by another player's ability:
# gh2t8ZP9wXM 29:28.5 ("(Boseiju, Who Endures) Search your library for a land card with a
# basic land type?").
prompt-may-search =
    .title = Search your library for { $what }?
    .unnamed = Search your library?
    .with-source = ({ $source }) Search your library for { $what }?

# Composed: no recording shows a card revealed for miracle.
prompt-miracle =
    .title = Reveal for miracle?

# Composed: modelled on proliferate's prompt above, because no recording shows a card spliced.
# Each pick reveals a card from the hand, and Done casts the spell with those picked or none.
prompt-splice =
    .title = Splice
    .subtitle = Choose cards to splice

# Composed: no recording shows soulbond. Modelled on exploit's "Sacrifice a creature?" over the
# creatures the soulbond creature may pair with, answered by one of them or by Decline.
prompt-pair =
    .title = Pair with a creature?

# Composed: modelled on miracle's prompt above, because no recording shows a card cast for
# madness. `$card` is the exiled card's name.
prompt-madness =
    .title = Cast { $card } for its madness cost?
    .unnamed = Cast for its madness cost?

# Composed: a placeholder until the command zone's interface takes Arena's Brawl wording.
# `$card` is the commander's name.
prompt-command-zone =
    .title = Put { $card } into the command zone?
    .unnamed = Put your commander into the command zone?

# Arena: 3sEoP_s4DQE 17:44.0, 5UHzpVvUkfI 25:00.5 ("Exile that card from your graveyard?").
# Composed: the other places. `$from` is `prompt-from-*` or empty.
prompt-move =
    .exile = Exile that card{ $from }?
    .hand = Put that card into your hand{ $from }?
    .graveyard = Put that card into your graveyard{ $from }?
    .battlefield = Put that card onto the battlefield{ $from }?
    .top = Put that card on top of your library{ $from }?
    .bottom = Put that card on the bottom of your library{ $from }?
    .none = Move that card{ $from }?

# Arena: vPdoSA5H5xU 19:31.0 ("Are You Sure?" over "Do you want to target Nadu, Winged Wisdom with
# this ability?", answered "Yes" or "No"; the one time the recordings show it). Composed: `.title`
# stops at the name, because the record does not say whether a spell or an ability asks.
# `.unnamed` is used where the target has no name the viewer knows. UI Conventions, exception 7.
prompt-own-target =
    .title = Do you want to target { $name }?
    .unnamed = Are You Sure?
    .yes = Yes
    .no = No

# Arena: kQSea5k5YQs 9:41.5 and 9:52.0 ("Are You Sure?" over "This target has Ward. Your spell will
# be countered unless you pay the Ward cost.", answered "Yes" or "No", as Ulamog, the Defiler is
# chosen as Sink into Stupor's target). Arena says "spell" for an ability's target too.
prompt-ward-warning =
    .title = Are You Sure?
    .subtitle = This target has Ward. Your spell will be countered unless you pay the Ward cost.

# Arena: jD7VqaT8VC8 17:54.5, SN9QFe2kM4Y 26:54.0 ("Target a spell.", Arena's browser of the stack
# with nothing picked, `.unnamed`). Composed: `.title`, the spell picked while it waits to be
# confirmed.
prompt-aimed =
    .title = Target { $name }
    .unnamed = Target a spell.

# Arena: 3SEgIYXJgdQ 44:52.0, tovCPHl-gOM 15:37.0 ("Target a player.", a spell copy's player target).
prompt-retarget-player = Target a player.

# Arena: 0VsYGs88NXA 55:32.0 ("X = 0" under the button "Pay"): the value set.
prompt-x-value = X = { $n }

# Arena: IHPV6yRaFlk 35:30.0, gIhJjyoJ0_M 20:07.0 ("Submit 0", the button of a pick that may take
# nothing: "Target up to one nonland permanent you control.", "Untap up to two lands.").
prompt-submit-none = Submit 0

# Arena: WQiYBv23buw 35:54.3, 2VW6ZzmS8U4 6:13.7 ("Choose One" over "Target a creature card." with
# Reanimate, "Target a land card." with Deathrite Shaman): targeting across graveyards.
# `.aura` is an Aura's instruction (Arena: WQiYBv23buw 32:31.5, "Target ... in a graveyard.").
prompt-graveyard-target =
    .title = Choose One
    .subtitle = Target { $what }.
    .aura = Target { $what } in a graveyard.

# Arena: XQi0k3X_Zu0 4:39.0, XQi0k3X_Zu0 5:40.0 ("Your Library" and "Your Graveyard", the tabs of
# Doomsday's search); WQiYBv23buw 35:54.5, 2VW6ZzmS8U4 6:14.0 ("Your Graveyard", "Opponent
# Graveyard" across graveyards).
prompt-zone-tab =
    .your-library = Your Library
    .your-graveyard = Your Graveyard
    .opponent-graveyard = Opponent Graveyard

# Arena: XQi0k3X_Zu0 4:39.0, XQi0k3X_Zu0 5:40.0 ("Choose Cards" over "Click a zone name on the left
# to view that zone. Choose a card by clicking it.", answered by "Done" with no count).
prompt-zones-browser =
    .title = Choose Cards
    .subtitle = Click a zone name on the left to view that zone. Choose a card by clicking it.
    .confirm = Done
