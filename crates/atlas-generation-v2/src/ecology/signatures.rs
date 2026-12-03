//! Signature species: the living things a distinctive landscape holds and nowhere else
//! does. Land standing apart across wide water, ground a craft has made its own, fungal
//! and salt country, heights above the land around them, the heart of a great desert
//! and a great wetland each grow several, across the kingdoms, in number by their size.
//! Each grows out of its place: it bears the mark of its ground and leans further from
//! the ordinary than the world's staples, and each carries something a game can turn
//! on, a danger, a value or a spectacle.
use super::lineages::{Kind, Pool};
use super::species::*;
use super::*;

/// Square kilometres a landscape needs to hold living things of its own, by its kind.
fn least_km2(kind: Distinct) -> f64 {
    match kind {
        Distinct::Island => 0.,
        Distinct::Crafted | Distinct::Fungal | Distinct::Salt => 2_000.,
        Distinct::Heights => 3_000.,
        Distinct::Wetland => 20_000.,
        Distinct::Desert => 40_000.,
    }
}
/// The largest land that holds signatures as an island; larger land apart grows whole
/// lineages of its own.
const ISLAND_KM2: f64 = 250_000.;
/// Metres of open water around land that stands apart.
const APART_M: f64 = 150_000.;
/// Metres above the sea that make heights.
const HEIGHTS_M: f64 = 2_200.;
/// Square kilometres of landscape for each signature it holds, before the diversity
/// control: the number grows with the square root of its size.
const KM2_PER_SIGNATURE: f64 = 4_000.;

/// A distinctive landscape.
struct Place {
    kind: Distinct,
    cells: Vec<usize>,
}
impl Pool<'_, '_> {
    /// Found the signature species of every distinctive landscape, leaving out those a
    /// parent map already gave signatures of their kind: `held` marks each station with
    /// the kinds of landscape whose signatures it holds, a bit for each.
    pub fn signatures(&mut self, held: &[u8]) {
        for place in self.distinct() {
            let bit = 1u8 << place.kind as u8;
            if place
                .cells
                .iter()
                .any(|&i| held.get(i).is_some_and(|h| h & bit != 0))
            {
                continue;
            }
            self.signify(&place);
        }
    }
    /// The share of a world's least landscape that holds signatures on a map of this
    /// detail: a refined map finds landscapes too small for its parent to see.
    fn scale(&self) -> f64 {
        match self.d.detail {
            Detail::World => 1.,
            Detail::Region => 0.1,
            _ => 0.01,
        }
    }
    fn km2(&self) -> f64 {
        (self.s.land.spacing() / 1_000.).powi(2)
    }
    /// The distinctive landscapes of the map.
    fn distinct(&self) -> Vec<Place> {
        let land = self.s.land;
        let km2 = self.km2();
        let mut places = vec![];
        // Whether land stands apart is a question of the whole world; a refined map
        // does not see the land beyond its frame.
        let world = self.d.detail == Detail::World;
        for (a, arena) in self.arenas.iter().enumerate().filter(|_| world) {
            let a = a as u16;
            let mut near = self.links.iter().filter(|l| l.a == a || l.b == a);
            let apart = near.all(|l| !l.rift && l.water_m >= APART_M);
            let area = arena.stations as f64 * km2;
            if arena.kind != ArenaKind::Land || !apart || area > ISLAND_KM2 {
                continue;
            }
            let cells: Vec<usize> = (0..land.len())
                .filter(|&i| self.arena[i] == a + 1 && self.habitat[i].is_some())
                .collect();
            if !cells.is_empty() {
                places.push(Place {
                    kind: Distinct::Island,
                    cells,
                });
            }
        }
        let labels: Vec<u8> = (0..land.len()).map(|i| self.label(i)).collect();
        for (label, cells) in self.s.m.groups(&labels) {
            let kind = match label {
                1 => Distinct::Fungal,
                2 => Distinct::Salt,
                3 => Distinct::Heights,
                4 => Distinct::Desert,
                5 => Distinct::Wetland,
                _ => Distinct::Crafted,
            };
            if cells.len() as f64 * km2 >= (least_km2(kind) * self.scale()).max(km2) {
                places.push(Place { kind, cells });
            }
        }
        places
    }
    /// The kind of distinctive landscape station `i` belongs to: one label for each, and
    /// one for each craft's ground.
    fn label(&self, i: usize) -> u8 {
        let land = self.s.land;
        let Some(h) = self.habitat[i].filter(|_| land.land(i)) else {
            return 0;
        };
        if medium(h).is_some() {
            return 10 + h as u8;
        }
        match Family::of(h) {
            Family::Fungal => 1,
            Family::Saline => 2,
            _ if f64::from(land.height[i]) >= HEIGHTS_M => 3,
            _ if h == Habitat::Desert => 4,
            Family::Wet => 5,
            _ => 0,
        }
    }
    /// The signature species of one landscape, the kingdoms taking turns.
    fn signify(&mut self, place: &Place) {
        let first = *place.cells.iter().min().unwrap();
        let landscape = self.d.id("distinct landscape", first);
        let draw = Chance::for_seed(self.seed, "signature species").about(&landscape.to_bytes());
        let area = place.cells.len() as f64 * self.km2();
        let n = ((area / KM2_PER_SIGNATURE).sqrt() * (0.6 + 0.8 * self.c.diversity))
            .round()
            .clamp(2., 8.) as usize;
        let habitat = self.common_habitat(&place.cells);
        let family = Family::of(habitat);
        let arena = self.arena[first].saturating_sub(1);
        let style = self.arenas[arena as usize].style;
        let mut kinds: Vec<Kind> = vec![];
        for &i in &place.cells {
            if let Some(h) = self.habitat[i] {
                for k in roles(Family::of(h), &style) {
                    if !kinds.contains(&k) {
                        kinds.push(k);
                    }
                }
            }
        }
        // Drawn in an order of their own, then taken a kingdom at a time.
        let mut order: Vec<(f64, Kind)> = kinds
            .into_iter()
            .enumerate()
            .map(|(j, k)| (draw.unit([j as f64, 0.]), k))
            .collect();
        order.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut left: Vec<Kind> = order.into_iter().map(|(_, k)| k).collect();
        let turns = [
            Kingdom::Animal,
            Kingdom::Plant,
            Kingdom::Fungus,
            Kingdom::Animal,
            Kingdom::Microbe,
            Kingdom::Plant,
        ];
        for j in 0..n {
            if left.is_empty() {
                break;
            }
            let want = turns[j % turns.len()];
            let at = left.iter().position(|k| k.0 == want).unwrap_or(0);
            let kind = left.remove(at);
            let id = Id::v5(landscape, format!("signature {kind:?} {j}").as_bytes());
            let striking = Style {
                exaggeration: style.exaggeration.max(0.75),
                luminous: style.luminous.max(0.4),
                ..style
            };
            let choose = Choices {
                draw: Chance::for_seed(self.seed, "species").about(&id.to_bytes()),
                niche: Niche {
                    habitat,
                    kingdom: kind.0,
                    role: kind.1,
                    form: kind.2,
                },
                style: striking,
            };
            let t = self.typical(&place.cells);
            let mut traits = choose.traits(&t, &[]);
            if let Some((mark, _)) = medium(habitat) {
                if !traits.contains(&mark) {
                    traits.push(mark);
                }
            }
            let hooks: Vec<Trait> = hooks(place.kind, habitat)
                .into_iter()
                .filter(|&h| bears(h, kind))
                .collect();
            if !hooks.is_empty() && !traits.iter().any(|t| hooks.contains(t)) {
                let pick = (choose.draw.unit([20., 0.]) * hooks.len() as f64) as usize;
                traits.push(hooks[pick % hooks.len()]);
            }
            traits.sort();
            traits.dedup();
            let point = self.s.point(t.station);
            let word = descriptor(kind.0, kind.2, kind.1);
            let species = Id::v5(id, b"species");
            self.taxa.push(Taxon {
                id,
                parent: None,
                rank: Rank::Lineage,
                kingdom: kind.0,
                epithet: Epithet::Speech,
                descriptor: word.into(),
                origin: point,
                voice: None,
            });
            self.taxa.push(Taxon {
                id: species,
                parent: Some(id),
                rank: Rank::Species,
                kingdom: kind.0,
                epithet: Epithet::Ground(family),
                descriptor: word.into(),
                origin: point,
                voice: None,
            });
            let grouping = choose.grouping();
            let base = Species {
                id: species,
                lineage: id,
                band: None,
                kingdom: kind.0,
                role: kind.1,
                form: kind.2,
                leaf: choose.leaf(&t),
                dispersal: choose.dispersal(),
                grouping,
                season: choose.season(grouping, &t),
                size_m: choose.size(&traits),
                tolerance: choose.tolerance(&t, &traits),
                traits,
                families: {
                    let mut f: Vec<Family> = place
                        .cells
                        .iter()
                        .filter_map(|&i| self.habitat[i].map(Family::of))
                        .collect();
                    f.sort();
                    f.dedup();
                    f
                },
                arenas: vec![],
                abundance: 0.5,
                counted: None,
                origin: point,
                voice: None,
                pinned: false,
            };
            self.place(base, &place.cells, true);
            self.signatures.push(Signature {
                lineage: id,
                place: place.kind,
                landscape,
                at: point,
            });
        }
    }
}
/// The traits that give a landscape's signatures something to turn on: danger, value
/// or spectacle, in keeping with the place.
fn hooks(kind: Distinct, h: Habitat) -> Vec<Trait> {
    use Trait::*;
    let mut out = match kind {
        Distinct::Island => vec![Giant, Luminous, Edible, Venomous, Healing],
        Distinct::Crafted => vec![Luminous, Toxic, Medicinal],
        Distinct::Fungal => vec![SporeCloud, Luminous, Edible, Toxic],
        Distinct::Salt => vec![MineralAccumulating, Armoured, Medicinal, Luminous],
        Distinct::Heights => vec![Giant, Medicinal, Armoured, Healing],
        Distinct::Desert => vec![Venomous, Armoured, Fogdrinker, Edible],
        Distinct::Wetland => vec![Toxic, Luminous, Venomous, Edible],
    };
    if let Some((mark, _)) = medium(h) {
        out.push(mark);
    }
    out
}
/// Whether a living thing of `kind` can bear trait `t`.
fn bears(t: Trait, kind: Kind) -> bool {
    use Trait::*;
    let (kingdom, _, form) = kind;
    match t {
        Venomous | Armoured | Healing => kingdom == Kingdom::Animal,
        Edible | Medicinal | Toxic => matches!(kingdom, Kingdom::Plant | Kingdom::Fungus),
        SporeCloud => kingdom == Kingdom::Fungus,
        MineralAccumulating => kingdom != Kingdom::Animal,
        Giant => {
            kingdom != Kingdom::Microbe && !matches!(form, Form::Mat | Form::Crust | Form::Network)
        }
        _ => true,
    }
}
