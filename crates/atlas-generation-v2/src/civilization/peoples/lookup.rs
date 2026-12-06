//! Prepared `SpatialKernel`-backed multi-share lookup for [`Cultures`].
use super::*;
use atlas_map::spatial::AreaMask;
use std::rc::Rc;

/// One spoken language/dialect/koiné present at a point with its share (0..=1).
#[derive(Clone, Debug)]
pub struct SpokenLanguage<'a> {
    pub family: Option<&'a languages::Family>,
    pub dialect: Option<&'a Dialect>,
    pub common_tongue: Option<&'a CommonTongue>,
    pub voice: Voice,
    pub share: f64,
}

/// Multi-share cultural, linguistic, and faith demographics at one point.
#[derive(Clone, Debug)]
pub struct PointDemographics<'a> {
    pub cultures: Vec<(&'a Folk, f64)>,
    pub languages: Vec<SpokenLanguage<'a>>,
    pub faiths: Vec<(&'a Faith, f64)>,
    pub in_heartland: Option<&'a Folk>,
}

struct PointWeights<'a> {
    weights: BTreeMap<Id, f64>,
    in_heartland: Option<&'a Folk>,
}

struct PreparedEntry {
    bounds: Bounds,
    mask: Rc<dyn AreaMask>,
}

impl PreparedEntry {
    fn new(k: &dyn SpatialKernel, g: &Geometry) -> Result<Self, String> {
        Ok(Self {
            bounds: k.bounds(g)?,
            mask: k.prepare_area(g)?,
        })
    }

    fn contains(&self, p: Point) -> Result<bool, String> {
        if p[0] < self.bounds.0
            || p[0] > self.bounds.2
            || p[1] < self.bounds.1
            || p[1] > self.bounds.3
        {
            return Ok(false);
        }
        self.mask.covers(&point(p))
    }
}

/// Prepared spatial lookup over [`Cultures`], supporting multi-share demographics,
/// backward-compatible `at(p)`, and wrap-aware world queries.
pub struct CultureLookup<'a> {
    cultures: &'a Cultures,
    lands: Vec<PreparedEntry>,
    traditions: Vec<PreparedEntry>,
    blends: Vec<PreparedEntry>,
    heartlands: Vec<PreparedEntry>,
    ranges: Vec<PreparedEntry>,
    common_tongues: Vec<PreparedEntry>,
    faiths: Vec<PreparedEntry>,
    langs: Vec<PreparedEntry>,
    branches: Vec<PreparedEntry>,
}

impl<'a> CultureLookup<'a> {
    pub fn new(k: &'a dyn SpatialKernel, cultures: &'a Cultures) -> Result<Self, String> {
        let prep = |gs: Vec<&Geometry>| -> Result<Vec<PreparedEntry>, String> {
            gs.into_iter().map(|g| PreparedEntry::new(k, g)).collect()
        };
        Ok(Self {
            cultures,
            lands: prep(cultures.lands.iter().map(|e| &e.geometry).collect())?,
            traditions: prep(cultures.traditions.iter().map(|e| &e.geometry).collect())?,
            blends: prep(cultures.blends.iter().map(|e| &e.geometry).collect())?,
            heartlands: prep(cultures.heartlands.iter().map(|e| &e.geometry).collect())?,
            ranges: prep(cultures.ranges.iter().map(|e| &e.geometry).collect())?,
            common_tongues: prep(
                cultures
                    .common_tongues
                    .iter()
                    .map(|e| &e.geometry)
                    .collect(),
            )?,
            faiths: prep(cultures.faith_extents.iter().map(|e| &e.geometry).collect())?,
            langs: prep(cultures.lang_extents.iter().map(|e| &e.geometry).collect())?,
            branches: prep(
                cultures
                    .branch_extents
                    .iter()
                    .map(|e| &e.geometry)
                    .collect(),
            )?,
        })
    }

    fn normalize(&self, mut p: Point) -> Point {
        if let (Some(frame), Some(w)) = (self.cultures.frame, self.cultures.wrap) {
            if w > 0. {
                let mut x = p[0];
                while x < frame.0 {
                    x += w;
                }
                while x >= frame.0 + w {
                    x -= w;
                }
                p[0] = x;
            }
        }
        p
    }

    /// Multi-share demographics at `p`. Returns `None` on unpeopled ground (ice, open sea,
    /// dangerous zones, wild zones, or unpeopled wilderness).
    pub fn demographics_at(&self, p: Point) -> Result<Option<PointDemographics<'a>>, String> {
        let p = self.normalize(p);
        let pw = self.culture_weights_at(p)?;
        if pw.weights.is_empty() {
            return Ok(None);
        }
        let cultures = normalize_folk_weights(self.cultures, pw.weights);
        if cultures.is_empty() {
            return Ok(None);
        }
        let languages = self.languages_at(p, &cultures)?;
        let faiths = self.faiths_at(p, &cultures)?;
        Ok(Some(PointDemographics {
            cultures,
            languages,
            faiths,
            in_heartland: pw.in_heartland,
        }))
    }

    /// Backward-compatible single-point summary for downstream civilization consumers.
    pub fn at(&self, p: Point) -> Result<Option<Folkways<'a>>, String> {
        let p = self.normalize(p);
        let Some(demo) = self.demographics_at(p)? else {
            return Ok(None);
        };
        let people = demo.cultures[0].0;
        let minority = demo.cultures.get(1).copied();
        let former = self.substrate_folk_at(p)?;
        let faith = demo.faiths.first().map(|(f, _)| *f);
        Ok(Some(Folkways {
            people,
            minority,
            former,
            faith,
        }))
    }

    /// Dominant naming voice at `p` (living language or common tongue if peopled, otherwise
    /// deep language family/branch).
    pub fn speech_at(&self, p: Point) -> Result<Option<Voice>, String> {
        let p = self.normalize(p);
        if let Some(demo) = self.demographics_at(p)? {
            if let Some(top) = demo.languages.first() {
                return Ok(Some(top.voice.clone()));
            }
            return Ok(Some(demo.cultures[0].0.voice.clone()));
        }
        for (i, e) in self.branches.iter().enumerate() {
            if e.contains(p)? {
                let bi = self.cultures.branch_extents[i].branch as usize;
                if let Some(d) = self.cultures.dialects.get(bi) {
                    return Ok(Some(d.branch.voice.clone()));
                }
            }
        }
        for (i, e) in self.langs.iter().enumerate() {
            if e.contains(p)? {
                let fi = self.cultures.lang_extents[i].family as usize;
                if let Some(f) = self.cultures.languages.get(fi) {
                    return Ok(Some(f.voice.clone()));
                }
            }
        }
        Ok(None)
    }

    fn culture_weights_at(&self, p: Point) -> Result<PointWeights<'a>, String> {
        let mut w: BTreeMap<Id, f64> = BTreeMap::new();
        let active_trad = self.first_tradition_at(p)?;
        if let Some(tid) = active_trad {
            *w.entry(tid).or_insert(0.) += 1.0;
        }
        let trad_parent = active_trad
            .and_then(|tid| self.cultures.get_folk(tid))
            .and_then(|f| f.parent);
        for (i, e) in self.lands.iter().enumerate() {
            if e.contains(p)? {
                let cid = self.cultures.lands[i].culture;
                if trad_parent != Some(cid) {
                    *w.entry(cid).or_insert(0.) += 1.0;
                }
            }
        }
        self.add_blends_and_ranges(p, &mut w)?;
        let in_heartland = self.apply_heartland_at(p, &mut w, trad_parent, active_trad)?;
        Ok(PointWeights {
            weights: w,
            in_heartland,
        })
    }

    fn first_tradition_at(&self, p: Point) -> Result<Option<Id>, String> {
        for (i, e) in self.traditions.iter().enumerate() {
            if e.contains(p)? {
                return Ok(Some(self.cultures.traditions[i].culture));
            }
        }
        Ok(None)
    }

    fn add_blends_and_ranges(&self, p: Point, w: &mut BTreeMap<Id, f64>) -> Result<(), String> {
        for (i, e) in self.blends.iter().enumerate() {
            if e.contains(p)? {
                let bid = self.cultures.blends[i].culture;
                *w.entry(bid).or_insert(0.) += 1.25;
                if let Some(bf) = self.cultures.get_folk(bid) {
                    for &(pid, ps) in &bf.blended_from {
                        *w.entry(pid).or_insert(0.) += 0.35 * ps;
                    }
                }
            }
        }
        for (i, e) in self.ranges.iter().enumerate() {
            if e.contains(p)? {
                let r = &self.cultures.ranges[i];
                *w.entry(r.culture).or_insert(0.) += r.strength;
            }
        }
        Ok(())
    }

    fn apply_heartland_at(
        &self,
        p: Point,
        w: &mut BTreeMap<Id, f64>,
        trad_parent: Option<Id>,
        active_trad: Option<Id>,
    ) -> Result<Option<&'a Folk>, String> {
        for (i, e) in self.heartlands.iter().enumerate() {
            if e.contains(p)? {
                let h = &self.cultures.heartlands[i];
                if h.openness <= ISOLATIONIST_OPENNESS {
                    enforce_heartland_purity(w, h.culture, trad_parent, active_trad);
                }
                return Ok(self.cultures.get_folk(h.culture));
            }
        }
        Ok(None)
    }

    fn languages_at(
        &self,
        p: Point,
        cultures: &[(&'a Folk, f64)],
    ) -> Result<Vec<SpokenLanguage<'a>>, String> {
        let mut entries: Vec<SpokenLanguage<'a>> = vec![];
        for &(folk, share) in cultures {
            let fam = self.cultures.languages.iter().find(|f| f.id == folk.family);
            let dial = folk
                .branch
                .and_then(|bid| self.cultures.dialects.iter().find(|d| d.branch.id == bid));
            entries.push(SpokenLanguage {
                family: fam,
                dialect: dial,
                common_tongue: None,
                voice: folk.voice.clone(),
                share: share * 0.85,
            });
        }
        for (i, e) in self.common_tongues.iter().enumerate() {
            if e.contains(p)? {
                let ct = &self.cultures.common_tongues[i];
                entries.push(SpokenLanguage {
                    family: None,
                    dialect: None,
                    common_tongue: Some(ct),
                    voice: ct.voice.clone(),
                    share: 0.45,
                });
            }
        }
        let sum: f64 = entries.iter().map(|e| e.share).sum::<f64>().max(1e-9);
        entries.iter_mut().for_each(|e| e.share /= sum);
        entries.sort_by(|a, b| b.share.total_cmp(&a.share));
        Ok(entries)
    }

    fn faiths_at(
        &self,
        p: Point,
        cultures: &[(&'a Folk, f64)],
    ) -> Result<Vec<(&'a Faith, f64)>, String> {
        let mut present: Vec<&'a Faith> = vec![];
        for (i, e) in self.faiths.iter().enumerate() {
            if e.contains(p)? {
                if let Some(f) = self
                    .cultures
                    .get_faith(self.cultures.faith_extents[i].faith)
                {
                    present.push(f);
                }
            }
        }
        if present.is_empty() {
            return Ok(vec![]);
        }
        let mut weights: Vec<(&'a Faith, f64)> = present
            .iter()
            .map(|&f| (f, faith_point_weight(f, cultures)))
            .collect();
        apply_syncretic_replacement(&mut weights);
        let sum: f64 = weights.iter().map(|(_, w)| *w).sum::<f64>().max(1e-9);
        weights.iter_mut().for_each(|(_, w)| *w /= sum);
        weights.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
        Ok(weights)
    }

    fn substrate_folk_at(&self, p: Point) -> Result<Option<&'a Folk>, String> {
        for (i, e) in self.ranges.iter().enumerate() {
            let r = &self.cultures.ranges[i];
            if r.kind == RangeKind::Substrate && e.contains(p)? {
                return Ok(self.cultures.get_folk(r.culture));
            }
        }
        Ok(None)
    }
}

fn enforce_heartland_purity(
    w: &mut BTreeMap<Id, f64>,
    heartland_culture: Id,
    trad_parent: Option<Id>,
    active_trad: Option<Id>,
) {
    let own_id = if trad_parent == Some(heartland_culture) {
        active_trad.unwrap_or(heartland_culture)
    } else {
        heartland_culture
    };
    let own_w = w.get(&own_id).copied().unwrap_or(1.0).max(1.0);
    w.insert(own_id, own_w);
    let foreign_sum: f64 = w
        .iter()
        .filter(|(&id, _)| id != own_id)
        .map(|(_, &v)| v)
        .sum();
    let max_foreign = own_w * (1. - HEARTLAND_MIN_SHARE) / HEARTLAND_MIN_SHARE;
    if foreign_sum > max_foreign && foreign_sum > 0. {
        let scale = max_foreign / foreign_sum;
        for (&id, v) in w.iter_mut() {
            if id != own_id {
                *v *= scale;
            }
        }
    }
}

fn normalize_folk_weights<'a>(
    cultures: &'a Cultures,
    weights: BTreeMap<Id, f64>,
) -> Vec<(&'a Folk, f64)> {
    let mut out: Vec<(&'a Folk, f64)> = weights
        .into_iter()
        .filter_map(|(id, v)| {
            (v > 0.)
                .then(|| cultures.get_folk(id).map(|f| (f, v)))
                .flatten()
        })
        .collect();
    let sum: f64 = out.iter().map(|(_, v)| *v).sum::<f64>().max(1e-9);
    out.iter_mut().for_each(|(_, v)| *v /= sum);
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.id.cmp(&b.0.id)));
    out
}

fn faith_point_weight(f: &Faith, cultures: &[(&Folk, f64)]) -> f64 {
    if !f.syncretic_of.is_empty() {
        return 0.70;
    }
    if f.spreading {
        return 0.55 + 0.35 * f.exclusiveness;
    }
    if f.parent.is_some() {
        return 0.65;
    }
    let home_share = f
        .cause_id
        .and_then(|cid| {
            cultures
                .iter()
                .find(|(folk, _)| folk.id == cid || folk.parent == Some(cid))
                .map(|(_, s)| *s)
        })
        .unwrap_or(0.5);
    home_share.max(0.25)
}

fn apply_syncretic_replacement(weights: &mut Vec<(&Faith, f64)>) {
    let syn_devs: Vec<(Devotion, Devotion)> = weights
        .iter()
        .filter(|(f, _)| f.syncretic_of.len() >= 2)
        .map(|(f, _)| (f.syncretic_of[0], f.syncretic_of[1]))
        .collect();
    if syn_devs.is_empty() {
        return;
    }
    for (da, db) in &syn_devs {
        let bonus: f64 = weights
            .iter()
            .filter(|(f, _)| f.syncretic_of.is_empty() && (f.devotion == *da || f.devotion == *db))
            .map(|(_, w)| *w)
            .sum();
        if let Some((_, sw)) = weights.iter_mut().find(|(f, _)| {
            f.syncretic_of.len() >= 2 && f.syncretic_of[0] == *da && f.syncretic_of[1] == *db
        }) {
            *sw = sw.max(bonus);
        }
    }
    weights.retain(|(f, _)| {
        !f.syncretic_of.is_empty()
            || !syn_devs
                .iter()
                .any(|(da, db)| f.devotion == *da || f.devotion == *db)
    });
}
