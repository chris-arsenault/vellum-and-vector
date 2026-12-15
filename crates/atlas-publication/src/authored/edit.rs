use super::{HeightArea, HeightLine, HeightPeak, Rect, Stroke, Terrain};
use serde::{Deserialize, Serialize};
use std::io;
use ts_rs::TS;

/// One change to the height grid of an authored map.
#[derive(Clone, Debug, Deserialize, Serialize, TS)]
#[serde(tag = "type", content = "value", rename_all = "camelCase")]
pub enum TerrainEdit {
    Stroke(Stroke),
    Line(HeightLine),
    Area(HeightArea),
    Peak(HeightPeak),
    /// Bring the heights back into line with the coasts, as after redrawing a landmass.
    Conform,
}
fn union(a: Rect, b: Rect) -> Rect {
    Rect {
        col0: a.col0.min(b.col0),
        row0: a.row0.min(b.row0),
        col1: a.col1.max(b.col1),
        row1: a.row1.max(b.row1),
    }
}

impl Terrain {
    pub fn apply_edit(
        &mut self,
        edit: &TerrainEdit,
        coasts: &[Vec<Vec<[f64; 2]>>],
    ) -> io::Result<Rect> {
        let rect = match edit {
            TerrainEdit::Stroke(stroke) => self.brush(stroke)?,
            TerrainEdit::Line(line) => self.apply_line(line)?,
            TerrainEdit::Area(area) => self.apply_area(area)?,
            TerrainEdit::Peak(peak) => self.apply_peak(peak)?,
            TerrainEdit::Conform => self.full(),
        };
        Ok(union(rect, self.conform(coasts, Some(rect))?))
    }
}
