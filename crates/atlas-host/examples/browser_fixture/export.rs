//! Supply the exact same publication inputs to the Python PostGIS test host.
use super::*;
use serde::Serialize;

#[derive(Serialize)]
struct Supplied {
    descriptor: MapDescriptor,
    batches: Vec<PublicationBatch>,
    additional: Vec<(Vec<MapLayer>, PublishedAsset)>,
}

#[derive(Default)]
struct Capture(Vec<Supplied>);

impl Publisher for Capture {
    fn begin(&mut self, map: &MapDescriptor, _: Option<&MapRef>, _: bool) -> io::Result<()> {
        self.0.push(Supplied {
            descriptor: map.clone(),
            batches: Vec::new(),
            additional: Vec::new(),
        });
        Ok(())
    }
    fn append(&mut self, _: &MapRef, batch: PublicationBatch) -> io::Result<()> {
        self.0.last_mut().expect("open fixture").batches.push(batch);
        Ok(())
    }
    fn add_layers(
        &mut self,
        _: &MapRef,
        layers: &[MapLayer],
        asset: PublishedAsset,
    ) -> io::Result<()> {
        self.0
            .last_mut()
            .expect("open fixture")
            .additional
            .push((layers.to_vec(), asset));
        Ok(())
    }
    fn finish(&mut self, _: &MapRef) -> io::Result<()> {
        Ok(())
    }
    fn discard(&mut self, _: &MapRef) -> io::Result<()> {
        Err(io::Error::other("Invalid fixture"))
    }
}

pub fn write(root: &Path) -> io::Result<()> {
    fs::create_dir_all(root.join("map-assets"))?;
    let mut capture = Capture::default();
    let (refs, saved) = supply(&mut capture, &MapFiles::new(root.join("map-assets")))?;
    let stream = fs::File::create_new(root.join("maps.json"))?;
    serde_json::to_writer(io::BufWriter::new(stream), &(refs, saved, capture.0))?;
    Ok(())
}
