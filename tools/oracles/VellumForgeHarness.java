package vellum;

import com.google.gson.Gson;
import com.google.gson.GsonBuilder;
import com.google.gson.JsonArray;
import com.google.gson.JsonElement;
import com.google.gson.JsonObject;
import com.google.gson.JsonParser;
import forge.GuiDesktop;
import forge.ai.AiCostDecision;
import forge.ai.ComputerUtil;
import forge.ai.ComputerUtilCost;
import forge.ai.LobbyPlayerAi;
import forge.ai.PlayerControllerAi;
import forge.card.CardStateName;
import forge.card.ICardFace;
import forge.deck.Deck;
import forge.game.Game;
import forge.game.GameEntity;
import forge.game.GameObject;
import forge.game.GameRules;
import forge.game.GameStage;
import forge.game.GameState;
import forge.game.GameType;
import forge.game.Match;
import forge.game.card.Card;
import forge.game.card.CardCollection;
import forge.game.card.CardCollectionView;
import forge.game.card.CardCopyService;
import forge.game.card.CardLists;
import forge.game.card.CardPlayOption;
import forge.game.card.CardPredicates;
import forge.game.card.CounterEnumType;
import forge.game.card.CounterType;
import forge.game.combat.Combat;
import forge.game.combat.CombatUtil;
import forge.game.cost.Cost;
import forge.game.cost.CostBlight;
import forge.game.cost.CostDiscard;
import forge.game.cost.CostExile;
import forge.game.cost.CostPayment;
import forge.game.cost.CostPayEnergy;
import forge.game.cost.CostPartWithList;
import forge.game.cost.CostReturn;
import forge.game.cost.CostSacrifice;
import forge.game.cost.CostTap;
import forge.game.cost.ICostVisitor;
import forge.game.cost.PaymentDecision;
import forge.game.keyword.Keyword;
import forge.card.mana.ManaAtom;
import forge.game.mana.Mana;
import forge.game.mana.ManaPool;
import forge.game.phase.PhaseHandler;
import forge.game.phase.PhaseType;
import forge.game.player.DelayedReveal;
import forge.game.player.Player;
import forge.game.player.PlayerActionConfirmMode;
import forge.game.player.PlayerController.BinaryChoiceType;
import forge.game.player.PlayerController;
import forge.game.player.RegisteredPlayer;
import forge.game.ability.AbilityUtils;
import forge.game.ability.ApiType;
import forge.game.replacement.ReplacementEffect;
import forge.game.spellability.AbilitySub;
import forge.game.spellability.OptionalCostValue;
import forge.game.spellability.SpellAbility;
import forge.game.spellability.SpellAbilityStackInstance;
import forge.game.spellability.TargetRestrictions;
import forge.game.trigger.WrappedAbility;
import forge.game.zone.ZoneType;
import forge.gui.GuiBase;
import forge.localinstance.properties.ForgePreferences.FPref;
import forge.model.FModel;
import forge.util.MyRandom;
import forge.util.collect.FCollectionView;
import java.io.IOException;
import java.io.Reader;
import java.io.Writer;
import java.nio.file.Files;
import java.nio.file.Path;
import java.util.ArrayDeque;
import java.util.ArrayList;
import java.util.Collection;
import java.util.HashSet;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Locale;
import java.util.function.Predicate;
import java.util.Map;
import java.util.Random;
import java.util.Set;
import java.util.stream.Collectors;
import org.apache.commons.lang3.tuple.ImmutablePair;

/**
 * Plays Vellum's scenarios in Forge (docs/engine-architecture.md, section 17.2).
 *
 * <p>`vl oracle` writes each scenario in Forge's vocabulary: a `forge.game.GameState` text for the
 * setup and the scenario's steps, with card names, phases, ability selectors and optional costs
 * already mapped. This harness loads the state into a fresh two-player game and runs Forge's own
 * game loop with a scripted controller for both seats, a {@link PlayerControllerAi} whose
 * priority decisions and scripted questions come from the steps. Forge asks some questions Vellum
 * answers itself (a single candidate, mana payment, ordering); those keep the AI's answer and
 * are logged. Asserts are checked at the decision they precede, as Vellum's runner does.
 *
 * <p>Usage: {@code java -cp <forge jar>:<classes> vellum.VellumForgeHarness IN.json OUT.json}, from
 * Forge's forge-gui directory, the assets directory a desktop build reads. With
 * VELLUM_FORGE_TRACE set, each result's notes also list every priority and the choice that made
 * it a decision, for debugging a scenario.
 */
public final class VellumForgeHarness {
    private static final Set<String> MODE_ANSWERS = Set.of("Mode");

    private VellumForgeHarness() {}

    public static void main(String[] args) throws Exception {
        Throwable[] failure = new Throwable[1];
        // Forge runs game actions synchronously only on a thread whose name starts with "Game"
        // (ThreadUtil.isGameThread); elsewhere it hands them to its executor.
        Thread thread = new Thread(() -> {
            try {
                run(Path.of(args[0]), Path.of(args[1]));
            } catch (Throwable t) {
                failure[0] = t;
            }
        }, "Game-vellum");
        thread.start();
        thread.join();
        if (failure[0] != null) {
            failure[0].printStackTrace();
            System.exit(2);
        }
        // Forge leaves non-daemon worker threads behind.
        System.exit(0);
    }

    private static void run(Path in, Path out) throws IOException {
        GuiBase.setInterface(new GuiDesktop());
        FModel.initialize(null, preferences -> {
            preferences.setPref(FPref.LOAD_CARD_SCRIPTS_LAZILY, false);
            preferences.setPref(FPref.UI_LANGUAGE, "en-US");
            return null;
        });
        JsonArray scenarios;
        try (Reader reader = Files.newBufferedReader(in)) {
            scenarios = JsonParser.parseReader(reader).getAsJsonArray();
        }
        JsonArray results = new JsonArray();
        for (JsonElement element : scenarios) {
            JsonObject scenario = element.getAsJsonObject();
            results.add(new Run(scenario).play());
        }
        Gson gson = new GsonBuilder().setPrettyPrinting().disableHtmlEscaping().create();
        try (Writer writer = Files.newBufferedWriter(out)) {
            gson.toJson(results, writer);
        }
    }

    /** Thrown from a decision once every step has been played, to leave Forge's game loop. */
    static final class ScriptDone extends Error {
        ScriptDone() {
            super(null, null, false, false);
        }
    }

    /** Something the scenario needs that its export lacks: the scenario is unsupported. */
    static final class Unsupported extends Error {
        Unsupported(String message) {
            super(message, null, false, false);
        }
    }

    /** A step Forge cannot carry out: the scenario fails with this message. */
    static final class StepFailed extends Error {
        StepFailed(String message) {
            super(message, null, false, false);
        }
    }

    /**
     * Forge's random source, seeded with the scenario's seed, which can be told the next coin
     * flip's result and which rolls dice as Vellum's did. Forge flips with
     * {@code MyRandom.getRandom().nextBoolean()} right after the flipper calls heads or tails, and
     * rolls each die with {@code MyRandom.getRandom().nextInt(sides) + 1} in
     * {@code RollDiceEffect}, with no question to the player before it. MyRandom wraps this source
     * in one that draws each value from {@link #nextInt()}: a boolean from its top bit, and a
     * bounded int from its top 31 bits as {@link Random#nextInt(int)} uses them.
     */
    static final class FlipRandom extends Random {
        private static final String ROLLER = "forge.game.ability.effects.RollDiceEffect";
        private static final StackWalker WALKER = StackWalker.getInstance();

        private Boolean next;
        // Vellum's die rolls, in order, or null when the dump has no trace of them.
        private final ArrayDeque<JsonObject> rolls;

        FlipRandom(long seed, ArrayDeque<JsonObject> rolls) {
            super(seed);
            this.rolls = rolls;
        }

        void force(boolean result) {
            next = result;
        }

        @Override
        public int nextInt() {
            if (next != null) {
                int value = next ? Integer.MIN_VALUE : 0;
                next = null;
                return value;
            }
            if (rolling()) {
                return roll();
            }
            return super.nextInt();
        }

        /**
         * Whether Forge is rolling a die: whether RollDiceEffect itself draws this value, its die
         * roll being the only draw it makes, rather than code it runs, such as a shuffle.
         */
        private static boolean rolling() {
            return WALKER.walk(frames -> frames
                    .map(StackWalker.StackFrame::getClassName)
                    .filter(c -> !c.equals(FlipRandom.class.getName())
                            && !c.startsWith("forge.util.MyRandom")
                            && !c.equals("java.util.Random")
                            && !c.startsWith("jdk.internal.util.random."))
                    .findFirst()
                    .map(ROLLER::equals)
                    .orElse(false));
        }

        /**
         * The value that makes {@code nextInt(sides)} come up as Vellum's next roll (CR 706.2).
         * {@link Random#nextInt(int)} takes {@code u}, the top 31 bits, as {@code u % sides} for
         * most dice, and as {@code (sides * u) >> 31} for a die whose sides are a power of two.
         * A die with other sides than Vellum's comes up otherwise, which the scenario's
         * assertions then report.
         */
        private int roll() {
            if (rolls == null) {
                throw new Unsupported("a die roll, and the dump has no trace of Vellum's rolls");
            }
            JsonObject roll = rolls.poll();
            if (roll == null) {
                throw new StepFailed("Forge rolls a die Vellum did not roll");
            }
            long sides = roll.get("sides").getAsLong();
            long result = roll.get("result").getAsLong() - 1;
            long u = (sides & (sides - 1)) == 0 ? (result << 31) / sides : result;
            return (int) (u << 1);
        }
    }

    /** Loads a GameState on the calling thread: applyToGame would hand it to Forge's executor. */
    static final class Setup extends GameState {
        void apply(Game game) {
            applyGameOnThread(game);
        }
    }

    /** One scenario: its game, its script and what happened. */
    static final class Run {
        // Purposes of Vellum's choices that Forge is known not to ask in some scenarios: it
        // declares no attack when nothing can attack, decides replacement order itself, and so
        // on. An answer with one of these purposes that is still next at priority is skipped
        // over by the next step's handler. Any other purpose left over at priority is a choice
        // that no handler took, so the scenario fails instead of Forge's AI answering it.
        private static final Set<String> UNASKED_PURPOSES = Set.of(
                "attack", "block", "replace", "look", "unless-pays", "may-pay", "color", "choose", "trigger-order",
                "arrange", "may", "fight", "sacrifice", "surveil", "retarget", "change-target", "target", "scry", "fateseal",
                "search", "miracle", "pile-order", "explore", "resolving-mana-color", "combat-damage");

        // A scenario that has not finished after this many steps of Forge's game loop is stuck.
        private static final int MAX_LOOP_STEPS = 20000;

        final JsonObject scenario;
        final List<JsonObject> steps = new ArrayList<>();
        final List<String> failures = new ArrayList<>();
        final List<String> notes = new ArrayList<>();
        Game game;
        int next;

        enum Mode { PLAY, RESOLVE, ADVANCE }

        Mode mode = Mode.PLAY;
        // While resolving: the stack entry that has to leave the stack.
        SpellAbilityStackInstance resolving;
        // While advancing: the turn, phase, and maximum stack size to reach.
        int advanceTurn;
        PhaseType advancePhase;
        int advanceStackLimit;
        // Whether the game has stopped at a priority decision a step asked for (after a Resolve
        // or an AdvanceTo), where asserts apply even if passing is all the player can do.
        boolean stopped;
        // The first scripted priority action in Vellum came after any setup triggers resolved.
        boolean settleSetupStack;
        // The script's answer to a target requested by the opening stack, if any.
        int setupTarget;

        // Vellum's coin flips and die rolls, in order, and the random source that replays them.
        final java.util.ArrayDeque<JsonObject> flips = new java.util.ArrayDeque<>();
        final java.util.ArrayDeque<JsonObject> rolls = new java.util.ArrayDeque<>();
        FlipRandom random;
        // The keyword cost (offspring) of the spell being cast, which Forge asks about as it casts.
        String keywordCost;
        // How many times replicate or multikicker was paid for the spell being cast, read before
        // targets and consumed when Forge calls `chooseNumberForKeywordCost`.
        Integer pendingReplicate;
        // The cards the cast being played splices onto its spell (CR 702.47a), in order.
        List<String> splicing = List.of();
        // Whether the spell being played has cards spliced onto it by the script.
        boolean splicedCast;
        // The mana sources Vellum tapped to pay for the spell or ability being played, by name.
        JsonArray taps;
        ExilePayment exilePayment;
        ArrayDeque<JsonObject> returnPayment;
        ArrayDeque<JsonObject> sacrificePayment;
        TypeSelection typeSelection;

        record ExilePayment(JsonArray delve, ArrayDeque<JsonObject> exile) {}
        record TypeSelection(SpellAbility ability, Map<String, Card> byType) {}

        Run(JsonObject scenario) {
            this.scenario = scenario;
            setupTarget = scenario.has("setup_target") ? scenario.get("setup_target").getAsInt() : -1;
            settleSetupStack = scenario.has("settle_setup_stack")
                    && scenario.get("settle_setup_stack").getAsBoolean();
            for (JsonElement step : scenario.getAsJsonArray("steps")) {
                steps.add(step.getAsJsonObject());
            }
        }

        /**
         * GameState puts a battle on the battlefield without the replacement that chooses its
         * protector, so each one gets the protector Vellum's scenario setup gives it: the first
         * opponent for a Siege, its controller for any other battle (CR 310.11a).
         */
        void protectBattles() {
            for (Player owner : game.getPlayers()) {
                for (Card card : owner.getCardsIn(ZoneType.Battlefield)) {
                    if (card.isBattle() && card.getProtectingPlayer() == null) {
                        Player protector = card.getType().hasSubtype("Siege")
                                ? card.getController().getOpponents().get(0)
                                : card.getController();
                        card.setProtectingPlayer(protector);
                    }
                }
            }
        }

        JsonObject play() {
            JsonObject result = new JsonObject();
            result.addProperty("card", scenario.get("card").getAsString());
            result.addProperty("name", scenario.get("name").getAsString());
            try {
                game = newGame();
                random = new FlipRandom(scenario.get("seed").getAsLong(), scenario.has("rolls") ? rolls : null);
                MyRandom.setRandom(random);
                if (scenario.has("flips")) {
                    for (JsonElement flip : scenario.getAsJsonArray("flips")) {
                        flips.add(flip.getAsJsonObject());
                    }
                }
                if (scenario.has("rolls")) {
                    for (JsonElement roll : scenario.getAsJsonArray("rolls")) {
                        rolls.add(roll.getAsJsonObject());
                    }
                }
                Setup setup = new Setup();
                setup.parse(List.of(scenario.get("state").getAsString().split("\n")));
                setup.apply(game);
                protectBattles();
                applyCommanderSetup();
                applyRingSetup();
                if (scenario.has("day_night")) {
                    // Forge keeps day and night as a Boolean that is true at night.
                    game.setDayTime(scenario.get("day_night").getAsString().equals("night"));
                }
                PhaseType start = game.getPhaseHandler().getPhase();
                if (start.isAfter(PhaseType.MAIN1) && start.isBefore(PhaseType.MAIN2) && game.getCombat() == null) {
                    // A game set up during combat needs the combat its beginning step creates.
                    game.getPhaseHandler().setCombat(new Combat(game.getPhaseHandler().getPlayerTurn()));
                }
                game.getPhaseHandler().onStackResolved();
                stopped = true;
                PhaseHandler phases = game.getPhaseHandler();
                int loopSteps = 0;
                while (!game.isGameOver()) {
                    phases.mainLoopStep();
                    if (++loopSteps > MAX_LOOP_STEPS) {
                        throw new StepFailed("stuck before step " + next + ": " + describeNext());
                    }
                }
                finishTypeSelection();
                // The game is over: the remaining steps can only be asserts about the end.
                while (next < steps.size()) {
                    JsonObject step = steps.get(next++);
                    if (!step.get("op").getAsString().equals("assert")) {
                        throw new StepFailed("the game ended before step " + (next - 1) + ": " + step);
                    }
                    // Forge takes a player's cards out of the game when they lose, as CR 800.4a
                    // has only in multiplayer games, so their zones can't be counted.
                    JsonObject assertion = step.getAsJsonObject("assertion");
                    if (assertion.get("assert").getAsString().equals("Count") && player(assertion).hasLost()) {
                        notes.add("unchecked after p" + seat(player(assertion)) + " lost: " + assertion);
                        continue;
                    }
                    check(step);
                }
            } catch (ScriptDone done) {
                // Every step played.
            } catch (Unsupported e) {
                result.addProperty("status", "unsupported");
                result.addProperty("reason", e.getMessage());
                result.add("notes", strings(notes));
                return result;
            } catch (StepFailed e) {
                failures.add(e.getMessage());
            } catch (Throwable t) {
                failures.add("Forge threw " + t);
                notes.add(stackTrace(t));
            }
            if (game != null) {
                JsonObject finalState = finalState();
                result.add("final", finalState);
                compareFinal(finalState);
            }
            result.addProperty("status", failures.isEmpty() ? "pass" : "fail");
            result.add("failures", strings(failures));
            result.add("notes", strings(notes));
            return result;
        }

        /**
         * A Commander game's setup that GameState cannot say: how many times each player has cast
         * their commander (CR 903.8) and the commander damage each has been dealt (CR 903.10a).
         */
        private void applyCommanderSetup() {
            if (!scenario.has("commander")) {
                return;
            }
            JsonObject extras = scenario.getAsJsonObject("commander");
            JsonArray casts = extras.getAsJsonArray("casts");
            for (int seat = 0; seat < casts.size(); seat++) {
                Card commander = commanderOf(seat);
                for (int i = 0; i < casts.get(seat).getAsInt(); i++) {
                    game.getRegisteredPlayers().get(seat).incCommanderCast(commander);
                }
            }
            for (JsonElement entry : extras.getAsJsonArray("damage")) {
                JsonArray dealt = entry.getAsJsonArray();
                game.getRegisteredPlayers().get(dealt.get(0).getAsInt())
                        .addCommanderDamage(commanderOf(dealt.get(1).getAsInt()), dealt.get(2).getAsInt());
            }
        }

        /**
         * Gives each seat the Ring's abilities up to its level, the count of temptations Forge
         * keeps, and its Ring-bearer, a permanent of theirs found by name.
         */
        private void applyRingSetup() {
            if (!scenario.has("ring")) {
                return;
            }
            JsonArray seats = scenario.getAsJsonArray("ring");
            for (int seat = 0; seat < seats.size(); seat++) {
                JsonObject ring = seats.get(seat).getAsJsonObject();
                Player p = game.getRegisteredPlayers().get(seat);
                int level = ring.get("level").getAsInt();
                for (int l = 1; l <= level; l++) {
                    p.setRingLevel(l);
                }
                p.setNumRingTemptedYou(level);
                if (ring.has("bearer") && !ring.get("bearer").isJsonNull()) {
                    String name = ring.get("bearer").getAsString();
                    Card bearer = p.getCardsIn(ZoneType.Battlefield).stream()
                            .filter(c -> c.getName().equals(name))
                            .findFirst()
                            .orElseThrow(() -> new StepFailed("p" + p + " has no " + name + " to bear the Ring"));
                    p.setRingBearer(bearer);
                }
            }
        }

        private Card commanderOf(int seat) {
            List<Card> commanders = game.getRegisteredPlayers().get(seat).getCommanders();
            if (commanders.isEmpty()) {
                throw new StepFailed("p" + seat + " has no commander in Forge");
            }
            return commanders.get(0);
        }

        /**
         * Each player's life, command zone, commander damage and whether they have left the game
         * (CR 800.4a), in seat order. Vellum's dump carries the same shape under `final`.
         */
        JsonObject finalState() {
            JsonArray seats = new JsonArray();
            for (Player p : game.getRegisteredPlayers()) {
                JsonObject out = new JsonObject();
                out.addProperty("life", p.getLife());
                List<String> command = new ArrayList<>();
                for (Card card : p.getCardsIn(ZoneType.Command)) {
                    // Forge keeps effect cards (a commander's replacement effect) there too.
                    if (card.isCommander()) {
                        command.add(card.getName());
                    }
                }
                java.util.Collections.sort(command);
                out.add("command", strings(command));
                JsonArray damage = new JsonArray();
                for (Player owner : game.getRegisteredPlayers()) {
                    for (Card commander : owner.getCommanders()) {
                        int dealt = p.getCommanderDamage(commander);
                        if (dealt > 0) {
                            JsonObject entry = new JsonObject();
                            entry.addProperty("commander", seat(owner));
                            entry.addProperty("damage", dealt);
                            damage.add(entry);
                        }
                    }
                }
                out.add("commander_damage", damage);
                out.addProperty("left", p.hasLost());
                seats.add(out);
            }
            JsonObject state = new JsonObject();
            state.add("players", seats);
            return state;
        }

        /** Adds a failure for each field of Forge's final state that differs from Vellum's. */
        private void compareFinal(JsonObject forge) {
            if (!scenario.has("final")) {
                return;
            }
            JsonArray expected = scenario.getAsJsonObject("final").getAsJsonArray("players");
            JsonArray actual = forge.getAsJsonArray("players");
            for (int seat = 0; seat < expected.size(); seat++) {
                JsonObject want = expected.get(seat).getAsJsonObject();
                JsonObject got = actual.get(seat).getAsJsonObject();
                for (String field : List.of("life", "command", "commander_damage", "left")) {
                    if (want.has(field) && !want.get(field).equals(got.get(field))) {
                        failures.add("final state of p" + seat + " " + field + ": Vellum has " + want.get(field)
                                + ", Forge has " + got.get(field));
                    }
                }
            }
        }

        private Game newGame() {
            List<RegisteredPlayer> players = new ArrayList<>();
            // The exporter says how many seats the game has (2 to 6), in turn order: Forge's
            // registered players are seated in the order they are listed.
            int seats = scenario.has("players") ? scenario.get("players").getAsInt() : 2;
            for (int seat = 0; seat < seats; seat++) {
                players.add(new RegisteredPlayer(new Deck()).setPlayer(new ScriptedLobbyPlayer("p" + seat, this)));
            }
            boolean commander = scenario.has("commander");
            GameRules rules = new GameRules(commander ? GameType.Commander : GameType.Constructed);
            if (commander) {
                // CR 903.10a: Forge loses a player to 21 commander damage only with this variant.
                rules.setAppliedVariants(java.util.EnumSet.of(GameType.Commander));
            }
            Match match = new Match(rules, players, "Vellum");
            Game created = new Game(players, rules, match);
            created.setAge(GameStage.Play);
            created.EXPERIMENTAL_RESTORE_SNAPSHOT = false;
            return created;
        }

        // ---- The script ----

        // By the registered players: Forge drops a player who has lost from getPlayers().
        int seat(Player player) {
            return game.getRegisteredPlayers().indexOf(player);
        }

        Player player(JsonObject object) {
            return game.getRegisteredPlayers().get(object.get("player").getAsInt());
        }

        String describeNext() {
            return next < steps.size() ? steps.get(next).toString() : "(end)";
        }

        /** Checks the asserts at the head of the script; throws ScriptDone at its end. */
        void checkAsserts() {
            while (next < steps.size() && op(steps.get(next)).equals("assert")) {
                check(steps.get(next++));
            }
            if (next >= steps.size()) {
                throw new ScriptDone();
            }
        }

        static String op(JsonObject step) {
            return step.get("op").getAsString();
        }

        /** The first step after any asserts at the head of the script, or null at its end. */
        JsonObject peekPastAsserts() {
            for (int i = next; i < steps.size(); i++) {
                if (!op(steps.get(i)).equals("assert")) {
                    return steps.get(i);
                }
            }
            return null;
        }

        boolean isAnswer(JsonObject step, Player player, Set<String> kinds) {
            return step != null
                    && op(step).equals("answer")
                    && step.get("player").getAsInt() == seat(player)
                    && kinds.contains(step.get("kind").getAsString());
        }

        /**
         * Whether `step` answers a question of `player`'s whose prompt is for `purpose`, as
         * Vellum's trace names it: a kind says only the form of the answer.
         */
        boolean isAnswerFor(JsonObject step, Player player, String purpose) {
            return step != null
                    && op(step).equals("answer")
                    && step.get("player").getAsInt() == seat(player)
                    && step.has("purpose")
                    && !step.get("purpose").isJsonNull()
                    && purpose.equals(step.get("purpose").getAsString());
        }

        /**
         * At a question Forge asks `player` other than priority: if the script's next step (past
         * asserts) answers it, checks those asserts here, ends a Resolve and returns the pick;
         * otherwise returns null and the AI answers.
         */
        JsonObject take(Player player, Set<String> kinds, String question) {
            if (mode == Mode.ADVANCE || !isAnswer(peekPastAsserts(), player, kinds)) {
                notes.add("unscripted: " + question + " for p" + seat(player) + " (AI answered)");
                return null;
            }
            checkAsserts();
            mode = Mode.PLAY;
            stopped = false;
            return steps.get(next++).getAsJsonObject("pick");
        }

        /** Takes the next answer only if it is one that picks a card among `options`. */
        JsonObject takeFollowingAmong(Player player, Set<String> kinds, List<? extends GameObject> options) {
            if (next >= steps.size() || !isAnswer(steps.get(next), player, kinds)) {
                return null;
            }
            JsonObject pick = steps.get(next).getAsJsonObject("pick");
            if (!pick.has("card")) {
                return null;
            }
            String name = pick.get("card").getAsString();
            for (GameObject option : options) {
                if (option instanceof Card card && named(card, name)) {
                    next++;
                    return pick;
                }
            }
            return null;
        }

        /** Takes the next answer only if it is one of `kinds` for `purpose` (any, if null). */
        JsonObject takeFollowingFor(Player player, Set<String> kinds, String purpose) {
            if (next < steps.size() && isAnswer(steps.get(next), player, kinds)
                    && (purpose == null || isAnswerFor(steps.get(next), player, purpose))) {
                return steps.get(next++).getAsJsonObject("pick");
            }
            return null;
        }

        /** Takes the next answer only if it is one, without checking asserts first. */
        JsonObject takeFollowing(Player player, Set<String> kinds) {
            if (next < steps.size() && isAnswer(steps.get(next), player, kinds)) {
                return steps.get(next++).getAsJsonObject("pick");
            }
            return null;
        }

        /**
         * The pick of the first answer still to come whose prompt is for `purpose`, left in
         * place: for a choice Forge makes earlier than Vellum, as Forge picks a text change's kind
         * of word as a mode when the spell is cast and Vellum picks the word as it resolves.
         */
        JsonObject peekFor(Player player, String purpose) {
            for (int i = next; i < steps.size(); i++) {
                if (isAnswerFor(steps.get(i), player, purpose)) {
                    return steps.get(i).getAsJsonObject("pick");
                }
            }
            return null;
        }

        /** Answers a prompt of this purpose, checking intervening assertions while it is open. */
        JsonObject takeFor(Player player, String purpose) {
            if (mode == Mode.ADVANCE || !isAnswerFor(peekPastAsserts(), player, purpose)) {
                return null;
            }
            checkAsserts();
            mode = Mode.PLAY;
            stopped = false;
            return steps.get(next++).getAsJsonObject("pick");
        }

        /** Takes the next answer only if its prompt is for `purpose`, without checking asserts first. */
        /** The count of a cost paid any number of times: replicate or multikicker. */
        JsonObject takeRepeatedCount(Player player) {
            JsonObject replicate = takeFollowingFor(player, "replicate");
            return replicate != null ? replicate : takeFollowingFor(player, "multikicker");
        }

        JsonObject takeFollowingFor(Player player, String purpose) {
            if (next < steps.size() && isAnswerFor(steps.get(next), player, purpose)) {
                return steps.get(next++).getAsJsonObject("pick");
            }
            return null;
        }

        /** Forge can settle a type with one legal permanent before asking for the other types. */
        void takeForcedSacrifice(Player player, Card permanent) {
            for (int i = next; i < steps.size() && isAnswerFor(steps.get(i), player, "sacrifice"); i++) {
                JsonObject pick = steps.get(i).getAsJsonObject("pick");
                if (pick.has("card") && named(permanent, pick.get("card").getAsString())) {
                    steps.remove(i);
                    return;
                }
            }
        }

        void finishTypeSelection() {
            if (typeSelection != null && !typeSelection.byType().isEmpty()) {
                throw new StepFailed("Forge did not offer the remaining choices " + typeSelection.byType());
            }
            typeSelection = null;
        }

        // ---- Priority ----

        List<SpellAbility> priority(Player player) {
            finishTypeSelection();
            PhaseHandler phases = game.getPhaseHandler();
            boolean active = phases.getPlayerTurn() == player;
            if (System.getenv("VELLUM_FORGE_TRACE") != null) {
                notes.add("priority p" + seat(player) + " " + where() + " mode " + mode + " next " + next);
            }
            if (next <= setupTarget && game.getStack().isEmpty()) {
                // Loading a GameState can move permanents to the graveyard before the
                // triggers they cause are registered, so the opening target never comes up.
                throw new Unsupported("a setup trigger whose target Forge did not ask for");
            }
            setupTarget = -1;
            if (settleSetupStack) {
                // Forge gives both players priority on setup triggers that Vellum already
                // resolved while advancing to its first scripted action. Pass until that
                // action can start with the same empty stack.
                if (!game.getStack().isEmpty()) {
                    return null;
                }
                settleSetupStack = false;
            }
            if (mode == Mode.ADVANCE) {
                if (!reached() || !active || game.getStack().size() > advanceStackLimit) {
                    return null;
                }
                mode = Mode.PLAY;
                stopped = true;
            }
            if (mode == Mode.RESOLVE) {
                if (onStack(resolving) || !active) {
                    return null;
                }
                mode = Mode.PLAY;
                stopped = true;
            }
            // Where Vellum's runner stops, as its exact profile does: at a decision with more than
            // a pass in it, and at a breakpoint the next step sets: the active player's next
            // priority before a Resolve, the target of an AdvanceTo.
            JsonObject head = peekPastAsserts();
            if (head != null && op(head).equals("answer") && !head.get("kind").getAsString().equals("Priority")) {
                // Forge is at priority, so no handler is left to take this answer.
                String purpose = head.has("purpose") && !head.get("purpose").isJsonNull()
                        ? head.get("purpose").getAsString() : head.get("kind").getAsString();
                if (!UNASKED_PURPOSES.contains(purpose) && (!game.getStack().isEmpty() || phases.inCombat())) {
                    // Vellum gives no priority where neither player could act, so it went on
                    // resolving the stack or through combat to a choice it then answered (a
                    // Siege defeated by burn or combat damage offers its back face): both
                    // pass here until Forge asks.
                    return null;
                }
                if (!UNASKED_PURPOSES.contains(purpose)) {
                    throw new StepFailed("Vellum answered a \"" + purpose + "\" choice for p" + head.get("player").getAsInt()
                            + " that Forge never asked for; the harness may not handle this purpose");
                }
            }
            boolean mine = head != null && isPriorityStep(head, player);
            boolean stop;
            if (stopped || (mine && op(head).equals("answer"))) {
                stop = true;
            } else if (head != null && op(head).equals("resolve")) {
                stop = active || hasChoice(player);
            } else if (head != null && op(head).equals("advance")) {
                stop = active && at(head) || hasChoice(player);
            } else {
                stop = hasChoice(player);
            }
            if (!stop) {
                return null;
            }
            checkAsserts();
            JsonObject step = steps.get(next);
            switch (op(step)) {
                case "resolve" -> {
                    next++;
                    stopped = false;
                    if (game.getStack().isEmpty()) {
                        throw new StepFailed("Resolve with an empty stack at step " + (next - 1));
                    }
                    resolving = resolvedLast(step);
                    mode = Mode.RESOLVE;
                    return null;
                }
                case "advance" -> {
                    next++;
                    stopped = false;
                    advanceTurn = step.get("turn").getAsInt();
                    advancePhase = PhaseType.valueOf(step.get("phase").getAsString());
                    advanceStackLimit = step.has("stack") ? step.get("stack").getAsInt() : Integer.MAX_VALUE;
                    mode = Mode.ADVANCE;
                    return at(step) && active ? priority(player) : null;
                }
                default -> {
                }
            }
            if (!mine) {
                if (hasChoice(player)) {
                    notes.add("unscripted: priority for p" + seat(player) + " at " + phases.getPhase()
                            + " before " + step + " (passed)");
                }
                return null;
            }
            next++;
            stopped = false;
            return switch (op(step)) {
                case "answer" -> null; // a priority pass
                case "play_land" -> List.of(landPlay(player, step));
                case "cast" -> {
                    taps = step.getAsJsonArray("taps");
                    yield List.of(withCostPayments(cast(player, step), step));
                }
                case "activate" -> {
                    if (step.has("mana") && step.get("mana").getAsBoolean()) {
                        taps = step.has("priced_mana") ? step.getAsJsonArray("taps") : null;
                        // Forge gives the player priority again after putting any triggers
                        // from the activation onto the stack (CR 117.5).
                        stopped = true;
                        yield List.of(manaAbility(player, step));
                    }
                    taps = step.getAsJsonArray("taps");
                    yield List.of(withCostPayments(activate(player, step), step));
                }
                default -> throw new StepFailed("unknown step " + step);
            };
        }

        boolean isPriorityStep(JsonObject step, Player player) {
            String op = op(step);
            if (op.equals("answer")) {
                return step.get("kind").getAsString().equals("Priority") && step.get("player").getAsInt() == seat(player);
            }
            return (op.equals("cast") || op.equals("activate") || op.equals("play_land"))
                    && step.get("player").getAsInt() == seat(player);
        }

        boolean at(JsonObject advance) {
            PhaseHandler phases = game.getPhaseHandler();
            return phases.getTurn() == advance.get("turn").getAsInt()
                    && phases.getPhase() == PhaseType.valueOf(advance.get("phase").getAsString());
        }

        boolean reached() {
            PhaseHandler phases = game.getPhaseHandler();
            int turn = phases.getTurn();
            if (turn > advanceTurn || (turn == advanceTurn && phases.getPhase().isAfter(advancePhase))) {
                throw new StepFailed("passed turn " + advanceTurn + " " + advancePhase + " without priority there");
            }
            return turn == advanceTurn && phases.getPhase() == advancePhase;
        }

        /**
         * The deepest stack entry a "resolve" step resolves: the top one, or where the step
         * says how many objects Vellum's stack held as the Resolve began ("stack", n) and
         * Forge's holds more, the n-th from the bottom. Vellum gives no priority to a player
         * who could only pass, so a counterspell cast at a player with no answer resolved in
         * Vellum as it was cast, and Forge's harness resolves it first.
         */
        SpellAbilityStackInstance resolvedLast(JsonObject step) {
            int above = step.has("stack") ? game.getStack().size() - step.get("stack").getAsInt() : 0;
            SpellAbilityStackInstance last = game.getStack().peek();
            for (SpellAbilityStackInstance si : game.getStack()) {
                if (above-- < 0) {
                    break;
                }
                last = si;
            }
            return last;
        }

        boolean onStack(SpellAbilityStackInstance entry) {
            for (SpellAbilityStackInstance si : game.getStack()) {
                if (si == entry) {
                    return true;
                }
            }
            return false;
        }

        /** Whether `player` could do anything but pass: play a land, cast a spell, activate a non-mana ability. */
        boolean hasChoice(Player player) {
            for (Card card : game.getCardsInGame()) {
                if (card.isInZone(ZoneType.Stack) || card.isInZone(ZoneType.Library)) {
                    continue;
                }
                for (SpellAbility sa : card.getAllPossibleAbilities(player, true)) {
                    if (sa.isManaAbility()) {
                        // Vellum offers a mana ability that is activated only as an instant
                        // (CR 605.3b) as a choice, like any other activation.
                        if (sa.getRestrictions().isInstantSpeed() && sa.canPlay()
                                && ComputerUtilCost.canPayCost(sa, player, false)) {
                            return true;
                        }
                        continue;
                    }
                    if (sa.isLandAbility()) {
                        if (player.canPlayLand(card, false, sa)) {
                            return true;
                        }
                        continue;
                    }
                    if (sa.canPlay() && ComputerUtilCost.canPayCost(sa, player, false) && hasTargets(sa)) {
                        if (System.getenv("VELLUM_FORGE_TRACE") != null) {
                            notes.add("choice for p" + seat(player) + ": " + sa);
                        }
                        return true;
                    }
                }
            }
            return false;
        }

        boolean hasTargets(SpellAbility sa) {
            for (SpellAbility part = sa; part != null; part = part.getSubAbility()) {
                if (part.usesTargeting()) {
                    TargetRestrictions tr = part.getTargetRestrictions();
                    if (tr.getMinTargets(part.getHostCard(), part) > 0 && candidates(part).isEmpty()) {
                        return false;
                    }
                }
            }
            return true;
        }

        List<GameObject> candidates(SpellAbility sa) {
            List<GameObject> result = new ArrayList<>();
            for (GameEntity entity : sa.getTargetRestrictions().getAllCandidates(sa, false)) {
                // A spell is targeted as itself, not as its card on the stack.
                if (!(entity instanceof Card card && card.isInZone(ZoneType.Stack))) {
                    result.add(entity);
                }
            }
            for (SpellAbilityStackInstance si : game.getStack()) {
                if (sa.canTargetSpellAbility(si.getSpellAbility())) {
                    result.add(si.getSpellAbility());
                }
            }
            return result;
        }

        // ---- Actions ----

        Card find(Player player, String name, ZoneType... zones) {
            return find(player, name, false, zones);
        }

        Card find(Player player, String name, boolean mayUseExilePermission, ZoneType... zones) {
            for (ZoneType zone : zones) {
                for (Card card : game.getCardsIn(zone)) {
                    if (!named(card, name)) {
                        continue;
                    }
                    Player holder = zone == ZoneType.Battlefield ? card.getController() : card.getOwner();
                    // A permission can let this player play another player's card from exile.
                    if (holder == player || mayUseExilePermission && zone == ZoneType.Exile
                            && card.getAllPossibleAbilities(player, true).stream()
                                    .anyMatch(sa -> (sa.isSpell() || sa.isLandAbility()) && sa.canPlay())) {
                        return card;
                    }
                }
            }
            throw new StepFailed("p" + seat(player) + " has no " + name);
        }

        SpellAbility landPlay(Player player, JsonObject step) {
            // A permission can allow a land play from exile, including from another player's exile.
            // A static rule change can also allow a land play from a graveyard or the top of a
            // library.
            Card card = find(player, step.get("card").getAsString(), true,
                    ZoneType.Hand, ZoneType.Exile, ZoneType.Graveyard, ZoneType.Library);
            for (SpellAbility sa : card.getAllPossibleAbilities(player, true)) {
                if (sa.isLandAbility() && sa.canPlay()) {
                    sa.setActivatingPlayer(player);
                    return sa;
                }
            }
            throw new StepFailed("Forge offers no land play for " + card);
        }

        /** Forge puts each spell on its own card state, with separate abilities for these casting modes. */
        static String spellMode(SpellAbility ability) {
            if (ability.isCastFaceDown()) {
                return "Morph";
            }
            if (ability.isKeyword(Keyword.FUSE)) {
                return "Fuse";
            }
            return ability.hasParam("Prototype") ? "Prototype" : null;
        }

        static boolean matchesSpell(SpellAbility ability, JsonObject step) {
            if (!ability.isSpell()) {
                return false;
            }
            CardStateName state = ability.getCardStateName();
            if (step.has("spell")) {
                return state != null && ability.getCardState().getName().equals(step.get("spell").getAsString());
            }
            return state == null || state == CardStateName.Original;
        }

        SpellAbility cast(Player player, JsonObject step) {
            String name = step.get("card").getAsString();
            String cost = step.has("cost") ? step.get("cost").getAsString() : null;
            boolean escape = "Escape".equals(cost);
            // Escape, retrace and disturb each cast the card from its owner's graveyard.
            boolean graveyardCost = escape || "Retrace".equals(cost) || "Disturb".equals(cost);
            Card card = graveyardCost || step.has("from_graveyard") ? find(player, name, ZoneType.Graveyard)
                    : find(player, name, true, ZoneType.Hand, ZoneType.Graveyard, ZoneType.Exile, ZoneType.Library,
                            ZoneType.Command);
            boolean withoutManaCost = "WithoutManaCost".equals(cost);
            SpellAbility chosen = null;
            SpellAbility plain = null;
            for (SpellAbility sa : card.getAllPossibleAbilities(player, true)) {
                String mode = spellMode(sa);
                if (!matchesSpell(sa, step) || card.getOwner() != player && !sa.canPlay()) {
                    continue;
                }
                if (mode != null) {
                    if (mode.equals(cost)) {
                        chosen = sa;
                        break;
                    }
                    continue;
                }
                if (withoutManaCost) {
                    CardPlayOption permission = sa.getMayPlayOption();
                    if (permission != null && permission.getPayManaCost() == CardPlayOption.PayManaCost.NO
                            && sa.getAlternativeCost() == null && sa.canPlay()) {
                        chosen = sa;
                        break;
                    }
                    continue;
                }
                // An alternative cost no keyword names, as Force of Will's, is a spell Forge
                // builds from a static ability: one that is not the card's basic spell and has
                // no keyword's alternative cost.
                boolean unnamed = sa.getAlternativeCost() == null && !sa.isBasicSpell();
                boolean alternative = sa.getAlternativeCost() != null || unnamed;
                // A plotted card is cast from exile without paying its mana cost: Forge's own
                // alternative cost for it, taken whenever the step names no cost.
                if (cost == null && sa.getAlternativeCost() != null && sa.getAlternativeCost().name().equals("Plotted")) {
                    chosen = sa;
                    break;
                }
                if (!alternative && plain == null) {
                    plain = sa;
                }
                if (cost == null && card.getOwner() != player && alternative
                        && sa.getPayCosts().getTotalMana().isZero()) {
                    chosen = sa; // The permission to cast the opponent's card without its mana cost.
                    break;
                }
                boolean conditional = "ConditionalAlternative".equals(cost);
                if (alternative && cost != null && (conditional
                        ? sa.canPlay()
                        : unnamed ? cost.equalsIgnoreCase("Alternative")
                        : sa.getAlternativeCost().name().equalsIgnoreCase(cost.equals("Foretell") ? "Foretold" : cost))) {
                    chosen = sa;
                }
            }
            if (chosen == null && !escape && !withoutManaCost && !"ConditionalAlternative".equals(cost) && !"Morph".equals(cost) && !"Fuse".equals(cost) && !"Prototype".equals(cost)) {
                chosen = plain; // with an optional cost, chosen on the spell itself below
            }
            if (chosen == null) {
                throw new StepFailed("Forge offers no castable spell for " + name + (cost == null ? "" : " with " + cost));
            }
            if (cost != null && !withoutManaCost && !"ConditionalAlternative".equals(cost) && spellMode(chosen) == null && chosen.getAlternativeCost() == null) {
                List<OptionalCostValue> picked = optionalCosts(chosen, cost);
                if (picked.isEmpty()) {
                    keywordCost = cost; // a keyword cost, chosen as Forge casts
                } else {
                    chosen = forge.game.GameActionUtil.addOptionalCosts(chosen, picked);
                }
            }
            chosen = withAdditionalCostChoice(chosen, step);
            chosen.setActivatingPlayer(player);
            splicing = new ArrayList<>();
            splicedCast = step.has("splice");
            if (step.has("splice")) {
                step.getAsJsonArray("splice").forEach(spliced -> splicing.add(spliced.getAsString()));
            }
            Integer divided = step.has("divided") ? step.get("divided").getAsInt() : null;
            prepare(player, chosen, divided);
            if (step.has("exile-cost")) {
                ZoneType from = escape ? ZoneType.Graveyard : ZoneType.Hand;
                ArrayDeque<JsonObject> picks = new ArrayDeque<>();
                step.getAsJsonArray("exile-cost").forEach(pick -> picks.add(pick.getAsJsonObject()));
                Cost payment = chosen.getPayCosts().copy();
                payment.getCostParts().replaceAll(part -> part instanceof CostExile exile
                        && exile.getFrom().equals(List.of(from)) && exile.zoneRestriction == 1
                        ? new ScriptedExile(exile, from, picks) : part);
                chosen.setPayCosts(payment);
                exilePayment = new ExilePayment(escape ? new JsonArray() : null, picks);
            }
            if (step.has("delve")) {
                exilePayment = new ExilePayment(step.getAsJsonArray("delve"),
                        exilePayment == null ? new ArrayDeque<>() : exilePayment.exile());
            }
            return chosen;
        }

        static List<OptionalCostValue> optionalCosts(SpellAbility spell, String cost) {
            List<OptionalCostValue> available = forge.game.GameActionUtil.getOptionalCostValues(spell);
            List<OptionalCostValue> picked = new ArrayList<>();
            for (String raw : cost.split(",")) {
                String token = raw.trim();
                if (token.isEmpty()) {
                    continue;
                }
                boolean matched = false;
                for (OptionalCostValue value : available) {
                    if (value.getType().name().equalsIgnoreCase(token) || value.toString().contains(token)) {
                        if (!picked.contains(value)) {
                            picked.add(value);
                        }
                        matched = true;
                    }
                }
                if (matched) {
                    continue;
                }
                int split = token.length();
                while (split > 0 && Character.isDigit(token.charAt(split - 1))) {
                    split--;
                }
                if (split < token.length()) {
                    String base = token.substring(0, split);
                    int wantedIndex = Integer.parseInt(token.substring(split));
                    int seen = 0;
                    for (OptionalCostValue value : available) {
                        if (value.getType().name().equalsIgnoreCase(base)) {
                            seen++;
                            if (seen == wantedIndex && !picked.contains(value)) {
                                picked.add(value);
                            }
                        }
                    }
                }
            }
            return picked;
        }

        /**
         * Forge's AI chooses all cost cards before paying mana. Replay the scripted picks
         * when this cost is paid, after any cards used for delve have been exiled.
         */
        private final class ScriptedExile extends CostExile {
            private final ArrayDeque<JsonObject> picks;
            private final ZoneType from;

            ScriptedExile(CostExile cost, ZoneType from, ArrayDeque<JsonObject> picks) {
                super(cost.getAmount(), cost.getType(), cost.getTypeDescription(), from);
                this.from = from;
                this.picks = picks;
            }

            @Override
            public boolean payAsDecided(Player payer, PaymentDecision decision, SpellAbility ability, boolean effect) {
                CardCollection candidates = CardLists.getValidCards(payer.getCardsIn(from),
                        getType().split(";"), payer, ability.getHostCard(), ability);
                candidates = CardLists.filter(candidates, CardPredicates.canExiledBy(ability, effect));
                return super.payAsDecided(payer, scriptedCostCards(this, ability, candidates, picks), ability, effect);
            }
        }

        /**
         * A spell whose additional cost is one of several ("blight 2 or pay {1}") is a spell for
         * each alternative in Forge (`GameActionUtil.getAdditionalCostSpell`), and its basic spell
         * pays none of them. Take the one Vellum paid: the alternative at the index of its
         * "cost-choice" answer where it asked, and otherwise the only one it could pay, the first
         * Forge can pay: the blight where a creature can be blighted. The blight's creature is
         * the script's where Vellum asked ("blight-cost").
         */
        SpellAbility withAdditionalCostChoice(SpellAbility spell, JsonObject step) {
            List<SpellAbility> alternatives = forge.game.GameActionUtil.getAdditionalCostSpell(spell);
            if (alternatives.size() == 1 && alternatives.get(0) == spell) {
                return spell;
            }
            ArrayDeque<JsonObject> blight = step.has("blight-cost") ? costPicks(step, "blight-cost") : null;
            SpellAbility chosen;
            if (step.has("cost-choice")) {
                int index = step.get("cost-choice").getAsInt();
                if (index >= alternatives.size()) {
                    throw new StepFailed("alternative " + index + " of " + alternatives);
                }
                chosen = alternatives.get(index);
            } else {
                // Forge lists the alternatives it can pay, in the card's order, as Vellum does.
                chosen = alternatives.get(0);
            }
            if (blight != null) {
                Cost payment = chosen.getPayCosts().copy();
                payment.getCostParts().replaceAll(part -> part instanceof CostBlight cost
                        ? new ScriptedBlight(cost, blight) : part);
                chosen.setPayCosts(payment);
            }
            return chosen;
        }

        /** The AI chooses the creature to blight internally. Use the script's choice. */
        private final class ScriptedBlight extends CostBlight {
            private final ArrayDeque<JsonObject> picks;

            ScriptedBlight(CostBlight cost, ArrayDeque<JsonObject> picks) {
                super(cost.getAmount());
                this.picks = picks;
            }

            @Override
            public boolean payAsDecided(Player payer, PaymentDecision decision, SpellAbility ability, boolean effect) {
                JsonObject pick = picks.poll();
                if (pick == null) {
                    throw new StepFailed("missing scripted blight for " + this);
                }
                CardCollection candidates = CardLists.getValidCards(payer.getCardsIn(ZoneType.Battlefield),
                        "Creature.YouCtrl".split(";"), payer, ability.getHostCard(), ability);
                Card card = (Card) resolvePick(pick, List.copyOf(candidates));
                return super.payAsDecided(payer, PaymentDecision.card(card), ability, effect);
            }
        }

        static ArrayDeque<JsonObject> costPicks(JsonObject step, String key) {
            ArrayDeque<JsonObject> picks = new ArrayDeque<>();
            step.getAsJsonArray(key).forEach(pick -> picks.add(pick.getAsJsonObject()));
            return picks;
        }

        SpellAbility withCostPayments(SpellAbility ability, JsonObject step) {
            boolean hasReturn = step.has("return-to-hand-cost");
            boolean hasSacrifice = step.has("sacrifice-cost");
            if (!hasReturn && !hasSacrifice) {
                return ability;
            }
            Cost payment = ability.getPayCosts().copy();
            if (hasReturn) {
                ArrayDeque<JsonObject> picks = costPicks(step, "return-to-hand-cost");
                payment.getCostParts().replaceAll(part -> part instanceof CostReturn returning && !returning.payCostFromSource()
                        ? new ScriptedReturn(returning, picks) : part);
                returnPayment = picks;
            }
            if (hasSacrifice) {
                ArrayDeque<JsonObject> picks = costPicks(step, "sacrifice-cost");
                payment.getCostParts().replaceAll(part -> part instanceof CostSacrifice sac && !sac.payCostFromSource()
                        ? new ScriptedSacrifice(sac, picks) : part);
                sacrificePayment = picks;
            }
            ability.setPayCosts(payment);
            return ability;
        }

        /** The AI chooses what to return internally. Use the script's choice when Forge pays. */
        private final class ScriptedReturn extends CostReturn {
            private final ArrayDeque<JsonObject> picks;

            ScriptedReturn(CostReturn cost, ArrayDeque<JsonObject> picks) {
                super(cost.getAmount(), cost.getType(), cost.getTypeDescription());
                this.picks = picks;
            }

            @Override
            @SuppressWarnings("unchecked")
            public <T> T accept(ICostVisitor<T> visitor) {
                if ((ICostVisitor<?>) visitor instanceof AiCostDecision) {
                    // Forge's AI skips targets when choosing what to return. The script can
                    // legally return a target and validates its choice when the cost is paid.
                    return (T) PaymentDecision.number(0);
                }
                return super.accept(visitor);
            }

            @Override
            public boolean payAsDecided(Player payer, PaymentDecision decision, SpellAbility ability, boolean effect) {
                CardCollection candidates = CardLists.getValidCards(payer.getCardsIn(ZoneType.Battlefield),
                        getType().split(";"), payer, ability.getHostCard(), ability);
                return super.payAsDecided(payer, scriptedCostCards(this, ability, candidates, picks), ability, effect);
            }
        }

        /** The AI chooses what to sacrifice internally. Use the script's choice when Forge pays. */
        private final class ScriptedSacrifice extends CostSacrifice {
            private final ArrayDeque<JsonObject> picks;

            ScriptedSacrifice(CostSacrifice cost, ArrayDeque<JsonObject> picks) {
                super(cost.getAmount(), cost.getType(), cost.getTypeDescription());
                this.picks = picks;
            }

            @Override
            public boolean payAsDecided(Player payer, PaymentDecision decision, SpellAbility ability, boolean effect) {
                CardCollection candidates = CardLists.getValidCards(payer.getCardsIn(ZoneType.Battlefield),
                        getType().split(";"), payer, ability.getHostCard(), ability);
                candidates = CardLists.filter(candidates, CardPredicates.canBeSacrificedBy(ability, effect));
                return super.payAsDecided(payer, scriptedCostCards(this, ability, candidates, picks), ability, effect);
            }
        }

        /** Takes the scripted discard when Forge pays a resolving ability's cost. */
        private final class ScriptedDiscard extends CostDiscard {
            ScriptedDiscard(CostDiscard cost) {
                super(cost.getAmount(), cost.getType(), cost.getTypeDescription());
            }

            @Override
            public boolean payAsDecided(Player payer, PaymentDecision decision, SpellAbility ability, boolean effect) {
                JsonObject pick = takeFor(payer, "discard");
                if (pick != null) {
                    Card card = (Card) resolvePick(pick, List.copyOf(payer.getCardsIn(ZoneType.Hand)));
                    decision = PaymentDecision.card(card);
                }
                return super.payAsDecided(payer, decision, ability, effect);
            }
        }

        PaymentDecision scriptedCostCards(CostPartWithList cost, SpellAbility ability, CardCollection candidates,
                ArrayDeque<JsonObject> picks) {
            CardCollection chosen = new CardCollection();
            for (int i = 0; i < cost.getAbilityAmount(ability); i++) {
                JsonObject pick = picks.poll();
                if (pick == null) {
                    throw new StepFailed("missing scripted pick for " + cost);
                }
                Card card = (Card) resolvePick(pick, List.copyOf(candidates));
                candidates.remove(card);
                chosen.add(card);
            }
            return PaymentDecision.card(chosen);
        }

        /**
         * Selects a mana ability activated at priority (CR 605.3b), as Lion's Eye Diamond's.
         */
        SpellAbility manaAbility(Player player, JsonObject step) {
            String name = step.get("card").getAsString();
            String selector = step.get("ability").getAsString();
            Card card = find(player, name, ZoneType.Battlefield);
            List<String> seen = new ArrayList<>();
            for (SpellAbility sa : card.getManaAbilities()) {
                seen.add(sa.toString());
                if (!sa.toString().contains(selector)) {
                    continue;
                }
                sa.setActivatingPlayer(player);
                return sa;
            }
            throw new StepFailed("Forge offers no mana ability of " + name + " matching " + selector + "; it offers " + seen);
        }

        SpellAbility activate(Player player, JsonObject step) {
            String name = step.get("card").getAsString();
            String selector = step.get("ability").getAsString();
            Card card = find(player, name, ZoneType.Battlefield, ZoneType.Hand, ZoneType.Graveyard, ZoneType.Exile);
            List<String> seen = new ArrayList<>();
            List<SpellAbility> offered = new ArrayList<>();
            for (SpellAbility sa : card.getAllPossibleAbilities(player, true)) {
                if (sa.isSpell() || sa.isLandAbility() || sa.isManaAbility()) {
                    continue;
                }
                sa.setActivatingPlayer(player);
                // An ability with a turn limit can remain in the card's list after use.
                if (step.has("once_each_turn") && !sa.canPlay()) {
                    continue;
                }
                seen.add(sa.toString());
                offered.add(sa);
                if (sa.toString().contains(selector)) {
                    prepare(player, sa);
                    return sa;
                }
            }
            // Forge builds a description from its own script, whose wording may be older than
            // the Oracle text the selector comes from ("Exile all cards from target player's
            // graveyard" for "Exile target player's graveyard"). A card with one activated
            // ability has only that one to activate.
            if (offered.size() == 1) {
                SpellAbility sa = offered.get(0);
                prepare(player, sa);
                return sa;
            }
            throw new StepFailed("Forge offers no ability of " + name + " matching " + selector + "; it offers " + seen);
        }

        /** Takes the casting's X and targets. A modal cast needs its modes before its targets. */
        void prepare(Player player, SpellAbility sa) {
            prepare(player, sa, null);
        }

        void prepare(Player player, SpellAbility sa, Integer divided) {
            JsonObject x = takeFollowing(player, Set.of("X"));
            if (x != null) {
                sa.setXManaCostPaid(x.get("n").getAsInt());
            }
            JsonObject replicate = takeRepeatedCount(player);
            if (replicate != null) {
                pendingReplicate = replicate.get("n").getAsInt();
            }
            if (!scriptedModes(player, sa)) {
                chooseTargets(player, sa, divided);
            }
        }

        boolean scriptedModes(Player player, SpellAbility sa) {
            return sa.getApi() == ApiType.Charm && isAnswer(peekPastAsserts(), player, MODE_ANSWERS);
        }

        /** Mana the scripted modes add after Forge starts casting. */
        String modeMana(Player player, SpellAbility sa) {
            if (!scriptedModes(player, sa)) {
                return "";
            }
            StringBuilder mana = new StringBuilder();
            for (int i = next; i < steps.size(); i++) {
                JsonObject step = steps.get(i);
                if ("assert".equals(op(step))) {
                    continue;
                }
                if (!isAnswer(step, player, MODE_ANSWERS)) {
                    break;
                }
                JsonObject pick = step.getAsJsonObject("pick");
                if (pick.has("mode_mana")) {
                    mana.append(pick.get("mode_mana").getAsString());
                }
            }
            return mana.toString();
        }

        /** Chooses each targeted part's targets from the script's TargetCount and Target answers, or the only candidates. */
        void chooseTargets(Player player, SpellAbility sa) {
            chooseTargets(player, sa, null);
        }

        /** Chooses the targets of the parts of a spliced spell that its cast has not chosen yet. */
        void chooseUnchosenTargets(Player player, SpellAbility sa) {
            for (SpellAbility part = sa; part != null; part = part.getSubAbility()) {
                if (part.usesTargeting() && part.getTargets().isEmpty()) {
                    chooseTargets(player, part, null);
                }
            }
        }

        void chooseTargets(Player player, SpellAbility sa, Integer divided) {
            for (SpellAbility part = sa; part != null; part = part.getSubAbility()) {
                if (!part.usesTargeting()) {
                    continue;
                }
                // A copy keeps the original number of targets and the share at
                // each position, even if its controller chooses new recipients.
                boolean divides = part.isDividedAsYouChoose();
                List<Integer> shares = sa.isCopied() && divides
                        ? part.getTargets().stream().map(part::getDividedValue).toList() : List.of();
                part.resetTargets();
                TargetRestrictions tr = part.getTargetRestrictions();
                int min = tr.getMinTargets(part.getHostCard(), part);
                int max = tr.getMaxTargets(part.getHostCard(), part);
                JsonObject count = takeFollowing(player, Set.of("TargetCount"));
                int wanted = shares.isEmpty() ? (count != null ? count.get("n").getAsInt() : min)
                        : shares.size();
                List<GameObject> candidates = candidates(part);
                List<GameObject> chosen = new ArrayList<>();
                for (int i = 0; i < wanted; i++) {
                    JsonObject pick = takeFollowing(player, Set.of("Target"));
                    GameObject target;
                    if (pick != null) {
                        target = resolvePick(pick, candidates);
                    } else if (candidates.size() == 1 || (max == 1 && wanted == 1 && sameName(candidates))) {
                        // Vellum asks nothing of one candidate, or of interchangeable ones.
                        target = candidates.get(0);
                    } else {
                        throw new StepFailed("unscripted target for " + part + " among " + candidates);
                    }
                    candidates.remove(target);
                    part.getTargets().add(target);
                    chosen.add(target);
                }
                if (!shares.isEmpty()) {
                    for (int i = 0; i < chosen.size(); i++) {
                        part.addDividedAllocation(chosen.get(i), shares.get(i));
                    }
                } else if (divides && !chosen.isEmpty()) {
                    int total = divided != null ? divided : AbilityUtils.calculateAmount(
                            part.getHostCard(), part.getParam("DividedAsYouChoose"), part);
                    int remaining = total;
                    for (int i = 0; i < chosen.size(); i++) {
                        int others = chosen.size() - 1 - i;
                        int share;
                        if (others == 0) {
                            share = remaining;
                        } else if (remaining == others + 1) {
                            share = 1;
                        } else {
                            JsonObject pick = takeFollowing(player, Set.of("DivideDamage"));
                            if (pick == null) {
                                throw new StepFailed("unscripted divided damage share for " + part);
                            }
                            share = pick.get("n").getAsInt();
                        }
                        remaining -= share;
                        part.addDividedAllocation(chosen.get(i), share);
                    }
                }
            }
        }

        static boolean sameName(List<GameObject> objects) {
            if (objects.isEmpty()) {
                return false;
            }
            String first = null;
            for (GameObject object : objects) {
                if (!(object instanceof Card card)) {
                    return false;
                }
                if (first == null) {
                    first = card.getName();
                } else if (!first.equals(card.getName())) {
                    return false;
                }
            }
            return true;
        }

        GameObject resolvePick(JsonObject pick, List<? extends GameObject> options) {
            String kind = pick.get("pick").getAsString();
            for (GameObject option : options) {
                switch (kind) {
                    case "Card" -> {
                        String name = pick.get("card").getAsString();
                        if (option instanceof Card card && named(card, name)) {
                            return option;
                        }
                        if (option instanceof SpellAbility spell && named(spell.getHostCard(), name)) {
                            return option;
                        }
                    }
                    case "Player" -> {
                        if (option instanceof Player p && seat(p) == pick.get("player").getAsInt()) {
                            return option;
                        }
                    }
                    case "DefendingPlayer" -> {
                        // A created attacker can choose the defending player or their planeswalker.
                        if (option instanceof Player) {
                            return option;
                        }
                    }
                    default -> throw new StepFailed("a " + kind + " pick where Forge wants one of " + options);
                }
            }
            throw new StepFailed("no " + pick + " among " + options);
        }

        // ---- Asserts ----

        /** Whether `card` goes by `name` in a scenario: its own name, or for a face-down card, which has none (CR 708.2a), its card's. */
        static boolean named(Card card, String name) {
            return card.getName().equals(name)
                    || (card.isFaceDown() && card.getState(CardStateName.Original).getName().equals(name))
                    || (card.isSplitCard() && card.getCurrentStateName() == CardStateName.Original
                        && card.getState(CardStateName.LeftSplit).getName().equals(name));
        }

        List<Card> controlled(Player player, String name) {
            List<Card> result = new ArrayList<>();
            for (Card card : player.getCardsIn(ZoneType.Battlefield)) {
                if (named(card, name)) {
                    result.add(card);
                }
            }
            return result;
        }

        Card first(Player player, String name, Boolean token) {
            for (Card card : controlled(player, name)) {
                if (token == null || card.isToken() == token) {
                    return card;
                }
            }
            throw new StepFailed("p" + seat(player) + " controls no " + (Boolean.TRUE.equals(token) ? "token " : "") + name);
        }

        /** The first object named `name` in `zone`: a permanent `player` controls, a spell they control, or a card they own elsewhere. */
        Card in(Player player, String zone, String name) {
            ZoneType type = ZoneType.valueOf(zone);
            if (type == ZoneType.Battlefield) {
                return first(player, name, null);
            }
            for (Card card : game.getCardsIn(type)) {
                Player who = type == ZoneType.Stack ? card.getController() : card.getOwner();
                if (who == player && named(card, name)) {
                    return card;
                }
            }
            throw new StepFailed("p" + seat(player) + " has no " + name + " in " + zone);
        }

        /** A card's colors by name, white first. */
        static List<String> colorNames(Card card) {
            forge.card.ColorSet set = card.getColor();
            List<String> names = new ArrayList<>();
            if (set.hasWhite()) {
                names.add("White");
            }
            if (set.hasBlue()) {
                names.add("Blue");
            }
            if (set.hasBlack()) {
                names.add("Black");
            }
            if (set.hasRed()) {
                names.add("Red");
            }
            if (set.hasGreen()) {
                names.add("Green");
            }
            return names;
        }

        Card snapshotObject(JsonObject ref) {
            Player player = player(ref);
            ZoneType zone = ZoneType.valueOf(ref.get("zone").getAsString());
            String name = ref.get("name").isJsonNull() ? null : ref.get("name").getAsString();
            int left = ref.get("index").getAsInt();
            for (Card card : player.getCardsIn(zone)) {
                if ((card.isFaceDown() ? name == null : card.getName().equals(name)) && left-- == 0) {
                    return card;
                }
            }
            List<String> found = new ArrayList<>();
            for (Card card : player.getCardsIn(zone)) {
                found.add("'" + card.getName() + "' (face down: " + card.isFaceDown()
                        + ", token: " + card.isToken() + ")");
            }
            throw new StepFailed("no object at " + ref + " among " + found);
        }

        // Forge models basic landwalk as a parameterized keyword. The remaining entries
        // use its keyword enum. Mana abilities do not appear in either list.
        static final Map<String, String> SNAPSHOT_LANDWALK = Map.of(
                "PLAINSWALK", "Landwalk:Plains", "ISLANDWALK", "Landwalk:Island",
                "SWAMPWALK", "Landwalk:Swamp", "MOUNTAINWALK", "Landwalk:Mountain",
                "FORESTWALK", "Landwalk:Forest");
        static final Set<Keyword> SNAPSHOT_KEYWORDS = Set.of(
                Keyword.BANDING, Keyword.MENACE, Keyword.FIRST_STRIKE, Keyword.DOUBLE_STRIKE, Keyword.FLYING, Keyword.REACH,
                Keyword.VIGILANCE,
                Keyword.FLASH, Keyword.HASTE, Keyword.DELVE, Keyword.CONVOKE, Keyword.IMPROVISE, Keyword.TRAMPLE,
                Keyword.LIFELINK,
                Keyword.DEATHTOUCH, Keyword.INDESTRUCTIBLE, Keyword.SHROUD, Keyword.CHANGELING, Keyword.DEVOID,
                Keyword.SHADOW, Keyword.ASCEND, Keyword.FLANKING, Keyword.DEFENDER, Keyword.FEAR,
                Keyword.INTIMIDATE, Keyword.SKULK, Keyword.HORSEMANSHIP, Keyword.INFECT,
                Keyword.WITHER);

        static List<String> strings(JsonArray values) {
            List<String> result = new ArrayList<>();
            for (JsonElement value : values) {
                result.add(value.getAsString());
            }
            return result;
        }

        static void snapshotEquals(String field, Object expected, Object actual) {
            if (!expected.equals(actual)) {
                throw new StepFailed(field + ": expected " + expected + ", Forge has " + actual);
            }
        }

        void checkPermanentState(JsonObject assertion) {
            Card card = snapshotObject(assertion.getAsJsonObject("object"));
            JsonObject state = assertion.getAsJsonObject("state");
            snapshotEquals("colors", strings(state.getAsJsonArray("colors")), colorNames(card));
            var type = card.getType();
            snapshotEquals("types", Set.copyOf(strings(state.getAsJsonArray("types"))),
                    type.getCoreTypes().stream().map(t -> t.name().toUpperCase(java.util.Locale.ROOT))
                            .collect(Collectors.toSet()));
            boolean allCreatureTypes = state.get("all_creature_types").getAsBoolean();
            snapshotEquals("has every creature type", allCreatureTypes, type.hasAllCreatureTypes());
            snapshotEquals("subtypes", Set.copyOf(strings(state.getAsJsonArray("subtypes"))),
                    type.getSubtypes().stream()
                            .filter(subtype -> !allCreatureTypes || !forge.card.CardType.isACreatureType(subtype))
                            .collect(Collectors.toSet()));
            Set<String> keywords = SNAPSHOT_KEYWORDS.stream().filter(card::hasKeyword)
                    .map(Enum::name).collect(Collectors.toSet());
            SNAPSHOT_LANDWALK.forEach((keyword, script) -> {
                if (card.hasKeyword(script)) {
                    keywords.add(keyword);
                }
            });
            for (var hexproof : card.getKeywords(Keyword.HEXPROOF)) {
                String original = hexproof.getOriginal();
                if (original.equals("Hexproof")) {
                    keywords.add("HEXPROOF");
                    continue;
                }
                for (String color : List.of("White", "Blue", "Black", "Red", "Green")) {
                    if (original.equals("Hexproof:" + color)) {
                        keywords.add("HEXPROOF_FROM_" + color.toUpperCase(java.util.Locale.ROOT));
                    }
                }
            }
            snapshotEquals("keywords", Set.copyOf(strings(state.getAsJsonArray("keywords"))), keywords);
            snapshotEquals("damage marked", state.get("damage").getAsInt(), card.getDamage());
            GameEntity host = null;
            if (!state.get("attached_to").isJsonNull()) {
                host = snapshotObject(state.getAsJsonObject("attached_to"));
            } else if (state.has("enchanted_player")) {
                host = game.getRegisteredPlayers().get(state.get("enchanted_player").getAsInt());
            }
            if (!java.util.Objects.equals(host, card.getEntityAttachedTo())) {
                throw new StepFailed("attached to " + card.getEntityAttachedTo() + ", expected " + host);
            }
            if (!state.get("pt").isJsonNull()) {
                JsonArray pt = state.getAsJsonArray("pt");
                snapshotEquals("power", pt.get(0).getAsInt(), card.getNetPower());
                snapshotEquals("toughness", pt.get(1).getAsInt(), card.getNetToughness());
            }
        }

        void checkStackObject(JsonObject assertion) {
            int depth = assertion.get("depth").getAsInt();
            int left = depth;
            for (SpellAbilityStackInstance item : game.getStack()) {
                if (left-- == 0) {
                    snapshotEquals("is a spell", assertion.get("spell").getAsBoolean(), item.isSpell());
                    snapshotEquals("stack controller", assertion.get("controller").getAsInt(), seat(item.getActivatingPlayer()));
                    snapshotEquals("stack name", assertion.get("name").getAsString(), item.getSourceCard().getName());
                    return;
                }
            }
            throw new StepFailed("empty stack at depth " + depth);
        }

        void checkManaPool(JsonObject assertion) {
            byte[] colors = forge.card.mana.ManaAtom.MANATYPES;
            JsonArray amounts = assertion.getAsJsonArray("amounts");
            for (int i = 0; i < colors.length; i++) {
                snapshotEquals("mana pool: " + colors[i], amounts.get(i).getAsInt(),
                        player(assertion).getManaPool().getAmountOfColor(colors[i]));
            }
        }

        void check(JsonObject step) {
            JsonObject a = step.getAsJsonObject("assertion");
            String kind = a.get("assert").getAsString();
            Object expected;
            Object actual;
            try {
                switch (kind) {
                    case "Life" -> {
                        expected = a.get("life").getAsInt();
                        actual = player(a).getLife();
                    }
                    case "Designation" -> {
                        expected = a.get("held").getAsBoolean();
                        Player holder = player(a);
                        actual = switch (a.get("designation").getAsString()) {
                            case "Monarch" -> holder.isMonarch();
                            case "Initiative" -> holder.hasInitiative();
                            case "CitysBlessing" -> holder.hasBlessing();
                            default -> throw new IllegalArgumentException("unknown designation " + a);
                        };
                    }
                    case "Speed" -> {
                        expected = a.get("speed").getAsInt();
                        actual = player(a).getSpeed();
                    }
                    case "RingLevel" -> {
                        expected = a.get("level").getAsInt();
                        actual = Math.min(4, player(a).getNumRingTemptedYou());
                    }
                    case "RingBearer" -> {
                        expected = a.get("card").isJsonNull() ? "none" : a.get("card").getAsString();
                        Card bearer = player(a).getRingBearer();
                        actual = bearer == null || !bearer.isInPlay() ? "none" : bearer.getName();
                    }
                    case "DayNight" -> {
                        expected = a.get("time").getAsString();
                        actual = game.isDay() ? "day" : game.isNight() ? "night" : "neither";
                    }
                    case "CastAvailable" -> {
                        expected = a.get("available").getAsBoolean();
                        ZoneType zone = ZoneType.valueOf(a.get("zone").getAsString());
                        String name = a.get("card").getAsString();
                        Player caster = player(a);
                        boolean offered = false;
                        for (Card card : game.getCardsIn(zone)) {
                            if (!named(card, name)) {
                                continue;
                            }
                            // Forge sets the origin when it moves a cast to the stack. Pass
                            // it on a copy so the static restriction can read it during a probe.
                            Card proposed = CardCopyService.getLKICopy(card);
                            proposed.setCastFrom(card.getZone());
                            if (card.getAllPossibleAbilities(caster, true).stream()
                                    .anyMatch(sa -> sa.isSpell() && sa.canPlay()
                                            && sa.checkRestrictions(proposed, caster)
                                            && ComputerUtilCost.canPayCost(sa, caster, false)
                                            && hasTargets(sa))) {
                                offered = true;
                                break;
                            }
                        }
                        actual = offered;
                    }
                    case "ActivationAvailable" -> {
                        expected = a.get("available").getAsBoolean();
                        Player activator = player(a);
                        boolean offered = false;
                        for (Card card : controlled(activator, a.get("card").getAsString())) {
                            if (card.getAllPossibleAbilities(activator, true).stream()
                                    .anyMatch(sa -> sa.isActivatedAbility() && !sa.isManaAbility()
                                            && sa.canPlay()
                                            && ComputerUtilCost.canPayCost(sa, activator, false)
                                            && hasTargets(sa))) {
                                offered = true;
                                break;
                            }
                        }
                        actual = offered;
                    }
                    case "Count" -> {
                        expected = a.get("count").getAsInt();
                        ZoneType zone = ZoneType.valueOf(a.get("zone").getAsString());
                        String name = a.get("card").isJsonNull() ? null : a.get("card").getAsString();
                        int count = 0;
                        for (Card card : game.getCardsIn(zone)) {
                            if (card.getOwner() == player(a) && (name == null || named(card, name))) {
                                count++;
                            }
                        }
                        actual = count;
                    }
                    case "CommanderDamage" -> {
                        // CR 903.10a: the combat damage `victim` has been dealt by the
                        // commander of the seat `commander`.
                        expected = a.get("damage").getAsInt();
                        Player victim = game.getRegisteredPlayers().get(a.get("victim").getAsInt());
                        actual = victim.getCommanderDamage(commanderOf(a.get("commander").getAsInt()));
                    }
                    case "Tapped" -> {
                        expected = a.get("count").getAsInt();
                        int count = 0;
                        for (Card card : controlled(player(a), a.get("card").getAsString())) {
                            if (card.isTapped()) {
                                count++;
                            }
                        }
                        actual = count;
                    }
                    case "TappedMana" -> {
                        // Vellum records it only while each of these permanents makes one
                        // mana for a tap, so Forge's choice of sources for a payment keeps it.
                        expected = a.get("count").getAsInt();
                        int count = 0;
                        for (Card card : player(a).getCardsIn(ZoneType.Battlefield)) {
                            if (card.isTapped() && !card.getManaAbilities().isEmpty()) {
                                count++;
                            }
                        }
                        actual = count;
                    }
                    case "Controls" -> {
                        expected = a.get("count").getAsInt();
                        actual = controlled(player(a), a.get("card").getAsString()).size();
                    }
                    case "FaceDown" -> {
                        expected = a.get("count").getAsInt();
                        int count = 0;
                        for (Card card : controlled(player(a), a.get("card").getAsString())) {
                            if (card.isFaceDown()) {
                                count++;
                            }
                        }
                        actual = count;
                    }
                    case "Attacking" -> {
                        expected = a.get("count").getAsInt();
                        Combat combat = game.getCombat();
                        int count = 0;
                        for (Card card : controlled(player(a), a.get("card").getAsString())) {
                            if (combat != null && combat.isAttacking(card)) {
                                count++;
                            }
                        }
                        actual = count;
                    }
                    case "Pt" -> {
                        Card card = first(player(a), a.get("card").getAsString(), a.get("token").getAsBoolean());
                        expected = a.get("power").getAsInt() + "/" + a.get("toughness").getAsInt();
                        actual = card.getNetPower() + "/" + card.getNetToughness();
                    }
                    case "Creature" -> {
                        expected = a.get("creature").getAsBoolean();
                        actual = first(player(a), a.get("card").getAsString(), null).isCreature();
                    }
                    case "Monstrous" -> {
                        expected = a.get("monstrous").getAsBoolean();
                        actual = first(player(a), a.get("card").getAsString(), null).isMonstrous();
                    }
                    case "Subtype" -> {
                        expected = a.get("has").getAsBoolean();
                        first(player(a), a.get("card").getAsString(), null);
                        actual = false;
                        for (Card card : controlled(player(a), a.get("card").getAsString())) {
                            actual = (Boolean) actual || card.getType().hasSubtype(a.get("subtype").getAsString());
                        }
                    }
                    case "Counters" -> {
                        expected = a.get("count").getAsInt();
                        CounterType type = CounterType.getType(a.get("kind").getAsString());
                        actual = first(player(a), a.get("card").getAsString(), null).getCounters(type);
                    }
                    case "PlayerCounters" -> {
                        expected = a.get("count").getAsLong();
                        CounterType type = CounterEnumType.valueOf(a.get("kind").getAsString());
                        actual = (long) player(a).getCounters(type);
                    }
                    case "Colors" -> {
                        List<String> colors = new ArrayList<>();
                        for (JsonElement color : a.getAsJsonArray("colors")) {
                            colors.add(color.getAsString());
                        }
                        expected = colors;
                        actual = colorNames(in(player(a), a.get("zone").getAsString(), a.get("card").getAsString()));
                    }
                    case "PtIn" -> {
                        Card card = in(player(a), a.get("zone").getAsString(), a.get("card").getAsString());
                        expected = a.get("power").getAsInt() + "/" + a.get("toughness").getAsInt();
                        actual = card.getNetPower() + "/" + card.getNetToughness();
                    }
                    case "ManaValue" -> {
                        Card permanent = snapshotObject(a.getAsJsonObject("object"));
                        expected = a.get("value").getAsInt();
                        actual = permanent.getCMC();
                    }
                    case "PermanentState" -> {
                        checkPermanentState(a);
                        return;
                    }
                    case "StackObject" -> {
                        checkStackObject(a);
                        return;
                    }
                    case "ManaPool" -> {
                        checkManaPool(a);
                        return;
                    }
                    case "Stack" -> {
                        expected = a.get("count").getAsInt();
                        actual = game.getStack().size();
                    }
                    case "Library" -> {
                        List<String> top = new ArrayList<>();
                        for (JsonElement name : a.getAsJsonArray("top")) {
                            top.add(name.getAsString());
                        }
                        expected = top;
                        List<String> names = new ArrayList<>();
                        CardCollectionView library = player(a).getCardsIn(ZoneType.Library);
                        for (int i = 0; i < Math.min(top.size(), library.size()); i++) {
                            names.add(library.get(i).getName());
                        }
                        actual = names;
                    }
                    case "Mana" -> {
                        expected = a.get("amount").getAsInt();
                        byte color = (byte) forge.card.mana.ManaAtom.class.getField(a.get("color").getAsString()).getInt(null);
                        actual = player(a).getManaPool().getAmountOfColor(color);
                    }
                    case "Outcome" -> {
                        JsonObject outcome = a.getAsJsonObject("outcome");
                        expected = outcome.toString();
                        JsonObject now = new JsonObject();
                        if (!game.isGameOver()) {
                            now.addProperty("ending", "InProgress");
                        } else if (game.getOutcome().isDraw()) {
                            now.addProperty("ending", "Draw");
                        } else {
                            now.addProperty("ending", "Win");
                            now.addProperty("player", seat(game.getOutcome().getWinningPlayer().getPlayer() == null
                                    ? null : winner()));
                        }
                        actual = now.toString();
                    }
                    default -> throw new StepFailed("unknown assert " + kind);
                }
            } catch (StepFailed e) {
                failures.add("step " + (next - 1) + " " + a + ": " + e.getMessage());
                return;
            } catch (ReflectiveOperationException e) {
                throw new StepFailed("bad mana color in " + a);
            }
            if (!expected.equals(actual)) {
                failures.add("step " + (next - 1) + " " + a + ": Forge has " + actual + " at " + where());
            }
        }

        Player winner() {
            for (Player p : game.getRegisteredPlayers()) {
                if (!p.hasLost()) {
                    return p;
                }
            }
            return null;
        }

        String where() {
            PhaseHandler phases = game.getPhaseHandler();
            return "turn " + phases.getTurn() + " " + phases.getPhase() + ", stack " + game.getStack().size();
        }

        static JsonArray strings(List<String> values) {
            JsonArray array = new JsonArray();
            values.forEach(array::add);
            return array;
        }

        static String stackTrace(Throwable t) {
            java.io.StringWriter writer = new java.io.StringWriter();
            t.printStackTrace(new java.io.PrintWriter(writer));
            String text = writer.toString();
            return text.length() > 4000 ? text.substring(0, 4000) : text;
        }
    }

    static final class ScriptedLobbyPlayer extends LobbyPlayerAi {
        private final Run run;

        ScriptedLobbyPlayer(String name, Run run) {
            super(name, null);
            this.run = run;
        }

        @Override
        public Player createIngamePlayer(Game game, int id) {
            Player player = new Player(getName(), game, id);
            player.setFirstController(new ScriptedController(game, player, this, run));
            return player;
        }

        @Override
        public PlayerController createMindSlaveController(Player master, Player slave) {
            return new ScriptedController(slave.getGame(), slave, this, run);
        }
    }

    /** The AI's controller, with the script's answers where it has them. */
    static final class ScriptedController extends PlayerControllerAi {
        private static final Set<String> YES_NO = Set.of("YesNo");
        private static final Set<String> KEEP_BY_TYPE = Set.of("KeepByType");
        private static final Set<String> TAKE_BY_TYPE = Set.of("TakeByType");
        private static final Set<String> DAMAGE_DIVISION = Set.of("DamageDivision");
        /** The colors by Vellum's number for each, as Forge names them in lower case. */
        private static final String[] COLORS = {"white", "blue", "black", "red", "green"};
        /** The name chosen for Vellum's "another card": a real card that no scenario uses. */
        private static final String ANOTHER_CARD = "Black Lotus";
        /**
         * The words a text change chooses among (purposes "replace-word" and "new-word"), in the
         * order Vellum numbers them: the five colors, then the five basic land types.
         */
        private static final String[] WORDS = {
            "white", "blue", "black", "red", "green", "Plains", "Island", "Swamp", "Mountain", "Forest"
        };
        private static final Set<String> OBJECTS = Set.of("ChooseObject", "ChooseUpTo", "Target", "AttackTarget", "CastOffer");
        private static final Set<String> OPTIONAL_OBJECTS = Set.of("ChooseObject", "ChooseUpTo", "Target", "AttackTarget", "CastOffer", "YesNo");

        private final Run run;
        // What the script picked since this player's last priority, in its order.
        private final List<Object> lastPicks = new ArrayList<>();
        // Whether the last `pickMany` ended because the script had no further answer, not Done.
        private boolean scriptRanOut;
        // The purpose of the last answer `pickMany` took, for the confirmation Forge asks after it.
        private String lastPurpose;

        ScriptedController(Game game, Player player, LobbyPlayerAi lobby, Run run) {
            super(game, player, lobby);
            this.run = run;
        }

        @Override
        public List<SpellAbility> chooseSpellAbilityToPlay() {
            lastPicks.clear();
            return run.priority(player);
        }

        @Override
        public boolean playChosenSpellAbility(SpellAbility sa) {
            if (sa.isManaAbility()) {
                JsonArray taps = run.taps;
                run.taps = null;
                floatTaps(sa, taps, true);
                if (!ComputerUtil.playNoStack(player, sa, getGame(), true)) {
                    throw new StepFailed("Forge could not activate " + sa);
                }
                // A mana ability does not use the stack (CR 605.3b), so the player's next
                // priority is the decision the asserts after the activation apply to. A choice
                // the activation asked for (such as which replacement effect applies to the
                // mana) cleared `stopped` as it was answered, so set it again here.
                run.stopped = true;
                return true;
            }
            if (sa.isLandAbility()) {
                if (!sa.canPlay()) {
                    throw new StepFailed("Forge does not allow " + sa);
                }
                sa.resolve();
                return true;
            }
            int before = getGame().getStack().size();
            // Forge chains the selected modes during casting, before calling for targets.
            // The AI pays from the mana pool first, so the sources
            // Vellum tapped go there before Forge pays the spell's costs.
            boolean played;
            try {
                floatTaps(sa);
                played = ComputerUtil.handlePlayingSpellAbility(player, sa,
                        run.scriptedModes(player, sa) ? spell -> run.chooseTargets(player, spell)
                                : run.splicedCast ? spell -> run.chooseUnchosenTargets(player, spell) : null);
                if (played && run.exilePayment != null && !run.exilePayment.exile().isEmpty()) {
                    throw new StepFailed("unused exile picks for " + sa);
                }
                if (played && run.returnPayment != null && !run.returnPayment.isEmpty()) {
                    throw new StepFailed("unused return-to-hand picks for " + sa);
                }
                if (played && run.sacrificePayment != null && !run.sacrificePayment.isEmpty()) {
                    throw new StepFailed("unused sacrifice picks for " + sa);
                }
            } finally {
                run.splicedCast = false;
                run.exilePayment = null;
                run.returnPayment = null;
                run.sacrificePayment = null;
            }
            if (!played) {
                throw new StepFailed("Forge did not play " + sa + " (stack " + before + ")");
            }
            return true;
        }

        @Override
        public List<AbilitySub> chooseModeForAbility(SpellAbility sa, List<AbilitySub> possible,
                int min, int max, boolean allowRepeat) {
            if (!run.scriptedModes(player, sa)) {
                return super.chooseModeForAbility(sa, possible, min, max, allowRepeat);
            }
            // Vellum identifies modes by their printed position even when Forge has filtered
            // out illegal choices. Forge sorts and copies the chosen modes before targeting.
            List<AbilitySub> printed = sa.getAdditionalAbilityList("Choices");
            List<AbilitySub> chosen = new ArrayList<>();
            while (run.isAnswer(run.peekPastAsserts(), player, MODE_ANSWERS)) {
                JsonObject pick = run.take(player, MODE_ANSWERS, "choose a mode");
                if ("Pass".equals(pick.get("pick").getAsString())) {
                    break;
                }
                int index = pick.get("n").getAsInt();
                if (index < 0 || index >= printed.size() || !possible.contains(printed.get(index))
                        || (!allowRepeat && chosen.contains(printed.get(index)))) {
                    throw new StepFailed("unavailable printed mode " + (index + 1) + " for " + sa);
                }
                chosen.add(printed.get(index));
            }
            // Vellum announces a spell's modes before its X (CR 601.2b), where `prepare` reads
            // the X of any other spell before anything else.
            JsonObject x = run.takeFollowing(player, Set.of("X"));
            if (x != null) {
                sa.setXManaCostPaid(x.get("n").getAsInt());
            }
            if (chosen.size() < min || chosen.size() > max) {
                throw new StepFailed("expected " + min + " to " + max + " scripted modes for " + sa
                        + ", got " + chosen.size());
            }
            return chosen;
        }

        /**
         * Taps each mana source Vellum tapped for the payment of `paying`, an untapped permanent
         * of that name this player controls, for mana in the pool. Left to the AI, the payment
         * could tap another source than Vellum did, as Winds of Abandon paid with the only Swamp
         * left no {B} for Drudge Skeletons' regeneration. A tap is a name, or for a source of
         * recorded mana an object naming the color and restriction, plus the amount when
         * tapping also sacrificed the source. For the others the trace
         * does not say which color a source of several made, so sources of one color go first,
         * and each of several then makes a color the cost still needs, if any.
         */
        void floatTaps(SpellAbility paying) {
            JsonArray names = run.taps;
            run.taps = null;
            floatTaps(paying, names, false);
        }

        void floatTaps(SpellAbility paying, JsonArray names, boolean ordered) {
            if (names == null) {
                return;
            }
            List<Card> sources = new ArrayList<>();
            Map<Card, JsonObject> made = new java.util.HashMap<>();
            for (JsonElement tap : names) {
                JsonObject known = tap.isJsonObject() ? tap.getAsJsonObject() : null;
                String name = known != null ? known.get("card").getAsString() : tap.getAsString();
                Card found = null;
                for (Card card : player.getCardsIn(ZoneType.Battlefield)) {
                    if (!card.isTapped() && !sources.contains(card) && card.getName().equals(name)
                            && !card.getManaAbilities().isEmpty()) {
                        found = card;
                        break;
                    }
                }
                if (found == null) {
                    throw new StepFailed("Forge has no untapped " + name + " to tap for mana");
                }
                sources.add(found);
                if (known != null) {
                    made.put(found, known);
                }
            }
            String modeMana = run.modeMana(player, paying);
            if (!ordered && made.values().stream().noneMatch(tap -> tap.has("ability"))) {
                sources.sort(java.util.Comparator.comparingInt(card -> manaOptions(card).size()));
            }
            for (Card card : sources) {
                JsonObject recorded = made.get(card);
                if (recorded != null && recorded.has("ability")) {
                    floatPricedTap(card, recorded);
                    continue;
                }
                List<Map.Entry<SpellAbility, String>> options = manaOptions(card);
                if (options.isEmpty()) {
                    throw new StepFailed("Forge has no free mana ability on " + card);
                }
                Map.Entry<SpellAbility, String> pick = options.get(0);
                boolean printedTap = recorded != null && recorded.has("printed_tap");
                if (printedTap) {
                    // Replay the printed ability. Forge applies the live mana replacement.
                    pick = options.stream()
                            .filter(option -> option.getKey().getPayCosts().hasSpecificCostType(CostTap.class))
                            .findFirst()
                            .orElseThrow(() -> new StepFailed("Forge has no printed tap ability on " + card));
                } else if (recorded != null) {
                    pick = recorded(card, options, recorded);
                } else {
                    for (Map.Entry<SpellAbility, String> option : options) {
                        if (needs(paying, option.getValue(), modeMana)) {
                            pick = option;
                            break;
                        }
                        // Mana of any color is made in the first color the cost still needs.
                        if (option.getKey().getManaPart().isAnyMana()) {
                            String color = java.util.stream.Stream.of("W", "U", "B", "R", "G")
                                    .filter(c -> needs(paying, c, modeMana)).findFirst().orElse(null);
                            if (color != null) {
                                pick = Map.entry(option.getKey(), color);
                                break;
                            }
                        }
                    }
                }
                SpellAbility mana = pick.getKey();
                // The ability keeps the player last offered it, who gets its mana.
                mana.setActivatingPlayer(player);
                forge.game.spellability.AbilityManaPart part = mana.getManaPart();
                if (part.isComboMana() || recorded != null && !printedTap && part.isAnyMana()
                        || recorded == null && part.isAnyMana() && !pick.getValue().equals("Any")) {
                    // Forge offers mana of any color only in the colors of the express choice.
                    part.setExpressChoice(pick.getValue());
                }
                if (!ComputerUtil.playNoStack(player, mana, getGame(), true)) {
                    throw new StepFailed("Forge could not tap " + card + " for mana");
                }
            }
            if (System.getenv("VELLUM_FORGE_TRACE") != null) {
                run.notes.add("floated for " + paying.getHostCard() + ": " + player.getManaPool().totalMana() + " cost " + paying.getPayCosts());
            }
        }

        /**
         * The mana ability of `card` and the color, among `options`, that made the mana the
         * trace recorded in `made`: of the color it names, restricted ("Spend this mana only
         * ...") or not as it says. Mana of any color ("Any") is made as the color named.
         */
        static Map.Entry<SpellAbility, String> recorded(
                Card card, List<Map.Entry<SpellAbility, String>> options, JsonObject made) {
            String color = made.get("color").getAsString();
            boolean restricted = made.get("restricted").getAsBoolean();
            for (Map.Entry<SpellAbility, String> option : options) {
                SpellAbility ability = option.getKey();
                forge.game.spellability.AbilityManaPart part = ability.getManaPart();
                boolean sacrifice = ability.getPayCosts().getCostParts().stream()
                        .anyMatch(cost -> cost instanceof CostSacrifice && cost.payCostFromSource());
                if (sacrifice != made.has("sacrifice")) {
                    continue;
                }
                if (sacrifice && (ability.getPayCosts().getCostParts().size() != 2
                        || !ability.getPayCosts().hasSpecificCostType(CostTap.class)
                        || !ability.getParamOrDefault("Amount", "1").equals(made.get("amount").getAsString()))) {
                    continue;
                }
                boolean kind = part.getManaRestrictions().isEmpty() != restricted;
                if (kind && (option.getValue().equals(color) || part.isAnyMana() && !color.equals("C"))) {
                    return Map.entry(option.getKey(), color);
                }
            }
            throw new StepFailed("Forge's " + card + " has no mana ability that makes " + made);
        }

        /** Activates a filter using mana floated by the preceding taps in the trace. */
        void floatPricedTap(Card card, JsonObject recorded) {
            String selector = recorded.get("ability").getAsString();
            SpellAbility mana = card.getManaAbilities().stream()
                    .filter(ability -> ability.toString().contains(selector))
                    .findFirst()
                    .orElseThrow(() -> new StepFailed("Forge has no " + selector + " on " + card));
            mana.setActivatingPlayer(player);
            forge.game.spellability.AbilityManaPart part = mana.getManaPart();
            if (part.isComboMana() || part.isAnyMana()) {
                part.setExpressChoice(recorded.get("colors").getAsString());
            }
            boolean paid = recorded.has("spent")
                    ? playWithRecordedMana(mana, recorded.getAsJsonArray("spent"))
                    : ComputerUtil.playNoStack(player, mana, getGame(), true);
            if (!paid) {
                throw new StepFailed("Forge could not activate " + mana + " after its prerequisite taps");
            }
        }

        /** Pays the original cost with the chosen mana. Restore the rest before resolving. */
        boolean playWithRecordedMana(SpellAbility ability, JsonArray spent) {
            ManaPool pool = player.getManaPool();
            List<Mana> reserved = new ArrayList<>();
            try {
                int[] needed = new int[ManaAtom.MANATYPES.length];
                int remaining = 0;
                for (int i = 0; i < needed.length; i++) {
                    needed[i] = spent.get(i).getAsInt();
                    remaining += needed[i];
                }
                for (var mana = pool.iterator(); mana.hasNext();) {
                    Mana unit = mana.next();
                    int color = ManaAtom.getIndexOfFirstManaType(unit.getColor());
                    if (needed[color] > 0 && !unit.isRestricted()) {
                        needed[color]--;
                        remaining--;
                    } else {
                        reserved.add(unit);
                        mana.remove();
                    }
                }
                if (remaining != 0) {
                    throw new StepFailed("Forge lacks the recorded mana for " + ability);
                }
                if (!ComputerUtilCost.canPayCost(ability, player, true)
                        || !new CostPayment(ability.getPayCosts(), ability)
                                .payComputerCosts(new AiCostDecision(player, ability, true))) {
                    return false;
                }
            } finally {
                reserved.forEach(pool::addManaNoEvent);
                player.updateManaForView();
            }
            AbilityUtils.resolve(ability);
            return true;
        }

        /** Each mana ability of `card` with each color it can make, as a short color name. */
        static List<Map.Entry<SpellAbility, String>> manaOptions(Card card) {
            List<Map.Entry<SpellAbility, String>> options = new ArrayList<>();
            for (SpellAbility mana : card.getManaAbilities()) {
                if (!mana.getPayCosts().getTotalMana().isZero()) {
                    continue;
                }
                forge.game.spellability.AbilityManaPart part = mana.getManaPart();
                if (part.isComboMana()) {
                    for (String color : part.getComboColors(mana).split(" ")) {
                        options.add(Map.entry(mana, color));
                    }
                } else {
                    options.add(Map.entry(mana, part.getOrigProduced()));
                }
            }
            return options;
        }

        /** Whether the cost of `paying` has more shards of `color` than the pool has mana of it. */
        boolean needs(SpellAbility paying, String color, String modeMana) {
            byte code = forge.card.MagicColor.fromName(color);
            if (code == 0 || paying.getPayCosts() == null) {
                return false;
            }
            int shards = 0;
            for (forge.card.mana.ManaCostShard shard : paying.getPayCosts().getTotalMana()) {
                if (shard.isMonoColor() && shard.isColor(code)) {
                    shards++;
                }
            }
            String symbol = "{" + color + "}";
            for (int at = modeMana.indexOf(symbol); at >= 0;
                    at = modeMana.indexOf(symbol, at + symbol.length())) {
                shards++;
            }
            return shards > player.getManaPool().getAmountOfColor(code);
        }

        boolean yes(Set<String> kinds, String question, boolean otherwise) {
            JsonObject pick = run.take(player, kinds, question);
            if (pick == null) {
                return otherwise;
            }
            return switch (pick.get("pick").getAsString()) {
                case "Yes" -> true;
                case "No", "Done" -> false;
                default -> throw new StepFailed("a " + pick + " answer to " + question);
            };
        }

        @Override
        public boolean chooseBinary(SpellAbility sa, String question, BinaryChoiceType kind, Boolean defaultVal) {
            if (kind == BinaryChoiceType.HeadsOrTails) {
                // Replays Vellum's flip (CR 705.2): call heads, and the coin lands as Vellum's did.
                if (!run.scenario.has("flips")) {
                    throw new Unsupported("a coin flip, and the dump has no trace of Vellum's flips");
                }
                JsonObject flip = run.flips.poll();
                if (flip == null) {
                    throw new StepFailed("p" + run.seat(player) + " flips a coin Vellum did not flip");
                } else {
                    if (flip.get("player").getAsInt() != run.seat(player)) {
                        throw new StepFailed("p" + run.seat(player) + " flips a coin where Vellum's p" + flip.get("player") + " did");
                    }
                    run.random.force(flip.get("won").getAsBoolean());
                }
                return true;
            }
            return super.chooseBinary(sa, question, kind, defaultVal);
        }

        /**
         * Vellum's answer to a choice of a color (its purpose "color"), a number in the order
         * white, blue, black, red, green (CR 105.1), as the color of a protection Forge offers
         * among `choices` by lower-case name.
         */
        @Override
        public String chooseProtectionType(SpellAbility sa, List<String> choices) {
            JsonObject pick = run.takeFollowingFor(player, "color");
            if (pick == null) {
                return super.chooseProtectionType(sa, choices);
            }
            String color = COLORS[pick.get("n").getAsInt()];
            if (!choices.contains(color)) {
                throw new StepFailed("protection from " + color + " among " + choices);
            }
            return color;
        }

        /**
         * Vellum's answer to a choice of a card name (its purpose "card-name"), as Pithing
         * Needle asks as it enters: the card's name, or for "another card", which stands for
         * every name no card of the game has, a name no scenario uses.
         */
        @Override
        public String chooseCardName(SpellAbility sa, Predicate<ICardFace> cpp, String valid, String message) {
            String name = scriptedCardName();
            return name != null ? name : super.chooseCardName(sa, cpp, valid, message);
        }

        @Override
        public String chooseCardName(SpellAbility sa, List<ICardFace> faces, String message) {
            String name = scriptedCardName();
            return name != null ? name : super.chooseCardName(sa, faces, message);
        }

        /** The name Vellum's next answer chooses, if it answers a choice of a card name. */
        private String scriptedCardName() {
            JsonObject pick = run.takeFollowingFor(player, "card-name");
            if (pick == null) {
                // A choice among the cards of a kind ("card-name-of-kind") is asked in pages
                // when the catalog is long: each "Another card" opens the next page, so
                // follow the pages until one names a card or the last page says "another".
                pick = run.takeFollowingFor(player, "card-name-of-kind");
                while (pick != null && !pick.has("card")) {
                    JsonObject next = run.takeFollowingFor(player, "card-name-of-kind");
                    if (next == null) {
                        break;
                    }
                    pick = next;
                }
            }
            if (pick == null) {
                return null;
            }
            return pick.has("card") ? pick.get("card").getAsString() : ANOTHER_CARD;
        }

        /**
         * Vellum's answer to a choice of a color (its purpose "color") where Forge asks for a set,
         * as "As this creature enters, choose a color" does: the one color it names.
         */
        @Override
        public forge.card.ColorSet chooseColors(String message, SpellAbility sa, int min, int max, forge.card.ColorSet options) {
            JsonObject pick = run.takeFollowingFor(player, "color");
            if (pick == null) {
                return super.chooseColors(message, sa, min, max, options);
            }
            forge.card.ColorSet chosen = forge.card.ColorSet.fromNames(COLORS[pick.get("n").getAsInt()]);
            if (!options.hasAllColors(chosen.getColor())) {
                throw new StepFailed("color " + chosen + " among " + options);
            }
            return chosen;
        }

        /**
         * The kind of word of a text change, a color word or a basic land type, that Vellum's
         * coming "replace-word" answer names: Forge chooses it among the effect's two abilities
         * first, Vellum picks the word itself.
         */
        @Override
        public List<SpellAbility> chooseSpellAbilitiesForEffect(List<SpellAbility> spells, SpellAbility sa, String title, int num, Map<String, Object> params) {
            JsonObject word = run.peekFor(player, "replace-word");
            if (word != null && num == 1) {
                String kind = word.get("n").getAsInt() < 5 ? "ChangeColorWord" : "ChangeTypeWord";
                for (SpellAbility spell : spells) {
                    if (spell.hasParam(kind)) {
                        return List.of(spell);
                    }
                }
            }
            return super.chooseSpellAbilitiesForEffect(spells, sa, title, num, params);
        }

        /** Vellum's word for a text change, the one it replaces and then the new one. */
        private String scriptedWord() {
            JsonObject pick = run.takeFollowingFor(player, "replace-word");
            if (pick == null) {
                pick = run.takeFollowingFor(player, "new-word");
            }
            return pick == null ? null : WORDS[pick.get("n").getAsInt()];
        }

        /** Vellum's color word for a text change, or its choice of a color or mana color. */
        @Override
        public byte chooseColor(String message, SpellAbility sa, forge.card.ColorSet colors) {
            String word = scriptedWord();
            if (word == null) {
                JsonObject pick = run.takeFor(player, "resolving-mana-color");
                if (pick == null) {
                    pick = run.takeFollowingFor(player, "mana-color");
                }
                if (pick == null) {
                    pick = run.takeFollowingFor(player, "color");
                }
                if (pick == null) {
                    return super.chooseColor(message, sa, colors);
                }
                word = COLORS[pick.get("n").getAsInt()];
            }
            byte color = forge.card.MagicColor.fromName(word);
            if (!colors.hasAnyColor(color)) {
                throw new StepFailed("color word " + word + " among " + colors);
            }
            return color;
        }

        /**
         * Vellum's basic land type for a text change (purposes "replace-word", "new-word"), or
         * its answer to a choice of a creature type (its purpose "creature-type"), the type by
         * name. Vellum's "Another creature type", one no card of the game has, is a Kithkin
         * here: no card a scenario uses is one.
         */
        @Override
        public String chooseSomeType(String kindOfType, SpellAbility sa, Collection<String> validTypes, boolean isOptional) {
            String word = scriptedWord();
            if (word != null) {
                if (!validTypes.contains(word)) {
                    throw new StepFailed("land type " + word + " among " + validTypes);
                }
                return word;
            }
            JsonObject pick = run.takeFollowingFor(player, "creature-type");
            if (pick == null || !pick.has("name")) {
                return super.chooseSomeType(kindOfType, sa, validTypes, isOptional);
            }
            String type = pick.get("name").getAsString();
            if (type.equals("Another creature type")) {
                type = "Kithkin";
            }
            if (!validTypes.contains(type)) {
                throw new StepFailed("creature type " + type + " among " + validTypes.size() + " offered");
            }
            return type;
        }

        @Override
        public boolean confirmAction(SpellAbility sa, PlayerActionConfirmMode mode, String message, List<String> options, Card cardToShow, Map<String, Object> params) {
            // "Do you want to copy it?" after the permanent is chosen: Vellum's pick of the
            // permanent (`copies`) already said yes.
            if (sa != null && sa.getApi() == ApiType.Clone) {
                return true;
            }
            // "Do you want to play [land]?": Forge plays a land an effect offers without a
            // spell to cast (`PlayEffect`), so Vellum's offer, a pick of the land or a pass,
            // is answered here.
            if (sa != null && sa.getApi() == ApiType.Play && cardToShow != null && cardToShow.isLand()) {
                JsonObject pick = run.take(player, Set.of("CastOffer", "YesNo"), "play " + cardToShow);
                if (pick != null) {
                    String kind = pick.get("pick").getAsString();
                    return !(kind.equals("Pass") || kind.equals("No") || kind.equals("Done"));
                }
            }
            // "Do you want to play [card] transformed?" (a defeated Siege): Forge asks this
            // before it casts the spell, where Vellum's cast offer is one pick. A pass is the
            // answer no; a cast is left for `playSaFromPlayEffect`, which casts the spell.
            if (sa != null && sa.getApi() == ApiType.Play && sa.hasParam("CastTransformed")) {
                JsonObject head = run.peekPastAsserts();
                if (run.isAnswer(head, player, Set.of("CastOffer"))) {
                    String kind = head.getAsJsonObject("pick").get("pick").getAsString();
                    if (kind.equals("Pass") || kind.equals("Done")) {
                        run.take(player, Set.of("CastOffer"), "play " + cardToShow);
                        return false;
                    }
                    return true;
                }
            }
            // "Cancel Search? Up to 1 more card(s) can be selected": Forge asks one card at a
            // time and then whether to stop, where Vellum asks for one card after another and
            // takes a Done to stop. A Done of the same purpose as the last pick is that stop; a
            // card of that purpose is the next pick, and no answer left means stopping.
            if (message != null && message.startsWith("Cancel Search?") && lastPurpose != null) {
                JsonObject head = run.peekPastAsserts();
                if (run.isAnswerFor(head, player, lastPurpose) && run.isAnswer(head, player, Set.of("ChooseUpTo"))) {
                    if (head.getAsJsonObject("pick").get("pick").getAsString().equals("Done")) {
                        run.takeFollowing(player, Set.of("ChooseUpTo"));
                        return true;
                    }
                    return false;
                }
                return true;
            }
            return yes(YES_NO, "confirm " + message, super.confirmAction(sa, mode, message, options, cardToShow, params));
        }

        @Override
        public boolean confirmTrigger(WrappedAbility wrapper) {
            if (wrapper.isMandatory()) {
                return true;
            }
            return yes(YES_NO, "optional trigger " + wrapper, true);
        }

        @Override
        public void playSpellAbilityNoStack(SpellAbility ability, boolean canSetupTargets) {
            if (ability.getPayCosts() != null && run.isAnswerFor(run.peekPastAsserts(), player, "discard")) {
                Cost payment = ability.getPayCosts().copy();
                payment.getCostParts().replaceAll(part -> part instanceof CostDiscard discard
                        && "Card".equals(discard.getType()) && discard.getAbilityAmount(ability) == 1
                        ? run.new ScriptedDiscard(discard) : part);
                ability.setPayCosts(payment);
            }
            super.playSpellAbilityNoStack(ability, canSetupTargets);
        }

        /**
         * Vellum's answer to a replacement effect's choice among optional ones (its purpose
         * "replace"), while Forge applies it: the card whose effect applies, or "" for none.
         * Forge picks one effect ([`chooseSingleReplacementEffect`]) and then asks whether to
         * apply it ([`confirmReplacementEffect`]), and after a no picks among the rest again,
         * so declining is a no to each of the `declining` effects it offers.
         */
        private String replacing;
        private int declining;

        @Override
        public ReplacementEffect chooseSingleReplacementEffect(List<ReplacementEffect> possibleReplacers) {
            // Which of several mandatory effects applies first, as Chains of Mephistopheles,
            // Notion Thief, or Furnace of Rath against a damage shield: Vellum asks it as a pick of
            // one card, with no way to decline.
            if (replacing == null && possibleReplacers.size() > 1
                    && possibleReplacers.stream().noneMatch(re -> re.hasParam("Optional"))) {
                JsonObject pick = run.take(player, Set.of("ChooseObject"), "replacement among " + possibleReplacers);
                if (pick != null && pick.has("card")) {
                    String first = pick.get("card").getAsString();
                    for (ReplacementEffect re : possibleReplacers) {
                        // A shield a spell made is hosted by an effect card of that spell's.
                        Card host = re.getHostCard();
                        Card source = host.getEffectSource();
                        if (Run.named(host, first) || (source != null && Run.named(source, first))) {
                            return re;
                        }
                    }
                }
            }
            if (replacing == null) {
                for (ReplacementEffect re : possibleReplacers) {
                    Boolean copies = copies(re);
                    if (copies == null) {
                        continue;
                    }
                    replacing = copies ? re.getHostCard().getName() : "";
                    if (copies) {
                        return re;
                    }
                    break;
                }
            }
            if (replacing == null && possibleReplacers.stream().anyMatch(re -> re.hasParam("Optional"))) {
                JsonObject pick = run.take(player, Set.of("ChooseUpTo"), "replacement among " + possibleReplacers);
                if (pick != null) {
                    replacing = pick.has("card") ? pick.get("card").getAsString() : "";
                }
            }
            if (replacing != null && replacing.isEmpty()) {
                // A no to the optional effects leaves a mandatory one, if any, to apply first:
                // Vellum offers the optional ones again for whatever replaces the event.
                for (ReplacementEffect re : possibleReplacers) {
                    if (!re.hasParam("Optional")) {
                        replacing = null;
                        return re;
                    }
                }
                declining = possibleReplacers.size();
            } else if (replacing != null) {
                for (ReplacementEffect re : possibleReplacers) {
                    if (Run.named(re.getHostCard(), replacing)) {
                        return re;
                    }
                }
            }
            return super.chooseSingleReplacementEffect(possibleReplacers);
        }

        /**
         * For an optional replacement that has its permanent enter as a copy ("You may have this
         * creature enter as a copy of ..."), whether Vellum's script copies, or null for any other
         * effect or where the script does not say. Vellum asks one pick of the permanent to copy,
         * or none, where Forge asks whether to apply the effect and then which permanent: a pick
         * of a card applies the effect and is left for that choice; declining is taken here.
         */
        private Boolean copies(ReplacementEffect re) {
            SpellAbility copy = re.getOverridingAbility();
            if (!re.hasParam("Optional") || copy == null || copy.getApi() != ApiType.Clone) {
                return null;
            }
            JsonObject step = run.peekPastAsserts();
            if (!run.isAnswer(step, player, Set.of("ChooseUpTo"))) {
                return null;
            }
            if (step.getAsJsonObject("pick").has("card")) {
                return true;
            }
            run.take(player, Set.of("ChooseUpTo"), "copy " + re);
            return false;
        }

        @Override
        public boolean confirmReplacementEffect(ReplacementEffect re, SpellAbility effectSA, GameEntity affected, String question) {
            if (replacing == null) {
                Boolean copies = copies(re);
                if (copies != null) {
                    return copies;
                }
            }
            if (replacing != null) {
                boolean apply = !replacing.isEmpty() && Run.named(re.getHostCard(), replacing);
                if (apply || --declining <= 0) {
                    replacing = null;
                }
                return apply;
            }
            return yes(YES_NO, "replacement " + question, super.confirmReplacementEffect(re, effectSA, affected, question));
        }

        /**
         * Vellum asks once how many counters to pay ("pay-any-counters"). Forge asks the number
         * first and then whether to pay that much energy as a cost of its own, which follows
         * from the number, so the energy cost after the number is paid without an answer.
         */
        private boolean payingChosenEnergy;

        @Override
        public int chooseNumber(SpellAbility sa, String title, int min, int max) {
            JsonObject pick = run.takeFor(player, "pay-any-counters");
            if (pick == null && min < max) {
                return super.chooseNumber(sa, title, min, max);
            }
            // With nothing to choose between, Vellum asks nothing.
            long amount = pick == null ? min : pick.get("n").getAsLong();
            if (amount < min || amount > max) {
                throw new StepFailed("counter payment " + amount + " outside " + min + ".." + max);
            }
            payingChosenEnergy = true;
            return (int) amount;
        }

        @Override
        public forge.card.ICardFace chooseSingleCardFace(SpellAbility sa, List<forge.card.ICardFace> faces, String title) {
            JsonObject pick = run.takeFollowingFor(player, "dungeon");
            if (pick == null) {
                return super.chooseSingleCardFace(sa, faces, title);
            }
            String name = pick.get("name").getAsString();
            return faces.stream().filter(face -> face.getName().equals(name)).findFirst()
                    .orElseThrow(() -> new StepFailed("dungeon " + name + " among " + faces));
        }

        @Override
        public SpellAbility chooseSingleSpellForEffect(List<SpellAbility> options, SpellAbility sa, String title, Map<String, Object> params) {
            JsonObject pick = run.takeFollowingFor(player, "room");
            if (pick == null) {
                return super.chooseSingleSpellForEffect(options, sa, title, params);
            }
            String name = pick.get("name").getAsString();
            return options.stream().filter(option -> name.equals(option.getParam("RoomName"))).findFirst()
                    .orElseThrow(() -> new StepFailed("room " + name + " among " + options));
        }

        @Override
        public boolean payCostToPreventEffect(Cost cost, SpellAbility sa, boolean alreadyPaid, FCollectionView<Player> allPayers) {
            if (payingChosenEnergy && cost.getCostParts().stream().allMatch(part -> part instanceof CostPayEnergy)) {
                payingChosenEnergy = false;
                CostPayment pay = new CostPayment(cost, sa);
                return pay.payComputerCosts(new AiCostDecision(player, sa, true));
            }
            if (!ComputerUtilCost.canPayCost(cost, sa, player, true)) {
                return false;
            }
            JsonObject pick = run.take(player, YES_NO, "pay " + cost + " for " + sa);
            if (pick == null) {
                return super.payCostToPreventEffect(cost, sa, alreadyPaid, allPayers);
            }
            if (!pick.get("pick").getAsString().equals("Yes")) {
                return false;
            }
            if (cost.getCostParts().size() == 1 && cost.getCostParts().get(0) instanceof CostSacrifice sacrifice) {
                JsonObject permanent = run.takeFollowingFor(player, "sacrifice");
                if (permanent != null) {
                    ArrayDeque<JsonObject> picks = new ArrayDeque<>();
                    picks.add(permanent);
                    cost = cost.copy();
                    cost.getCostParts().set(0, run.new ScriptedSacrifice(sacrifice, picks));
                }
            }
            CostPayment pay = new CostPayment(cost, sa);
            return pay.payComputerCosts(new AiCostDecision(player, sa, true) {
                @Override
                public PaymentDecision visit(CostDiscard discard) {
                    // The AI picks the card while paying the cost, without asking the controller.
                    // Replay Vellum's choice when it asked which card to discard.
                    if (!Integer.valueOf(1).equals(discard.getAbilityAmount(sa))) {
                        return super.visit(discard);
                    }
                    JsonObject chosen = run.takeFor(player, "discard");
                    if (chosen == null) {
                        return super.visit(discard);
                    }
                    CardCollection candidates = CardLists.getValidCards(player.getCardsIn(ZoneType.Hand),
                            discard.getType().split(";"), player, sa.getHostCard(), sa);
                    return PaymentDecision.card((Card) run.resolvePick(chosen, List.copyOf(candidates)));
                }

                @Override
                public PaymentDecision visit(CostSacrifice sacrifice) {
                    // The AI picks what to sacrifice while paying this cost. Follow the script
                    // when the scenario chose which permanent to sacrifice.
                    if (sacrifice.payCostFromSource() || !Integer.valueOf(1).equals(sacrifice.getAbilityAmount(sa))) {
                        return super.visit(sacrifice);
                    }
                    JsonObject chosen = run.takeFor(player, "sacrifice");
                    if (chosen == null) {
                        return super.visit(sacrifice);
                    }
                    CardCollection candidates = CardLists.getValidCards(player.getCardsIn(ZoneType.Battlefield),
                            sacrifice.getType().split(";"), player, sa.getHostCard(), sa);
                    candidates = CardLists.filter(candidates, CardPredicates.canBeSacrificedBy(sa, true));
                    return PaymentDecision.card((Card) run.resolvePick(chosen, List.copyOf(candidates)));
                }
            });
        }

        /**
         * Forge asks for the new targets of a spell or ability whose targets an effect changes
         * (`ChangeTargetsEffect`), and its AI never changes them. Vellum's answer of purpose
         * "change-target" (a target that must change) or "retarget" names the new target. Where Vellum answered silently because only one
         * other legal target exists, that one is taken.
         */
        @Override
        public forge.game.spellability.TargetChoices chooseNewTargetsFor(SpellAbility ability, Predicate<GameObject> filter, boolean optional) {
            SpellAbility sa = ability instanceof WrappedAbility wrapped ? wrapped.getWrappedAbility() : ability;
            if (!sa.usesTargeting()) {
                return null;
            }
            forge.game.spellability.TargetChoices old = sa.getTargets();
            List<GameObject> options = new ArrayList<>();
            for (GameObject option : run.candidates(sa)) {
                if (!old.contains(option) && (filter == null || filter.test(option))) {
                    options.add(option);
                }
            }
            JsonObject next = run.peekPastAsserts();
            boolean retargeting = run.isAnswerFor(next, player, "retarget");
            JsonObject pick = run.isAnswerFor(next, player, "change-target") || retargeting
                    ? run.take(player, Set.of("Target"), "new target")
                    : null;
            if (pick != null && retargeting) {
                // "Choose new targets" (CR 115.7d): one answer for each old target, in order,
                // naming that target to keep it or another legal one to change it.
                List<GameObject> keptOrNew = new ArrayList<>();
                List<GameObject> olds = new ArrayList<>();
                for (GameObject o : old) {
                    olds.add(o);
                }
                for (int i = 0; i < olds.size(); i++) {
                    JsonObject each = i == 0 ? pick : run.take(player, Set.of("Target"), "new target");
                    List<GameObject> choices = new ArrayList<>(options);
                    choices.add(olds.get(i));
                    keptOrNew.add(run.resolvePick(each, choices));
                }
                sa.resetTargets();
                for (GameObject target : keptOrNew) {
                    sa.getTargets().add(target);
                }
                return sa.getTargets();
            }
            GameObject chosen;
            if (pick != null) {
                chosen = run.resolvePick(pick, options);
            } else if (options.size() == 1 && old.size() == 1) {
                chosen = options.get(0);
            } else {
                return super.chooseNewTargetsFor(ability, filter, optional);
            }
            sa.resetTargets();
            sa.getTargets().add(chosen);
            return sa.getTargets();
        }

        @Override
        public <T extends GameEntity> T chooseSingleEntityForEffect(FCollectionView<T> options, DelayedReveal delayedReveal, SpellAbility sa, String title, boolean isOptional, Player targetedPlayer, Map<String, Object> params) {
            // Forge asks a mutating spell's controller which card goes on top (`MutateEffect`);
            // Vellum asks over (yes) or under (CR 702.140c).
            if (sa != null && sa.getApi() == ApiType.Mutate) {
                JsonObject pick = run.take(player, YES_NO, "mutate over " + options);
                if (pick != null) {
                    boolean over = pick.get("pick").getAsString().equals("Yes");
                    for (T option : options) {
                        if ((option instanceof Card c && c.getId() == sa.getHostCard().getId()) == over) {
                            return option;
                        }
                    }
                }
            }
            // The legend rule can ask before the script's next target or card choice.
            if (sa != null && sa.getApi() == ApiType.InternalLegendaryRule) {
                JsonObject pick = run.takeFollowingFor(player, "legend-rule");
                if (pick != null) {
                    @SuppressWarnings("unchecked")
                    T chosen = (T) run.resolvePick(pick, List.copyOf(options));
                    lastPicks.add(chosen);
                    return chosen;
                }
                return super.chooseSingleEntityForEffect(options, delayedReveal, sa, title, isOptional, targetedPlayer, params);
            }
            // The permanent a copy effect copies is Vellum's one pick of it, whatever the count.
            boolean copying = sa != null && sa.getApi() == ApiType.Clone;
            if (options.size() == 1 && !isOptional && !copying) {
                return options.get(0);
            }
            T kept = chooseKeepByType(List.copyOf(options), title);
            if (kept != null) {
                return kept;
            }
            List<T> picked = pickMany(List.copyOf(options), isOptional || copying ? 0 : 1, 1, "choose " + title);
            if (picked == null) {
                return super.chooseSingleEntityForEffect(options, delayedReveal, sa, title, isOptional, targetedPlayer, params);
            }
            return picked.isEmpty() ? null : picked.get(0);
        }

        @Override
        public <T extends GameEntity> List<T> chooseEntitiesForEffect(FCollectionView<T> options, int min, int max, DelayedReveal delayedReveal, SpellAbility sa, String title, Player relatedPlayer, Map<String, Object> params) {
            if (max == 1) {
                T kept = chooseKeepByType(List.copyOf(options), title);
                if (kept != null) {
                    return List.of(kept);
                }
            }
            List<T> picked = pickMany(List.copyOf(options), min, max, "choose " + title);
            return picked != null ? picked : super.chooseEntitiesForEffect(options, min, max, delayedReveal, sa, title, relatedPlayer, params);
        }

        @Override
        public CardCollectionView chooseCardsForEffect(CardCollectionView options, SpellAbility sa, String title, int min, int max, boolean isOptional, Map<String, Object> params) {
            if (isOptional && max == 1 && sa != null && sa.getApi() == ApiType.ChooseCard
                    && "Library".equals(sa.getParam("ChoiceZone"))
                    && "Card.ChosenType+YouOwn+IsImprinted".equals(sa.getParam("Choices"))) {
                CardCollectionView picked = chooseRevealedCardOfType(options, sa);
                if (picked != null) {
                    return picked;
                }
            }
            if (max == 1) {
                Card kept = chooseKeepByType(List.copyOf(options), title);
                if (kept != null) {
                    return new CardCollection(List.of(kept));
                }
            }
            List<Card> picked = pickMany(List.copyOf(options), isOptional ? 0 : min, max, "choose " + title);
            return picked != null ? new CardCollection(picked) : super.chooseCardsForEffect(options, sa, title, min, max, isOptional, params);
        }

        /** Replays one category's choice from the battlefield on resolution. */
        private <T extends GameEntity> T chooseKeepByType(List<T> options, String title) {
            if (options.size() < 2
                    || !run.isAnswer(run.peekPastAsserts(), player, KEEP_BY_TYPE)
                    || !options.stream().allMatch(o -> o instanceof Card c && c.isInZone(ZoneType.Battlefield))) {
                return null;
            }
            JsonObject step = run.peekPastAsserts();
            Set<String> category = new HashSet<>();
            if (step.has("category")) {
                for (JsonElement type : step.getAsJsonArray("category")) {
                    category.add(type.getAsString());
                }
            }
            if (!category.isEmpty() && !options.stream().allMatch(o ->
                    ((Card) o).getType().getCoreTypes().stream().anyMatch(t -> category.contains(t.name().toUpperCase(Locale.ROOT))))) {
                return null;
            }
            JsonObject pick = run.take(player, KEEP_BY_TYPE, "keep " + title);
            if (pick == null) {
                return null;
            }
            @SuppressWarnings("unchecked")
            T kept = (T) run.resolvePick(pick, options);
            lastPicks.add(kept);
            return kept;
        }

        /**
         * Forge offers one type at a time from the revealed cards, which the host holds as
         * imprinted cards during these callbacks. Vellum offers one set, so assign each
         * scripted card a distinct type before answering Forge's first prompt.
         */
        private CardCollectionView chooseRevealedCardOfType(CardCollectionView options, SpellAbility sa) {
            if (run.typeSelection == null || run.typeSelection.ability() != sa) {
                run.finishTypeSelection();
                JsonObject head = run.peekPastAsserts();
                if (run.mode == Run.Mode.ADVANCE || !run.isAnswer(head, player, TAKE_BY_TYPE)) {
                    return null;
                }
                int limit = head.has("limit") ? head.get("limit").getAsInt() : Integer.MAX_VALUE;
                List<Card> revealed = new ArrayList<>(sa.getHostCard().getImprintedCards());
                Map<String, Card> byType = new LinkedHashMap<>();
                while (byType.size() < limit && run.isAnswer(run.peekPastAsserts(), player, TAKE_BY_TYPE)) {
                    JsonObject pick = run.take(player, TAKE_BY_TYPE, "choose cards of distinct types");
                    if (pick.get("pick").getAsString().equals("Done")) {
                        break;
                    }
                    Card card = (Card) run.resolvePick(pick, revealed);
                    revealed.remove(card);
                    if (!assignType(card, byType, new HashSet<>())) {
                        throw new StepFailed("no distinct type for " + card + " with " + byType);
                    }
                }
                run.typeSelection = new Run.TypeSelection(sa, byType);
            }
            String type = sa.getHostCard().getChosenType();
            if (type == null || type.isEmpty()) {
                throw new StepFailed("Forge offered a revealed-card choice without a card type");
            }
            Card card = run.typeSelection.byType().remove(type.toLowerCase(Locale.ROOT));
            CardCollection picked = new CardCollection();
            if (card != null) {
                if (!options.contains(card)) {
                    throw new StepFailed("Forge did not offer " + card + " as " + type + " among " + options);
                }
                picked.add(card);
                lastPicks.add(card);
            }
            return picked;
        }

        /** Try another type for an earlier card if this card needs its current type. */
        private static boolean assignType(Card card, Map<String, Card> byType, Set<String> tried) {
            for (var type : card.getType().getCoreTypes()) {
                String name = type.name().toLowerCase(Locale.ROOT);
                if (tried.add(name)) {
                    Card previous = byType.get(name);
                    if (previous == null || assignType(previous, byType, tried)) {
                        byType.put(name, card);
                        return true;
                    }
                }
            }
            return false;
        }

        @Override
        public CardCollectionView choosePermanentsToSacrifice(SpellAbility sa, int min, int max, CardCollectionView valid, String message) {
            if (min == 1 && max == 1 && valid.size() == 1) {
                run.takeForcedSacrifice(player, valid.get(0));
            }
            if (sa.isEmerge() && run.sacrificePayment != null && !run.sacrificePayment.isEmpty()) {
                // Emerge's sacrifice is chosen as the cost is adjusted, which the script
                // recorded among the cast's cost picks.
                Card chosen = (Card) run.resolvePick(run.sacrificePayment.poll(), List.copyOf(valid));
                return new CardCollection(chosen);
            }
            List<Card> picked = pickMany(List.copyOf(valid), min, max, "sacrifice");
            return picked != null ? new CardCollection(picked) : super.choosePermanentsToSacrifice(sa, min, max, valid, message);
        }

        @Override
        public CardCollection chooseCardsToDiscardFrom(Player p, SpellAbility sa, CardCollection valid, int min, int max, CardCollectionView visible) {
            List<Card> picked = pickMany(List.copyOf(valid), min, max, "discard");
            return picked != null ? new CardCollection(picked) : super.chooseCardsToDiscardFrom(p, sa, valid, min, max, visible);
        }

        @Override
        public CardCollectionView chooseCardsForCost(CardCollectionView options, SpellAbility sa, CostPartWithList cpl, int amount, boolean isOptional, String prompt) {
            List<Card> picked = pickMany(List.copyOf(options), isOptional ? 0 : amount, amount, "cost " + prompt);
            return picked != null ? new CardCollection(picked) : super.chooseCardsForCost(options, sa, cpl, amount, isOptional, prompt);
        }

        /**
         * The cards delve exiles for the spell's generic mana (CR 702.66a), which Forge asks before
         * any mana is paid. The script's picks answer it; with none, Forge's AI chooses.
         */
        @Override
        public CardCollectionView chooseCardsToDelve(int genericAmount, CardCollection grave) {
            if (run.exilePayment != null && run.exilePayment.delve() != null) {
                JsonArray delve = run.exilePayment.delve();
                if (delve.size() > genericAmount) {
                    throw new StepFailed("too many scripted delve cards for " + genericAmount + " generic mana");
                }
                CardCollection remaining = new CardCollection(grave);
                CardCollection picked = new CardCollection();
                for (JsonElement pick : delve) {
                    Card card = (Card) run.resolvePick(pick.getAsJsonObject(), List.copyOf(remaining));
                    remaining.remove(card);
                    picked.add(card);
                }
                return picked;
            }
            scriptRanOut = false;
            List<Card> picked = pickMany(List.copyOf(grave), 0, genericAmount, "delve");
            if (picked == null) {
                return super.chooseCardsToDelve(genericAmount, grave);
            }
            // When the script's picks end without a Done and the cards left are all one name,
            // Vellum exiled as many of them as the generic mana still needed without asking
            // (CR 702.66a: each exiled card pays for {1}), so the harness does the same.
            // Forge would otherwise pay for the missing mana with nothing and not cast.
            List<Card> remaining = new ArrayList<>(grave);
            remaining.removeAll(picked);
            if (scriptRanOut && !picked.isEmpty() && alike(remaining)) {
                picked.addAll(remaining.subList(0, Math.min(genericAmount - picked.size(), remaining.size())));
            }
            return new CardCollection(picked);
        }

        /** Card picks until Done or `max`, or null if the script has none here. */
        <T> List<T> pickMany(List<T> options, int min, int max, String question) {
            return pickMany(options, min, max, question, min == 0 ? OPTIONAL_OBJECTS : OBJECTS, OBJECTS);
        }

        private <T> List<T> pickMany(List<T> options, int min, int max, String question,
                                    Set<String> firstKinds, Set<String> followingKinds) {
            if (options.size() == min && min == max) {
                lastPicks.addAll(options);
                return new ArrayList<>(options);
            }
            JsonObject firstStep = run.peekPastAsserts();
            String purpose = firstStep != null && firstStep.has("purpose") && !firstStep.get("purpose").isJsonNull()
                    ? firstStep.get("purpose").getAsString()
                    : null;
            if (options.isEmpty()) {
                // Nothing to pick: the next answer is for a later question.
                return new ArrayList<>();
            }
            JsonObject pick = run.take(player, firstKinds, question + " from " + options);
            if (pick == null) {
                return null;
            }
            lastPurpose = purpose;
            List<T> remaining = new ArrayList<>(options);
            List<T> picked = new ArrayList<>();
            // Vellum asks whether to take an optional pick, then which, unless only one can be taken.
            if (pick.get("pick").getAsString().equals("No")) {
                return picked;
            }
            if (pick.get("pick").getAsString().equals("Yes")) {
                if (options.size() == 1) {
                    picked.add(options.get(0));
                    return picked;
                }
                pick = run.takeFollowing(player, followingKinds);
                if (pick == null) {
                    throw new StepFailed("a Yes to " + question + " without a pick among " + options);
                }
            }
            while (pick != null && !pick.get("pick").getAsString().equals("Done")) {
                @SuppressWarnings("unchecked")
                T chosen = (T) run.resolvePick(pick, (List<? extends GameObject>) remaining);
                remaining.remove(chosen);
                picked.add(chosen);
                lastPicks.add(chosen);
                if (picked.size() >= max || remaining.isEmpty()) {
                    // Vellum asks again only while there is a card left to pick, so an answer
                    // after the last card belongs to its next question.
                    break;
                }
                pick = run.takeFollowingFor(player, followingKinds, purpose);
            }
            if (picked.isEmpty() && max > 1 && "look".equals(purpose)) {
                // Vellum asks "up to two" of a hand as one pick after another, and asks again
                // after a Done; Forge asks once, so the Dones that follow answer nothing.
                while (run.takeFollowingFor(player, Set.of("ChooseUpTo"), purpose) != null) {
                    // consumed
                }
            }
            // The picks short of `min` that Vellum made unasked, its choice settled: as many
            // options left as picks, or all of them alike, as the second of Thirst for
            // Discovery's two discards from a hand of identical basic lands.
            scriptRanOut = pick == null;
            int missing = min - picked.size();
            if (pick == null && missing > 0 && (remaining.size() == missing || alike(remaining))) {
                List<T> settled = remaining.subList(0, Math.min(missing, remaining.size()));
                picked.addAll(settled);
                lastPicks.addAll(settled);
            }
            return picked;
        }

        /** Whether `options` are all cards of one name, which Vellum does not tell apart. */
        static boolean alike(List<?> options) {
            String name = null;
            for (Object option : options) {
                if (!(option instanceof Card card)) {
                    return false;
                }
                if (name != null && !card.getName().equals(name)) {
                    return false;
                }
                name = card.getName();
            }
            return name != null;
        }

        @Override
        public CardCollectionView orderMoveToZoneList(CardCollectionView cards, ZoneType destination, SpellAbility source) {
            // Cards the script picked one at a time move in its order, each onto the last.
            if (!cards.isEmpty() && lastPicks.containsAll(cards)) {
                return cards;
            }
            // A merged permanent's cards, which its owner arranges in a graveyard or library
            // (CR 731.3a): Vellum asks for the lowest of those left, one at a time, the last
            // unasked, as Forge moves them in turn, each onto the last.
            List<Card> components = new ArrayList<>(cards);
            CardCollection arranged = new CardCollection();
            while (components.size() > 1) {
                JsonObject pick = run.takeFollowingFor(player, "pile-order");
                if (pick == null) {
                    break;
                }
                Card card = (Card) run.resolvePick(pick, components);
                components.remove(card);
                arranged.add(card);
            }
            if (!arranged.isEmpty()) {
                arranged.addAll(components);
                return arranged;
            }
            // Cards for the bottom of a library that the script orders next, as Stock Up's rest:
            // Vellum puts each under the one before, the last unasked, as Forge moves them in turn.
            if (destination == ZoneType.Library && cards.size() > 1) {
                List<Card> rest = new ArrayList<>(cards);
                CardCollection order = new CardCollection();
                while (rest.size() > 1) {
                    JsonObject pick = run.takeFollowingAmong(player, Set.of("ChooseObject"), rest);
                    if (pick == null) {
                        break;
                    }
                    Card card = (Card) run.resolvePick(pick, rest);
                    rest.remove(card);
                    order.add(card);
                }
                if (!order.isEmpty()) {
                    order.addAll(rest);
                    return order;
                }
            }
            return super.orderMoveToZoneList(cards, destination, source);
        }

        @Override
        public CardCollectionView chooseCardsToDiscardUnlessType(int num, CardCollectionView hand, String[] uTypes, SpellAbility sa) {
            // Vellum asks whether to discard a card of the type instead when that differs from
            // discarding `num` (a hand of more than one card), then which; else the `num` discards.
            List<Card> ofType = new ArrayList<>();
            for (Card card : hand) {
                if (card.isValid(uTypes, sa.getActivatingPlayer(), sa.getHostCard(), sa)) {
                    ofType.add(card);
                }
            }
            boolean instead = !ofType.isEmpty()
                    && (hand.size() < 2 || yes(YES_NO, "discard " + String.join(",", uTypes) + " instead", false));
            List<Card> options = instead ? ofType : List.copyOf(hand);
            int count = instead ? 1 : Math.min(num, hand.size());
            List<Card> picked = pickMany(options, count, count, "discard");
            return picked != null ? new CardCollection(picked) : super.chooseCardsToDiscardUnlessType(num, hand, uTypes, sa);
        }

        @Override
        public ImmutablePair<CardCollection, CardCollection> arrangeForScry(CardCollection topN) {
            List<Card> bottom = pickMany(List.copyOf(topN), 0, topN.size(), "scry (to the bottom)");
            if (bottom == null) {
                return super.arrangeForScry(topN);
            }
            return arrangeLibraryTop(topN, bottom, Set.of("ChooseObject"));
        }

        @Override
        public ImmutablePair<CardCollection, CardCollection> arrangeForSurveil(CardCollection topN) {
            Set<String> graveyardPicks = Set.of("SurveilGraveyard");
            List<Card> graveyard = pickMany(List.copyOf(topN), 0, topN.size(),
                    "surveil (to the graveyard)", graveyardPicks, graveyardPicks);
            if (graveyard == null) {
                return super.arrangeForSurveil(topN);
            }
            return arrangeLibraryTop(topN, graveyard, Set.of("SurveilTop"));
        }

        /** The picks for the cards left on top, topmost first, as both Vellum and Forge order them. */
        private ImmutablePair<CardCollection, CardCollection> arrangeLibraryTop(
                CardCollection topN, List<Card> removed, Set<String> kinds) {
            List<Card> rest = new ArrayList<>(topN);
            rest.removeAll(removed);
            CardCollection top = new CardCollection();
            while (rest.size() > 1) {
                JsonObject pick = run.takeFollowing(player, kinds);
                if (pick == null) {
                    break;
                }
                Card card = (Card) run.resolvePick(pick, rest);
                rest.remove(card);
                top.add(card);
            }
            top.addAll(rest);
            return ImmutablePair.of(top, new CardCollection(removed));
        }

        @Override
        public void declareAttackers(Player attacker, Combat combat) {
            JsonObject pick = run.take(player, Set.of("Attacker"), "declare attackers");
            if (pick == null) {
                return; // no attack unless the script says so
            }
            while (pick != null && pick.get("pick").getAsString().equals("Card")) {
                String name = pick.get("card").getAsString();
                // With one opponent that player is attacked unless the script says otherwise;
                // with more, each attacker's target is one of the script's answers.
                List<Player> opponents = new ArrayList<>(attacker.getOpponents());
                GameEntity defender = opponents.size() == 1 ? opponents.get(0) : null;
                JsonObject target = run.takeFollowing(player, Set.of("AttackTarget"));
                if (target != null) {
                    switch (target.get("pick").getAsString()) {
                        case "Player" -> defender = run.game.getRegisteredPlayers().get(target.get("player").getAsInt());
                        case "Card" -> {
                            String targetName = target.get("card").getAsString();
                            // The attacked planeswalker or battle is one an opponent controls, or a
                            // Siege the attacker controls and an opponent protects (CR 310.8b).
                            for (Player opponent : opponents) {
                                if (!run.controlled(opponent, targetName).isEmpty()) {
                                    defender = run.first(opponent, targetName, null);
                                    break;
                                }
                            }
                            if (defender == null || defender instanceof Player) {
                                for (Card own : run.controlled(attacker, targetName)) {
                                    if (own.isBattle()) {
                                        defender = own;
                                        break;
                                    }
                                }
                            }
                        }
                        default -> { }
                    }
                }
                if (defender == null) {
                    throw new StepFailed("no attack target for " + name + " among " + opponents.size() + " opponents");
                }
                GameEntity attacked = defender;
                Card card = run.controlled(player, name).stream()
                        .filter(candidate -> !combat.isAttacking(candidate) && CombatUtil.canAttack(candidate, attacked))
                        .findFirst()
                        .orElseThrow(() -> new StepFailed("Forge does not offer " + name + " to attack " + attacked));
                combat.addAttacker(card, attacked);
                pick = run.takeFollowing(player, Set.of("Attacker"));
            }
        }

        @Override
        public void declareBlockers(Player defender, Combat combat) {
            JsonObject pick = run.take(player, Set.of("Blocker"), "declare blockers");
            if (pick == null) {
                return; // no block unless the script says so
            }
            while (pick != null && pick.get("pick").getAsString().equals("Card")) {
                // Of several permanents with the name, the first that can block an attacker:
                // Vellum offers only those, and a tapped one cannot.
                String name = pick.get("card").getAsString();
                Card blocker = null;
                List<Card> attackers = new ArrayList<>();
                for (Card candidate : run.controlled(player, name)) {
                    // A blocker that can block any number of creatures (Palace Guard) is offered
                    // again for the attackers it is not yet blocking; canBlock refuses a blocker
                    // already at its limit.
                    for (Card attacker : combat.getAttackers()) {
                        if (!combat.getBlockers(attacker).contains(candidate)
                                && CombatUtil.canBlock(attacker, candidate, combat)) {
                            attackers.add(attacker);
                        }
                    }
                    if (!attackers.isEmpty()) {
                        blocker = candidate;
                        break;
                    }
                }
                if (blocker == null) {
                    throw new StepFailed("Forge does not let " + run.first(player, name, null) + " block");
                }
                // Vellum can name the attacker in a separate answer after choosing a blocker.
                JsonObject target = run.takeFollowing(player, Set.of("BlockTarget"));
                Card attacker = target == null ? attackers.get(0) : (Card) run.resolvePick(target, attackers);
                combat.addBlocker(attacker, blocker);
                pick = run.takeFollowing(player, Set.of("Blocker"));
            }
        }

        @Override
        public Map<Card, Integer> assignCombatDamage(Card attacker, CardCollectionView blockers,
                CardCollectionView remaining, int damage, GameEntity defender, boolean overrideOrder) {
            if (blockers.size() < 2 || run.mode == Run.Mode.ADVANCE || getGame().getCombat() == null
                    || !run.isAnswer(run.peekPastAsserts(), player, DAMAGE_DIVISION)) {
                return super.assignCombatDamage(attacker, blockers, remaining, damage, defender, overrideOrder);
            }
            // Vellum names the creatures that receive lethal damage, then ends the
            // division with Done. Spend any excess as Vellum does, in battlefield order.
            JsonObject pick = run.take(player, DAMAGE_DIVISION, "divide combat damage");
            List<Card> candidates = new ArrayList<>(blockers);
            Map<Card, Integer> assigned = new LinkedHashMap<>();
            while (pick != null && pick.get("pick").getAsString().equals("Card")) {
                Card blocker = (Card) run.resolvePick(pick, candidates);
                // Any damage from a source with deathtouch is lethal (CR 702.2c).
                int lethal = attacker.hasKeyword(Keyword.DEATHTOUCH)
                        ? 1
                        : Math.max(1, blocker.getNetToughness() - blocker.getDamage());
                if (lethal > damage) {
                    throw new StepFailed("cannot assign lethal combat damage to " + blocker);
                }
                candidates.remove(blocker);
                assigned.put(blocker, lethal);
                damage -= lethal;
                pick = run.takeFollowing(player, DAMAGE_DIVISION);
            }
            if (damage > 0 && candidates.isEmpty() && defender != null && attacker.hasKeyword(Keyword.TRAMPLE)) {
                assigned.put(null, damage); // Forge's damage entry for the attacked player or planeswalker.
            } else if (damage > 0 && !assigned.isEmpty()) {
                Card first = assigned.keySet().stream()
                        .min(java.util.Comparator.comparingLong(Card::getGameTimestamp)).orElseThrow();
                assigned.merge(first, damage, Integer::sum);
            } else if (damage > 0) {
                candidates.sort(java.util.Comparator.comparingLong(Card::getGameTimestamp));
                for (Card blocker : candidates) {
                    int belowLethal = Math.max(0, blocker.getNetToughness() - blocker.getDamage() - 1);
                    int assignedHere = Math.min(belowLethal, damage);
                    if (assignedHere > 0) {
                        assigned.put(blocker, assignedHere);
                        damage -= assignedHere;
                    }
                }
                if (damage > 0) {
                    throw new StepFailed("no legal assignment of remaining damage from " + attacker);
                }
            }
            return assigned;
        }

        @Override
        public boolean playTrigger(Card host, WrappedAbility wrapper, boolean isMandatory) {
            boolean scripted = false;
            for (SpellAbility part = wrapper.getWrappedAbility(); part != null; part = part.getSubAbility()) {
                scripted |= part.usesTargeting();
            }
            if (scripted && run.isAnswer(run.peekPastAsserts(), player, Set.of("Target", "TargetCount"))) {
                run.checkAsserts();
                run.mode = Run.Mode.PLAY;
                run.chooseTargets(player, wrapper.getWrappedAbility());
                return ComputerUtil.playNoStack(wrapper.getActivatingPlayer(), wrapper, getGame(), true);
            }
            return super.playTrigger(host, wrapper, isMandatory);
        }

        @Override
        public boolean playSaFromPlayEffect(SpellAbility spell) {
            JsonObject pick = run.take(player, Set.of("CastOffer", "YesNo"), "cast " + spell);
            if (pick == null) {
                if (run.isAnswer(run.peekPastAsserts(), player, Set.of("Target", "TargetCount"))) {
                    // The card was chosen from several, which took the cast offer's answer, and
                    // the script goes on to choose the spell's targets.
                    spell.setActivatingPlayer(player);
                    run.chooseTargets(player, spell);
                    return ComputerUtil.playStack(spell, player, getGame());
                }
                return super.playSaFromPlayEffect(spell);
            }
            String kind = pick.get("pick").getAsString();
            if (kind.equals("Done") || kind.equals("No") || kind.equals("Pass")) {
                return false;
            }
            spell.setActivatingPlayer(player);
            if (kind.equals("Cast")) {
                if (!Run.named(spell.getHostCard(), pick.get("card").getAsString())) {
                    throw new StepFailed("Forge offered " + spell + " for " + pick);
                }
                if (pick.has("cost")) {
                    String cost = pick.get("cost").getAsString();
                    List<OptionalCostValue> costs = Run.optionalCosts(spell, cost);
                    if (costs.size() != 1) {
                        throw new StepFailed("Forge does not offer one " + cost + " cost for " + spell);
                    }
                    spell = forge.game.GameActionUtil.addOptionalCosts(spell, costs);
                }
                run.prepare(player, spell);
                run.taps = pick.getAsJsonArray("taps");
                floatTaps(spell);
            } else {
                run.chooseTargets(player, spell);
            }
            boolean played = ComputerUtil.playStack(spell, player, getGame());
            if (kind.equals("Cast") && !played) {
                throw new StepFailed("Forge could not cast " + spell + " from the offer");
            }
            return played;
        }

        /**
         * Forge's AI reconsiders a spell it has spliced onto and declines it if it would not play
         * it (`ComputerUtil.handlePlayingSpellAbility`), but the script has chosen the cast, so
         * the player is not an AI while it is played.
         */
        @Override
        public boolean isAI() {
            return !run.splicedCast && super.isAI();
        }

        /** The cards the script splices onto the spell being cast, in the order it picked them. */
        @Override
        public List<Card> chooseCardsForSplice(SpellAbility sa, List<Card> cards) {
            List<Card> picked = new ArrayList<>();
            for (String name : run.splicing) {
                for (Card card : cards) {
                    if (card.getName().equals(name) && !picked.contains(card)) {
                        picked.add(card);
                        break;
                    }
                }
            }
            run.splicing = List.of();
            return picked;
        }

        @Override
        public List<OptionalCostValue> chooseOptionalCosts(SpellAbility chosen, List<OptionalCostValue> values) {
            return new ArrayList<>(); // the script's optional costs are added when it casts
        }

        @Override
        public int chooseNumberForKeywordCost(SpellAbility sa, Cost cost,
                forge.game.keyword.KeywordInterface keyword, String prompt, int max) {
            if (run.pendingReplicate != null) {
                int times = run.pendingReplicate;
                run.pendingReplicate = null;
                return times;
            }
            JsonObject pick = run.takeRepeatedCount(player);
            if (pick != null) {
                return pick.get("n").getAsInt();
            }
            return 0;
        }

        @Override
        public void orderAndPlaySimultaneousSa(List<SpellAbility> sas) {
            List<SpellAbility> remaining = new ArrayList<>(super.orderSimultaneousSa(sas));
            while (!remaining.isEmpty()) {
                // Vellum chooses the next trigger and then its targets before ordering
                // the rest. Put each trigger on the stack before taking another choice.
                SpellAbility sa = remaining.remove(nextTrigger(remaining));
                if (sa.isTrigger() && !sa.isCopied() && scriptedTargets(sa)) {
                    run.checkAsserts();
                    run.mode = Run.Mode.PLAY;
                    run.chooseTargets(player, sa);
                    ComputerUtil.playStack(sa, player, getGame());
                } else if (sa.isCopied() && sa.isMayChooseNewTargets() && scriptedTargets(sa)) {
                    // A copy whose controller may choose new targets (CR 707.10c): the script's
                    // answers, one for each target, as Vellum asks them as the copy is made.
                    run.checkAsserts();
                    run.mode = Run.Mode.PLAY;
                    run.stopped = false;
                    if (sa.isSpell()) {
                        if (!sa.getHostCard().isInZone(ZoneType.Stack)) {
                            sa.setHostCard(getGame().getAction().moveToStack(sa.getHostCard(), sa));
                        } else {
                            getGame().getStackZone().add(sa.getHostCard());
                        }
                    }
                    run.chooseTargets(player, sa);
                    getGame().getStack().add(sa);
                } else {
                    super.orderAndPlaySimultaneousSa(List.of(sa));
                }
            }
        }

        int nextTrigger(List<SpellAbility> remaining) {
            if (remaining.size() == 1) {
                return 0;
            }
            JsonObject pick = run.take(player, Set.of("TriggerOrder"), "order " + remaining);
            if (pick == null || !pick.get("pick").getAsString().equals("Trigger")) {
                return 0; // Legacy answers by card name keep Forge's order.
            }
            String card = pick.get("card").getAsString();
            List<SpellAbility> matches = remaining.stream()
                    .filter(sa -> sa.isTrigger() && Run.named(sa.getHostCard(), card))
                    .filter(sa -> {
                        var trigger = sa.getTrigger();
                        if (pick.has("keyword")) {
                            return trigger.getKeyword() != null
                                    && trigger.getKeyword().getKeyword().name()
                                            .equalsIgnoreCase(pick.get("keyword").getAsString());
                        }
                        boolean batched = pick.has("batched_trigger");
                        String text = triggerText(pick.get("text").getAsString(), batched);
                        String namedText = triggerText(pick.get("named_text").getAsString(), batched);
                        String description = triggerText(trigger.toString(), batched);
                        return description.startsWith(text) || description.startsWith(namedText);
                    })
                    .toList();
            if (matches.isEmpty()) {
                throw new StepFailed("No trigger matching " + pick + " among " + remaining);
            }
            SpellAbility first = matches.get(0);
            // Select the first instance when one printed ability on this source triggered
            // more than once. A selector matching different abilities is still ambiguous.
            if (matches.stream().anyMatch(sa -> !first.getHostCard().equals(sa.getHostCard())
                    || !first.getTrigger().toString().equals(sa.getTrigger().toString()))) {
                throw new StepFailed("Different trigger abilities match " + pick + " among " + remaining);
            }
            return remaining.indexOf(first);
        }

        // Forge can describe a printed “Whenever” trigger with “When”.
        private static String triggerText(String text, boolean batched) {
            String lower = text.toLowerCase(Locale.ROOT);
            if (batched) {
                lower = lower.strip().replaceAll("\\s+", " ");
            }
            String whenever = "whenever ";
            return lower.startsWith(whenever) ? "when " + lower.substring(whenever.length()) : lower;
        }

        boolean scriptedTargets(SpellAbility sa) {
            boolean targets = false;
            for (SpellAbility part = sa; part != null; part = part.getSubAbility()) {
                targets |= part.usesTargeting();
            }
            return targets && run.isAnswer(run.peekPastAsserts(), player, Set.of("Target", "TargetCount"));
        }

        @Override
        public boolean addKeywordCost(SpellAbility sa, Cost cost, forge.game.keyword.KeywordInterface keyword, String prompt) {
            boolean wanted = run.keywordCost != null && keyword.getOriginal().startsWith(run.keywordCost);
            if (wanted) {
                run.keywordCost = null;
                if (run.sacrificePayment != null) {
                    // Casualty's sacrifice is added to a copy of the spell, after the script's
                    // picks were attached to the original, so attach them to this cost too.
                    cost.getCostParts().replaceAll(part -> part instanceof CostSacrifice sac && !sac.payCostFromSource()
                            ? run.new ScriptedSacrifice(sac, run.sacrificePayment) : part);
                }
            }
            return wanted;
        }

        @Override
        public Card chooseSingleCardForZoneChange(ZoneType destination, List<ZoneType> origin, SpellAbility sa, CardCollection fetchList, DelayedReveal delayedReveal, String selectPrompt, boolean isOptional, Player decider) {
            List<Card> picked = pickMany(List.copyOf(fetchList), isOptional ? 0 : 1, 1, "move " + selectPrompt);
            if (picked == null) {
                return super.chooseSingleCardForZoneChange(destination, origin, sa, fetchList, delayedReveal, selectPrompt, isOptional, decider);
            }
            return picked.isEmpty() ? null : picked.get(0);
        }

        @Override
        public List<Card> chooseCardsForZoneChange(ZoneType destination, List<ZoneType> origin, SpellAbility sa, CardCollection fetchList, int min, int max, DelayedReveal delayedReveal, String selectPrompt, Player decider) {
            List<Card> picked = pickMany(List.copyOf(fetchList), min, max, "move " + selectPrompt);
            return picked != null ? picked : super.chooseCardsForZoneChange(destination, origin, sa, fetchList, min, max, delayedReveal, selectPrompt, decider);
        }

        @Override
        public Map<Card, forge.card.mana.ManaCostShard> chooseCardsForConvokeOrImprovise(SpellAbility sa, forge.card.mana.ManaCost manaCost, CardCollectionView untapped, boolean artifacts, boolean creatures, Integer maxReduction) {
            String purpose = creatures ? "convoke" : "improvise";
            if (!(artifacts && creatures) && run.isAnswerFor(run.peekPastAsserts(), player, purpose)) {
                run.checkAsserts();
                Map<Card, forge.card.mana.ManaCostShard> tapped = new java.util.LinkedHashMap<>();
                List<Card> remaining = new ArrayList<>(untapped);
                var colors = List.of(forge.card.mana.ManaCostShard.WHITE, forge.card.mana.ManaCostShard.BLUE,
                        forge.card.mana.ManaCostShard.BLACK, forge.card.mana.ManaCostShard.RED,
                        forge.card.mana.ManaCostShard.GREEN);
                Map<forge.card.mana.ManaCostShard, Integer> owed = new java.util.HashMap<>();
                var symbols = new ArrayList<>(colors);
                for (var shard : forge.card.mana.ManaCostShard.values()) {
                    if (Integer.bitCount(shard.getColorMask()) == 2 && manaCost.getShardCount(shard) > 0) {
                        symbols.add(shard);
                    }
                }
                for (var symbol : symbols) {
                    owed.put(symbol, manaCost.getShardCount(symbol));
                }
                for (JsonObject pick = run.takeFollowingFor(player, purpose); pick != null; pick = run.takeFollowingFor(player, purpose)) {
                    if (pick.get("pick").getAsString().equals("Done")) {
                        break;
                    }
                    Card card = (Card) run.resolvePick(pick, remaining);
                    remaining.remove(card);
                    var shard = forge.card.mana.ManaCostShard.GENERIC;
                    if (creatures) {
                        int pair = pick.has("convoke_pair") ? pick.get("convoke_pair").getAsInt() : 0;
                        String color = pick.has("convoke_color") ? pick.get("convoke_color").getAsString() : "";
                        for (var symbol : symbols) {
                            if (owed.get(symbol) > 0 && card.getColor().hasAnyColor(symbol.getColorMask())
                                    && (pair == 0 || symbol.getColorMask() == pair)
                                    && (color.isEmpty() || symbol.name().equalsIgnoreCase(color))) {
                                shard = symbol;
                                owed.put(symbol, owed.get(symbol) - 1);
                                break;
                            }
                        }
                        if (shard == forge.card.mana.ManaCostShard.GENERIC && (pair != 0 || !color.isEmpty())) {
                            throw new StepFailed("no remaining convoke symbol for " + pick);
                        }
                    }
                    tapped.put(card, shard);
                }
                return tapped;
            }
            if (!run.isAnswerFor(run.peekPastAsserts(), player, "waterbend")) {
                return super.chooseCardsForConvokeOrImprovise(sa, manaCost, untapped, artifacts, creatures, maxReduction);
            }
            run.checkAsserts();
            Map<Card, forge.card.mana.ManaCostShard> tapped = new java.util.LinkedHashMap<>();
            List<Card> remaining = new ArrayList<>(untapped);
            for (JsonObject pick = run.takeFollowingFor(player, "waterbend"); pick != null && pick.get("pick").getAsString().equals("Card"); pick = run.takeFollowingFor(player, "waterbend")) {
                Card card = (Card) run.resolvePick(pick, remaining);
                remaining.remove(card);
                tapped.put(card, forge.card.mana.ManaCostShard.GENERIC);
            }
            // Vellum taps one more while mana could not pay the rest without it: it offers the
            // only way left without asking.
            int mana = 0;
            for (Card card : player.getCardsIn(ZoneType.Battlefield)) {
                if (card.isUntapped() && !card.getManaAbilities().isEmpty() && !tapped.containsKey(card)) {
                    mana++;
                }
            }
            int left = manaCost.getGenericCost() - tapped.size();
            if (maxReduction != null) {
                left = Math.min(left, maxReduction - tapped.size());
            }
            for (int i = 0; i < left - mana && i < remaining.size(); i++) {
                tapped.put(remaining.get(i), forge.card.mana.ManaCostShard.GENERIC);
            }
            return tapped;
        }
    }
}
