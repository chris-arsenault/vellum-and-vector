//! Map and metric applicability shared by semantic process owners and the atlas scheduler.
//! Each owner declares, beside its algorithms, what the process does at every type of map.
mod applicability;
mod contract;
#[cfg(test)]
mod tests;
pub use applicability::{EffectTime, MapType, Resolution, ScaleBand, Site, Timing};
pub use contract::{Absent, Condition, Contract, NoSource, Product, Source, Strategy};
use std::io;

/// What a process does where a declaration holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Runs the owner's strategy of the same name.
    Algorithm,
    /// Answers other processes' questions from the state it finds; nothing runs.
    Provider,
    /// Takes the parent map's result as it stands.
    Inherited,
    /// Deliberately does nothing, for the reason each scope gives.
    NoOp,
    /// Not designed for this map type. An owner may bind a carrier of the same name.
    Unspecified,
}

/// One type of map and the cell sizes a declaration covers there.
#[derive(Clone, Copy, Debug)]
pub struct Scope {
    pub map: MapType,
    /// Without a band the scope covers every cell size at its map type.
    pub resolution: Option<ScaleBand>,
    /// Why a NoOp does nothing here.
    pub reason: Option<&'static str>,
}

impl Scope {
    pub const WORLD: Self = Self::within(MapType::World, ScaleBand::World);
    pub const REGION: Self = Self::within(MapType::Region, ScaleBand::Regional);
    pub const CITY: Self = Self::within(MapType::City, ScaleBand::Regional);
    pub const STREET: Self = Self::within(MapType::Street, ScaleBand::Street);
    /// Region and City maps, which share the regional cell sizes.
    pub const REGIONAL: &[Self] = &[Self::REGION, Self::CITY];
    /// World, Region and City maps at any cell size, for a process designed for Street only.
    pub const COARSER_THAN_STREET: &[Self] = &[
        Self::any(MapType::World),
        Self::any(MapType::Region),
        Self::any(MapType::City),
    ];
    /// World and Region maps at any cell size, for a process designed for City and Street.
    pub const COARSER_THAN_CITY: &[Self] = &[Self::any(MapType::World), Self::any(MapType::Region)];

    pub const fn within(map: MapType, band: ScaleBand) -> Self {
        Self {
            map,
            resolution: Some(band),
            reason: None,
        }
    }

    pub const fn any(map: MapType) -> Self {
        Self {
            map,
            resolution: None,
            reason: None,
        }
    }

    pub const fn because(mut self, reason: &'static str) -> Self {
        self.reason = Some(reason);
        self
    }
}

/// One named disposition of a process: what it does, where, and on which clock.
#[derive(Clone, Copy, Debug)]
pub struct Definition {
    pub id: &'static str,
    pub kind: Kind,
    pub scopes: &'static [Scope],
    /// An algorithm's clock. Other dispositions hold on either clock.
    pub clock: Option<Timing>,
    /// An algorithm's place among those that run together at one site.
    pub order: Option<u16>,
}

impl Definition {
    const fn new(id: &'static str, kind: Kind, scopes: &'static [Scope]) -> Self {
        Self {
            id,
            kind,
            scopes,
            clock: None,
            order: None,
        }
    }

    pub const fn algorithm(id: &'static str, clock: Timing, scopes: &'static [Scope]) -> Self {
        Self {
            clock: Some(clock),
            ..Self::new(id, Kind::Algorithm, scopes)
        }
    }

    pub const fn ordered(mut self, order: u16) -> Self {
        self.order = Some(order);
        self
    }

    pub const fn provider(id: &'static str, scopes: &'static [Scope]) -> Self {
        Self::new(id, Kind::Provider, scopes)
    }

    pub const fn inherited(id: &'static str, scopes: &'static [Scope]) -> Self {
        Self::new(id, Kind::Inherited, scopes)
    }

    pub const fn noop(id: &'static str, scopes: &'static [Scope]) -> Self {
        Self::new(id, Kind::NoOp, scopes)
    }

    pub const fn unspecified(id: &'static str, scopes: &'static [Scope]) -> Self {
        Self::new(id, Kind::Unspecified, scopes)
    }

    fn validate(&self, process: &str) -> io::Result<()> {
        let invalid = |detail| io::Error::other(format!("{process} / {}: {detail}", self.id));
        if self.id.trim().is_empty() || self.scopes.is_empty() {
            return Err(invalid("missing strategy ID or applicability"));
        }
        if (self.kind == Kind::Algorithm) != self.clock.is_some()
            || (self.order.is_some() && self.kind != Kind::Algorithm)
        {
            return Err(invalid("invalid clock or composition order"));
        }
        for scope in self.scopes {
            if self.clock == Some(Timing::Elapsed) && scope.map != MapType::World {
                return Err(invalid(
                    "child refinement cannot advance elapsed world history",
                ));
            }
            if self.kind == Kind::NoOp && !scope.reason.is_some_and(substantive) {
                return Err(invalid("NoOp requires a reason for each applicability"));
            }
            if let Some(range) = scope.resolution {
                let (lower, upper, _) = range.endpoints();
                if !lower.is_finite() || !upper.is_finite() || lower < 0.0 || upper <= lower {
                    return Err(invalid("invalid metric interval"));
                }
            } else if self.kind != Kind::Unspecified {
                return Err(invalid("missing metric interval"));
            }
        }
        Ok(())
    }
}

fn substantive(reason: &str) -> bool {
    !matches!(
        reason.trim().to_ascii_lowercase().as_str(),
        "" | "none"
            | "n/a"
            | "noop"
            | "no-op"
            | "inactive"
            | "not applicable"
            | "not scheduled"
            | "tbd"
    )
}

/// The dispositions of `process` that hold at a site on a clock, in composition order.
pub(crate) fn at<'a>(
    process: &str,
    definitions: &'a [Definition],
    site: Site,
    timing: Timing,
) -> io::Result<Vec<&'a Definition>> {
    let mut selected = Vec::new();
    let mut covered = false;
    for strategy in definitions {
        for scope in strategy.scopes {
            if scope.map == site.map_type
                && scope
                    .resolution
                    .is_none_or(|band| band.contains(site.cell_metres))
            {
                covered = true;
                if strategy.clock.is_none_or(|clock| clock == timing) {
                    selected.push(strategy);
                }
            }
        }
    }
    if !covered {
        return Err(io::Error::other(format!(
            "{process} declares nothing at {site:?}"
        )));
    }
    // hpc-exempt: explicit composition orders a process's applicable algorithms.
    selected.sort_by_key(|s| s.order);
    for pair in selected.windows(2) {
        if pair[0].order.is_none() || pair[0].order == pair[1].order {
            return Err(io::Error::other(format!(
                "Conflicting applicability for {process} / {} and {} at {site:?}",
                pair[0].id, pair[1].id
            )));
        }
    }
    Ok(selected)
}

/// Check a process's declarations when it registers: each one is well formed, no name
/// repeats, and every supported cell size of every map type has exactly one answer.
pub(crate) fn check(process: &str, definitions: &[Definition]) -> io::Result<()> {
    for (i, definition) in definitions.iter().enumerate() {
        definition.validate(process)?;
        if definitions[..i].iter().any(|d| d.id == definition.id) {
            return Err(io::Error::other(format!(
                "Duplicate strategy {process} / {}",
                definition.id
            )));
        }
    }
    validate_coverage(process, definitions)
}

/// Membership only changes at interval endpoints, so those cuts are the sites to check.
fn validate_coverage(process: &str, definitions: &[Definition]) -> io::Result<()> {
    for &map_type in MapType::ALL {
        let supported = match map_type {
            MapType::World => ScaleBand::World,
            MapType::City | MapType::Region => ScaleBand::Regional,
            MapType::Street => ScaleBand::Street,
        };
        let (lo, hi, _) = supported.endpoints();
        let mut cuts = vec![lo, lo.next_up(), hi];
        for scope in definitions
            .iter()
            .flat_map(|d| d.scopes)
            .filter(|s| s.map == map_type)
        {
            if let Some(band) = scope.resolution {
                let (lo, hi, _) = band.endpoints();
                cuts.extend([lo, lo.next_up(), hi, hi.next_up()]);
            }
        }
        for cell_metres in cuts.into_iter().filter(|m| supported.contains(*m)) {
            let site = Site {
                map_type,
                cell_metres,
            };
            at(process, definitions, site, Timing::Elapsed)?;
            at(process, definitions, site, Timing::Present)?;
        }
    }
    Ok(())
}
