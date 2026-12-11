package org.mage.test.vellum;

import java.io.Serializable;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.EnumMap;
import java.util.HashMap;
import java.util.HashSet;
import java.util.List;
import java.util.Locale;
import java.util.Map;
import java.util.Set;
import java.util.UUID;
import java.util.function.Predicate;
import java.util.function.Supplier;
import java.util.regex.Matcher;
import java.util.regex.Pattern;
import java.util.stream.Collectors;
import java.util.stream.Stream;

import mage.MageItem;
import mage.MageObject;
import mage.Mana;
import mage.ObjectColor;
import mage.abilities.Ability;
import mage.abilities.OpeningHandAction;
import mage.abilities.SpellAbility;
import mage.abilities.TriggeredAbility;
import mage.abilities.common.SagaAbility;
import mage.abilities.common.SimpleStaticAbility;
import mage.abilities.costs.mana.ManaCost;
import mage.abilities.effects.ContinuousRuleModifyingEffectImpl;
import mage.abilities.effects.common.CounterUnlessPaysEffect;
import mage.abilities.keyword.ChangelingAbility;
import mage.abilities.keyword.ConvokeAbility;
import mage.abilities.keyword.BandingAbility;
import mage.abilities.keyword.DoubleStrikeAbility;
import mage.abilities.keyword.DelveAbility;
import mage.abilities.keyword.DevoidAbility;
import mage.abilities.keyword.FirstStrikeAbility;
import mage.abilities.keyword.FlashAbility;
import mage.abilities.keyword.FlyingAbility;
import mage.abilities.keyword.ForestwalkAbility;
import mage.abilities.keyword.HasteAbility;
import mage.abilities.keyword.HexproofAbility;
import mage.abilities.keyword.HexproofFromBlackAbility;
import mage.abilities.keyword.HexproofFromBlueAbility;
import mage.abilities.keyword.HexproofFromGreenAbility;
import mage.abilities.keyword.HexproofFromRedAbility;
import mage.abilities.keyword.HexproofFromWhiteAbility;
import mage.abilities.keyword.IndestructibleAbility;
import mage.abilities.keyword.IslandwalkAbility;
import mage.abilities.keyword.LifelinkAbility;
import mage.abilities.keyword.DeathtouchAbility;
import mage.abilities.keyword.MenaceAbility;
import mage.abilities.keyword.ShadowAbility;
import mage.abilities.keyword.MountainwalkAbility;
import mage.abilities.keyword.PlainswalkAbility;
import mage.abilities.keyword.ProwessAbility;
import mage.abilities.keyword.ReachAbility;
import mage.abilities.keyword.ShroudAbility;
import mage.abilities.keyword.SwampwalkAbility;
import mage.abilities.keyword.TrampleAbility;
import mage.abilities.keyword.VigilanceAbility;
import mage.abilities.keyword.DefenderAbility;
import mage.abilities.keyword.FearAbility;
import mage.abilities.keyword.HorsemanshipAbility;
import mage.abilities.keyword.IntimidateAbility;
import mage.abilities.keyword.SkulkAbility;
import mage.abilities.mana.ActivatedManaAbilityImpl;
import mage.cards.Card;
import mage.cards.Cards;
import mage.cards.DoubleFacedCard;
import mage.choices.Choice;
import mage.choices.ChoiceColor;
import mage.constants.AbilityType;
import mage.constants.Duration;
import mage.constants.EmptyNames;
import mage.constants.ManaType;
import mage.constants.MultiAmountType;
import mage.constants.Outcome;
import mage.constants.PhaseStep;
import mage.constants.RangeOfInfluence;
import mage.constants.SubType;
import mage.constants.TurnPhase;
import mage.constants.Zone;
import mage.counters.CounterType;
import mage.counters.Counters;
import mage.game.ExileZone;
import mage.game.Game;
import mage.game.events.GameEvent;
import mage.game.permanent.Permanent;
import mage.game.permanent.PermanentToken;
import mage.game.stack.Spell;
import mage.game.stack.StackAbility;
import mage.game.stack.StackObject;
import mage.game.turn.Step;
import mage.player.ai.PossibleTargetsSelector;
import mage.players.Player;
import mage.target.Target;
import mage.target.TargetCard;
import mage.util.CardUtil;
import mage.util.MultiAmountMessage;
import org.junit.Assert;
import org.mage.test.player.PlayerAction;
import org.mage.test.player.TestComputerPlayer;
import org.mage.test.player.TestPlayer;
import org.mage.test.serverside.base.CardTestPlayerBase;

/**
 * The base of the XMage tests `just oracle` generates from Vellum's scenarios (Vellum's
 * docs/engine-architecture.md, section 17.2): a pass-priority command, and the scenario
 * assertions XMage's own assert family does not state the same way. Each assertion reads the
 * live game, so a test runs it inside `runCode` at the turn and step where Vellum asserted it.
 * Written into the XMage checkout by tools/src/vellum_tools/xmage.py; do not edit it there.
 */
public abstract class VellumScenarioTest extends CardTestPlayerBase {

    /**
     * The seats of a game of other than two players or of the Commander format, on a generated
     * test method. `playerA` is the setup's active seat and the others follow in turn order.
     */
    @java.lang.annotation.Retention(java.lang.annotation.RetentionPolicy.RUNTIME)
    @java.lang.annotation.Target(java.lang.annotation.ElementType.METHOD)
    protected @interface Seats {
        int value();

        boolean commander() default false;
    }

    @org.junit.Rule
    public org.junit.rules.TestName testName = new org.junit.rules.TestName();

    protected TestPlayer playerC;
    protected TestPlayer playerD;
    protected TestPlayer playerE;
    protected TestPlayer playerF;

    private static final String PASS = "vellum:pass";
    private static final String RESOLVE = "vellum:resolve";
    private static final String STACK = "vellum:stack:";
    private static final String OPTIONAL = "vellum:optional:";
    private static final String MANA_COLOR = "vellum:manaColor:";
    private static final String DUNGEON_ROOM = "vellum:dungeonRoom:";
    private static final String TAP = "vellum:tap:";
    private static final String TAP_CHANGED_MANA = "vellum:tapChangedMana:";
    private static final String NORMAL_COST = "Cast with no";

    protected void setDungeonRoomChoice(TestPlayer player, String room) {
        setChoice(player, DUNGEON_ROOM + room);
    }

    protected void setManaColorChoice(TestPlayer player, int color) {
        setChoice(player, MANA_COLOR + color);
    }

    /** A cast's alternative-cost answer and manual payment belong to its command. */
    private static final class CastCommand extends PlayerAction {
        private final String cost;
        private final CastPayment payment;

        CastCommand(PlayerAction cast, String cost, CastPayment payment) {
            super(cast.getActionName(), cast.getTurnNum(), cast.getStep(), cast.getAction());
            this.cost = cost;
            this.payment = payment;
        }
    }

    protected static final class ManaTap {
        private final String name;
        private final String ability;
        private final String color;
        private final int amount;

        ManaTap(String name, String ability, String color, int amount) {
            this.name = name;
            this.ability = ability;
            this.color = color;
            this.amount = amount;
        }
    }

    protected static final class ObjectTap {
        private final String name;
        private final String color;

        ObjectTap(String name, String color) {
            this.name = name;
            this.color = color;
        }
    }

    private static final class CastPayment {
        private final String method;
        private final ManaTap[] sources;
        private final ObjectTap[] objects;

        CastPayment(String method, ManaTap[] sources, ObjectTap[] objects) {
            this.method = method;
            this.sources = sources;
            this.objects = objects;
        }
    }

    /** Mutable payment state for one attempt to cast a spell. */
    private static final class PaymentReplay {
        private final CastPayment script;
        private final Map<ManaType, Integer> mana = new EnumMap<>(ManaType.class);
        private boolean activated;
        private int nextObject;
        private int improviseMana;
        private ObjectTap convoker;
        private int choosingObjects;

        PaymentReplay(CastPayment script) {
            this.script = script;
        }

        boolean finished() {
            return (activated || script.sources.length == 0)
                    && nextObject == script.objects.length && improviseMana == 0;
        }
    }

    /**
     * A test player that also takes `passPriority`, `resolveTop` and `setOptionalChoice`. XMage runs a command
     * as soon as its player holds priority, so a command Vellum made after the other player's
     * spell resolved would otherwise run before that spell was cast. An optional choice answers a
     * question Vellum answered without asking, or did not ask, which XMage may or may not ask: it is used if the
     * question comes, and dropped at its player's first priority after the step where Vellum
     * answered it if not.
     */
    /** XMage's question whether a loop of the game is a draw. */
    private static final String INFINITE_LOOP = "Draw game because of infinite looping?";

    private static final class VellumTestPlayer extends TestPlayer {
        private final Set<UUID> declaredAttackers = new HashSet<>();
        private static final Pattern GENERIC_PAYMENT = Pattern.compile("Pay \\{([0-9]+)\\}\\?");
        private String castCost;
        private PaymentReplay payment;
        private final Map<String, Integer> startingLore = new HashMap<>();
        /** The counters each aliased setup permanent starts with, put on without an event. */
        private final Map<String, Map.Entry<CounterType, Integer>> startingCounters = new HashMap<>();

        VellumTestPlayer(TestComputerPlayer computerPlayer) {
            super(computerPlayer);
        }

        VellumTestPlayer(final VellumTestPlayer player) {
            super(player);
        }

        @Override
        public VellumTestPlayer copy() {
            return new VellumTestPlayer(this);
        }

        /** A replay can name the source before the tab when several abilities share a prefix. */
        @Override
        public boolean hasAbilityTargetNameOrAlias(Game game, Ability ability, String selector) {
            int separator = selector.indexOf('\t');
            if (separator < 0) {
                return super.hasAbilityTargetNameOrAlias(game, ability, selector);
            }
            return hasObjectTargetNameOrAlias(ability.getSourceObject(game), selector.substring(0, separator))
                    && super.hasAbilityTargetNameOrAlias(game, ability, selector.substring(separator + 1));
        }

        /**
         * A target on the stack named "source, tab, ability prefix" is the ability whose source has
         * that name. XMage matches a stack ability by its prefix alone, so with several abilities on
         * the stack the source tells them apart. Two abilities from one source match the same name,
         * which XMage would settle by taking either, so that fails the scenario.
         */
        @Override
        public boolean hasObjectTargetNameOrAlias(MageObject object, String nameOrAlias) {
            int separator = nameOrAlias == null ? -1 : nameOrAlias.indexOf('\t');
            if (separator < 0 || !(object instanceof StackAbility)) {
                return super.hasObjectTargetNameOrAlias(object, nameOrAlias);
            }
            if (!matchesStackAbility((StackAbility) object, nameOrAlias, separator)) {
                return false;
            }
            long matching = currentGame.getStack().stream()
                    .filter(StackAbility.class::isInstance)
                    .filter(item -> matchesStackAbility((StackAbility) item, nameOrAlias, separator))
                    .count();
            Assert.assertEquals("stack abilities named " + nameOrAlias.replace('\t', ' '), 1, matching);
            return true;
        }

        private boolean matchesStackAbility(StackAbility ability, String selector, int separator) {
            MageObject source = ability.getSourceObject(currentGame);
            return source != null
                    && super.hasObjectTargetNameOrAlias(source, selector.substring(0, separator))
                    && super.hasObjectTargetNameOrAlias(ability, selector.substring(separator + 1));
        }

        /**
         * Asks `question` with the optional choices in the queue made ordinary ones, and makes
         * those it did not use optional again, as when XMage settles a choice of one card
         * itself. The leading optional choices that `fits` says this question cannot take wait
         * outside the queue while it is asked: their questions were settled unasked, as a
         * discard of the only card in a hand before a yes or no. An optional choice reads
         * `vellum:optional:<turn>:<step>:<choice>`, with the turn and step where Vellum answered it.
         */
        private <T> T withOptional(Predicate<String> fits, Supplier<T> question) {
            List<String> choices = getChoices();
            List<String> bypassed = new ArrayList<>();
            while (!choices.isEmpty() && choices.get(0).startsWith(OPTIONAL)
                    && !fits.test(optionalValue(choices.get(0)))) {
                bypassed.add(choices.remove(0));
            }
            // The question takes choices from the front, so each optional one is kept by its
            // distance from the end of the queue.
            Map<Integer, String> optional = new HashMap<>();
            int size = choices.size();
            for (int i = 0; i < size; i++) {
                String choice = choices.get(i);
                if (choice.startsWith(OPTIONAL)) {
                    optional.put(size - i, choice);
                    choices.set(i, optionalValue(choice));
                }
            }
            try {
                return question.get();
            } finally {
                int left = choices.size();
                for (Map.Entry<Integer, String> entry : optional.entrySet()) {
                    if (entry.getKey() <= left) {
                        choices.set(left - entry.getKey(), entry.getValue());
                    }
                }
                choices.addAll(0, bypassed);
            }
        }

        private static String optionalValue(String choice) {
            return choice.split(":", 5)[4];
        }

        /** Whether `name` names one of the objects or players `target` can choose. */
        private boolean selectable(String name, Outcome outcome, Target target, Ability source, Game game, Cards cards) {
            PossibleTargetsSelector selector = new PossibleTargetsSelector(
                    outcome, target, target.getAffectedAbilityControllerId(getId()), source, game);
            selector.findNewTargets(cards);
            for (MageItem item : selector.getAny()) {
                if (item instanceof MageObject && ((MageObject) item).getName().equals(name)) {
                    return true;
                }
                if (item instanceof Player && ((Player) item).getName().equals(name)) {
                    return true;
                }
            }
            return false;
        }

        /** Whether an optional choice's question would have come by now. */
        private static boolean overdue(String choice, Game game) {
            if (!choice.startsWith(OPTIONAL)) {
                return false;
            }
            String[] parts = choice.split(":", 5);
            int turn = Integer.parseInt(parts[2]);
            int step = PhaseStep.valueOf(parts[3]).getIndex();
            return game.getTurnNum() > turn
                    || (game.getTurnNum() == turn && game.getTurnStepType().getIndex() > step);
        }

        /**
         * A choice from the queue, but with the queue empty, the only candidate of a choice
         * that needs one: Vellum answers a question with one answer without asking, and records
         * it in the scenario only where it asks. An Aura that a loop returns again and again
         * chooses what it enchants each time (CR 303.4f), more times than any queue holds.
         */
        @Override
        public boolean choose(Outcome outcome, Target target, Ability source, Game game, Map<String, Serializable> options) {
            if (getChoices().isEmpty() && target.getMinNumberOfTargets() > 0) {
                Set<UUID> possible = target.possibleTargets(getId(), source, game);
                if (possible.size() == 1) {
                    target.add(possible.iterator().next(), game);
                    return true;
                }
            }
            return withOptional(
                    name -> selectable(name, outcome, target, source, game, null),
                    () -> super.choose(outcome, target, source, game, options));
        }

        @Override
        public boolean choose(Outcome outcome, Cards cards, TargetCard target, Ability source, Game game) {
            return withOptional(
                    name -> selectable(name, outcome, target, source, game, cards),
                    () -> super.choose(outcome, cards, target, source, game));
        }

        @Override
        public boolean chooseTarget(Outcome outcome, Target target, Ability source, Game game) {
            if (payment != null && payment.choosingObjects > 0 && source != null
                    && source.getAbilityType() == AbilityType.SPECIAL_MANA_PAYMENT) {
                for (int i = target.getTargets().size(); i < payment.choosingObjects; i++) {
                    String name = payment.script.objects[payment.nextObject + i].name;
                    UUID selected = target.possibleTargets(getId(), source, game).stream()
                            .filter(id -> !target.contains(id) && paymentTarget(game.getPermanent(id), name))
                            .findFirst().orElseThrow(() -> new AssertionError("no eligible " + name + " for " + payment.script.method));
                    target.addTarget(selected, source, game);
                }
                return true;
            }
            return super.chooseTarget(outcome, target, source, game);
        }

        private boolean paymentTarget(Permanent permanent, String name) {
            return hasObjectTargetNameOrAlias(permanent, EmptyNames.replaceTestCommandByObjectName(name));
        }

        /**
         * XMage's `TargetCardInLibrary.choose` still prompts `chooseTarget` when the library has
         * no matching cards (including when it is empty), where Vellum asks nothing.
         */
        @Override
        public boolean chooseTarget(Outcome outcome, Cards cards, TargetCard target, Ability source, Game game) {
            if (source == null && game.getTurnStepType() == null
                    && "card for opening hand action".equals(target.getTargetName())) {
                // The setup already reflects opening-hand decisions. XMage still needs a card
                // to consider before the test player can decline its pregame action.
                target.addTarget(cards.iterator().next(), null, game);
                return true;
            }
            if (target instanceof mage.target.common.TargetCardInLibrary) {
                if (target.possibleTargets(target.getAffectedAbilityControllerId(getId()), source, game, cards).isEmpty()) {
                    return false;
                }
                // XMage marks searches for a stated quality as optional (CR 701.23b).
                // Its test player only accepts TARGET_SKIP when the target count is a range.
                if (!target.isRequired() && !getTargets().isEmpty() && getTargets().get(0).equals(TARGET_SKIP)) {
                    getTargets().remove(0);
                    int found = target.getTargets().size();
                    target.setMinNumberOfTargets(found);
                    return found > 0;
                }
            }
            return super.chooseTarget(outcome, cards, target, source, game);
        }

        /**
         * Prowess triggers each boost their own source for the turn. Their order cannot change
         * the resulting boosts, so Vellum does not ask for it when these are the only triggers.
         * Preserve a queued choice that explicitly names one of them.
         */
        @Override
        public TriggeredAbility chooseTriggeredAbility(List<TriggeredAbility> abilities, Game game) {
            List<String> choices = getChoices();
            String choice = choices.isEmpty() ? "" : choices.get(0);
            if (choice.startsWith("vellum-trigger\t")) {
                String[] selector = choice.split("\t", 4);
                boolean batched = selector[2].equals("batched");
                String expected = triggerRule(selector[3], batched);
                List<TriggeredAbility> matches = abilities.stream().filter(ability -> {
                    MageObject source = ability.getSourceObject(game);
                    if (source == null || !source.getName().equals(selector[1])) {
                        return false;
                    }
                    String rule = triggerRule(ability.toString(), batched);
                    return selector[2].equals("paid") ? rule.contains(expected) : rule.startsWith(expected);
                }).collect(Collectors.toList());
                Assert.assertFalse("No trigger matching " + choice + " among " + abilities,
                        matches.isEmpty());
                TriggeredAbility first = matches.get(0);
                // The script picks the first instance of a printed ability. One resolution can
                // trigger that ability more than once on the same source.
                Assert.assertTrue("Different trigger abilities match " + choice + " among " + abilities,
                        matches.stream().allMatch(ability ->
                                first.getSourceId().equals(ability.getSourceId())
                                && first.toString().equals(ability.toString())));
                choices.remove(0);
                return first;
            }
            // Prowess instances, or instances of one ability of one source that triggered more
            // than once at a time (two life gain events for "whenever you gain life"), are
            // alike: their order changes nothing, and Vellum does not ask it.
            TriggeredAbility one = abilities.isEmpty() ? null : abilities.get(0);
            boolean alike = one != null && abilities.stream().allMatch(ability ->
                    one.getSourceId().equals(ability.getSourceId())
                    && one.toString().equals(ability.toString()));
            if (!abilities.isEmpty()
                    && (alike || abilities.stream().allMatch(ProwessAbility.class::isInstance))) {
                boolean namesTrigger = !choice.isEmpty() && abilities.stream().anyMatch(ability ->
                        ability.toString().startsWith(choice)
                                || ability.getSourceObject(game).getName().startsWith(choice));
                if (!namesTrigger) {
                    return abilities.get(0);
                }
            }
            return super.chooseTriggeredAbility(abilities, game);
        }

        private String triggerRule(String text, boolean batched) {
            String lower = text.toLowerCase(Locale.ROOT);
            return batched ? lower.strip().replaceAll("\\s+", " ").replaceFirst("^whenever ", "when ")
                    : lower;
        }

        /** XMage can ask for one mana with either a color choice or a distribution. */
        private int queuedManaColor() {
            List<String> choices = getChoices();
            if (choices.isEmpty() || !choices.get(0).startsWith(MANA_COLOR)) {
                return -1;
            }
            return Integer.parseInt(choices.get(0).substring(MANA_COLOR.length()));
        }

        @Override
        public List<Integer> getMultiAmountWithIndividualConstraints(Outcome outcome,
                List<MultiAmountMessage> messages, int totalMin, int totalMax, MultiAmountType type, Game game) {
            int color = type == MultiAmountType.MANA ? queuedManaColor() : -1;
            if (color >= 0) {
                String symbol = Arrays.asList("W", "U", "B", "R", "G").get(color);
                List<String> amounts = messages.stream()
                        .map(message -> message.message.equals(symbol) ? "X=1" : "X=0")
                        .collect(Collectors.toList());
                getChoices().remove(0);
                getChoices().addAll(0, amounts);
            }
            return super.getMultiAmountWithIndividualConstraints(outcome, messages, totalMin, totalMax, type, game);
        }

        @Override
        public boolean choose(Outcome outcome, Choice choice, Game game) {
            int manaColor = choice instanceof ChoiceColor ? queuedManaColor() : -1;
            if (manaColor >= 0) {
                getChoices().set(0, ChoiceColor.getBaseColors().get(manaColor));
            }
            if (payment != null && payment.convoker != null
                    && choice.getMessage().startsWith("Choose mana color to reduce from ")) {
                String color = payment.convoker.color;
                Assert.assertTrue("no recorded convoke color among " + choice.getChoices(),
                        color != null && choice.getChoices().contains(color));
                choice.setChoice(color, false);
                return true;
            }
            if ((castCost != null || getChoices().isEmpty()) && choice.isKeyChoice()
                    && (choice.getMessage().equals("You may choose an alternative cost")
                        || choice.getMessage().equals("Choose an alternative cost"))) {
                String wanted = castCost == null ? NORMAL_COST : castCost;
                for (Map.Entry<String, String> item : choice.getKeyChoices().entrySet()) {
                    if (item.getValue().startsWith(wanted)) {
                        castCost = null;
                        choice.setChoiceByKey(item.getKey(), false);
                        return true;
                    }
                }
                if (castCost != null) {
                    Assert.fail("Cast cost " + wanted + " is missing from " + choice.getKeyChoices().values());
                }
            }
            return super.choose(outcome, choice, game);
        }

        /**
         * Which of several replacement effects applies first (CR 616.1). Vellum names the card
         * whose effect it chose, which the queue answers as XMage does. It asks nothing where
         * XMage still may: among effects of identically named sources, which do the same, and
         * between an optional effect that works from a graveyard (dredge) and the others, where
         * it asks only the yes or no to the optional effect, which XMage asks again after this
         * (`chooseUse`). A yes applies that effect; a no applies one of the others first, and
         * is used up here.
         */
        @Override
        public int chooseReplacementEffect(Map<String, String> effectsMap, Map<String, MageObject> objectsMap, Game game) {
            List<String> choices = getChoices();
            String next = choices.isEmpty() ? null : choices.get(0);
            boolean named = next != null && effectsMap.values().stream().anyMatch(text -> text.startsWith(next));
            if (effectsMap.size() > 1 && !named) {
                List<String> keys = new ArrayList<>(effectsMap.keySet());
                long sources = keys.stream().map(key -> objectsMap.get(key).getName()).distinct().count();
                if (sources == 1) {
                    return 0;
                }
                if ("Yes".equals(next) || "No".equals(next)) {
                    for (int i = 0; i < keys.size(); i++) {
                        MageObject source = objectsMap.get(keys.get(i));
                        boolean graveyard = game.getState().getZone(source.getId()) == Zone.GRAVEYARD;
                        if (graveyard == "Yes".equals(next)) {
                            if (!graveyard) {
                                choices.remove(0);
                            }
                            return i;
                        }
                    }
                }
            }
            return super.chooseReplacementEffect(effectsMap, objectsMap, game);
        }

        /**
         * A yes or no from the queue, but for XMage's question whether a loop it found is a
         * draw (`GameImpl.checkInfiniteLoop`), always yes: in the rules a loop of mandatory
         * actions is a draw with no player asked (CR 104.4b), and Vellum asks nothing.
         */
        @Override
        public boolean chooseUse(Outcome outcome, String message, String secondMessage, String trueText,
                String falseText, Ability source, Game game) {
            if (!getChoices().isEmpty() && getChoices().get(0).startsWith(DUNGEON_ROOM)
                    && message != null && message.startsWith("Choose which room to go to in")) {
                String room = getChoices().remove(0).substring(DUNGEON_ROOM.length());
                Assert.assertTrue("room " + room + " among " + trueText + " and " + falseText,
                        room.equals(trueText) || room.equals(falseText));
                return room.equals(trueText);
            }
            if (INFINITE_LOOP.equals(message)) {
                return true;
            }
            if (source instanceof OpeningHandAction && game.getTurnStepType() == null) {
                // The hand in a replay represents the position after pregame choices.
                return false;
            }
            if (source != null && source.getModes().size() > 1
                    && source.getEffects().stream().anyMatch(CounterUnlessPaysEffect.class::isInstance)) {
                // XMage prompts for this mode even if the target's controller has no way to
                // pay the generic cost. Vellum skips that choice, so leave the queue alone.
                Matcher generic = GENERIC_PAYMENT.matcher(message);
                if (generic.matches()) {
                    int cost = Integer.parseInt(generic.group(1));
                    if (cost > 0 && getManaAvailable(game).stream().noneMatch(mana -> mana.count() >= cost)) {
                        return false;
                    }
                }
            }
            if (outcome == Outcome.PlayForFree && message.startsWith("Cast another nonland card exiled with ")) {
                Permanent permanent = game.getPermanentOrLKIBattlefield(source.getSourceId());
                if (permanent != null) {
                    UUID exileId = CardUtil.getExileZoneId(game, permanent.getId(), permanent.getZoneChangeCounter(game));
                    ExileZone linkedExile = game.getExile().getExileZone(exileId);
                    // XMage asks even when the only linked card is the spell it just exiled.
                    // Vellum has no offer to script in that case. Leave the next queued choice alone.
                    if (linkedExile != null && linkedExile.size() == 1) {
                        return false;
                    }
                }
            }
            return withOptional(
                    answer -> answer.equals("Yes") || answer.equals("No"),
                    () -> super.chooseUse(outcome, message, secondMessage, trueText, falseText, source, game));
        }

        /** A choice XMage settled silently can still precede the scripted X in the queue. */
        @Override
        public int announceX(int min, int max, String message, Game game, Ability source, boolean isManaPay) {
            return withOptional(answer -> answer.startsWith("X="),
                    () -> super.announceX(min, max, message, game, source, isManaPay));
        }

        @Override
        public boolean playMana(Ability ability, ManaCost unpaid, String promptText, Game game) {
            if (payment == null) {
                return super.playMana(ability, unpaid, promptText, game);
            }
            if (!payment.activated) {
                payment.activated = true;
                for (ManaTap source : payment.script.sources) {
                    int choices = getChoices().size();
                    if (source.ability.endsWith("any color")) {
                        getChoices().add(0, source.color);
                    }
                    Assert.assertTrue("could not activate recorded mana source " + source.name,
                            tap(source.name, source.ability, game));
                    Assert.assertEquals("mana source choice for " + source.name, choices, getChoices().size());
                    payment.mana.merge(ManaType.findByName(source.color), source.amount, Integer::sum);
                }
                getManaPool().lockManaType();
            }
            Mana remaining = unpaid.getMana();
            int objects = payment.script.objects.length - payment.nextObject;
            // Use the same outstanding colored symbols to choose a convoke color as Vellum did.
            if (objects > 0 && payment.script.method.equals("Convoke")) {
                payment.convoker = payment.script.objects[payment.nextObject];
                return payWithObjects(1, ability, unpaid, promptText, game);
            }
            if (objects > 0 && remaining.getGeneric() == objects && remaining.count() == objects) {
                // XMage unlocks one unit per prompt, even when improvise adds several.
                payment.improviseMana = objects - 1;
                return payWithObjects(objects, ability, unpaid, promptText, game);
            }
            if (payment.improviseMana > 0) {
                payment.improviseMana--;
                getManaPool().unlockManaType(ManaType.COLORLESS);
                return true;
            }
            ManaType color = payment.mana.entrySet().stream()
                    .filter(e -> e.getValue() > 0 && (e.getKey() == ManaType.COLORLESS
                            ? remaining.getColorless() : remaining.get(e.getKey())) > 0)
                    .map(Map.Entry::getKey).findFirst().orElse(null);
            if (color == null && remaining.getGeneric() > objects) {
                color = payment.mana.entrySet().stream().filter(e -> e.getValue() > 0)
                        .map(Map.Entry::getKey).findFirst().orElse(null);
            }
            Assert.assertNotNull("no recorded mana to pay " + unpaid.getText(), color);
            Assert.assertTrue("no " + color + " in pool to pay " + unpaid.getText(), getManaPool().get(color) > 0);
            payment.mana.merge(color, -1, Integer::sum);
            getManaPool().unlockManaType(color);
            return true;
        }

        private boolean payWithObjects(int count, Ability ability, ManaCost unpaid, String promptText, Game game) {
            // XMage can select the only eligible permanent without calling chooseTarget.
            List<UUID> untapped = game.getBattlefield().getAllActivePermanents(getId()).stream()
                    .filter(p -> !p.isTapped()).map(Permanent::getId).collect(Collectors.toList());
            payment.choosingObjects = count;
            getChoices().add(0, payment.script.method);
            try {
                Assert.assertTrue(super.playMana(ability, unpaid, promptText, game));
                List<Permanent> tapped = untapped.stream().map(game::getPermanent)
                        .filter(p -> p != null && p.isTapped()).collect(Collectors.toList());
                for (int i = 0; i < count; i++) {
                    String name = payment.script.objects[payment.nextObject++].name;
                    Permanent selected = tapped.stream().filter(p -> paymentTarget(p, name)).findFirst()
                            .orElseThrow(() -> new AssertionError("XMage did not tap " + name + " for " + payment.script.method));
                    tapped.remove(selected);
                }
                Assert.assertTrue("XMage tapped extra permanents for " + payment.script.method, tapped.isEmpty());
                return true;
            } finally {
                payment.choosingObjects = 0;
                payment.convoker = null;
            }
        }

        /**
         * Activates the mana ability starting with `text` of the untapped permanent `name`.
         * XMage's own `activateManaAbility` would pick a Seachrome Coast for "{T}: Add {W}"
         * where Vellum tapped a Plains.
         */
        private boolean tap(String name, String text, Game game) {
            for (Permanent permanent : game.getBattlefield().getAllActivePermanents(getId())) {
                if (permanent.isTapped() || !permanent.getName().equals(name)) {
                    continue;
                }
                for (ActivatedManaAbilityImpl ability : permanent.getAbilities(game)
                        .getAvailableActivatedManaAbilities(Zone.BATTLEFIELD, getId(), game)) {
                    if (ability.toString().startsWith(text)) {
                        return activateAbility(ability.copy(), game);
                    }
                }
            }
            throw new AssertionError("no untapped " + name + " of " + getName() + " has " + text);
        }

        /** Replays mana when a land type change and a grant may both affect the source. */
        private boolean tapChangedMana(String name, String symbol, String color, String priced, Game game) {
            for (Permanent permanent : game.getBattlefield().getAllActivePermanents(getId())) {
                if (permanent.isTapped() || !permanent.getName().equals(name)) {
                    continue;
                }
                for (ActivatedManaAbilityImpl ability : permanent.getAbilities(game)
                        .getAvailableActivatedManaAbilities(Zone.BATTLEFIELD, getId(), game)) {
                    if (ability.toString().startsWith("{T}: Add one mana of any color")) {
                        getChoices().add(0, color);
                        return activateAbility(ability.copy(), game);
                    }
                }
                for (ActivatedManaAbilityImpl ability : permanent.getAbilities(game)
                        .getAvailableActivatedManaAbilities(Zone.BATTLEFIELD, getId(), game)) {
                    if (ability.toString().startsWith("{T}: Add " + symbol)) {
                        return activateAbility(ability.copy(), game);
                    }
                }
                for (ActivatedManaAbilityImpl ability : permanent.getAbilities(game)
                        .getAvailableActivatedManaAbilities(Zone.BATTLEFIELD, getId(), game)) {
                    if (!priced.isEmpty() && ability.toString().startsWith(priced)) {
                        return activateAbility(ability.copy(), game);
                    }
                }
            }
            throw new AssertionError("no untapped " + name + " of " + getName() + " makes " + color);
        }

        @Override
        public void beginTurn(Game game) {
            // XMage cheats setup cards onto the battlefield before the first beginTurn.
            // Vellum starts with those permanents already there, so their entry chapters never trigger.
            for (Map.Entry<String, Integer> setup : startingLore.entrySet()) {
                String alias = setup.getKey();
                UUID id = getAliasByName(alias);
                Permanent permanent = game.getPermanent(id);
                // The setup alias for a front-face double-faced card names its whole card.
                if (permanent == null && id != null) {
                    Card card = game.getCard(id);
                    if (card instanceof DoubleFacedCard) {
                        permanent = game.getPermanent(((DoubleFacedCard) card).getLeftHalfCard().getId());
                    }
                }
                Assert.assertNotNull("no setup permanent with alias " + alias, permanent);
                for (TriggeredAbility ability : game.getState().getTriggered(getId())) {
                    if (permanent.getId().equals(ability.getSourceId()) && SagaAbility.isChapterAbility(ability)) {
                        game.getState().removeTriggeredAbility(ability);
                    }
                }
                Counters counters = permanent.getCounters(game);
                counters.remove(CounterType.LORE.getName());
                int count = setup.getValue();
                if (count > 0) {
                    counters.addCounter(CounterType.LORE.createInstance(count));
                }
            }
            startingLore.clear();
            // Vellum's setup puts a permanent's counters on with no event, so no "whenever
            // counters are put on" ability triggers on them.
            for (Map.Entry<String, Map.Entry<CounterType, Integer>> setup : startingCounters.entrySet()) {
                Permanent permanent = game.getPermanent(getAliasByName(setup.getKey()));
                Assert.assertNotNull("no setup permanent with alias " + setup.getKey(), permanent);
                CounterType type = setup.getValue().getKey();
                permanent.getCounters(game).addCounter(type.createInstance(setup.getValue().getValue()));
            }
            startingCounters.clear();
            super.beginTurn(game);
        }

        @Override
        public void selectAttackers(Game game, UUID attackingPlayerId) {
            acceptDeclaredAttacks(game);
            super.selectAttackers(game, attackingPlayerId);
            declaredAttackers.addAll(game.getCombat().getAttackers());
        }

        /**
         * XMage declares required attackers before asking the test player for optional
         * attacks. If there are none to choose, priority is the first callback. Consume a
         * command once its creature and defender match a declaration already made.
         */
        private void acceptDeclaredAttacks(Game game) {
            for (UUID id : game.getCombat().getAttackers()) {
                Permanent attacker = game.getPermanent(id);
                if (attacker == null || !getId().equals(attacker.getControllerId())
                        || !declaredAttackers.add(id)) {
                    continue;
                }
                UUID defenderId = game.getCombat().getDefenderId(id);
                if (defenderId == null) {
                    continue;
                }
                Player defender = game.getPlayer(defenderId);
                Permanent permanent = game.getPermanent(defenderId);
                getActions().stream()
                        .filter(action -> action.getTurnNum() == game.getTurnNum()
                                && action.getStep() == PhaseStep.DECLARE_ATTACKERS)
                        .filter(action -> matchesDeclaredAttack(action.getAction(), attacker, defender, permanent))
                        .findFirst().ifPresent(getActions()::remove);
            }
        }

        private boolean matchesDeclaredAttack(String command, Permanent attacker, Player defender, Permanent permanent) {
            if (!command.startsWith("attack:")) {
                return false;
            }
            String[] parts = command.substring("attack:".length()).split("\\$", 2);
            if (parts.length != 2 || !hasObjectTargetNameOrAlias(attacker, parts[0])) {
                return false;
            }
            return (defender != null && parts[1].equals("defendingPlayer=" + defender.getName()))
                    || (permanent != null && parts[1].startsWith("permanent=")
                            && hasObjectTargetNameOrAlias(permanent, parts[1].substring("permanent=".length())));
        }

        @Override
        public boolean priority(Game game) {
            if (game.getTurnStepType() == PhaseStep.DECLARE_ATTACKERS) {
                acceptDeclaredAttacks(game);
            } else {
                declaredAttackers.clear();
            }
            // The optional choices of questions that never came.
            getChoices().removeIf(choice -> overdue(choice, game));
            // The first command for this turn and step, past the waits that are already over.
            for (PlayerAction action : getActions()) {
                if (action.getTurnNum() != game.getTurnNum() || action.getStep() != game.getTurnStepType()) {
                    continue;
                }
                if (action.getAction().startsWith("waitStackResolved") && game.getStack().isEmpty()) {
                    continue;
                }
                if (action.getAction().equals(PASS)) {
                    getActions().remove(action);
                    pass(game);
                    return false;
                }
                if (action.getAction().startsWith(STACK)) {
                    String[] counts = action.getAction().substring(STACK.length()).split("\t");
                    long spells = game.getStack().stream().filter(Spell.class::isInstance).count();
                    if (spells != Integer.parseInt(counts[0])
                            || game.getStack().size() - spells != Integer.parseInt(counts[1])) {
                        pass(game);
                        return false;
                    }
                    getActions().remove(action);
                    return priority(game);
                }
                if (action.getAction().startsWith(RESOLVE)) {
                    StackObject top = game.getStack().getFirstOrNull();
                    if (top != null && (action.getAction().equals(RESOLVE)
                            || hasObjectTargetNameOrAlias(top, action.getAction().substring(RESOLVE.length() + 1)))) {
                        getActions().remove(action);
                    }
                    pass(game);
                    return false;
                }
                if (action.getAction().startsWith(TAP_CHANGED_MANA)) {
                    getActions().remove(action);
                    String[] parts = action.getAction().substring(TAP_CHANGED_MANA.length()).split("\t", -1);
                    tapChangedMana(parts[0], parts[1], parts[2], parts[3], game);
                    return true;
                }
                if (action.getAction().startsWith(TAP)) {
                    getActions().remove(action);
                    String[] parts = action.getAction().substring(TAP.length()).split("\t", 2);
                    tap(parts[0], parts[1], game);
                    return true;
                }
                if (action instanceof CastCommand) {
                    CastCommand cast = (CastCommand) action;
                    castCost = cast.cost;
                    boolean automatic = getManaPool().isAutoPayment();
                    if (cast.payment != null) {
                        payment = new PaymentReplay(cast.payment);
                        getManaPool().setAutoPayment(false);
                    }
                    try {
                        boolean result = tryUnlistedImproviseCast(cast, game) || super.priority(game);
                        if (!getActions().contains(cast)) {
                            Assert.assertTrue("XMage did not offer " + castCost,
                                    castCost == null || NORMAL_COST.equals(castCost));
                            Assert.assertTrue("XMage did not finish the recorded payment",
                                    payment == null || payment.finished());
                        }
                        return result;
                    } finally {
                        castCost = null;
                        if (payment != null) {
                            getManaPool().setAutoPayment(automatic);
                            payment = null;
                        }
                    }
                }
                break;
            }
            return super.priority(game);
        }

        boolean canCastFrom(Zone zone, String name, Game game) {
            return getPlayable(game, true).stream()
                    .filter(SpellAbility.class::isInstance)
                    .anyMatch(ability -> {
                        UUID source = ability.getSourceId();
                        Card card = game.getCard(source);
                        return card != null && game.getState().getZone(source) == zone
                                && card.getName().equals(name);
                    });
        }

        boolean canActivateOn(String name, Game game) {
            return getPlayable(game, true).stream()
                    .filter(ability -> ability.getAbilityType() == AbilityType.ACTIVATED_NONMANA)
                    .anyMatch(ability -> {
                        Permanent permanent = game.getPermanent(ability.getSourceId());
                        return permanent != null && permanent.isControlledBy(getId())
                                && permanent.getName().equals(name);
                    });
        }

        private boolean tryUnlistedImproviseCast(CastCommand cast, Game game) {
            String command = cast.getAction();
            if (payment == null || !payment.script.method.equals("Improvise")
                    || !game.getStack().isEmpty() || !command.startsWith(ACTIVATE_CAST) || command.contains("$")) {
                return false;
            }
            // XMage's playable calculation caps improvise at the printed generic cost.
            // Let the real cast check legality and pay the trace when a cost increase
            // made the ordinary test command overlook a spell we can pay for.
            String name = command.substring(ACTIVATE_CAST.length());
            for (Card card : getHand().getCards(game)) {
                if (!hasObjectTargetNameOrAlias(card, name)) {
                    continue;
                }
                SpellAbility ability = card.getSpellAbility();
                if (ability == null || !ability.getTargets().isEmpty()
                        || getPlayable(game, true).stream().anyMatch(a -> a.getId().equals(ability.getId()))) {
                    return false;
                }
                List<PlayerAction> actions = getActions();
                actions.subList(0, actions.indexOf(cast)).removeIf(wait ->
                        wait.getTurnNum() == cast.getTurnNum() && wait.getStep() == cast.getStep()
                                && wait.getAction().startsWith("waitStackResolved"));
                Assert.assertTrue("could not cast " + name + " with the recorded improvise payment",
                        activateAbility(ability.copy(), game));
                actions.remove(cast);
                return true;
            }
            return false;
        }
    }

    /**
     * Two players play XMage's usual duel. A `@Seats` method plays a free-for-all of that many
     * players in which each may attack any other (CR 802.2). XMage plays players it creates in the
     * order A, then the last one created, and back to B ("Player order: A -> D -> C -> B" in its
     * own multiplayer test bases), or XMage's `CommanderFreeForAll`,
     * where each starts at 40 life (CR 903.7) with a command zone.
     */
    @Override
    protected Game createNewGameAndPlayers() throws mage.game.GameException, java.io.FileNotFoundException {
        Seats seats;
        try {
            seats = getClass().getMethod(testName.getMethodName()).getAnnotation(Seats.class);
        } catch (NoSuchMethodException e) {
            throw new IllegalStateException(e);
        }
        if (seats == null) {
            return super.createNewGameAndPlayers();
        }
        Game game = seats.commander()
                ? new mage.game.CommanderFreeForAll(mage.constants.MultiplayerAttackOption.MULTIPLE,
                        RangeOfInfluence.ALL, mage.game.mulligan.MulliganType.GAME_DEFAULT.getMulligan(0), 40, 7)
                : new mage.game.FreeForAll(mage.constants.MultiplayerAttackOption.MULTIPLE,
                        RangeOfInfluence.ALL, mage.game.mulligan.MulliganType.GAME_DEFAULT.getMulligan(0), 20, 7);
        TestPlayer[] seated = new TestPlayer[seats.value()];
        String[] names = {"PlayerA", "PlayerB", "PlayerC", "PlayerD", "PlayerE", "PlayerF"};
        for (int i = 0; i < seated.length; i++) {
            seated[i] = createPlayer(game, names[i]);
        }
        playerA = seated[0];
        playerB = seated[1];
        playerC = seated.length > 2 ? seated[2] : null;
        playerD = seated.length > 3 ? seated[3] : null;
        playerE = seated.length > 4 ? seated[4] : null;
        playerF = seated.length > 5 ? seated[5] : null;
        return game;
    }

    @Override
    protected TestPlayer createNewPlayer(String playerName, RangeOfInfluence rangeOfInfluence) {
        return new VellumTestPlayer(new TestComputerPlayer(playerName, rangeOfInfluence));
    }

    /** `player` passes priority at its first priority in this turn and step. */
    protected void passPriority(int turn, PhaseStep step, TestPlayer player) {
        player.addAction(new PlayerAction("pass priority", turn, step, PASS));
    }

    /**
     * `player` passes priority until the stack has something on it, then once more, to let the
     * top object resolve. XMage's `waitStackResolved` for one object is done at once on an empty
     * stack, before the other player has cast what it was to wait for.
     */
    protected void resolveTop(int turn, PhaseStep step, TestPlayer player) {
        player.addAction(new PlayerAction("resolve the top object", turn, step, RESOLVE));
    }

    /**
     * `player` passes priority until the stack holds exactly `spells` spells and `abilities`
     * other objects, then goes on to its next command. XMage runs a command as soon as its
     * player holds priority, so a command that Vellum made at that stack would otherwise run
     * earlier. A count of objects alone is not enough: with Uro cast, its spell alone on the
     * stack has the size of one of its enter triggers alone, and Stifle, cast at the next
     * priority with both triggers on the stack, could counter the draw trigger.
     */
    protected void waitStack(int turn, PhaseStep step, TestPlayer player, int spells, int abilities) {
        player.addAction(new PlayerAction("wait for " + spells + " spells and " + abilities + " abilities on the stack",
                turn, step, STACK + spells + "\t" + abilities));
    }

    /** Passes until the named spell is on top, then passes to let it resolve. */
    protected void resolveSpell(int turn, PhaseStep step, TestPlayer player, String spell) {
        player.addAction(new PlayerAction("resolve " + spell, turn, step, RESOLVE + "\t" + spell));
    }

    /**
     * `player` activates the mana ability whose text starts with `text` of an untapped
     * permanent named `card` that it controls, at its first priority in this turn and step.
     */
    protected void tapSource(int turn, PhaseStep step, TestPlayer player, String card, String text) {
        player.addAction(new PlayerAction("tap " + card, turn, step, TAP + card + "\t" + text));
    }

    /** Taps a source for its recorded color, selecting an ability present in this game. */
    protected void tapChangedMana(int turn, PhaseStep step, TestPlayer player, String card, String symbol, String color, String priced) {
        player.addAction(new PlayerAction("tap " + card, turn, step,
                TAP_CHANGED_MANA + card + "\t" + symbol + "\t" + color + "\t" + priced));
    }

    /** `choice` answers `player`'s next question, if it comes by the end of `step`. */
    protected void setOptionalChoice(TestPlayer player, int turn, PhaseStep step, String choice) {
        player.addChoice(OPTIONAL + turn + ":" + step.name() + ":" + choice);
    }

    /** Answers the last scheduled cast's alternative-cost menu if XMage opens it. */
    protected void setCastCost(TestPlayer player, String cost) {
        List<PlayerAction> actions = player.getActions();
        int last = actions.size() - 1;
        actions.set(last, new CastCommand(actions.get(last), cost, null));
    }

    /** Replays the last scheduled cast's mana abilities and convoke or improvise picks. */
    protected void setCastPayment(TestPlayer player, String method, ManaTap[] sources, ObjectTap[] objects) {
        List<PlayerAction> actions = player.getActions();
        int last = actions.size() - 1;
        PlayerAction action = actions.get(last);
        String cost = action instanceof CastCommand ? ((CastCommand) action).cost : null;
        actions.set(last, new CastCommand(action, cost, new CastPayment(method, sources, objects)));
    }

    /** Gives a player the counters specified by the starting position. */
    protected void setStartingCounters(TestPlayer player, CounterType type, int count) {
        // The cards are placed by execute(), so their abilities cannot affect this setup.
        Ability setup = new SimpleStaticAbility(Zone.OUTSIDE, null);
        setup.setControllerId(player.getId());
        player.addCounters(type.createInstance(count), player.getId(), setup, currentGame);
    }

    /** Sets a setup permanent's lore before the first turn begins. */
    protected void setLoreAtStart(TestPlayer player, String alias, int count) {
        ((VellumTestPlayer) player).startingLore.put(alias, count);
    }

    /** The aliased setup permanent starts with `count` counters of `type`, put on with no event. */
    protected void setCountersAtStart(TestPlayer player, String alias, CounterType type, int count) {
        ((VellumTestPlayer) player).startingCounters.put(alias, new java.util.AbstractMap.SimpleEntry<>(type, count));
    }

    /** The scenario starts with the opening main phase's turn-based lore action already done. */
    protected void skipOpeningMainLore() {
        currentGame.getState().addAbility(new SimpleStaticAbility(Zone.ALL, new OpeningMainLore()), null);
    }

    private static final class OpeningMainLore extends ContinuousRuleModifyingEffectImpl {
        OpeningMainLore() {
            super(Duration.EndOfTurn, Outcome.Neutral, false, false);
        }

        private OpeningMainLore(OpeningMainLore effect) {
            super(effect);
        }

        @Override
        public OpeningMainLore copy() {
            return new OpeningMainLore(this);
        }

        @Override
        public boolean checksEventType(GameEvent event, Game game) {
            return event.getType() == GameEvent.EventType.ADD_COUNTERS;
        }

        @Override
        public boolean applies(GameEvent event, Ability source, Game game) {
            return event.getSourceId() == null
                    && CounterType.LORE.getName().equals(event.getData())
                    && game.getTurnNum() == 1
                    && game.getTurnStepType() == PhaseStep.PRECOMBAT_MAIN
                    && game.getPhase() == game.getState().getTurn().getPhase(TurnPhase.PRECOMBAT_MAIN)
                    && game.getStep().getStepPart() == Step.StepPart.PRE;
        }
    }

    /**
     * Taps an untapped permanent named `name` that `player` controls when `step` of turn 1
     * comes, without a tap event. XMage plays turn 1 from its untap step, which untaps the
     * active player's permanents, so one the scenario starts tapped is added untapped and
     * tapped here.
     */
    protected void tapAtStart(TestPlayer player, PhaseStep step, String name) {
        runCode("tap " + name + " at the start", 1, step, player, (info, who, game) -> {
            Permanent untapped = controlled(who, name).stream()
                    .filter(p -> !p.isTapped())
                    .findFirst()
                    .orElse(null);
            Assert.assertNotNull(who.getName() + " controls no untapped " + name, untapped);
            untapped.setTapped(true);
        });
    }

    /**
     * Untaps one tapped permanent named `name` that `owner` controls, if there is one, at the
     * first priority of `active`, the player whose turn the scenario starts in, in `step`.
     * XMage puts each setup permanent onto the battlefield with its replacement effects, so a
     * land that enters tapped starts tapped, where the scenario starts it untapped. Player
     * A's untap step untaps it; player B's does not come in the first turn.
     */
    protected void untapAtStart(TestPlayer active, TestPlayer owner, PhaseStep step, String name) {
        runCode("untap " + name + " at the start", 1, step, active, (info, who, game) -> {
            controlled(owner, name).stream()
                    .filter(Permanent::isTapped)
                    .findFirst()
                    .ifPresent(tapped -> tapped.setTapped(false));
        });
    }

    /**
     * Whether `permanent` goes by `name` in a scenario: its own name, or for a face-down
     * permanent, which has none (CR 708.2a), its card's.
     */
    private boolean named(Permanent permanent, String name) {
        if (permanent.getName().equals(name)) {
            return true;
        }
        Card card = currentGame.getCard(permanent.getId());
        return permanent.isFaceDown(currentGame) && card != null && card.getName().equals(name);
    }

    /** The permanents named `name` that `controller` controls, in the order they entered. */
    private List<Permanent> controlled(Player controller, String name) {
        return currentGame.getBattlefield().getAllActivePermanents().stream()
                .filter(p -> p.isControlledBy(controller.getId()) && named(p, name))
                .collect(Collectors.toList());
    }

    private Permanent first(Player controller, String name) {
        List<Permanent> found = controlled(controller, name);
        Assert.assertFalse(controller.getName() + " controls no " + name, found.isEmpty());
        return found.get(0);
    }

    /** How many cards `owner` owns on the battlefield: all of them, or those named `name`. */
    protected void assertCastAvailable(Player player, Zone zone, String name, boolean expected) {
        boolean offered = ((VellumTestPlayer) player).canCastFrom(zone, name, currentGame);
        Assert.assertEquals(name + " cast available from " + zone, expected, offered);
    }

    /**
     * Whether `player` may activate an ability, other than a mana ability, of a permanent named
     * `name` they control.
     */
    protected void assertActivationAvailable(Player player, String name, boolean expected) {
        boolean offered = ((VellumTestPlayer) player).canActivateOn(name, currentGame);
        Assert.assertEquals(name + " activation available", expected, offered);
    }

    protected void assertOwnedOnBattlefield(Player owner, String name, int count) {
        long found = currentGame.getBattlefield().getAllActivePermanents().stream()
                .filter(p -> p.isOwnedBy(owner.getId()) && (name == null || named(p, name)))
                .count();
        Assert.assertEquals("(Battlefield) " + owner.getName() + " owns " + name, count, found);
    }

    protected void assertTappedControlled(Player controller, String name, int count) {
        long found = controlled(controller, name).stream().filter(Permanent::isTapped).count();
        Assert.assertEquals("tapped " + name + " of " + controller.getName(), count, found);
    }

    /**
     * How many of the permanents `controller` controls that have a mana ability are tapped.
     * Vellum records it only while each of them makes one mana for a tap, so it is the same
     * whichever of them XMage chose to pay a cost with.
     */
    protected void assertTappedManaSources(Player controller, int count) {
        long found = currentGame.getBattlefield().getAllActivePermanents().stream()
                .filter(p -> p.isControlledBy(controller.getId()) && p.isTapped())
                .filter(p -> !p.getAbilities(currentGame).getActivatedManaAbilities(Zone.BATTLEFIELD).isEmpty())
                .count();
        Assert.assertEquals("tapped mana sources of " + controller.getName(), count, found);
    }

    protected void assertFaceDownControlled(Player controller, String name, int count) {
        long found = controlled(controller, name).stream().filter(p -> p.isFaceDown(currentGame)).count();
        Assert.assertEquals("face-down " + name + " of " + controller.getName(), count, found);
    }

    protected void assertAttackingControlled(Player controller, String name, int count) {
        long found = controlled(controller, name).stream().filter(Permanent::isAttacking).count();
        Assert.assertEquals("attacking " + name + " of " + controller.getName(), count, found);
    }

    /** The first permanent named `name` that `controller` controls and is a token, or a card. */
    protected void assertPt(Player controller, String name, boolean token, int power, int toughness) {
        Permanent permanent = controlled(controller, name).stream()
                .filter(p -> (p instanceof PermanentToken) == token)
                .findFirst()
                .orElse(null);
        Assert.assertNotNull(controller.getName() + " controls no " + name + (token ? " token" : " card"), permanent);
        Assert.assertEquals("power of " + name, power, permanent.getPower().getValue());
        Assert.assertEquals("toughness of " + name, toughness, permanent.getToughness().getValue());
    }

    protected void assertCreature(Player controller, String name, boolean creature) {
        Assert.assertEquals(name + " is a creature", creature, first(controller, name).isCreature(currentGame));
    }

    /**
     * The first object named `name` in `zone` has exactly the colors `colors`, white first: a
     * permanent `player` controls, a spell they control on the stack, or a card they own anywhere
     * else.
     */
    protected void assertColorsIn(Player player, Zone zone, String name, String... colors) {
        Assert.assertEquals("colors of " + name + " in " + zone, Arrays.asList(colors),
                colorNames(objectIn(player, zone, name).getColor(currentGame)));
    }

    private static List<String> colorNames(ObjectColor color) {
        List<String> names = new ArrayList<>();
        if (color.isWhite()) {
            names.add("White");
        }
        if (color.isBlue()) {
            names.add("Blue");
        }
        if (color.isBlack()) {
            names.add("Black");
        }
        if (color.isRed()) {
            names.add("Red");
        }
        if (color.isGreen()) {
            names.add("Green");
        }
        return names;
    }

    /**
     * The first object named `name` in `zone`, found as by {@link #assertColorsIn}, has this power
     * and toughness: off the battlefield, what a characteristic-defining ability defines there.
     */
    protected void assertPtIn(Player player, Zone zone, String name, int power, int toughness) {
        MageObject object = objectIn(player, zone, name);
        Assert.assertEquals("power of " + name + " in " + zone, power, object.getPower().getValue());
        Assert.assertEquals("toughness of " + name + " in " + zone, toughness, object.getToughness().getValue());
    }

    private MageObject objectIn(Player player, Zone zone, String name) {
        List<? extends MageObject> found;
        switch (zone) {
            case BATTLEFIELD:
                return first(player, name);
            case STACK:
                found = currentGame.getStack().stream()
                        .filter(o -> o instanceof Spell && o.isControlledBy(player.getId()))
                        .collect(Collectors.toList());
                break;
            case HAND:
                found = new ArrayList<>(player.getHand().getCards(currentGame));
                break;
            case GRAVEYARD:
                found = new ArrayList<>(player.getGraveyard().getCards(currentGame));
                break;
            case LIBRARY:
                found = player.getLibrary().getCards(currentGame);
                break;
            default:
                found = currentGame.getExile().getAllCards(currentGame).stream()
                        .filter(c -> c.isOwnedBy(player.getId()))
                        .collect(Collectors.toList());
        }
        return found.stream()
                .filter(o -> o.getName().equals(name))
                .findFirst()
                .orElseThrow(() -> new AssertionError(player.getName() + " has no " + name + " in " + zone));
    }

    protected MageObject snapshotObject(Player player, Zone zone, String name, int index) {
        Stream<? extends MageObject> objects = zone == Zone.BATTLEFIELD
                ? currentGame.getBattlefield().getAllActivePermanents(player.getId()).stream()
                        .filter(p -> name == null ? p.isFaceDown(currentGame)
                                : !p.isFaceDown(currentGame) && p.getName().equals(name))
                : player.getGraveyard().getCards(currentGame).stream().filter(card -> card.getName().equals(name));
        return objects.skip(index).findFirst().orElseThrow(() -> new AssertionError(
                player.getName() + " has no " + (name == null ? "face-down permanent" : name)
                        + " in " + zone + " at index " + index));
    }

    protected void assertPermanentManaValue(MageObject object, int expected) {
        Permanent permanent = (Permanent) object;
        Assert.assertEquals("mana value of " + permanent.getName(), expected, permanent.getManaValue());
    }

    // Vellum's keyword flags have these XMage ability classes. Other abilities are outside
    // the snapshot's vocabulary, including the intrinsic mana abilities of basic land types.
    private static final Map<String, Class<? extends Ability>> SNAPSHOT_KEYWORDS = new HashMap<>();
    static {
        SNAPSHOT_KEYWORDS.put("FIRST_STRIKE", FirstStrikeAbility.class);
        SNAPSHOT_KEYWORDS.put("DOUBLE_STRIKE", DoubleStrikeAbility.class);
        SNAPSHOT_KEYWORDS.put("BANDING", BandingAbility.class);
        SNAPSHOT_KEYWORDS.put("MENACE", MenaceAbility.class);
        SNAPSHOT_KEYWORDS.put("FLYING", FlyingAbility.class);
        SNAPSHOT_KEYWORDS.put("SHADOW", ShadowAbility.class);
        SNAPSHOT_KEYWORDS.put("ASCEND", mage.abilities.keyword.AscendAbility.class);
        SNAPSHOT_KEYWORDS.put("REACH", ReachAbility.class);
        SNAPSHOT_KEYWORDS.put("VIGILANCE", VigilanceAbility.class);
        SNAPSHOT_KEYWORDS.put("FLASH", FlashAbility.class);
        SNAPSHOT_KEYWORDS.put("HASTE", HasteAbility.class);
        SNAPSHOT_KEYWORDS.put("DELVE", DelveAbility.class);
        SNAPSHOT_KEYWORDS.put("CONVOKE", ConvokeAbility.class);
        SNAPSHOT_KEYWORDS.put("IMPROVISE", mage.abilities.keyword.ImproviseAbility.class);
        SNAPSHOT_KEYWORDS.put("TRAMPLE", TrampleAbility.class);
        SNAPSHOT_KEYWORDS.put("LIFELINK", LifelinkAbility.class);
        SNAPSHOT_KEYWORDS.put("DEATHTOUCH", DeathtouchAbility.class);
        SNAPSHOT_KEYWORDS.put("INDESTRUCTIBLE", IndestructibleAbility.class);
        SNAPSHOT_KEYWORDS.put("SHROUD", ShroudAbility.class);
        SNAPSHOT_KEYWORDS.put("HEXPROOF", HexproofAbility.class);
        SNAPSHOT_KEYWORDS.put("HEXPROOF_FROM_BLACK", HexproofFromBlackAbility.class);
        SNAPSHOT_KEYWORDS.put("HEXPROOF_FROM_BLUE", HexproofFromBlueAbility.class);
        SNAPSHOT_KEYWORDS.put("HEXPROOF_FROM_GREEN", HexproofFromGreenAbility.class);
        SNAPSHOT_KEYWORDS.put("HEXPROOF_FROM_RED", HexproofFromRedAbility.class);
        SNAPSHOT_KEYWORDS.put("HEXPROOF_FROM_WHITE", HexproofFromWhiteAbility.class);
        SNAPSHOT_KEYWORDS.put("CHANGELING", ChangelingAbility.class);
        SNAPSHOT_KEYWORDS.put("DEVOID", DevoidAbility.class);
        SNAPSHOT_KEYWORDS.put("PLAINSWALK", PlainswalkAbility.class);
        SNAPSHOT_KEYWORDS.put("ISLANDWALK", IslandwalkAbility.class);
        SNAPSHOT_KEYWORDS.put("SWAMPWALK", SwampwalkAbility.class);
        SNAPSHOT_KEYWORDS.put("MOUNTAINWALK", MountainwalkAbility.class);
        SNAPSHOT_KEYWORDS.put("FORESTWALK", ForestwalkAbility.class);
        SNAPSHOT_KEYWORDS.put("FLANKING", mage.abilities.keyword.FlankingAbility.class);
        SNAPSHOT_KEYWORDS.put("DEFENDER", DefenderAbility.class);
        SNAPSHOT_KEYWORDS.put("FEAR", FearAbility.class);
        SNAPSHOT_KEYWORDS.put("INTIMIDATE", IntimidateAbility.class);
        SNAPSHOT_KEYWORDS.put("SKULK", SkulkAbility.class);
        SNAPSHOT_KEYWORDS.put("HORSEMANSHIP", HorsemanshipAbility.class);
        SNAPSHOT_KEYWORDS.put("INFECT", mage.abilities.keyword.InfectAbility.class);
        SNAPSHOT_KEYWORDS.put("WITHER", mage.abilities.keyword.WitherAbility.class);
    }

    private static Set<String> snapshotNames(String names) {
        return names.isEmpty() ? Collections.emptySet() : new HashSet<>(Arrays.asList(names.split("[|]")));
    }

    protected void assertPermanentState(Permanent permanent, String colors, String types,
            String subtypes, String keywords, boolean allCreatureTypes, int damage,
            UUID host, Integer power, Integer toughness) {
        String name = permanent.getName();
        Assert.assertEquals("colors of " + name, snapshotNames(colors),
                new HashSet<>(colorNames(permanent.getColor(currentGame))));
        Assert.assertEquals("types of " + name, snapshotNames(types),
                permanent.getCardType(currentGame).stream().map(Enum::name).collect(Collectors.toSet()));
        Assert.assertEquals("has every creature type: " + name, allCreatureTypes,
                permanent.isAllCreatureTypes(currentGame));
        Assert.assertEquals("subtypes of " + name, snapshotNames(subtypes),
                permanent.getSubtype(currentGame).stream()
                        .filter(subtype -> !allCreatureTypes || !SubType.getCreatureTypes().contains(subtype))
                        .map(SubType::toString).collect(Collectors.toSet()));
        Set<String> actualKeywords = SNAPSHOT_KEYWORDS.entrySet().stream()
                .filter(entry -> permanent.getAbilities(currentGame).stream().anyMatch(entry.getValue()::isInstance))
                .map(Map.Entry::getKey).collect(Collectors.toSet());
        Assert.assertEquals("keywords of " + name, snapshotNames(keywords), actualKeywords);
        Assert.assertEquals("damage marked on " + name, damage, permanent.getDamage());
        Assert.assertEquals("attachment on " + name, host, permanent.getAttachedTo());
        if (power != null) {
            Assert.assertEquals("power of " + name, power.intValue(), permanent.getPower().getValue());
            Assert.assertEquals("toughness of " + name, toughness.intValue(), permanent.getToughness().getValue());
        }
    }

    protected void assertStackObject(int depth, Player controller, String name, boolean spell) {
        StackObject item = currentGame.getStack().stream().skip(depth).findFirst()
                .orElseThrow(() -> new AssertionError("empty stack at depth " + depth + ": expected " + name));
        Assert.assertEquals("is a spell at stack depth " + depth, spell, item instanceof Spell);
        Assert.assertTrue("controller of " + name + " on the stack", item.isControlledBy(controller.getId()));
        MageObject source = item instanceof Spell ? item : item.getStackAbility().getSourceObject(currentGame);
        Assert.assertEquals("name at stack depth " + depth, name, source == null ? null : source.getName());
    }

    protected void assertPool(Player player, int... amounts) {
        ManaType[] colors = {ManaType.WHITE, ManaType.BLUE, ManaType.BLACK, ManaType.RED,
                ManaType.GREEN, ManaType.COLORLESS};
        for (int i = 0; i < colors.length; i++) {
            Assert.assertEquals(player.getName() + " mana pool: " + colors[i], amounts[i],
                    player.getManaPool().get(colors[i]));
        }
    }

    protected void assertSubtype(Player controller, String name, SubType subtype, boolean has) {
        Assert.assertFalse(controller.getName() + " controls no " + name, controlled(controller, name).isEmpty());
        boolean found = controlled(controller, name).stream().anyMatch(p -> p.hasSubtype(subtype, currentGame));
        Assert.assertEquals(name + " has subtype " + subtype, has, found);
    }

    protected void assertMonstrous(Player controller, String name, boolean monstrous) {
        Assert.assertEquals(name + " is monstrous", monstrous, first(controller, name).isMonstrous());
    }

    protected void assertCountersOn(Player controller, String name, CounterType type, int count) {
        int found = first(controller, name).getCounters(currentGame).getCount(type);
        Assert.assertEquals(type.getName() + " counters on " + name, count, found);
    }

    protected void assertDesignation(Player player, mage.designations.DesignationType type, boolean held) {
        Assert.assertEquals(type + " for " + player.getName(), held, player.hasDesignation(type));
    }

    protected void assertPlayerCounters(Player player, CounterType type, long count) {
        Assert.assertEquals(type.getName() + " counters on " + player.getName(), count,
                player.getCountersCount(type));
    }

    protected void assertStackSize(int count) {
        Assert.assertEquals("stack size", count, currentGame.getStack().size());
    }

    /** The top cards of `player`'s library, top first. */
    protected void assertLibraryTop(Player player, String... top) {
        List<String> found = player.getLibrary().getTopCards(currentGame, top.length).stream()
                .map(Card::getName)
                .collect(Collectors.toList());
        Assert.assertEquals("top of " + player.getName() + "'s library", Arrays.asList(top), found);
    }

    /** How many cards `player`'s command zone holds, all of them or those named `name` (CR 408.1). */
    protected void assertCommandCount(Player player, String name, int count) {
        long found = currentGame.getState().getCommand().stream()
                .filter(object -> object.getControllerId().equals(player.getId()))
                .filter(object -> name == null || name.equals(object.getName()))
                .count();
        Assert.assertEquals("command zone of " + player.getName(), count, found);
    }

    /** The combat damage `victim` has been dealt by `owner`'s commander (CR 903.10a). */
    protected void assertCommanderDamage(Player victim, Player owner, int damage) {
        int found = 0;
        for (UUID commander : currentGame.getCommandersIds(owner,
                mage.constants.CommanderCardType.COMMANDER_OR_OATHBREAKER, false)) {
            mage.watchers.common.CommanderInfoWatcher watcher = currentGame.getState()
                    .getWatcher(mage.watchers.common.CommanderInfoWatcher.class, commander);
            if (watcher != null) {
                found += watcher.getDamageToPlayer().getOrDefault(victim.getId(), 0);
            }
        }
        Assert.assertEquals("commander damage to " + victim.getName() + " from " + owner.getName(), damage, found);
    }

    /** Whether `player` has left the game (CR 800.4). */
    protected void assertLeftGame(Player player, boolean left) {
        Assert.assertEquals(player.getName() + " left the game", left, player.hasLeft());
    }
}
