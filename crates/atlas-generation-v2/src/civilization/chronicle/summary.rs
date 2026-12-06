//! Compact, human-readable chronicle printer (~40 lines) so any world's full
//! civilizational history can be audited directly.
use super::*;

pub(crate) fn format(c: &WorldChronicle) -> String {
    let mut lines: Vec<String> = Vec::with_capacity(48);
    let living_realms = c.realms.iter().filter(|r| r.living).count();
    let fallen_realms = c.realms.iter().filter(|r| !r.living).count();
    let ruins = c
        .places
        .iter()
        .filter(|p| p.status == PlaceStatus::Ruined)
        .count();
    let contested = c
        .places
        .iter()
        .filter(|p| p.status == PlaceStatus::Contested)
        .count();
    lines.push(format!(
        "WORLD CHRONICLE — {:.2}M km² habitable | {} latent loci -> {} World places ({} living, {} contested, {} ruined)",
        c.habitable_land_km2 / 1e6,
        c.loci.len(),
        c.places.len(),
        c.places.len().saturating_sub(ruins + contested),
        contested,
        ruins
    ));
    let peoples_summary: Vec<String> = c
        .peoples
        .iter()
        .map(|p| {
            format!(
                "{}({})",
                p.ancestry.leaning().plural,
                if p.seat_locus.is_some() {
                    "seat"
                } else {
                    "rural"
                }
            )
        })
        .collect();
    lines.push(format!(
        "Cast: {} peoples [{}] | {} living realms, {} fallen powers",
        c.peoples.len(),
        peoples_summary.join(", "),
        living_realms,
        fallen_realms
    ));
    for (i, place) in c.places.iter().enumerate() {
        let status = match place.status {
            PlaceStatus::Living => "living",
            PlaceStatus::Contested => "CONTESTED",
            PlaceStatus::Ruined => "RUINED",
        };
        let beats: Vec<&str> = place.events.iter().map(|e| e.summary.as_str()).collect();
        let label = place
            .name
            .as_deref()
            .unwrap_or_else(|| place.primary_role.label());
        lines.push(format!(
            "  {:2}. [{}] {} ({:.0}k, {:.0}k) — {}",
            i + 1,
            status,
            label,
            place.at[0] / 1_000.,
            place.at[1] / 1_000.,
            beats.join(" -> ")
        ));
    }
    lines.join("\n")
}
