story table 1600x900 desktop
// Every kind of table object keyboard focus can land on: a fan of hand cards, your creatures
// and lands, an aura on one of your creatures, a spell on the stack, and an opponent's row of
// twelve differently named tokens, which a phone collapses into one pile. Nothing is waiting
// for a choice, so no card here can be pressed to play it, and each is still a focus target.
card "Counterspell" #1 hand.yours
card "Brainstorm" #2 hand.yours
card "Swords to Plowshares" #3 hand.yours
card "Island" #4 hand.yours
card "Plains" #5 hand.yours
card "Snapcaster Mage" #10 battlefield.yours.creatures stats(2/1)
card "Spectral Procession" #11 battlefield.yours.others
card "Rancor" #12 battlefield.yours.others on(#10)
card "Island" #13 battlefield.yours.lands
card "Plains" #14 battlefield.yours.lands tapped
card "Soldier {n}" #20 battlefield.theirs.creatures stats(1/1) token x12
card "Island" #40 battlefield.theirs.lands
card "Lightning Bolt" #50 stack.theirs
card library.yours x20
card library.theirs x20
card "Brainstorm" #90 graveyard.yours
