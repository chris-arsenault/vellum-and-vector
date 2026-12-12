//! Named records for the numbers a catalogue item authors, so each number says what it is.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A range an item authors: the least and the most of one measure, in the unit its field
/// names.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Span {
    pub low: f64,
    pub high: f64,
}
impl Span {
    pub const fn new(low: f64, high: f64) -> Self {
        Self { low, high }
    }
    /// The point `t` of the way from low to high.
    pub fn at(self, t: f64) -> f64 {
        self.low + (self.high - self.low) * t
    }
    pub fn mid(self) -> f64 {
        self.at(0.5)
    }
    pub fn width(self) -> f64 {
        self.high - self.low
    }
    pub fn contains(self, value: f64) -> bool {
        (self.low..=self.high).contains(&value)
    }
}

/// How far a measure has risen past a threshold, nought to one: nought at `from`, one at
/// `from + over`. A negative `over` makes it rise as the measure falls.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Rise {
    pub from: f64,
    pub over: f64,
}
impl Rise {
    pub const fn new(from: f64, over: f64) -> Self {
        Self { from, over }
    }
    pub fn of(self, value: f64) -> f64 {
        ((value - self.from) / self.over).clamp(0., 1.)
    }
}

/// The share of a whole an item holds for one item of another catalogue, such as a
/// rock's share of a crust province.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Share<K> {
    pub key: K,
    pub share: f64,
}
impl<K> Share<K> {
    pub const fn new(key: K, share: f64) -> Self {
        Self { key, share }
    }
}

/// What one item of another catalogue adds to an item's weight where it is present.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Added<K> {
    pub key: K,
    pub add: f64,
}
impl<K> Added<K> {
    pub const fn new(key: K, add: f64) -> Self {
        Self { key, add }
    }
}
/// What `key` adds in `list`: nought where the list does not name it.
pub fn added<K: PartialEq>(list: &[Added<K>], key: &K) -> f64 {
    list.iter().filter(|r| r.key == *key).map(|r| r.add).sum()
}

/// How strongly something holds for one item of another catalogue, such as how deeply a
/// people practises a craft: nought to one unless its field says otherwise.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Level<K> {
    pub key: K,
    pub level: f64,
}
impl<K> Level<K> {
    pub const fn new(key: K, level: f64) -> Self {
        Self { key, level }
    }
}
/// The level of `key` in `list`: nought where the list does not name it.
pub fn level<K: PartialEq>(list: &[Level<K>], key: &K) -> f64 {
    list.iter().find(|r| r.key == *key).map_or(0., |r| r.level)
}

/// What one item of another catalogue multiplies an item's weight or measure by.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, JsonSchema)]
pub struct Scaled<K> {
    pub key: K,
    pub times: f64,
}
impl<K> Scaled<K> {
    pub const fn new(key: K, times: f64) -> Self {
        Self { key, times }
    }
}
/// What `key` multiplies by in `list`: one where the list does not name it.
pub fn scaled<K: PartialEq>(list: &[Scaled<K>], key: &K) -> f64 {
    list.iter().find(|r| r.key == *key).map_or(1., |r| r.times)
}

/// Where a schema holds values by position rather than in named fields: a list or tuple
/// of numbers, or a fixed-length array or tuple of anything other than an item's own
/// key. Each place is a path of field names. Referenced definitions are followed once.
pub fn positional_numbers(schema: &Value) -> Vec<String> {
    let mut found = Vec::new();
    let mut seen = Vec::new();
    walk(schema, schema, "", &mut found, &mut seen);
    found
}
fn walk(root: &Value, schema: &Value, path: &str, found: &mut Vec<String>, seen: &mut Vec<String>) {
    let Some(object) = schema.as_object() else {
        return;
    };
    if let Some(Value::String(reference)) = object.get("$ref") {
        if seen.contains(reference) {
            return;
        }
        seen.push(reference.clone());
        let name = reference.rsplit('/').next().unwrap_or_default();
        if let Some(def) = root.get("$defs").and_then(|d| d.get(name)) {
            walk(root, def, &format!("{path}<{name}>"), found, seen);
        }
        return;
    }
    let elements = object
        .get("prefixItems")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .chain(object.get("items"));
    let fixed_length = object.contains_key("prefixItems")
        || object
            .get("minItems")
            .is_some_and(|n| Some(n) == object.get("maxItems"));
    let mut positional = fixed_length && path != ".key";
    for element in elements {
        positional |= numeric(element);
        walk(root, element, &format!("{path}[]"), found, seen);
    }
    if positional {
        found.push(if path.is_empty() {
            "(item)".into()
        } else {
            path.into()
        });
    }
    if let Some(Value::Object(properties)) = object.get("properties") {
        for (name, property) in properties {
            walk(root, property, &format!("{path}.{name}"), found, seen);
        }
    }
    for branch in ["anyOf", "oneOf", "allOf"] {
        for each in object
            .get(branch)
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            walk(root, each, path, found, seen);
        }
    }
}
fn numeric(schema: &Value) -> bool {
    let is_number = |t: &Value| matches!(t.as_str(), Some("number" | "integer"));
    match schema.get("type") {
        Some(Value::Array(types)) => types.iter().any(is_number),
        Some(t) => is_number(t),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn records_find_their_numbers() {
        let adds = [
            Added::new('a', 1.),
            Added::new('b', 2.),
            Added::new('a', 0.5),
        ];
        assert_eq!(added(&adds, &'a'), 1.5);
        assert_eq!(added(&adds, &'c'), 0.);
        let times = [Scaled::new('a', 0.5)];
        assert_eq!(scaled(&times, &'a'), 0.5);
        assert_eq!(scaled(&times, &'b'), 1.);
        let span = Span::new(2., 6.);
        assert_eq!((span.mid(), span.width(), span.at(0.25)), (4., 4., 3.));
        assert!(span.contains(6.) && !span.contains(6.5));
    }

    #[test]
    fn positional_numbers_are_found_and_named_ones_pass() {
        #[derive(JsonSchema)]
        #[allow(dead_code)]
        struct Named {
            key: (String, String),
            span: Span,
            shares: Vec<Share<char>>,
            labels: Vec<String>,
        }
        let named = serde_json::to_value(schemars::schema_for!(Named)).unwrap();
        assert_eq!(positional_numbers(&named), Vec::<String>::new());
        #[derive(JsonSchema)]
        #[allow(dead_code)]
        struct Inner {
            pairs: Vec<(char, f64)>,
        }
        #[derive(JsonSchema)]
        #[allow(dead_code)]
        struct Bare {
            range: [f64; 2],
            inner: Option<Inner>,
            levels: Vec<u32>,
            by_scale: [Option<String>; 3],
            label: (String, String),
        }
        let bare = serde_json::to_value(schemars::schema_for!(Bare)).unwrap();
        let mut found = positional_numbers(&bare);
        found.sort();
        assert_eq!(
            found,
            [
                ".by_scale",
                ".inner<Inner>.pairs[]",
                ".label",
                ".levels",
                ".range"
            ]
        );
    }
}
