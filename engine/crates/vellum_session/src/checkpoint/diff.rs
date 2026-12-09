use serde_json::Value;

/// Where `b` first differs from `a`, at `path`: the first leaf that differs, or for lists of
/// different lengths, what only one of them has.
pub(super) fn first_difference(path: &str, a: &Value, b: &Value) -> Option<String> {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            let mut keys: Vec<&String> = x.keys().chain(y.keys()).collect();
            keys.sort();
            keys.dedup();
            keys.into_iter().find_map(|k| {
                let null = Value::Null;
                first_difference(
                    &format!("{path}.{k}"),
                    x.get(k).unwrap_or(&null),
                    y.get(k).unwrap_or(&null),
                )
            })
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x
            .iter()
            .zip(y)
            .enumerate()
            .find_map(|(i, (a, b))| first_difference(&format!("{path}[{i}]"), a, b)),
        (Value::Array(x), Value::Array(y)) => {
            let only = |x: &[Value], y: &[Value]| {
                let mut y = y.to_vec();
                let mut only = Vec::new();
                for v in x {
                    match y.iter().position(|w| w == v) {
                        Some(i) => {
                            y.swap_remove(i);
                        }
                        None => only.push(v.to_string()),
                    }
                }
                only.join(", ")
            };
            Some(format!(
                "{path}: only the record has [{}], only the replay [{}]",
                only(x, y),
                only(y, x)
            ))
        }
        _ if a == b => None,
        _ => Some(format!("{path}: the record has {a}, the replay {b}")),
    }
}
