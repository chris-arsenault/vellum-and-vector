//! The catalogue contract: one shape for every authored set of kinds in the engine
//! ([ADR 0027](../../../docs/adr/0027-catalogue-contract.md)).
//!
//! - A [`Catalogue`] is a named, described table of items, stored in the order of their
//!   keys.
//! - Every item is a domain struct of its own facts that carries the standard [`Entry`]:
//!   its key, its name and what it is. An item's id is its key's serialized form.
//! - A [`CatalogueKey`] names an item of its own catalogue. A [`Closed`] key is an enum
//!   whose catalogue holds an item for every variant, so [`Closed::item`] always has one.
//! - A reference from one catalogue to another is a field typed with the other's key.
//! - [`Weighed`] says how much an item weighs for the inputs it is drawn against;
//!   `atlas-chance` draws items by those weights.
//!
//! Authored values are item fields. A value computed from one item is a method on the
//! item type. A choice that ranges over a catalogue is an associated function of its key.
//!
//! Every item, key and type an item holds describes itself with a JSON schema, so a reader
//! sees what each authored number means. A number is a named field: a range is a
//! [`Span`], and a number held for each of another catalogue's items is a list of
//! [`Share`], [`Added`] or [`Scaled`] records, never a positional array or a tuple.
use schemars::JsonSchema;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt::Debug;

mod id;
mod records;
pub use id::id_of;
pub use records::{
    added, level, positional_numbers, scaled, Added, Level, Rise, Scaled, Share, Span,
};

/// An item type's JSON schema: its fields with their types and descriptions, and the
/// definitions of the types they hold, each named by its type.
pub fn schema_of<T: JsonSchema>() -> serde_json::Value {
    serde_json::to_value(schemars::schema_for!(T)).expect("a schema serializes")
}

/// The standard head of every catalogue item. A catalogue loaded from an embedded file
/// reads its entries from the same shape they serialize to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
pub struct Entry<K> {
    /// The item's key; its serialized form is the item's id.
    pub key: K,
    /// The item's name as a reader sees it.
    #[serde(deserialize_with = "text")]
    pub name: &'static str,
    /// What the item is, in a sentence or two; empty where the name says it.
    #[serde(
        default,
        skip_serializing_if = "str::is_empty",
        deserialize_with = "text"
    )]
    pub about: &'static str,
}

/// Text of a catalogue loaded once from an embedded file, kept for the life of the
/// program as its catalogue is.
pub fn text<'de, D: Deserializer<'de>>(deserializer: D) -> Result<&'static str, D::Error> {
    Ok(String::deserialize(deserializer)?.leak())
}
impl<K: Copy> Entry<K> {
    /// An entry with no description beyond its name.
    pub const fn new(key: K, name: &'static str) -> Self {
        Self {
            key,
            name,
            about: "",
        }
    }
    /// The same entry with a description.
    pub const fn about(self, about: &'static str) -> Self {
        Self { about, ..self }
    }
}

/// One item of a catalogue: a struct of its own facts with an [`Entry`].
pub trait CatalogueItem: Serialize + JsonSchema + Sync + 'static {
    type Key: Copy + Ord + Debug + Serialize + JsonSchema + Sync + 'static;
    fn entry(&self) -> &Entry<Self::Key>;
    /// The item's key.
    fn key(&self) -> Self::Key {
        self.entry().key
    }
    /// The item's name as a reader sees it.
    fn name(&self) -> &'static str {
        self.entry().name
    }
    /// The item's id: its key's serialized form.
    fn id(&self) -> String {
        id_of(&self.key())
    }
}

/// A key that names an item of its own catalogue.
pub trait CatalogueKey: Copy + Ord + Debug + Serialize + JsonSchema + Sync + 'static {
    type Item: CatalogueItem<Key = Self>;
    fn catalogue() -> &'static Catalogue<Self::Item>;
}

/// A key whose catalogue holds an item for every key, stored in the key's own order:
/// an enum and its table. Lookups always find their item.
pub trait Closed: CatalogueKey {
    /// Every key, in order.
    const KEYS: &'static [Self];
    /// The key's place in [`Closed::KEYS`] and in its catalogue.
    fn ordinal(self) -> usize;
    /// The key's item.
    fn item(self) -> &'static Self::Item {
        &Self::catalogue().items[self.ordinal()]
    }
    /// The key whose id is `id`, such as text read from a record.
    fn from_id(id: &str) -> Option<Self> {
        Self::KEYS.iter().copied().find(|key| id_of(key) == id)
    }
}

/// How much an item weighs for a draw against these inputs: the inputs of the place or
/// thing it is drawn for. Nought or less leaves the item out, so a hard requirement
/// (water nearby, a practised craft, not already chosen) is part of the weighing.
pub trait Weighed<In: ?Sized>: CatalogueItem {
    fn weight(&self, inputs: &In) -> f64;
}

/// The inputs a catalogue is weighed against, as a reader sets them to explore its odds:
/// only the signals its weights read, each named and described by the schema. A list
/// the process lends is a `Cow`, so a process borrows and a reader owns.
pub trait Inputs: Serialize + serde::de::DeserializeOwned + JsonSchema {
    /// A typical case, where a reader starts.
    fn typical() -> Self;
}

/// A named, described table of items in the order of their keys.
#[derive(Debug)]
pub struct Catalogue<I: 'static> {
    /// The catalogue's id, unique among catalogues.
    pub id: &'static str,
    pub name: &'static str,
    pub about: &'static str,
    pub items: &'static [I],
}

impl<I: CatalogueItem> Catalogue<I> {
    /// The item with this key, if the catalogue holds one.
    pub fn get(&self, key: &I::Key) -> Option<&'static I> {
        let items = self.items;
        items
            .binary_search_by(|item| item.key().cmp(key))
            .ok()
            .map(|at| &items[at])
    }
    /// The item a borrowed form of its key finds, such as text read from a record:
    /// `order` compares an item's key with the form sought.
    pub fn find(&self, order: impl Fn(&I::Key) -> std::cmp::Ordering) -> Option<&'static I> {
        let items = self.items;
        items
            .binary_search_by(|item| order(&item.key()))
            .ok()
            .map(|at| &items[at])
    }
    /// Every item, in key order.
    pub fn iter(&self) -> std::slice::Iter<'static, I> {
        self.items.iter()
    }
    /// Every key, in order.
    pub fn keys(&self) -> impl Iterator<Item = I::Key> + 'static {
        self.items.iter().map(CatalogueItem::key)
    }
    /// Each item that weighs anything for these inputs, with its share of the whole
    /// weight: what a draw would favour, without drawing.
    pub fn odds<In: ?Sized>(&self, inputs: &In) -> Vec<(&'static I, f64)>
    where
        I: Weighed<In>,
    {
        self.distribution(inputs)
            .filter(|(_, weight, _)| *weight > 0.)
            .map(|(item, _, share)| (item, share))
            .collect()
    }

    /// One evaluation per item. The explorer also shows items excluded from the draw.
    pub fn distribution<In: ?Sized>(
        &self,
        inputs: &In,
    ) -> impl Iterator<Item = (&'static I, f64, f64)>
    where
        I: Weighed<In>,
    {
        let weights: Vec<_> = self
            .iter()
            .map(|item| {
                let weight = item.weight(inputs);
                (
                    item,
                    if weight.is_finite() {
                        weight.max(0.)
                    } else {
                        0.
                    },
                )
            })
            .collect();
        let total: f64 = weights.iter().map(|(_, w)| w).sum();
        weights.into_iter().map(move |(item, weight)| {
            let share = if total > 0. { weight / total } else { 0. };
            (item, weight, share)
        })
    }

    /// Whether the catalogue keeps the contract: it has an id and a name, its items are
    /// in strict key order, every item has a name, and its items hold no number by
    /// position.
    pub fn check(&self) -> Result<(), String> {
        if self.id.is_empty() || self.name.is_empty() {
            return Err("a catalogue needs an id and a name".into());
        }
        let positional = positional_numbers(&schema_of::<I>());
        if !positional.is_empty() {
            return Err(format!(
                "{}: numbers held by position rather than named: {positional:?}",
                self.id
            ));
        }
        for pair in self.items.windows(2) {
            if pair[0].key() >= pair[1].key() {
                return Err(format!(
                    "{}: {:?} is not before {:?}",
                    self.id,
                    pair[0].key(),
                    pair[1].key()
                ));
            }
        }
        if let Some(item) = self.items.iter().find(|i| i.name().is_empty()) {
            return Err(format!("{}: {:?} has no name", self.id, item.key()));
        }
        let mut ids: Vec<String> = self.items.iter().map(CatalogueItem::id).collect();
        ids.sort_unstable();
        if let Some(pair) = ids.windows(2).find(|p| p[0] == p[1] || p[0].is_empty()) {
            return Err(format!(
                "{}: the id {:?} is empty or repeated",
                self.id, pair[0]
            ));
        }
        Ok(())
    }
}

/// Whether a closed key's catalogue keeps the contract and holds exactly one item for
/// each key, at the key's own place.
pub fn check_closed<K: Closed>() -> Result<(), String> {
    let catalogue = K::catalogue();
    catalogue.check()?;
    if catalogue.items.len() != K::KEYS.len() {
        return Err(format!(
            "{}: {} items for {} keys",
            catalogue.id,
            catalogue.items.len(),
            K::KEYS.len()
        ));
    }
    for (at, key) in K::KEYS.iter().enumerate() {
        if key.ordinal() != at || catalogue.items[at].key() != *key {
            return Err(format!(
                "{}: {key:?} is not at its place {at}",
                catalogue.id
            ));
        }
    }
    Ok(())
}

impl<I: CatalogueItem> Serialize for Catalogue<I> {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = serializer.serialize_struct("Catalogue", 4)?;
        out.serialize_field("id", self.id)?;
        out.serialize_field("name", self.name)?;
        out.serialize_field("about", self.about)?;
        out.serialize_field("items", self.items)?;
        out.end()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(
        Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, JsonSchema,
    )]
    #[serde(rename_all = "camelCase")]
    enum Tree {
        Oak,
        Ash,
        Yew,
    }
    #[derive(Serialize, JsonSchema)]
    struct TreeFacts {
        #[serde(flatten)]
        entry: Entry<Tree>,
        height_m: f64,
        evergreen: bool,
    }
    impl CatalogueItem for TreeFacts {
        type Key = Tree;
        fn entry(&self) -> &Entry<Tree> {
            &self.entry
        }
    }
    impl CatalogueKey for Tree {
        type Item = TreeFacts;
        fn catalogue() -> &'static Catalogue<TreeFacts> {
            &TREES
        }
    }
    impl Closed for Tree {
        const KEYS: &'static [Self] = &[Tree::Oak, Tree::Ash, Tree::Yew];
        fn ordinal(self) -> usize {
            self as usize
        }
    }
    /// Ground a tree is weighed against.
    struct Ground {
        wet: f64,
    }
    impl Weighed<Ground> for TreeFacts {
        fn weight(&self, ground: &Ground) -> f64 {
            match self.entry.key {
                Tree::Oak => 1.,
                Tree::Ash => 3. * ground.wet,
                Tree::Yew => 0.,
            }
        }
    }
    const fn tree(key: Tree, name: &'static str, height_m: f64, evergreen: bool) -> TreeFacts {
        TreeFacts {
            entry: Entry::new(key, name),
            height_m,
            evergreen,
        }
    }
    static TREES: Catalogue<TreeFacts> = Catalogue {
        id: "tree",
        name: "Trees",
        about: "Trees of the test wood.",
        items: &[
            tree(Tree::Oak, "Oak", 25., false),
            tree(Tree::Ash, "Ash", 30., false),
            TreeFacts {
                entry: Entry::new(Tree::Yew, "Yew").about("Dark and long-lived."),
                height_m: 15.,
                evergreen: true,
            },
        ],
    };

    #[test]
    fn a_closed_key_finds_its_own_item() {
        assert_eq!(check_closed::<Tree>(), Ok(()));
        assert_eq!(Tree::from_id("ash"), Some(Tree::Ash));
        assert_eq!(Tree::from_id("Ash"), None);
        assert_eq!(Tree::Ash.item().height_m, 30.);
        assert!(Tree::Yew.item().evergreen);
        assert_eq!(Tree::Oak.item().name(), "Oak");
        assert_eq!(TREES.get(&Tree::Yew).map(|t| t.height_m), Some(15.));
        assert_eq!(TREES.keys().collect::<Vec<_>>(), Tree::KEYS);
    }

    #[test]
    fn items_out_of_key_order_or_unnamed_break_the_contract() {
        static SHUFFLED: Catalogue<TreeFacts> = Catalogue {
            id: "shuffled",
            name: "Shuffled",
            about: "",
            items: &[
                tree(Tree::Ash, "Ash", 1., false),
                tree(Tree::Oak, "Oak", 1., false),
            ],
        };
        assert!(SHUFFLED.check().is_err());
        static UNNAMED: Catalogue<TreeFacts> = Catalogue {
            id: "unnamed",
            name: "Unnamed",
            about: "",
            items: &[tree(Tree::Oak, "", 1., false)],
        };
        assert!(UNNAMED.check().is_err());
        assert_eq!(UNNAMED.get(&Tree::Yew).map(|t| t.height_m), None);
    }

    #[test]
    fn text_keyed_items_are_found_by_borrowed_text() {
        #[derive(Serialize, JsonSchema)]
        struct Use {
            #[serde(flatten)]
            entry: Entry<(&'static str, &'static str)>,
        }
        impl CatalogueItem for Use {
            type Key = (&'static str, &'static str);
            fn entry(&self) -> &Entry<Self::Key> {
                &self.entry
            }
        }
        static USES: Catalogue<Use> = Catalogue {
            id: "use",
            name: "Uses",
            about: "",
            items: &[
                Use {
                    entry: Entry::new(("wood", "ash"), "Ash wood"),
                },
                Use {
                    entry: Entry::new(("wood", "oak"), "Oak wood"),
                },
            ],
        };
        assert_eq!(USES.check(), Ok(()));
        let (layer, kind) = (String::from("wood"), String::from("oak"));
        let found = USES.find(|&(l, k)| (l, k).cmp(&(layer.as_str(), kind.as_str())));
        assert_eq!(found.map(CatalogueItem::id), Some("wood:oak".into()));
        assert!(USES.find(|&(l, k)| (l, k).cmp(&("wood", "yew"))).is_none());
    }

    #[test]
    fn odds_share_the_weight_and_leave_out_what_weighs_nothing() {
        let odds = TREES.odds(&Ground { wet: 1. });
        let share = |t: Tree| odds.iter().find(|(i, _)| i.key() == t).map(|(_, s)| *s);
        assert_eq!(share(Tree::Oak), Some(0.25));
        assert_eq!(share(Tree::Ash), Some(0.75));
        assert_eq!(share(Tree::Yew), None);
    }

    #[test]
    fn a_loaded_entry_reads_the_shape_it_serializes_to() {
        let entry: Entry<Tree> =
            serde_json::from_str(r#"{"key": "yew", "name": "Yew \"the dark\""}"#).unwrap();
        assert_eq!(entry, Entry::new(Tree::Yew, "Yew \"the dark\""));
        let json: &'static str = serde_json::to_string(&entry.about("Old.")).unwrap().leak();
        let back: Entry<Tree> = serde_json::from_str(json).unwrap();
        assert_eq!(back.about, "Old.");
    }

    #[test]
    fn items_serialize_with_their_entry_flattened_and_the_key_as_id() {
        let json = serde_json::to_value(&TREES).unwrap();
        assert_eq!(json["id"], "tree");
        assert_eq!(json["items"][2]["key"], "yew");
        assert_eq!(json["items"][2]["about"], "Dark and long-lived.");
        assert_eq!(json["items"][0].get("about"), None);
        assert_eq!(json["items"][1]["height_m"], 30.);
    }
}
