//! Builders for tokens, copies and emblems.

use crate::definition::CardDef;
use crate::effect::{Amount, Effect, Objects, Players};
use crate::index::ExceptIx;

/// [`Effect::CreateTokens`]: "[player] creates [count] [token] tokens"
/// ([CR 701.7a](https://yawgatog.com/resources/magic-rules/#R7017a)): "To create one or
/// more tokens with certain characteristics, put the specified number of tokens with the
/// specified characteristics onto the battlefield."
/// [CR 111.2](https://yawgatog.com/resources/magic-rules/#R1112): "The player who creates
/// a token is its owner. The token enters the battlefield under that player's control."
/// The token's definition is its text
/// ([CR 111.3](https://yawgatog.com/resources/magic-rules/#R1113)).
pub const fn create_tokens(player: Players, token: &'static CardDef, count: u8) -> Effect {
    Effect::CreateTokens {
        player,
        token,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::CreateTappedTokens`]: "[player] creates [count] tapped [token] tokens", which
/// enter the battlefield tapped (see CR 701.7a).
pub const fn create_tapped_tokens(player: Players, token: &'static CardDef, count: u8) -> Effect {
    Effect::CreateTappedTokens {
        player,
        token,
        count: Amount::Fixed(count),
    }
}

/// [`Effect::CreateAttackingTokens`]: "[player] creates [count] [token] tokens that are tapped
/// and attacking [attacking] or a planeswalker they control"
/// ([CR 508.4](https://yawgatog.com/resources/magic-rules/#R5084)):
/// "If a creature is put onto the battlefield attacking, its controller chooses which defending
/// player, planeswalker a defending player controls, or battle a defending player protects it's
/// attacking as it enters the battlefield (unless the effect that put it onto the battlefield
/// specifies what it's attacking)." A token whose controller is not attacking one of those
/// players enters tapped and attacks nothing (CR 506.3b, CR 506.3c).
pub const fn create_attacking_tokens(
    player: Players,
    token: &'static CardDef,
    count: u8,
    attacking: Players,
) -> Effect {
    Effect::CreateAttackingTokens {
        player,
        token,
        count: Amount::Fixed(count),
        attacking,
    }
}

/// [`Effect::CreateCopies`] of one exact copy: "[player] creates a token that's a copy of
/// [object]"
/// ([CR 707.2](https://yawgatog.com/resources/magic-rules/#R7072)): "When copying an object,
/// the copy acquires the copiable values of the original object's characteristics".
/// A target the effect has moved is copied as it last was
/// ([CR 608.2h](https://yawgatog.com/resources/magic-rules/#R6082h)): "the effect uses
/// the object's last known information."
pub const fn create_copy(player: Players, of: Objects) -> Effect {
    Effect::CreateCopies {
        player,
        of,
        count: Amount::Fixed(1),
        except: None,
    }
}

/// [`Effect::CreateCopies`] of one copy made with the exception at `except` among those the
/// ability's face lists: "[player] creates a token that's a copy of [object], except ...".
pub const fn create_copy_except(player: Players, of: Objects, except: ExceptIx) -> Effect {
    Effect::CreateCopies {
        player,
        of,
        count: Amount::Fixed(1),
        except: Some(except),
    }
}

/// [`Effect::BecomeCopy`] with the exception at `except` among those the ability's face lists:
/// "[objects] becomes a copy of [object], except ...".
///
/// Each permanent takes the copiable values of the one it copies, with the exception at `except` of the ability's own face ([`crate::Face::excepts`])
/// after them ([CR 707.2]): "When copying an object, the copy acquires the copiable values of
/// the original object's characteristics". Those values are what is printed on it, as other
/// copy effects modify them, not what other effects make it ([CR 707.2]). Becoming a copy is
/// not entering the battlefield: the permanent keeps its counters, its status and what it
/// remembers, and nothing that happens as an object enters applies (a permanent that becomes a
/// copy of Dark Depths has no ice counters). The copy effect lasts until the permanent leaves
/// the battlefield or a later copy effect overrides it ([CR 613.2a]), as a copy effect without
/// a duration does. Nothing happens if what it copies has left the battlefield.
///
/// [CR 707.2]: https://yawgatog.com/resources/magic-rules/#R7072
/// [CR 613.2a]: https://yawgatog.com/resources/magic-rules/#R6132a
pub const fn become_copy_except(objects: Objects, of: Objects, except: ExceptIx) -> Effect {
    Effect::BecomeCopy {
        objects,
        of,
        except: Some(except),
    }
}

/// [`Effect::CopySpell`] of one copy made with the exception at `except` among those the
/// ability's face lists, for which its controller may choose new targets: "Copy [spell], except
/// .... You may choose new targets for the copy."
pub const fn copy_spell_except(spells: Objects, except: ExceptIx) -> Effect {
    Effect::CopySpell {
        spells,
        count: Amount::Fixed(1),
        except: Some(except),
        new_targets: true,
    }
}

/// [`Effect::CopySpell`] of one copy made with the exception at `except` among those the
/// ability's face lists, with no choice of new targets: "Copy [spell], except ...."
pub const fn copy_spell_except_keeping_targets(spells: Objects, except: ExceptIx) -> Effect {
    Effect::CopySpell {
        spells,
        count: Amount::Fixed(1),
        except: Some(except),
        new_targets: false,
    }
}

/// [`Effect::GetEmblem`]: "[player] gets an emblem with [abilities]".
pub const fn get_emblem(player: Players, emblem: &'static CardDef) -> Effect {
    Effect::GetEmblem { player, emblem }
}
