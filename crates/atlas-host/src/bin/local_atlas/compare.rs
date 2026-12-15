//! Compare the geology that each accepted map actually published.
use crate::{client::Server, report::features};
use atlas_map::{HistoryEntry, MapRef};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    io,
};

struct Inventory {
    revisions: BTreeMap<String, String>,
    kinds: BTreeMap<(String, String), usize>,
}
impl Inventory {
    fn read(server: &Server, reference: &MapRef) -> io::Result<Self> {
        let map: Value = server.call("maps/read", &json!({"method":"open","args":[reference]}))?;
        let primary_space = map["primarySpaceId"]
            .as_str()
            .ok_or_else(|| io::Error::other("maps/read open reply missing primarySpaceId"))?;
        let mut revisions = BTreeMap::new();
        let mut cursor = None;
        loop {
            let page: atlas_host::geology::Page<HistoryEntry> = server.call(
                "maps/read",
                &json!({"method":"history","args":[reference,cursor]}),
            )?;
            revisions.extend(page.items.into_iter().map(|r| (r.title, r.id.to_string())));
            cursor = page.next;
            if cursor.is_none() {
                break;
            }
        }
        let mut kinds = BTreeMap::new();
        features(server, reference, primary_space, None, |f| {
            *kinds.entry((f.layer_id, f.kind)).or_default() += 1;
        })?;
        Ok(Self { revisions, kinds })
    }
}
pub fn compare(server: &Server, maps: [(&str, &MapRef); 2]) -> io::Result<()> {
    let [(first, a), (second, b)] = maps;
    let (a, b) = (Inventory::read(server, a)?, Inventory::read(server, b)?);
    println!("{first} against {second}");
    for owner in a
        .revisions
        .keys()
        .chain(b.revisions.keys())
        .collect::<BTreeSet<_>>()
    {
        let before = a.revisions.get(owner).map_or("absent", String::as_str);
        let after = b.revisions.get(owner).map_or("absent", String::as_str);
        if before == after {
            println!("  {owner}: shared {before}");
        } else {
            println!("  {owner}: {before} -> {after}");
        }
    }
    println!("layer / feature kind\t{first}\t{second}");
    for key in a
        .kinds
        .keys()
        .chain(b.kinds.keys())
        .collect::<BTreeSet<_>>()
    {
        println!(
            "{} / {}\t{}\t{}",
            key.0,
            key.1,
            a.kinds.get(key).copied().unwrap_or_default(),
            b.kinds.get(key).copied().unwrap_or_default()
        );
    }
    Ok(())
}
