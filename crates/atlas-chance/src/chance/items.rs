//! Drawing catalogue items by their weights ([ADR 0027](../../../../docs/adr/0027-catalogue-contract.md)).
//!
//! Each item weighs itself for the inputs it is drawn against ([`Weighed`]) and draws for
//! itself under its own id, so adding, removing or reordering a catalogue's items never
//! changes another item's draw. Items are ordered by [`order`] of their weight and draw:
//! the first is taken in proportion to its weight, and each next in proportion to its
//! weight among those left. Taking one item takes the first of that order.
use super::{order, Chance, Key};
use atlas_catalogue::{Catalogue, Weighed};

impl Chance {
    /// One item of `catalogue`, taken in proportion to its weight for `inputs`; none
    /// where nothing weighs above nought. `key` names the thing the item is drawn for.
    pub fn item<I: Weighed<In>, In: ?Sized>(
        self,
        catalogue: &Catalogue<I>,
        key: Key,
        inputs: &In,
    ) -> Option<&'static I> {
        super::best(self.scored(catalogue, key, inputs), |(score, _)| *score).map(|(_, i)| i)
    }
    /// Up to `count` different items of `catalogue`: the first in proportion to its
    /// weight for `inputs`, and each next in proportion to its weight among those left.
    pub fn items<I: Weighed<In>, In: ?Sized>(
        self,
        catalogue: &Catalogue<I>,
        key: Key,
        inputs: &In,
        count: usize,
    ) -> Vec<&'static I> {
        let mut all = self.item_order(catalogue, key, inputs);
        all.truncate(count);
        all
    }
    /// Every item of `catalogue` that weighs anything for `inputs`, in the order a draw
    /// takes them: for a rule that tries items in turn until one fits.
    pub fn item_order<I: Weighed<In>, In: ?Sized>(
        self,
        catalogue: &Catalogue<I>,
        key: Key,
        inputs: &In,
    ) -> Vec<&'static I> {
        let mut scored: Vec<_> = self.scored(catalogue, key, inputs).collect();
        // hpc-exempt: a catalogue's few items ranked once by their draws, the first of
        // equals first.
        scored.sort_by(|a, b| b.0.total_cmp(&a.0));
        scored.into_iter().map(|(_, item)| item).collect()
    }
    /// Each item that weighs above nought, with the order its weight and own draw give it.
    fn scored<'c, I: Weighed<In>, In: ?Sized>(
        self,
        catalogue: &'c Catalogue<I>,
        key: Key,
        inputs: &'c In,
    ) -> impl Iterator<Item = (f64, &'static I)> + 'c {
        catalogue.iter().filter_map(move |item| {
            let weight = item.weight(inputs);
            (weight.is_finite() && weight > 0.).then(|| {
                let draw = self.about(item.id().as_bytes()).unit(key);
                (order(weight, draw), item)
            })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use atlas_catalogue::{CatalogueItem, Entry, Weighed};
    use serde::Serialize;

    #[derive(
        Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, schemars::JsonSchema,
    )]
    #[serde(rename_all = "camelCase")]
    enum Tree {
        Oak,
        Ash,
        Yew,
        Elm,
    }
    #[derive(Serialize, schemars::JsonSchema)]
    struct TreeFacts {
        #[serde(flatten)]
        entry: Entry<Tree>,
        weight: f64,
    }
    impl CatalogueItem for TreeFacts {
        type Key = Tree;
        fn entry(&self) -> &Entry<Tree> {
            &self.entry
        }
    }
    /// How much each tree weighs is its own weight, unless the wood bars it.
    struct Wood {
        barred: Option<Tree>,
    }
    impl Weighed<Wood> for TreeFacts {
        fn weight(&self, wood: &Wood) -> f64 {
            if wood.barred == Some(self.entry.key) {
                0.
            } else {
                self.weight
            }
        }
    }
    const fn tree(key: Tree, weight: f64) -> TreeFacts {
        TreeFacts {
            entry: Entry::new(key, "tree"),
            weight,
        }
    }
    static WOOD: Catalogue<TreeFacts> = Catalogue {
        id: "tree",
        name: "Trees",
        about: "",
        items: &[
            tree(Tree::Oak, 1.),
            tree(Tree::Ash, 3.),
            tree(Tree::Yew, 0.),
            tree(Tree::Elm, 6.),
        ],
    };
    static FEWER: Catalogue<TreeFacts> = Catalogue {
        id: "tree",
        name: "Trees",
        about: "",
        items: &[tree(Tree::Oak, 1.), tree(Tree::Ash, 3.)],
    };
    const OPEN: Wood = Wood { barred: None };

    #[test]
    fn items_are_drawn_in_proportion_to_their_weight_and_nothing_weighs_nought() {
        let chance = Chance::named(5, "test trees");
        let mut taken = [0usize; 4];
        for n in 0..20_000 {
            let tree = chance.item(&WOOD, [f64::from(n), 0.], &OPEN).unwrap();
            taken[tree.entry.key as usize] += 1;
        }
        let share = |t: Tree| taken[t as usize] as f64 / 20_000.;
        assert!((share(Tree::Oak) - 0.1).abs() < 0.015, "{taken:?}");
        assert!((share(Tree::Ash) - 0.3).abs() < 0.02, "{taken:?}");
        assert!((share(Tree::Elm) - 0.6).abs() < 0.02, "{taken:?}");
        assert_eq!(taken[Tree::Yew as usize], 0);
        let barred = Wood {
            barred: Some(Tree::Elm),
        };
        assert!((0..500).all(|n| {
            chance
                .item(&WOOD, [f64::from(n), 1.], &barred)
                .unwrap()
                .entry
                .key
                != Tree::Elm
        }));
    }

    #[test]
    fn several_items_never_repeat_and_the_first_is_the_single_draw() {
        let chance = Chance::named(9, "test trees");
        for n in 0..500 {
            let key = [f64::from(n), 2.];
            let three = chance.items(&WOOD, key, &OPEN, 3);
            assert_eq!(three.len(), 3);
            assert!(three[0].entry.key != three[1].entry.key);
            assert!(three[1].entry.key != three[2].entry.key);
            assert!(three[0].entry.key != three[2].entry.key);
            let one = chance.item(&WOOD, key, &OPEN).unwrap();
            assert_eq!(three[0].entry.key, one.entry.key);
            // Yew weighs nothing, so at most three ever come.
            assert_eq!(chance.items(&WOOD, key, &OPEN, 9).len(), 3);
        }
    }

    #[test]
    fn adding_items_never_reorders_the_others() {
        let chance = Chance::named(3, "test trees");
        for n in 0..500 {
            let key = [f64::from(n), 3.];
            let few: Vec<Tree> = chance
                .item_order(&FEWER, key, &OPEN)
                .iter()
                .map(|t| t.entry.key)
                .collect();
            let many: Vec<Tree> = chance
                .item_order(&WOOD, key, &OPEN)
                .iter()
                .map(|t| t.entry.key)
                .filter(|t| few.contains(t))
                .collect();
            assert_eq!(few, many);
        }
    }

    #[test]
    fn nothing_is_drawn_where_nothing_weighs() {
        static BARE: Catalogue<TreeFacts> = Catalogue {
            id: "tree",
            name: "Trees",
            about: "",
            items: &[tree(Tree::Yew, 0.)],
        };
        let chance = Chance::named(1, "test trees");
        assert!(chance.item(&BARE, [0., 0.], &OPEN).is_none());
        assert!(chance.items(&BARE, [0., 0.], &OPEN, 2).is_empty());
    }
}
