//! The contract every resource and hazard forms by, and the driver that runs them. A
//! formation names where it can arise (its settings, each a place an earlier process
//! made), how rich it comes to be there, the ground it holds by the form its cause gives
//! it, and what it records. Adding a kind is one formation, with its facts in the
//! catalogues of `atlas-materials`.
use super::*;

/// Where a formation can arise: the earlier feature that is its cause, the ground it
/// may hold, the line it runs along where it has one, the point at its heart, its
/// breadth in metres, and the geological setting it is, where it is one.
#[derive(Clone, Debug)]
pub(super) struct Site {
    pub cause: Id,
    pub ground: Geometry,
    pub line: Option<Geometry>,
    pub at: Point,
    pub size_m: f64,
    /// The cause's own strength where it has one — a district's grade, a craft's
    /// strength — else one.
    pub strength: f64,
    /// The width of the line it runs along, where it has one.
    pub width_m: f64,
    pub setting: Option<Setting>,
    /// What the formation drew for it: the commodity it carries, where it carries one.
    pub commodity: Option<Commodity>,
}
/// What a formation records on the ground it formed.
pub(super) struct Record {
    pub kind: ResourceKind,
    pub source: Id,
    pub grade: f64,
    pub commodity: Option<Commodity>,
    pub species: Option<Id>,
    pub drawn: bool,
}
pub(super) trait Formation {
    /// The places on this map it can arise.
    fn settings(&self, w: &Formations<'_>) -> Result<Vec<Site>, String>;
    /// How rich it comes to be at `site`, nought where it comes to nothing; it may fix
    /// what the site carries.
    fn richness(&self, w: &Formations<'_>, site: &mut Site) -> f64;
    /// The ground it holds at `site`, by the form its cause gives it.
    fn shape(
        &self,
        w: &Formations<'_>,
        site: &Site,
        richness: f64,
    ) -> Result<Option<Geometry>, String>;
    /// What it records there.
    fn record(&self, w: &Formations<'_>, site: &Site, richness: f64) -> Record;
}
impl Formations<'_> {
    /// Runs `f` over every setting it names: draws its richness, shapes it, and keeps
    /// what it records on the ground it holds within the map.
    pub(super) fn run(&mut self, f: &dyn Formation) -> Result<(), String> {
        for mut site in f.settings(self)? {
            let richness = f.richness(self, &mut site);
            if richness <= 0. {
                continue;
            }
            let Some(g) = f.shape(self, &site, richness)? else {
                continue;
            };
            let Some(geometry) = self.clip(&g)? else {
                continue;
            };
            let r = f.record(self, &site, richness);
            let before = self.found.len();
            self.keep(Offer {
                kind: r.kind,
                source: r.source,
                geometry,
                grade: r.grade,
                commodity: r.commodity,
                species: r.species,
                drawn: r.drawn,
            });
            // The setting that made it is recorded on what it made.
            if self.found.len() > before {
                if let Some(kept) = self.found.last_mut() {
                    kept.setting = site.setting;
                }
            }
        }
        Ok(())
    }
    /// The noise that moves a formation's edge, on this map's terrain readings.
    pub(super) fn edge(&self, purpose: &'static str) -> crate::forming::Edge<'static> {
        crate::forming::Edge::of_map(self.seed, purpose, self.d.fidelity())
    }
    /// A long-tailed richness for `cause`'s system, scaled by the abundance control, and
    /// nought where it falls below what the diversity control keeps: most settings come
    /// to nothing, a few to much.
    pub(super) fn fertility(&self, cause: Id, kind: ResourceKind) -> f64 {
        let draw = self.draw(cause, kind);
        let f = draw.long_tail([0., 1.], 2.) * (FERTILITY[0] + self.c.abundance);
        if f < FERTILITY[1] - FERTILITY[2] * self.c.diversity {
            0.
        } else {
            f
        }
    }
}
/// A system's richness is its long-tailed draw times the first plus the abundance
/// control; it comes to something from the second less the third times the diversity
/// control.
const FERTILITY: [f64; 3] = [0.3, 1.2, 0.5];
