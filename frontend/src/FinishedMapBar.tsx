import type { FinishedMapModel } from "./FinishedMapEditor";
import { FinishedSave } from "./FinishedSave";
import { download } from "./download";

export function FinishedMapBar({ model }: { model: FinishedMapModel }) {
  const { props, map, context, value, navigation, setError } = model;
  return (
    <div className="finished-map-bar" aria-label="Current map controls" role="region">
      <nav aria-label="Map navigation" className="finished-map-location">
        <span>{map.realScale ? "Real-scale map" : map.parent ? "Regional map" : "World map"}</span>
      </nav>
      <div className="finished-map-actions" role="group" aria-label="Map actions">
        <FinishedSave
          {...props}
          value={value}
          navigation={navigation.state}
          edits={map.realScale?.edits ?? 0}
        />
        <button
          onClick={() =>
            void context.maps
              .export(map.reference, "geojson")
              .then(
                (asset) =>
                  download(
                    `${map.name}.geojson`,
                    new Blob([new Uint8Array(asset.bytes)], { type: asset.mediaType })
                  ),
                setError
              )
          }
        >
          Export GIS
        </button>
        <GenerationAction model={model} />
      </div>
    </div>
  );
}

function GenerationAction({ model }: { model: FinishedMapModel }) {
  const { map, props } = model;
  if (map.realScale?.kind === "authored" && ["world", "region"].includes(map.profile))
    return <button onClick={props.generation.regenerate}>Generate from authored coasts</button>;
  return (
    <button
      onClick={model.canGenerate ? () => model.setPanel("generation") : props.generation.regenerate}
      disabled={map.state !== "complete" || !!map.realScale?.edits}
      title={map.realScale?.edits ? "Edited by hand; regenerating would replace it" : undefined}
    >
      Regenerate map
    </button>
  );
}
