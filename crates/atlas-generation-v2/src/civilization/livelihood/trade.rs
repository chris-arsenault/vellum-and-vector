//! Gravity trade matching, routed authored partners, volume-accurate export accounting
//! (fixing the `value²` bug), and settlement livelihood/prosperity calculation.
use super::graph::{TradeEdge, TradeGraph};
use super::ledgers::LedgerSet;
use super::*;
use crate::civilization::peoples::{CultureLookup, Governance};
use atlas_catalogue::Closed;

/// Least share of a buyer's demand one supplier must satisfy to form a trade exchange.
const LEAST_SHARE: f64 = 0.12;
/// Minimum gravity distance factor `exp(-cost / reach)` below which a good is too costly
/// to haul (~3.2× reach).
const MIN_GRAVITY_FACTOR: f64 = 0.04;
/// Maximum number of top suppliers one buyer draws a given good from.
const MAX_SUPPLIERS: usize = 3;

struct MarketState<'a> {
    living: &'a [&'a Settlement],
    net: TradeGraph,
    ledger: LedgerSet,
    edge_traffic: Vec<f64>,
    extra_traffic: Vec<(Id, Id, f64)>,
    through: Vec<f64>,
    /// Shipped volume (loads, NOT pre-multiplied by good value!).
    sent: Ledger,
    /// Imported volume (loads, NOT pre-multiplied by good value!).
    brought: Ledger,
    exchanges: Vec<Exchange>,
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_market(
    living: &[&Settlement],
    net: TradeGraph,
    ledger: LedgerSet,
    cultures_ix: &CultureLookup<'_>,
    seed: u64,
    controls: &EconomyControls,
    parent: Option<&Economy>,
) -> Result<Economy, String> {
    let n = living.len();
    let mut market = MarketState {
        living,
        edge_traffic: vec![0.; net.edges.len()],
        extra_traffic: vec![],
        through: vec![0.; n],
        sent: vec![[0.; GOOD_COUNT]; n],
        brought: vec![[0.; GOOD_COUNT]; n],
        exchanges: vec![],
        net,
        ledger,
    };

    for good in Good::ALL {
        market.trade_good(good, controls);
    }
    market.apply_required_partners(controls)?;
    inherit_cross_border_exchanges(&mut market, parent);

    let draw = Chance::for_seed(seed, "regional specialization");
    let livelihoods = build_livelihoods(&market, cultures_ix, controls, draw, parent)?;

    let mut traffic: Vec<(Id, Id, f64)> = market
        .net
        .edges
        .iter()
        .zip(&market.edge_traffic)
        .filter(|(_, &t)| t > 0.)
        .map(|(e, &t)| (living[e.a].id, living[e.b].id, t.round()))
        .collect();
    traffic.extend(market.extra_traffic);

    Ok(Economy {
        livelihoods,
        exchanges: market.exchanges,
        traffic,
    })
}

impl MarketState<'_> {
    fn trade_good(&mut self, good: Good, controls: &EconomyControls) {
        let g = good as usize;
        let sources: Vec<usize> = (0..self.living.len())
            .filter(|&k| self.ledger.supply[k][g] > 0.)
            .collect();
        if sources.is_empty() {
            return;
        }
        let reach = good.item().reach_m * (0.5 + controls.exchange_reach);
        let door_safe = good.item().door_safe;
        let open = |e: &TradeEdge| door_safe || e.mode != Mode::Door;
        let trips: Vec<_> = sources
            .iter()
            .map(|&k| self.net.journeys(k, &open))
            .collect();

        for m in 0..self.living.len() {
            let need = self.ledger.demand[m][g];
            if need <= 0. {
                continue;
            }
            let mut offers: Vec<(usize, f64, f64)> = sources
                .iter()
                .enumerate()
                .filter(|(si, &k)| k != m && trips[*si].cost[m].is_finite())
                .filter_map(|(si, &k)| {
                    let decay = (-trips[si].cost[m] / reach).exp();
                    (decay >= MIN_GRAVITY_FACTOR).then_some((
                        si,
                        self.ledger.supply[k][g] * decay,
                        decay,
                    ))
                })
                .filter(|&(_, w, _)| w > 0.)
                .collect();
            offers.sort_by(|a, b| b.1.total_cmp(&a.1));
            offers.truncate(MAX_SUPPLIERS);
            let total: f64 = offers.iter().map(|&(_, w, _)| w).sum();
            let best_decay: f64 = offers.iter().map(|&(_, _, d)| d).fold(0., f64::max);
            if total <= 0. || best_decay <= 0. {
                continue;
            }
            // Distance friction attenuates fulfilled volume when suppliers are far off,
            // so `exchange_reach` moves traded volume and distance monotonically.
            let fulfill = best_decay.powf(0.45).clamp(0., 1.);
            for (si, w, _) in offers {
                if w / total >= LEAST_SHARE {
                    let route = trips[si].route(&self.net, m);
                    self.ship(sources[si], m, good, need * fulfill * (w / total), &route);
                }
            }
        }
    }

    fn ship(&mut self, k: usize, m: usize, good: Good, volume: f64, route: &[usize]) {
        if volume <= 0. {
            return;
        }
        let worth = volume * good.item().value;
        let mut mode = Mode::Land;
        let mut longest = 0.;
        let mut at = k;
        for &ei in route {
            self.edge_traffic[ei] += worth;
            let edge = &self.net.edges[ei];
            let c = edge.cost_from(at);
            if c > longest {
                longest = c;
                mode = edge.mode;
            }
            at = edge.other(at);
            if at != m {
                self.through[at] += worth;
            }
        }
        // Store volume (loads), NOT worth, so value is applied exactly once downstream.
        self.sent[k][good as usize] += volume;
        self.brought[m][good as usize] += volume;
        let (from, to) = (self.living[k].id, self.living[m].id);
        self.exchanges.push(Exchange {
            id: Id::v5(child(from, &format!("{good:?} trade")), &to.to_bytes()),
            from,
            to,
            cargo: good,
            volume: volume.round().max(1.),
            mode,
        });
    }

    /// Authored required trading partners route over `TradeGraph` through `ship()` so they
    /// generate real mode, edge traffic, and transit wealth.
    fn apply_required_partners(&mut self, controls: &EconomyControls) -> Result<(), String> {
        for &(from, to) in &controls.partners {
            let (Some(k), Some(m)) = (
                self.living.iter().position(|s| s.id == from),
                self.living.iter().position(|s| s.id == to),
            ) else {
                return Err("A required trading partner is not on this map".into());
            };
            let cargo = Good::ALL
                .into_iter()
                .max_by(|a, b| {
                    self.ledger.produced[k][*a as usize]
                        .total_cmp(&self.ledger.produced[k][*b as usize])
                })
                .unwrap_or(Good::Cloth);
            let vol = self.ledger.demand[m][cargo as usize].max(50.);
            let door_safe = cargo.item().door_safe;
            let trips = self.net.journeys(k, &|e| door_safe || e.mode != Mode::Door);
            if trips.cost[m].is_finite() {
                let route = trips.route(&self.net, m);
                self.ship(k, m, cargo, vol, &route);
            } else {
                let worth = vol * cargo.item().value;
                self.sent[k][cargo as usize] += vol;
                self.brought[m][cargo as usize] += vol;
                self.extra_traffic.push((from, to, worth.round()));
                self.exchanges.push(Exchange {
                    id: Id::v5(child(from, "required trade"), &to.to_bytes()),
                    from,
                    to,
                    cargo,
                    volume: vol.round().max(1.),
                    mode: Mode::Land,
                });
            }
        }
        Ok(())
    }
}

fn inherit_cross_border_exchanges(market: &mut MarketState<'_>, parent: Option<&Economy>) {
    let here: BTreeSet<Id> = market.living.iter().map(|s| s.id).collect();
    for e in parent.into_iter().flat_map(|p| &p.exchanges) {
        if here.contains(&e.from) != here.contains(&e.to) {
            market.exchanges.push(e.clone());
        }
    }
}

fn build_livelihoods(
    market: &MarketState<'_>,
    cultures_ix: &CultureLookup<'_>,
    controls: &EconomyControls,
    draw: Chance,
    parent: Option<&Economy>,
) -> Result<Vec<Livelihood>, String> {
    let n = market.living.len();
    let mut raw_earn = Vec::with_capacity(n);
    let mut gov_ineq = Vec::with_capacity(n);

    for k in 0..n {
        let s = market.living[k];
        let people = s.census.unwrap_or(1).max(1) as f64;
        // Single multiplication by Good::value() (fixes the value^2 bug!).
        let export_worth: f64 = Good::ALL
            .iter()
            .map(|&g| market.sent[k][g as usize] * g.item().value)
            .sum();
        let earned = export_worth + market.through[k] * 0.30;
        raw_earn.push((earned / people).ln_1p());
        let gov = cultures_ix
            .at(s.center)?
            .map_or(Governance::Kingship, |h| h.people.ways.governance);
        gov_ineq.push(gov.item().inequality_mod);
    }

    let mean_earn = raw_earn.iter().sum::<f64>() / (n.max(1) as f64);
    let mut out = Vec::with_capacity(n);
    for k in 0..n {
        let s = market.living[k];
        let local = draw.about(&s.id.to_bytes());
        let (trade, secondary) = rank_sectors(market, k, controls, local, parent);
        let spread = (controls.inequality + gov_ineq[k]).clamp(0.05, 1.0);
        let dev = (raw_earn[k] - mean_earn) * (0.25 + 0.55 * spread)
            + spread * 0.18 * local.signed([0., 7.]);
        let prosperity = (controls.prosperity + dev).clamp(0.05, 1.0);
        let exports = top_goods(&market.sent[k], 4);
        let imports = top_goods(&market.brought[k], 4);
        out.push(Livelihood {
            settlement: s.id,
            center: s.center,
            trade,
            secondary,
            prosperity,
            practices: market.ledger.practices[k].clone(),
            exports,
            imports,
            transit: market.through[k].round(),
        });
    }
    Ok(out)
}

fn rank_sectors(
    market: &MarketState<'_>,
    k: usize,
    controls: &EconomyControls,
    local: Chance,
    parent: Option<&Economy>,
) -> (Trade, Trade) {
    let s = market.living[k];
    let mut sectors: BTreeMap<Trade, f64> = BTreeMap::new();
    for good in Good::ALL {
        let gi = good as usize;
        // Count gross production once, plus a 0.5 export-specialization weight (no double-count!).
        let vol = market.ledger.produced[k][gi] + 0.5 * market.sent[k][gi];
        let facts = good.item();
        *sectors.entry(facts.sector).or_default() += vol * facts.value;
    }
    let people = s.census.unwrap_or(1) as f64;
    *sectors.entry(Trade::Transport).or_default() += market.through[k] * 0.35;
    *sectors.entry(Trade::Service).or_default() += people * 0.02 * s.development;

    let jitter_amp = (1. - controls.specialization) * 0.85;
    let mut ranked: Vec<(Trade, f64)> = sectors
        .into_iter()
        .map(|(t, v)| {
            (
                t,
                v * (1. + jitter_amp * local.signed([t as usize as f64, 1.])),
            )
        })
        .collect();
    ranked.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));

    let inherited = parent.and_then(|p| p.livelihood(s.id));
    let trade = controls
        .roles
        .get(&s.id)
        .copied()
        .or(inherited.map(|r| r.trade))
        .or(ranked.first().map(|r| r.0))
        .unwrap_or(Trade::Service);
    let secondary = ranked
        .iter()
        .map(|r| r.0)
        .find(|t| *t != trade)
        .unwrap_or(Trade::Service);
    (trade, secondary)
}

fn top_goods(volumes: &[f64; GOOD_COUNT], limit: usize) -> Vec<Good> {
    let mut list: Vec<(Good, f64)> = Good::ALL
        .iter()
        .map(|&g| (g, volumes[g as usize] * g.item().value))
        .filter(|&(_, w)| w > 0.)
        .collect();
    list.sort_by(|a, b| b.1.total_cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    list.into_iter().take(limit).map(|(g, _)| g).collect()
}
