import { useState } from "react";
import type { CityChoice, MapDescriptor, RealScaleChoice, RegionSelection } from "@atlas/map";
import type { PublishedFeature } from "./publishedAppearance";
import { citySelection, districtChoice, districtSelection, streetSelection } from "./cityMaps";

interface Props {
  map: MapDescriptor;
  feature: PublishedFeature;
  open(
    selection: RegionSelection,
    name: string,
    realScale?: RealScaleChoice,
    city?: CityChoice
  ): void;
}
/** Opens a city map for city-scale settlements, or directly opens Street view for smaller towns and districts. */
export function CityOpen({ map, feature, open }: Props) {
  const [name, setName] = useState(feature.name);
  const [countryside, setCountryside] = useState(true);
  const city = citySelection(map, feature);
  const street = streetSelection(map, feature);
  const district = districtSelection(map, feature);
  if (!city && !street && !district) return null;
  const label = city
    ? "Generate city map"
    : street
      ? "Generate street map"
      : "Generate district map";
  return (
    <div className="city-refinement-action">
      <label>
        Map name
        <input value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      {city && (
        <label>
          <input
            type="checkbox"
            checked={countryside}
            onChange={(event) => setCountryside(event.target.checked)}
          />
          Include surrounding countryside
        </label>
      )}
      <button
        className="primary"
        type="button"
        disabled={!name.trim()}
        onClick={() => {
          if (city) {
            const framing = countryside ? "sheet" : "outline";
            open(city.selection, name.trim(), undefined, { ...city.city, framing });
          } else if (street) {
            open(street.selection, name.trim(), street.realScale);
          } else if (district) {
            open(district, name.trim(), districtChoice);
          }
        }}
      >
        {label}
      </button>
    </div>
  );
}
