use super::*;
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Grade {
    pub cause: Id,
    pub support: Geometry,
    pub profile: GradeProfile,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum GradeProfile {
    Road {
        from: Point,
        to: Point,
        ends_m: [f64; 2],
    },
    Foundation {
        height_m: f64,
    },
    Channel {
        axis: Geometry,
        bed_levels_m: [f64; 2],
    },
}
impl LocalWorks {
    pub fn grade_operations(&self) -> Vec<Grade> {
        self.millraces
            .iter()
            .map(|race| Grade {
                cause: race.mill,
                support: race.bed.clone(),
                profile: GradeProfile::Channel {
                    axis: race.channel.clone(),
                    bed_levels_m: race.stages_m.map(|z| z - 0.65),
                },
            })
            .collect()
    }
}
impl AccessNetwork {
    pub fn grade_operations(&self) -> Vec<Grade> {
        self.grades
            .iter()
            .map(|g| Grade {
                cause: g.cause,
                support: g.support.clone(),
                profile: GradeProfile::Road {
                    from: g.from,
                    to: g.to,
                    ends_m: g.ends_m,
                },
            })
            .collect()
    }
}
impl Premises {
    pub fn grade_operations(&self) -> Vec<Grade> {
        self.foundations
            .iter()
            .filter_map(|f| {
                Some(Grade {
                    cause: f.building,
                    support: f.support.clone(),
                    profile: GradeProfile::Foundation {
                        height_m: f.height_m?,
                    },
                })
            })
            .collect()
    }
    pub fn cover_clearance(&self) -> impl Iterator<Item = (Id, &Geometry)> {
        self.foundations
            .iter()
            .filter(|f| f.clear_cover)
            .map(|f| (f.building, &f.support))
    }
}
/// A caller can evaluate one accepted stage's operations or their causal composition.
pub struct LocalGrading<'a> {
    kernel: &'a dyn SpatialKernel,
    operations: &'a [Grade],
    index: BoundsIndex,
}
impl<'a> LocalGrading<'a> {
    pub fn new(k: &'a dyn SpatialKernel, operations: &'a [Grade]) -> Result<Self, String> {
        let mut index = BoundsIndex::default();
        for g in operations {
            if g.cause == Id::NIL || k.area(&g.support)? <= 0. {
                return Err("A local grade needs its causing feature and actual footprint".into());
            }
            match g.profile {
                GradeProfile::Channel {
                    ref axis,
                    bed_levels_m,
                } if !bed_levels_m.iter().all(|z| z.is_finite()) || k.length(axis)? <= 0. => {
                    return Err("A race bed needs a finite profile along its channel".into());
                }
                GradeProfile::Foundation { height_m } if !height_m.is_finite() => {
                    return Err("A foundation needs a finite target elevation".into())
                }
                GradeProfile::Road { from, to, ends_m }
                    if !from.iter().chain(&to).chain(&ends_m).all(|v| v.is_finite())
                        || distance(from, to) == 0. =>
                {
                    return Err(
                        "A graded road needs two distinct finite endpoints and elevations".into(),
                    )
                }
                _ => (),
            }
            index.push(k.bounds(&g.support)?);
        }
        Ok(Self {
            kernel: k,
            operations,
            index,
        })
    }
    pub fn height(&self, p: Point, base_height: f64) -> Result<f64, String> {
        let here = pt(p);
        for idx in self
            .index
            .query(Bounds(p[0], p[1], p[0], p[1]))
            .into_iter()
            .rev()
        {
            let g = &self.operations[idx];
            if !self.kernel.relation(&g.support, &here, Predicate::Covers)? {
                continue;
            }
            return Ok(match g.profile {
                GradeProfile::Channel {
                    ref axis,
                    bed_levels_m,
                } => {
                    let f = self
                        .kernel
                        .line_fraction(axis, Position::XY(p))?
                        .clamp(0., 1.);
                    base_height.min(bed_levels_m[0] + f * (bed_levels_m[1] - bed_levels_m[0]))
                }
                GradeProfile::Foundation { height_m } => height_m,
                GradeProfile::Road { from, to, ends_m } => {
                    let t = self
                        .kernel
                        .line_fraction(&line(from, to), Position::XY(p))?
                        .clamp(0., 1.);
                    ends_m[0] + t * (ends_m[1] - ends_m[0])
                }
            });
        }
        Ok(base_height)
    }
}
