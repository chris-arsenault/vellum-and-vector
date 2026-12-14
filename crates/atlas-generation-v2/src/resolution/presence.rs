//! One lookup for the ground features cover and what they do to the ground around them.
//!
//! A process that wants to know whether ground is warm asks [`Presences::strongest`] for
//! [`EffectMedium::Heat`]; it does not ask the volcanoes. Whatever family emits heat — on this map or
//! reaching in from beyond it — answers, so a new family or a new reader needs no wiring between
//! the two.
use super::{
    container::{Effect, EffectMedium, Subject, SubjectSet},
    family::FamilyKey,
};
use crate::{
    spatial::{contains, intersects, Point},
    store::geometry_bounds,
};
use atlas_map::{
    spatial::{BoundsIndex, SpatialKernel},
    Bounds, Geometry, Id, Position,
};
use serde::{de::DeserializeOwned, Serialize};

/// One individual as every reader sees it, whatever its family: where it is, the ground it
/// covers and its effects.
#[derive(Clone, Debug, PartialEq)]
pub struct Presence {
    pub place_id: Id,
    pub family: FamilyKey,
    pub kind: String,
    pub at: Point,
    /// The ground it covers, once a map has drawn it.
    pub body: Option<Geometry>,
    pub effects: Vec<Effect>,
}

impl Presence {
    fn of<D>(family: FamilyKey, subject: Subject<D>) -> Self {
        Self {
            place_id: subject.place_id,
            family,
            kind: subject.kind,
            at: subject.roles.locus.map_or([0., 0.], |locus| locus.point),
            body: subject.roles.body.map(|body| body.geometry),
            effects: subject.roles.effects,
        }
    }
}

impl<D> SubjectSet<D>
where
    D: Clone + Serialize + DeserializeOwned + Send + Sync + 'static,
{
    /// The set's established occurrences as the shared lookup holds them. Aggregate
    /// distributions cover no specific body and emit no localized effects, so they are excluded.
    pub fn presences(&self, family: FamilyKey) -> Result<Vec<Presence>, String> {
        Ok(self
            .all()?
            .into_iter()
            .filter(|subject| !subject.is_distribution())
            .map(|subject| Presence::of(family, subject))
            .collect())
    }
}

/// The individuals of every family a process can see, indexed by the ground their bodies cover
/// and the ground their effects reach.
#[derive(Default)]
pub struct Presences {
    items: Vec<Presence>,
    bodies: BoundsIndex,
    /// The item each indexed body belongs to.
    body_of: Vec<usize>,
    effects: BoundsIndex,
    /// The item and the effect of it that each indexed effect is.
    effect_of: Vec<(usize, usize)>,
}

impl Presences {
    /// The lookup over these individuals, as [`SubjectSet::presences`] gives them for each
    /// family's set.
    pub fn gather(families: impl IntoIterator<Item = Vec<Presence>>) -> Self {
        let mut held = Self::default();
        for presence in families.into_iter().flatten() {
            let at = held.items.len();
            if let Some(body) = &presence.body {
                held.bodies.push(geometry_bounds(body));
                held.body_of.push(at);
            }
            for (n, effect) in presence.effects.iter().enumerate() {
                held.effects.push(effect.capture_bounds());
                held.effect_of.push((at, n));
            }
            held.items.push(presence);
        }
        held
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Every individual held.
    pub fn iter(&self) -> impl Iterator<Item = &Presence> {
        self.items.iter()
    }

    /// The strongest effect carried by `medium` at `p`: the feature it comes from and its
    /// strength there. An effect with an outline of its own is felt only inside it.
    pub fn strongest(
        &self,
        kernel: &dyn SpatialKernel,
        medium: EffectMedium,
        p: Point,
    ) -> Result<Option<(Id, f64)>, String> {
        let mut best: Option<(Id, f64)> = None;
        for hit in self.effects.query(Bounds(p[0], p[1], p[0], p[1])) {
            let (item, n) = self.effect_of[hit];
            let effect = &self.items[item].effects[n];
            if effect.medium != medium {
                continue;
            }
            let strength = effect.strength_by_distance(p);
            if strength <= 0. || best.is_some_and(|(_, held)| strength <= held) {
                continue;
            }
            if let Some(outline) = &effect.footprint {
                if !covers(kernel, outline, p)? {
                    continue;
                }
            }
            best = Some((self.items[item].place_id, strength));
        }
        Ok(best)
    }

    /// The features whose effect carried by `medium` reaches into `bounds`, each with that
    /// effect: a map's own features and those beyond its edge alike.
    pub fn reaching(
        &self,
        medium: EffectMedium,
        bounds: Bounds,
    ) -> impl Iterator<Item = (&Presence, &Effect)> {
        self.effects
            .query(bounds)
            .into_iter()
            .filter_map(move |hit| {
                let (item, n) = self.effect_of[hit];
                let effect = &self.items[item].effects[n];
                (effect.medium == medium && intersects(effect.capture_bounds(), bounds))
                    .then_some((&self.items[item], effect))
            })
    }

    /// The features whose bodies cover `p`.
    pub fn occupying(
        &self,
        kernel: &dyn SpatialKernel,
        p: Point,
    ) -> Result<Vec<&Presence>, String> {
        let mut found = Vec::new();
        for hit in self.bodies.query(Bounds(p[0], p[1], p[0], p[1])) {
            let presence = &self.items[self.body_of[hit]];
            let Some(body) = &presence.body else { continue };
            if contains(geometry_bounds(body), p) && covers(kernel, body, p)? {
                found.push(presence);
            }
        }
        Ok(found)
    }

    /// The features with a body touching `bounds`, each with that body.
    pub fn bodies(&self, bounds: Bounds) -> impl Iterator<Item = (&Presence, &Geometry)> {
        self.bodies
            .query(bounds)
            .into_iter()
            .filter_map(move |hit| {
                let presence = &self.items[self.body_of[hit]];
                presence.body.as_ref().map(|body| (presence, body))
            })
    }
}

fn covers(kernel: &dyn SpatialKernel, ground: &Geometry, p: Point) -> Result<bool, String> {
    Ok(kernel
        .covers_points(ground, &[Position::XY(p)])?
        .first()
        .copied()
        .unwrap_or(false))
}
