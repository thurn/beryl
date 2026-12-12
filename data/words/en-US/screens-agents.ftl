### What the agents of the registry are called and how they are described.
###
### Rules for every file in this folder (the build script of vellum_messages reads them all):
### - Each message id is lowercase words joined by hyphens and starts with its area.
### - The English text is the old text, character for character. A comment directly above
###   a message cites the MTG Arena recording and time its wording comes from, or says it is
###   composed.
### - A count that changes a word uses a plural selector on the number: { $count -> ... }.
### - Mana and tap symbols are written as quoted text, { "{T}" }, so the output is unchanged.
### - A variable that the client adds when it formats is declared directly above the message
###   with "# client: picked, of"; the constructor takes every other variable.
### - An English fragment passed as a hole is a nested message with its own id, written
###   { other-message-id }. Lists and possessives come from the formatter's functions.
### - Text that is data (a card's name, a player's name) is a variable, never a message.

# Composed: what a human calls the agent `adaptive-v1`.
agent-adaptive-v1-title = Adaptive Searcher

# Composed: the one line that helps a human choose the agent `adaptive-v1` as an opponent.
agent-adaptive-v1-description = Plans its own turn deeply and answers routine moves quickly

# Composed: what a human calls the agent `pimc72-hidden-30m-anchor`.
agent-pimc72-hidden-30m-anchor-title = Deep Searcher

# Composed: the one line that helps a human choose the agent `pimc72-hidden-30m-anchor` as an opponent.
agent-pimc72-hidden-30m-anchor-description = Guesses at the cards it cannot see, thinking seconds a move

# Composed: what a human calls the agent `mcts-hidden-quick`.
agent-mcts-hidden-quick-title = Quick Searcher

# Composed: the one line that helps a human choose the agent `mcts-hidden-quick` as an opponent.
agent-mcts-hidden-quick-description = Searches a few guesses at the cards it cannot see, answering in a moment

# Composed: what a human calls the agent `mcts-hidden`.
agent-mcts-hidden-title = Searcher

# Composed: the one line that helps a human choose the agent `mcts-hidden` as an opponent.
agent-mcts-hidden-description = Searches many guesses at the cards it cannot see, playing each out greedily

# Composed: what a human calls the agent `random`.
agent-random-title = Random

# Composed: the one line that helps a human choose the agent `random` as an opponent.
agent-random-description = Chooses uniformly at random among its legal options

# Composed: what a human calls the agent `greedy`.
agent-greedy-title = Greedy

# Composed: the one line that helps a human choose the agent `greedy` as an opponent.
agent-greedy-description = Plays its most valuable card, attacks when safe, never looks ahead

# Composed: what a human calls the agent `expert`.
agent-expert-title = Expert

# Composed: the one line that helps a human choose the agent `expert` as an opponent.
agent-expert-description = Plays by a strong player's rules for this deck, and works out combat

# Composed: what a human calls the agent `expert-frozen`.
agent-expert-frozen-title = Frozen Expert

# Composed: the one line that helps a human choose the agent `expert-frozen` as an opponent.
agent-expert-frozen-description = The expert as it stood when retuned for this deck, kept as a fixed bar

# Composed: what a human calls the agent `mcts-omniscient`.
agent-mcts-omniscient-title = Seer

# Composed: the one line that helps a human choose the agent `mcts-omniscient` as an opponent.
agent-mcts-omniscient-description = Cheats: searches the true game, your hand and its library order included

# Composed: what a human calls the agent `pimc18-omniscient-30m`.
agent-pimc18-omniscient-30m-title = Deep Seer, unanchored

# Composed: the one line that helps a human choose the agent `pimc18-omniscient-30m` as an opponent.
agent-pimc18-omniscient-30m-description = Deep Seer before it held spells it was unsure of
