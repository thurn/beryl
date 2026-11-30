//! The procedural effects `Material::Vfx` draws, and the styles some of them take.

use serde::Deserialize;

// Generate the sweep inventory from the declaration so it includes every shader effect.
macro_rules! vfx_kinds {
    ($($(#[$attr:meta])* $kind:ident = $code:literal,)*) => {
        /// Which procedural effect `Material::Vfx` draws, stored in `Draw::uv[0]`.
        #[repr(u16)]
        #[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
        #[serde(rename_all = "snake_case")]
        pub enum Vfx {
            $($(#[$attr])* $kind = $code,)*
        }

        impl Vfx {
            /// Every procedural effect, in declaration order.
            pub const ALL: &[Self] = &[$(Self::$kind,)*];
        }
    };
}

vfx_kinds! {
    /// Unblocked attacking chevron: crimson-ember plasma body with luminous V-rim.
    Chevron = 0,
    /// Blocked attacking chevron: amber-to-gold plasma body with warm ivory V-rim.
    ChevronBlocked = 1,
    /// Blocker shield: a flat golden crescent floating past the card, a bright crest over curling
    /// gold smoke.
    ShieldDome = 2,
    /// One tapered, mitred segment of a luminous curved or straight line ribbon.
    LineRibbon = 3,
    /// Faceted glowing spearhead seated at the end of a luminous line.
    LineHead = 4,
    /// Test-only soft expanding ring whose radius follows normalized progress.
    Probe = 5,
    /// Positive or standard counter added burst (`PS_Counter_Spawn_Sm_KH`).
    CounterAdd = 6,
    /// Harmful (-1/-1 style) counter added burst (`vfx_counter_spawn_neg`).
    CounterAddNeg = 7,
    /// Counter removed shatter burst (`vfx_counter_removal`).
    CounterRemove = 8,
    /// Shield counter added crest burst (`VFX_SNC_Shield_Counter_Add`).
    ShieldAdd = 9,
    /// Shield counter broken shatter (`VFX_SNC_Shield_Counter_Break`).
    ShieldRemove = 10,
    /// Power and toughness change glow and swell (`vfx_PowerToughness_plumping_final`).
    PtPlump = 21,
    /// Permanent landing dust, collision flash, shockwave, and ground shadow (`vfx_card_dust_*`).
    Settle = 11,
    /// Looping rounded-outline highlight with scrolling flare panner and thin additive rim.
    HighlightShimmer = 12,
    /// One-shot outward-expanding highlight appear pop burst.
    HighlightPop = 13,
    /// Mythic rare permanent arrival glow, flare, smoldering residue, and rings (`VFX_ETB_Mythic_Tier2_LUT`).
    MythicArrival = 14,
    /// Mana leaving a tapped source: a swirling ring in the mana's color round a hot pip, a ring
    /// burst, white sparks and a dark under-glow (`vfx_ManaTap_<Color>_Birth`).
    ManaBirth = 15,
    /// Mana landing on what it pays for: a four-point light-ping flare, colored wisps, sparks
    /// and side flares (`vfx_manaStack_<color>_hit`).
    ManaHit = 16,
    /// A spell landing on the stack: a gold flash in the card's outline, soft smoke, gold sparks,
    /// dark debris and white glitter (`vfx_stack_flare_enter`).
    StackEnter = 17,
    /// A card leaving the stack: a small puff of smoke, wisps, a ghost outline and spores
    /// (`vfx_stack_flare_exit`).
    StackExit = 18,
    /// Looping aura round a mythic rare spell on the stack: a card-shaped outline with upward
    /// wisps, rays, a chromatic shockwave, sparks, a travelling star flare and dust motes
    /// (`VFX_Stack_Mythic_Tier2_loop_LUT`).
    MythicStack = 19,
    /// The burst a mythic rare spell leaves as it leaves the stack: an outline flare, a
    /// card-shaped shockwave, rays, a star flare and thrown sparks
    /// (`VFX_Stack_Mythic_Tier2_outro_LUT`).
    MythicStackOutro = 20,
    /// A resolving spell's bolt leaving it for a permanent it destroys: a front and a back
    /// flash, a ring and 12 sparks (`Bucket_Projectile` `BirthVFX`).
    BoltBirth = 22,
    /// The head of that bolt along its way: a comet with a rounded hot front, a tapering body,
    /// flickering wisps and sparks shed behind (`VFX_Projectile_Generic_*` `SustainVFX`).
    Bolt = 23,
    /// That bolt landing: a white flash with rays, a back glow, licks of light that curl round
    /// the middle, a ring and 18 sparks (`Bucket_Projectile` `HitVFX`).
    BoltHit = 24,
    /// A permanent returned to its owner's hand: a wide lens flare, bokeh, a ring of fire-like
    /// waves, rising ghost lines, motes and fog (`vfx_bounce_card`).
    Bounce = 25,
    /// Loyalty gained: sparks and a beam rise from the loyalty shield
    /// (`VFX_Planeswalker_Loyalty_Increase`).
    LoyaltyUp = 26,
    /// Loyalty lost: sparks and a longer beam fall from the loyalty shield
    /// (`VFX_Planeswalker_Loyalty_Decrease`).
    LoyaltyDown = 27,
    /// A blow landing: a warm glow, a white-hot core, shock rings and thrown debris, in three
    /// strengths chosen by the layer's style (`VFX_CollisionCombat_NoDamage`, `_LowDamage` and
    /// `_HighDamage`). The strongest adds a dome glow, streaks of light and drifting embers.
    CombatHit = 28,
    /// Looping glow over a pile of cards while its owner scries: a symbol, pale blue wisps and a
    /// polar wave (`Bucket_Card.MultistepEffects_FX` Start, scry).
    Scry = 29,
    /// The burst a scry ends with, over the pile (`Bucket_Card.MultistepEffects_FX` End).
    ScryEnd = 30,
    /// Life gained: a green ring, mist, wisps and sparks rise round the avatar, in three sizes
    /// chosen by the layer's style (`vfx_life_up`).
    LifeUp = 31,
    /// A life total dropping: a dark red flare over the avatar with a hot core, a star flare,
    /// sharp rays and sparks (`Bucket_LifeChange.LifeLossVfx`).
    LifeLoss = 32,
    /// The active player's turn glow on their life orb, in the seat's color; style 1 adds combat
    /// spikes (`Player_TurnFrame`, `Opponent_TurnFill`, `Player_CombatFrame`).
    TurnFrame = 33,
    /// Rays fanning up behind the deciding player's life orb (`Player_DecisionGlow`).
    DecisionGlow = 34,
    /// A dying card's burst: a flash with rays, rings, wisps in its colors, smoke, dark flakes
    /// and embers (`VFX_Death_Card_Remastered`).
    Death = 35,
    /// A dying card's burning rim along the edge of its surface's `dissolve` channel.
    DeathEdge = 36,
    /// The flare and spiked emblem behind the title of the end-of-game display, in gold for a
    /// victory and violet for a defeat (Arena's `VictoryMatchEndDisplayPrefab`). Its time is the
    /// seconds since the banner appeared.
    ResultBanner = 37,
    /// The burst a picked card's gold outline begins with: a flash, a polar energy flash, 16 dust
    /// motes and three blue smoke wisps (`ALT_Card` `Highlight` `HighLightType=5`).
    SelectBurst = 38,
    /// The table's slow ambient light: a fan of soft warm light shafts from the far left corner
    /// that sway and breathe, with dust drifting along them, drawn under the cards (Arena's
    /// battlefield scenes, such as `Scene_Battlefield_FDN`).
    Ambient = 39,
    /// One small warm mote drifting over the table under the cards, a soft hot core in a faint
    /// halo, beside `Ambient` (Arena's battlefield fireflies and dust motes).
    AmbientMote = 40,
    /// Pale spiraling wisps and a flash as a subject vanishes.
    Exile = 41,
    /// Two orbiting strokes of slate mist on a summoning-sick creature's art.
    SummoningSickness = 42,
    /// Rising pale violet wisps around a graveyard card in the viewer's hand fan.
    GraveyardWisps = 43,
    /// Gold and blue comets orbit beneath the AI opponent's life orb while it decides.
    CometOrbit = 44,
    /// A cracked cover, warm border and violet ring while a permanent transforms.
    TransformFlare = 45,
    /// Dark wisps around a visible card the viewer may cast from exile.
    ExileCastWisps = 46,
    /// A flash and curling wisps on a permanent affected by a resolving effect.
    ChoiceFlash = 47,
    /// Cool haze and motes around a spell copy on the stack.
    StackCopy = 48,
    /// A player's avatar bursting as they lose, with a blue style for an empty library
    /// (`Bucket_Avatar.DeathVFX_*`).
    Defeat = 49,
}

/// Visual palette and shimmer style for outline highlight VFX (`Vfx::HighlightShimmer` and
/// `Vfx::HighlightPop`), encoded into `Draw::uv[3]` (`style` in `vfx.wgsl`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum HighlightStyle {
    /// Playable or pickable cyan-mint shimmer and appear pop.
    #[default]
    Eligible = 0,
    /// Picked orange-gold shimmer and appear pop.
    Selected = 1,
    /// Pointer hover cyan-blue shimmer and appear pop.
    Hover = 2,
}

/// Size and air/ground variant for permanent-landing dust (`Vfx::Settle`), encoded into
/// `Draw::uv[3]` (`style` in `vfx.wgsl`).
#[repr(u8)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SettleKind {
    /// Mana value up to 3, ground permanent (`vfx_card_dust_sm`).
    #[default]
    Small = 0,
    /// Mana value 4 or 5, ground permanent (`vfx_card_dust_med`).
    Medium = 1,
    /// Mana value 6 or more, ground permanent (`vfx_card_dust_lg`).
    Large = 2,
    /// Mana value up to 3, flying creature (`vfx_card_dust_flying_sm`).
    FlyingSmall = 3,
    /// Mana value 4 or 5, flying creature (`vfx_card_dust_flying_med`).
    FlyingMedium = 4,
    /// Mana value 6 or more, flying creature (`vfx_card_dust_flying_lg`).
    FlyingLarge = 5,
}

impl SettleKind {
    /// Chooses the landing dust size tier from `mana_value` (`<= 3`, `4..=5`, `6+`) and `flying`.
    #[must_use]
    pub const fn from_card(mana_value: Option<u32>, flying: bool) -> Self {
        match (mana_value, flying) {
            (Some(6..), false) => Self::Large,
            (Some(4..=5), false) => Self::Medium,
            (_, false) => Self::Small,
            (Some(6..), true) => Self::FlyingLarge,
            (Some(4..=5), true) => Self::FlyingMedium,
            (_, true) => Self::FlyingSmall,
        }
    }

    /// Quad scale multiplier relative to the base `settle` VFX layer size.
    #[must_use]
    pub const fn quad_scale(self) -> f32 {
        match self {
            Self::Small | Self::FlyingSmall => 1.0,
            Self::Medium | Self::FlyingMedium => 1.20,
            Self::Large | Self::FlyingLarge => 1.45,
        }
    }
}
