//! Notables: the individuals of a map, across every domain
//! ([ADR 0022](../../../docs/adr/0022-prominence-everyday-rare-and-individuals.md)). The
//! processes that make discrete things state them as instances with a salience; an
//! instance becomes an individual where it stands out from its kind around it, at the
//! map's scale. A refined map keeps its parent's individuals that it holds and adds
//! those its own scale reveals. Authors raise an instance to an individual or lower one.
use crate::prominence::{standing_out, Instance};
use crate::stage::ProcessFeature;
use atlas_map::{Geometry, Id, Position};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::collections::BTreeSet;

/// One individual: a named identity raised from its instance.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Individual {
    pub id: Id,
    pub instance: Instance,
    /// Raised by an author rather than by standing out.
    pub pinned: bool,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotableControls {
    /// Instances an author makes individuals.
    pub raise: Vec<Id>,
    /// Instances an author keeps from being individuals.
    pub lower: Vec<Id>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Notables {
    pub individuals: Vec<Individual>,
}
impl Notables {
    /// Each individual describes its instance; publication shows it on that record.
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.individuals
            .iter()
            .map(|n| ProcessFeature {
                id: n.id,
                layer: "notables",
                kind: "individual".into(),
                geometry: Geometry::Point {
                    coordinates: Position::XY(n.instance.at),
                },
                attributes: json!({
                    "instance": n.instance.id,
                    "layer": n.instance.layer,
                    "kind": n.instance.kind,
                    "salience": n.instance.salience,
                    "pinned": n.pinned,
                }),
                subject: Default::default(),
            })
            .collect()
    }
    /// The individuals among `instances` at `scale` of each kind's reach.
    pub fn generate(
        instances: &[Instance],
        scale: f64,
        c: &NotableControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let lowered: BTreeSet<Id> = c.lower.iter().copied().collect();
        let mut taken: BTreeSet<Id> = BTreeSet::new();
        let mut individuals = vec![];
        let mut raise = |i: &Instance, pinned: bool, out: &mut Vec<Individual>| {
            if lowered.contains(&i.id) || !taken.insert(i.id) {
                return;
            }
            out.push(Individual {
                id: Id::v5(i.id, b"individual"),
                instance: i.clone(),
                pinned,
            });
        };
        for id in &c.raise {
            let Some(i) = instances.iter().find(|i| i.id == *id) else {
                return Err("A raised individual needs a thing of this map to raise".into());
            };
            raise(i, true, &mut individuals);
        }
        // A refined map keeps the individuals of its parent that it holds.
        for kept in parent.into_iter().flat_map(|p| &p.individuals) {
            if let Some(i) = instances.iter().find(|i| i.id == kept.instance.id) {
                raise(i, kept.pinned, &mut individuals);
            }
        }
        for i in standing_out(instances, scale) {
            raise(i, false, &mut individuals);
        }
        Ok(Self { individuals })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn peak(n: u8, x: f64, height: f64) -> Instance {
        Instance {
            id: Id::v5(Id::NIL, &[n]),
            layer: "geology".into(),
            kind: "summit".into(),
            class: None,
            at: [x, 0.],
            salience: height,
        }
    }
    /// The one mountain far above its neighbours is an individual; a refined map that
    /// holds it keeps it though at its own scale it would not stand out; an author can
    /// raise another and lower one.
    #[test]
    fn individuals_stand_out_and_last_through_refinement() {
        let world = [
            peak(1, 0., 5_900.),
            peak(2, 50_000., 3_800.),
            peak(3, 90_000., 4_200.),
        ];
        let w = Notables::generate(&world, 1., &NotableControls::default(), None).unwrap();
        let ids = |n: &Notables| {
            n.individuals
                .iter()
                .map(|i| i.instance.id)
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&w), [world[0].id]);
        // The region holds the great mountain and one neighbour beside a new higher rival.
        let region = [
            peak(1, 0., 5_900.),
            peak(3, 90_000., 4_200.),
            peak(9, 1_000., 6_000.),
        ];
        let r = Notables::generate(&region, 0.25, &NotableControls::default(), Some(&w)).unwrap();
        assert!(ids(&r).contains(&world[0].id));
        let c = NotableControls {
            raise: vec![world[1].id],
            lower: vec![world[0].id],
        };
        let authored = Notables::generate(&world, 1., &c, None).unwrap();
        assert_eq!(ids(&authored), [world[1].id]);
        assert!(authored.individuals[0].pinned);
    }
}
