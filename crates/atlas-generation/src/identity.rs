//! Identities. Every record a map's generation makes is named by a hash of what it is, in
//! a namespace that is itself a hash of known things: a world's seed, and for a refined map
//! its parent's lineage and what was selected on it. Draws keyed on a record, and anything
//! ordered by identity, then repeat whenever the same map is generated again. A map's
//! storage identity is made at random and names nothing generation makes.
use atlas_map::Id;
use serde::{Deserialize, Serialize};

/// The identity of the record `key` of `kind` in a world: a version 5 identity in the world's
/// namespace over the kind and key bytes, so the same kind and key always name one record.
pub fn semantic_id(world: Id, kind: &str, key: &str) -> Id {
    let mut name = Vec::with_capacity(kind.len() + 1 + key.len());
    name.extend_from_slice(kind.as_bytes());
    // Kinds never contain a nul, so the boundary between kind and key is unambiguous.
    name.push(0);
    name.extend_from_slice(key.as_bytes());
    Id::v5(world, &name)
}

/// The namespaces a map's generation names its records in: its world's, and its own.
/// Neither is the identity the map is stored under. A world's lineage comes from its seed
/// and a refined map's from its parent's lineage and its selection, so the same map
/// generated twice names every record alike, draws alike and orders alike.
// owner-direction(2026-11-28): all randoms are deterministic random using known seeds and hashes, so nothing needs pinning; this is corrected at the fundamental level
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Lineage {
    pub world: Id,
    pub area: Id,
}
impl Lineage {
    /// A new world's lineage: its seed names it.
    pub fn of_world(seed: i32) -> Self {
        let world = Id::v5(
            Id::from_name("vellum and vector world of seed"),
            &seed.to_be_bytes(),
        );
        Self {
            world,
            area: Self::root(world),
        }
    }
    /// A world's own map in the lineage `world`.
    pub fn root(world: Id) -> Id {
        Id::v5(world, b"the world's own map")
    }
    /// The lineage of a map refined from this one: `selection` tells what was selected on
    /// the parent, so the same selection of the same parent is always the same map.
    pub fn refined(self, selection: &[u8]) -> Self {
        Self {
            world: self.world,
            area: Id::v5(self.area, selection),
        }
    }
    /// The identity of the record `key` that this map's world or regional generation
    /// makes: the origin and area are fixed-width, so they and the key never run into
    /// each other.
    pub fn record(self, regional: bool, key: &str) -> Id {
        let mut name = Vec::with_capacity(17 + key.len());
        name.push(u8::from(regional));
        name.extend_from_slice(&self.area.to_bytes());
        name.extend_from_slice(key.as_bytes());
        Id::v5(self.world, &name)
    }
    /// The identity of the record `key` of `kind` that belongs to the world, whichever
    /// of its maps makes it.
    pub fn of_world_kind(self, kind: &str, key: &str) -> Id {
        semantic_id(self.world, kind, key)
    }
    /// The identity of the record `key` of `kind` that is this map's own.
    pub fn own(self, kind: &str, key: &str) -> Id {
        semantic_id(self.area, kind, key)
    }
    /// The identity of a thing this map's generation makes for `purpose`, told apart by
    /// the bytes of `name`: a junction at a point, a node of a network.
    pub fn made(self, purpose: &[u8], name: &[u8]) -> Id {
        Id::v5(Id::v5(self.area, purpose), name)
    }
    /// As [`Self::made`], for a thing that belongs to the world.
    pub fn made_of_world(self, purpose: &[u8], name: &[u8]) -> Id {
        Id::v5(Id::v5(self.world, purpose), name)
    }
    /// The identity a captured record takes on this map: its kind and what it was on the
    /// map it was captured from, each fixed-width.
    pub fn captured(self, kind: &str, key: &[u8]) -> Id {
        let mut name = self.area.to_bytes().to_vec();
        name.extend_from_slice(kind.as_bytes());
        name.push(0);
        name.extend_from_slice(key);
        Id::v5(self.world, &name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_semantic_identity_depends_on_world_kind_and_key() {
        let world = Id::from_name("world");
        let id = semantic_id(world, "landmark", "a:1");
        assert_eq!(id, semantic_id(world, "landmark", "a:1"));
        assert_ne!(id, semantic_id(world, "landmark", "a:2"));
        assert_ne!(id, semantic_id(world, "landmar", "ka:1"));
        assert_ne!(id, semantic_id(Id::from_name("other"), "landmark", "a:1"));
    }

    #[test]
    fn a_lineage_is_told_by_the_seed_and_the_selections_and_nothing_else() {
        // In: two worlds of one seed and one of another; the same selection made twice
        // on the first, and a different one.
        // Out: the same seed is the same lineage and the same selection of it the same
        // map, so their records are named alike; another seed or another selection is
        // another map with other names.
        let world = Lineage::of_world(42);
        let city = world.refined(b"the city of Mitsu");
        let other = world.refined(b"the city of Vila");
        // A district of the city is told by the city's lineage, not only its own name.
        let district = city.refined(b"the first district");
        let same = [
            world == Lineage::of_world(42),
            city == world.refined(b"the city of Mitsu"),
            city.world == world.world,
            city.record(true, "lake:1")
                == world.refined(b"the city of Mitsu").record(true, "lake:1"),
        ];
        let differ = [
            world != Lineage::of_world(43),
            world.world != world.area,
            city.area != other.area,
            city.area != world.area,
            district != other.refined(b"the first district"),
        ];
        assert_eq!((same, differ), ([true; 4], [true; 5]));
    }

    #[test]
    fn each_kind_of_name_in_a_lineage_is_its_own() {
        // In: one map's lineage and its world's.
        // Out: a record of the map, of the world, a thing made for a purpose and a
        // captured record are each named apart, so none is taken for another.
        let world = Lineage::of_world(42);
        let city = world.refined(b"the city of Mitsu");
        let differ = [
            city.record(true, "lake:1") != world.record(true, "lake:1"),
            city.record(true, "lake:1") != city.record(false, "lake:1"),
            city.own("regional", "a") != city.of_world_kind("regional", "a"),
            city.made(b"node", b"a") != city.made_of_world(b"node", b"a"),
            city.captured("feature", b"a") != city.captured("node", b"a"),
        ];
        assert_eq!(differ, [true; 5]);
    }

    #[test]
    fn a_map_stored_before_lineages_keeps_the_names_it_gave() {
        // In: a map whose lineage is the identities it was stored under.
        // Out: its records are named as they always were, so regenerating it finds them.
        let (world, area) = (Id::from_name("stored world"), Id::from_name("stored area"));
        let stored = Lineage { world, area };
        let mut name = vec![1];
        name.extend_from_slice(&area.to_bytes());
        name.extend_from_slice(b"lake:1");
        assert_eq!(stored.record(true, "lake:1"), Id::v5(world, &name));
        assert_eq!(
            stored.own("generated", "k"),
            semantic_id(area, "generated", "k")
        );
    }
}
