"""List an encoded raster among a map's layers."""

from collections.abc import Mapping
from dataclasses import dataclass
from uuid import uuid4

from atlas.maps.features import Asset
from atlas.maps.layout import Catalog, Descriptor, Layer, PackedDescriptor, Raster, RasterData


@dataclass(frozen=True)
class Sheet:
    """What a raster is called and where the layer list shows it."""

    id: str
    name: str
    path: list[str]

    def layer(
        self, m: Descriptor | PackedDescriptor, data: Mapping[str, object], size: int
    ) -> tuple[Layer, Asset]:
        asset = Asset(
            id=f"{m.reference.map_id}:{self.id}",
            media_type="image/tiff",
            location=f"{uuid4()}.tiff",
            byte_length=size,
            illustration=False,
        )
        layer = Layer(
            id=self.id,
            name=self.name,
            space_id=m.primary_space_id,
            bounds=m.bounds,
            attribution=[],
            catalog=Catalog(
                path=self.path,
                common=True,
                feature_types=[],
                default_style=None,
                presets=[],
                properties={},
                examples=[],
                geometries=[],
            ),
            source=Raster(
                kind="raster", data=RasterData.model_validate({**data, "assetId": asset.id})
            ),
        )
        return layer, asset


TERRAIN = Sheet("terrain", "Elevation", ["Terrain"])
