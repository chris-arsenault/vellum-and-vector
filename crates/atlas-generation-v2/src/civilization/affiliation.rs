use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Affiliation {
    Culture,
    Language,
    Faith,
}
impl Affiliation {
    pub const ALL: [Self; 3] = [Self::Culture, Self::Language, Self::Faith];
    /// Position among the affiliations, which indexes their per-kind settings.
    fn index(self) -> usize {
        self as usize
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Identity {
    pub id: Id,
    pub family: Id,
    pub seat: Id,
    pub center: Point,
    pub kind: Affiliation,
    pub name: Option<String>,
    pub extent: Geometry,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Community {
    pub settlement: Id,
    pub center: Point,
    pub affiliation: Affiliation,
    pub members: Vec<(Id, f64)>,
    pub secondary_languages: Vec<Id>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Cultures {
    pub identities: Vec<Identity>,
    pub communities: Vec<Community>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Homeland {
    pub id: Id,
    pub kind: Affiliation,
    pub name: String,
    pub seat: Id,
    pub family: Option<Id>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct CultureControls {
    pub diversity: f64,
    pub cohesion: f64,
    pub contact: f64,
    pub faith_mixing: f64,
    pub homelands: Vec<Homeland>,
    pub enclaves: BTreeMap<Id, Vec<Id>>,
}
impl Default for CultureControls {
    fn default() -> Self {
        Self {
            diversity: 0.55,
            cohesion: 0.6,
            contact: 0.6,
            faith_mixing: 0.35,
            homelands: vec![],
            enclaves: Default::default(),
        }
    }
}
impl Cultures {
    pub fn features(&self) -> Vec<ProcessFeature> {
        let mut out: Vec<_> = self
            .identities
            .iter()
            .map(|i| {
                feature(
                    i.id,
                    "cultures",
                    match i.kind {
                        Affiliation::Culture => "cultural-region",
                        Affiliation::Language => "language-region",
                        Affiliation::Faith => "faith-region",
                    },
                    i.extent.clone(),
                    json!({"family":i.family,"seat":i.seat,"name":i.name}),
                )
            })
            .collect();
        out.extend(self.communities.iter().map(|c|feature(child(c.settlement,&format!("{:?} community",c.affiliation)),"cultures","community",point(c.center),
            json!({"affiliation":c.affiliation,"settlement":c.settlement,"mixture":c.members,"secondaryLanguages":c.secondary_languages}))));
        out
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &CultureControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let s = up.get::<Settlements>()?;
        shares(&[c.diversity, c.cohesion, c.contact, c.faith_mixing])?;
        let mut out = Self::default();
        for identity in parent.into_iter().flat_map(|p| &p.identities) {
            let relevant = parent
                .into_iter()
                .flat_map(|p| &p.communities)
                .any(|community| {
                    s.centers.iter().any(|s| s.id == community.settlement)
                        && community.members.iter().any(|(id, _)| *id == identity.id)
                });
            if let Some(extent) = d.clip_area(&identity.extent)? {
                out.identities.push(Identity {
                    extent,
                    center: d.point_in_chart(identity.center),
                    ..identity.clone()
                });
            } else if relevant {
                out.identities.push(identity.clone());
            }
        }
        for kind in Affiliation::ALL {
            seed_identities(d, up, c, kind, seed, &mut out)?;
            mix_communities(d, up, c, kind, parent, &mut out)?;
        }
        for (site, ids) in &c.enclaves {
            if ids.iter().any(|id| {
                !out.communities
                    .iter()
                    .any(|m| m.settlement == *site && m.members.iter().any(|(i, _)| i == id))
            }) {
                return Err("An enclave needs a known settlement and a realizable identity".into());
            }
        }
        Ok(out)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Polity {
    pub id: Id,
    pub capital: Id,
    pub center: Point,
    pub territory: Geometry,
    pub claim: Geometry,
    pub seats: Vec<Id>,
    pub controlled: Vec<Id>,
    pub contested: Vec<Id>,
}
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Realms {
    pub polities: Vec<Polity>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct RealmControls {
    pub fragmentation: f64,
    pub centralization: f64,
    pub frontier: f64,
    pub independent: Vec<Id>,
    pub allegiance: BTreeMap<Id, Id>,
}
impl Default for RealmControls {
    fn default() -> Self {
        Self {
            fragmentation: 0.5,
            centralization: 0.6,
            frontier: 0.45,
            independent: vec![],
            allegiance: Default::default(),
        }
    }
}
impl Realms {
    pub fn features(&self) -> Vec<ProcessFeature> {
        self.polities.iter().flat_map(|r|[feature(r.id,"realms","realm",r.territory.clone(),json!({"capital":r.capital,"seats":r.seats,"controlled":r.controlled,"contested":r.contested})),
            feature(child(r.id,"claim"),"realms","claim",r.claim.clone(),json!({"realm":r.id,"capital":r.capital}))]).collect()
    }
    pub fn generate(
        d: &Domain<'_>,
        up: &Upstream<'_>,
        seed: u64,
        c: &RealmControls,
        parent: Option<&Self>,
    ) -> Result<Self, String> {
        let (s, e) = (up.get::<Settlements>()?, up.get::<Economy>()?);
        shares(&[c.fragmentation, c.centralization, c.frontier])?;
        let mut out = Self::default();
        let present: BTreeSet<_> = s.centers.iter().map(|s| s.id).collect();
        capture_polities(d, parent, &present, &mut out)?;
        select_seats(up, seed, c, &present, &mut out)?;
        let districts = assign_control(d, s, e, c, &mut out)?;
        let points: Vec<_> = s.centers.iter().map(|s| Position::XY(s.center)).collect();
        let cells = if points.len() > 1 {
            d.kernel.voronoi_cells(&points, d.frame)?
        } else {
            vec![Some(d.outline.clone()); points.len()]
        };
        for (r, indices) in out.polities.iter_mut().zip(districts) {
            let mut land = vec![r.territory.clone()];
            for i in indices {
                let site = &s.centers[i];
                let Some(cell) = &cells[i] else { continue };
                let Some(reach) = d.kernel.buffer(
                    &point(site.center),
                    site.reach_m * (0.75 + c.centralization),
                )?
                else {
                    continue;
                };
                if let Some(shape) = d.kernel.overlay(cell, &reach, Overlay::Intersection)? {
                    if let Some(shape) = d.dry(&shape)? {
                        land.push(shape);
                    }
                }
            }
            if let Some(shape) = d.kernel.union_all(&land)?.and_then(polygon) {
                r.territory = shape;
            }
            if let Some(claim) = d
                .kernel
                .buffer(&r.territory, d.reach() * (0.005 + 0.015 * c.frontier))?
            {
                if let Some(shape) = d.dry(&claim)? {
                    r.claim = shape;
                }
            }
        }
        Ok(out)
    }
}
fn seed_identities(
    d: &Domain<'_>,
    up: &Upstream<'_>,
    c: &CultureControls,
    kind: Affiliation,
    seed: u64,
    out: &mut Cultures,
) -> Result<(), String> {
    let s = up.get::<Settlements>()?;
    // A language descends from the family whose speech first reached its seat.
    let families = up.optional::<crate::languages::LanguageFamilies>()?;
    let descends = |at: Point| -> Option<Id> {
        (kind == Affiliation::Language)
            .then_some(families)
            .flatten()
            .and_then(|f| f.at(at))
            .map(|f| f.id)
    };
    let n = kind.index();
    let draw = Chance::for_seed(seed, "identity nuclei").nth(n as i32);
    let mut roots = Vec::new();
    for h in c.homelands.iter().filter(|h| h.kind == kind) {
        let site = s
            .centers
            .iter()
            .find(|s| s.id == h.seat)
            .ok_or("The chosen homeland needs an existing settlement")?;
        roots.push((site, h.id, Some(h.name.clone()), h.family));
    }
    if !out.identities.iter().any(|i| i.kind == kind) && !s.centers.is_empty() {
        let frequency = [0.48, 0.39, 0.30][n];
        let count =
            (1. + (s.centers.len() as f64).sqrt() * c.diversity * frequency).round() as usize;
        let scores = s
            .centers
            .iter()
            .map(|s| draw.about(&s.id.to_bytes()).unit([0., 0.]) + s.development * 0.5)
            .collect::<Vec<_>>();
        for i in ordered(&scores, atlas_hpc::Direction::Descending)? {
            if roots.len() >= count {
                break;
            }
            let site = &s.centers[i];
            if roots
                .iter()
                .any(|(other, _, _, _)| dist(other.center, site.center) < site.reach_m)
            {
                continue;
            }
            roots.push((
                site,
                child(site.id, &format!("{kind:?} identity")),
                None,
                None,
            ));
        }
    }
    let mut first = None;
    for (site, id, name, family) in roots {
        if out.identities.iter().any(|i| i.id == id) {
            continue;
        }
        let reach = site.reach_m * (2. + 4. * [c.cohesion, c.contact, c.faith_mixing][n]);
        let Some(shape) = d.kernel.buffer(&point(site.center), reach)? else {
            continue;
        };
        let Some(extent) = d.dry(&shape)? else {
            continue;
        };
        let family = family
            .or_else(|| descends(site.center))
            .unwrap_or_else(|| *first.get_or_insert_with(|| child(id, "family")));
        out.identities.push(Identity {
            id,
            family,
            seat: site.id,
            center: site.center,
            kind,
            name,
            extent,
        });
    }
    Ok(())
}
fn mix_communities(
    d: &Domain<'_>,
    up: &Upstream<'_>,
    c: &CultureControls,
    kind: Affiliation,
    parent: Option<&Cultures>,
    out: &mut Cultures,
) -> Result<(), String> {
    let (s, e) = (up.get::<Settlements>()?, up.get::<Economy>()?);
    let n = kind.index();
    for site in &s.centers {
        let contacts = e
            .exchanges
            .iter()
            .filter(|t| t.from == site.id || t.to == site.id)
            .collect::<Vec<_>>();
        let prior = parent.and_then(|p| {
            p.communities
                .iter()
                .find(|m| m.settlement == site.id && m.affiliation == kind)
        });
        let mut ids = Vec::new();
        let mut weights = Vec::new();
        for identity in out.identities.iter().filter(|i| i.kind == kind) {
            let distance = dist(site.center, d.point_in_chart(identity.center));
            let connection = contacts
                .iter()
                .any(|t| t.from == identity.seat || t.to == identity.seat);
            let spread =
                site.reach_m * (1. + 3. * [c.contact, c.contact * 1.25, c.faith_mixing][n]);
            let geo = 1. / (1. + (distance / spread).powf(1. + 3. * c.cohesion));
            let inherited = prior
                .and_then(|p| p.members.iter().find(|(id, _)| *id == identity.id))
                .map_or(0., |(_, w)| *w);
            let authored = c
                .enclaves
                .get(&site.id)
                .is_some_and(|v| v.contains(&identity.id));
            let weight =
                geo + f64::from(connection) * c.contact + inherited * 2. + f64::from(authored) * 2.;
            ids.push(identity.id);
            weights.push(weight);
        }
        let order = ordered(&weights, atlas_hpc::Direction::Descending)?;
        let mut members = Vec::new();
        for i in order.into_iter().take(3) {
            if members.is_empty() || weights[i] > 0.12 {
                members.push((ids[i], weights[i]));
            }
        }
        if members.is_empty() {
            continue;
        }
        let total = members.iter().map(|(_, v)| v).sum::<f64>();
        for (_, v) in &mut members {
            *v /= total;
        }
        let secondary_languages = if kind == Affiliation::Language && !contacts.is_empty() {
            members.iter().skip(1).map(|(id, _)| *id).collect()
        } else {
            vec![]
        };
        out.communities.push(Community {
            settlement: site.id,
            center: site.center,
            affiliation: kind,
            members,
            secondary_languages,
        });
    }
    Ok(())
}
fn select_seats(
    up: &Upstream<'_>,
    seed: u64,
    c: &RealmControls,
    present: &BTreeSet<Id>,
    out: &mut Realms,
) -> Result<(), String> {
    let (s, e, cultures) = (
        up.get::<Settlements>()?,
        up.get::<Economy>()?,
        up.get::<Cultures>()?,
    );
    let draw = Chance::for_seed(seed, "political seats");
    let mut candidates = c.independent.clone();
    for id in &c.independent {
        if !present.contains(id) {
            return Err("An independent city must exist in the map".into());
        }
    }
    if out.polities.is_empty() && !s.centers.is_empty() {
        let desired =
            (1. + (s.centers.len() as f64).sqrt() * 1.3 * c.fragmentation).ceil() as usize;
        let scores = s
            .centers
            .iter()
            .map(|s| {
                let trade = e
                    .exchanges
                    .iter()
                    .filter(|t| t.from == s.id || t.to == s.id)
                    .count() as f64;
                let nucleus = cultures
                    .identities
                    .iter()
                    .filter(|i| i.seat == s.id)
                    .count() as f64;
                0.5 * s.development
                    + 0.13 * trade
                    + 0.1 * nucleus
                    + draw.about(&s.id.to_bytes()).unit([1., 0.])
            })
            .collect::<Vec<_>>();
        for i in ordered(&scores, atlas_hpc::Direction::Descending)? {
            if candidates.len() >= desired {
                break;
            }
            let site = &s.centers[i];
            if !candidates.contains(&site.id) {
                candidates.push(site.id);
            }
        }
    }
    for id in candidates {
        if out.polities.iter().any(|r| r.capital == id) {
            continue;
        }
        let site = s
            .centers
            .iter()
            .find(|s| s.id == id)
            .ok_or("Missing political seat")?;
        out.polities.push(Polity {
            id: child(id, "polity"),
            capital: id,
            center: site.center,
            territory: site.envelope.clone(),
            claim: site.envelope.clone(),
            seats: vec![],
            controlled: vec![id],
            contested: vec![],
        });
    }
    Ok(())
}
fn assign_control(
    d: &Domain<'_>,
    s: &Settlements,
    e: &Economy,
    c: &RealmControls,
    out: &mut Realms,
) -> Result<Vec<Vec<usize>>, String> {
    let mut districts = vec![Vec::new(); out.polities.len()];
    for (i, site) in s.centers.iter().enumerate() {
        let original = out
            .polities
            .iter()
            .position(|r| r.controlled.contains(&site.id));
        let forced = c.allegiance.get(&site.id).copied();
        let mut weights = Vec::new();
        for r in &out.polities {
            let exchange = e.exchanges.iter().any(|t| {
                (t.from == site.id && t.to == r.capital) || (t.to == site.id && t.from == r.capital)
            });
            let local = dist(site.center, r.center) / site.reach_m;
            let high = ((d.height)(site.center)? - (d.height)(r.center)?).abs() / 1400.;
            weights.push((1. + 0.6 * f64::from(exchange)) / (1. + local + high));
        }
        let order = ordered(&weights, atlas_hpc::Direction::Descending)?;
        let selected = if let Some(id) = forced {
            Some(
                out.polities
                    .iter()
                    .position(|p| p.id == id || p.capital == id)
                    .ok_or("Required polity does not exist")?,
            )
        } else {
            original.or(order.first().copied())
        };
        let Some(selected) = selected else { continue };
        let realm = &mut out.polities[selected];
        if !realm.controlled.contains(&site.id) {
            realm.controlled.push(site.id)
        }
        if site.id != realm.capital
            && site.development > 0.48 + 0.4 * c.centralization
            && !realm.seats.contains(&site.id)
        {
            realm.seats.push(site.id)
        }
        if let [first, second, ..] = order.as_slice() {
            if site.id != realm.capital
                && weights[*second] >= weights[*first] * (1. - 0.28 * c.frontier)
                && !realm.contested.contains(&site.id)
            {
                realm.contested.push(site.id)
            }
        }
        districts[selected].push(i);
    }
    Ok(districts)
}
fn capture_polities(
    d: &Domain<'_>,
    parent: Option<&Realms>,
    present: &BTreeSet<Id>,
    out: &mut Realms,
) -> Result<(), String> {
    for realm in parent.into_iter().flat_map(|p| &p.polities) {
        if let Some(claim) = d.clip_area(&realm.claim)? {
            let Some(territory) = d.clip_area(&realm.territory)? else {
                continue;
            };
            out.polities.push(Polity {
                claim,
                territory,
                center: d.point_in_chart(realm.center),
                controlled: realm
                    .controlled
                    .iter()
                    .filter(|i| present.contains(i))
                    .copied()
                    .collect(),
                ..realm.clone()
            });
        }
    }
    Ok(())
}
