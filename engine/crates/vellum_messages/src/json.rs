//! `Serialize` and `Deserialize` for `Msg` and `Arg`, behind the `serde` feature.
//!
//! A message is `{"id": "prompt-discard-cards", "args": {"count": 2}}`, with `args` left out
//! when it is empty. A literal is a bare string, so a view recorded before ids existed, whose
//! labels are strings, still reads. An argument is a number, a string (`Arg::Text`) or a nested
//! message; a nested literal is written `{"literal": "..."}` so that it does not read back as
//! text.

use std::fmt;

use serde::de::{self, Deserializer, MapAccess, Visitor};
use serde::ser::{SerializeMap, Serializer};
use serde::{Deserialize, Serialize};

use crate::{Arg, ArgName, MessageId, Msg};

impl Serialize for Msg {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Msg::Literal(text) => serializer.serialize_str(text),
            Msg::Id(id, args) => {
                let mut map = serializer.serialize_map(None)?;
                map.serialize_entry("id", id.as_str())?;
                if !args.is_empty() {
                    map.serialize_entry("args", &Args(args))?;
                }
                map.end()
            }
        }
    }
}

impl Serialize for Arg {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        match self {
            Arg::Number(number) => serializer.serialize_i64(*number),
            Arg::Text(text) => serializer.serialize_str(text),
            Arg::Msg(msg) => match &**msg {
                Msg::Literal(text) => {
                    let mut map = serializer.serialize_map(Some(1))?;
                    map.serialize_entry("literal", text)?;
                    map.end()
                }
                msg @ Msg::Id(..) => msg.serialize(serializer),
            },
        }
    }
}

struct Args<'a>(&'a [(ArgName, Arg)]);

impl Serialize for Args<'_> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for (name, arg) in self.0 {
            map.serialize_entry(name.as_str(), arg)?;
        }
        map.end()
    }
}

impl<'de> Deserialize<'de> for Msg {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(MsgVisitor)
    }
}

impl<'de> Deserialize<'de> for Arg {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(ArgVisitor)
    }
}

struct MsgVisitor;

impl<'de> Visitor<'de> for MsgVisitor {
    type Value = Msg;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a string or a message id with its arguments")
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Msg, E> {
        Ok(Msg::Literal(text.to_owned()))
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Msg, E> {
        Ok(Msg::Literal(text))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Msg, A::Error> {
        msg_from_map(map)
    }
}

/// Reads `{"id": ..., "args": {...}}` or `{"literal": ...}`.
fn msg_from_map<'de, A: MapAccess<'de>>(mut map: A) -> Result<Msg, A::Error> {
    let mut id = None;
    let mut args = Vec::new();
    let mut literal = None;
    while let Some(key) = map.next_key::<String>()? {
        match key.as_str() {
            "id" => {
                let name = map.next_value::<String>()?;
                let parsed = MessageId::parse(&name)
                    .ok_or_else(|| de::Error::custom(format!("unknown message id `{name}`")))?;
                id = Some(parsed);
            }
            "args" => args = map.next_value::<ArgList>()?.0,
            "literal" => literal = Some(map.next_value::<String>()?),
            other => return Err(de::Error::unknown_field(other, &["id", "args", "literal"])),
        }
    }
    match (id, literal) {
        (Some(id), None) => Ok(Msg::Id(id, args)),
        (None, Some(text)) if args.is_empty() => Ok(Msg::Literal(text)),
        _ => Err(de::Error::custom("a message has either an id or a literal")),
    }
}

struct ArgVisitor;

impl<'de> Visitor<'de> for ArgVisitor {
    type Value = Arg;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a number, a string or a message")
    }

    fn visit_i64<E: de::Error>(self, number: i64) -> Result<Arg, E> {
        Ok(Arg::Number(number))
    }

    fn visit_u64<E: de::Error>(self, number: u64) -> Result<Arg, E> {
        i64::try_from(number)
            .map(Arg::Number)
            .map_err(|_| E::custom(format!("{number} does not fit an i64")))
    }

    fn visit_str<E: de::Error>(self, text: &str) -> Result<Arg, E> {
        Ok(Arg::Text(text.to_owned()))
    }

    fn visit_string<E: de::Error>(self, text: String) -> Result<Arg, E> {
        Ok(Arg::Text(text))
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Arg, A::Error> {
        msg_from_map(map).map(|msg| Arg::Msg(Box::new(msg)))
    }
}

struct ArgList(Vec<(ArgName, Arg)>);

impl<'de> Deserialize<'de> for ArgList {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_map(ArgListVisitor)
    }
}

struct ArgListVisitor;

impl<'de> Visitor<'de> for ArgListVisitor {
    type Value = ArgList;

    fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
        formatter.write_str("a map from argument names to values")
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<ArgList, A::Error> {
        let mut args = Vec::new();
        while let Some(name) = map.next_key::<String>()? {
            let parsed = ArgName::parse(&name)
                .ok_or_else(|| de::Error::custom(format!("unknown argument `{name}`")))?;
            args.push((parsed, map.next_value::<Arg>()?));
        }
        Ok(ArgList(args))
    }
}
