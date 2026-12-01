import { useEffect, useMemo, useRef } from "react";
import Feature from "ol/Feature.js";
import GeoJSON from "ol/format/GeoJSON.js";
import { getArea, getCenter, intersects } from "ol/extent.js";
import { LineString, MultiPoint, Polygon } from "ol/geom.js";
import VectorLayer from "ol/layer/Vector.js";
import VectorSource from "ol/source/Vector.js";
import { unByKey } from "ol/Observable.js";
import { Circle, Fill, Stroke, Style } from "ol/style.js";
import type { GeologyFeature } from "@atlas/map";
import type { PublishedMapEngine } from "./publishedMapEngine";
import type { Point } from "./geologySteps";

interface Props {
  engine: PublishedMapEngine | null;
  /** The shapes the open step made. */
  features: GeologyFeature[];
  selected: string;
  /** Points placed for the tool in use; `closed` joins the last back to the first. */
  points: Point[];
  closed: boolean;
  /** While a tool draws, a map click places a point; otherwise it selects the shape under it. */
  drawing: boolean;
  select(id: string): void;
  place(point: Point): void;
}
const casing = new Stroke({ color: "#fffdf2cc", width: 3 });
// A clear fill lets a click anywhere inside an outline select it. Point features, such as
// vents, springs and settlements, show as marks.
const plain = [
  new Style({
    stroke: casing,
    fill: new Fill({ color: "#ffffff01" }),
    image: new Circle({
      radius: 4,
      fill: new Fill({ color: "#fffdf2" }),
      stroke: new Stroke({ color: "#3d3327", width: 1.5 }),
    }),
  }),
  new Style({ stroke: new Stroke({ color: "#3d3327", width: 1 }) }),
];
const chosen = [
  new Style({ stroke: new Stroke({ color: "#2b2118", width: 5 }) }),
  new Style({
    stroke: new Stroke({ color: "#ffd84a", width: 3 }),
    fill: new Fill({ color: "#ffd84a2e" }),
    image: new Circle({
      radius: 6,
      fill: new Fill({ color: "#ffd84a" }),
      stroke: new Stroke({ color: "#2b2118", width: 2 }),
    }),
  }),
];
const sketch = [
  new Style({
    stroke: new Stroke({ color: "#2b2118", width: 4 }),
    fill: new Fill({ color: "#ffd84a26" }),
  }),
  new Style({ stroke: new Stroke({ color: "#ffd84a", width: 2, lineDash: [6, 4] }) }),
  new Style({
    image: new Circle({
      radius: 4.5,
      fill: new Fill({ color: "#ffd84a" }),
      stroke: new Stroke({ color: "#2b2118", width: 1.5 }),
    }),
    geometry: (feature) => feature.get("vertices") as MultiPoint,
  }),
];
function createLayers(engine: PublishedMapEngine) {
  const wrapX = engine.space.periodicWidth !== null;
  const outlines: VectorLayer = new VectorLayer({
    className: "geology-outlines",
    source: new VectorSource({ wrapX }),
    style: (feature) => (feature.getId() === outlines.get("chosen") ? chosen : plain),
  });
  const drawn = new VectorLayer({
    className: "geology-sketch",
    source: new VectorSource({ wrapX }),
    style: sketch,
  });
  return { outlines, drawn };
}
type Layers = ReturnType<typeof createLayers>;
const reader = new GeoJSON();

/**
 * Outlines of the open step's shapes and the points being placed, drawn over the published
 * map. The layers stay for the life of the map and only their contents change, so choosing
 * a control never repaints the terrain.
 */
export function GeologyOverlay(props: Props) {
  const { engine, features, selected, points, closed } = props;
  const layers = useMemo(() => (engine ? createLayers(engine) : null), [engine]);
  useEffect(() => {
    if (!engine || !layers) return;
    layers.outlines.setMap(engine.map);
    layers.drawn.setMap(engine.map);
    return () => {
      layers.outlines.setMap(null);
      layers.drawn.setMap(null);
    };
  }, [engine, layers]);
  useEffect(() => {
    const source = layers?.outlines.getSource();
    if (!source) return;
    source.clear();
    source.addFeatures(
      features.map((made) => {
        const feature = new Feature({ geometry: reader.readGeometry(made.geometry) ?? undefined });
        feature.setId(made.id);
        return feature;
      })
    );
  }, [layers, features]);
  useChosen(engine, layers, selected);
  useEffect(() => showSketch(layers, points, closed), [layers, points, closed]);
  useMapClicks(engine, layers, props);
  return null;
}
/** Marks the chosen shape. One chosen from the list while off screen is brought into view once. */
function useChosen(engine: PublishedMapEngine | null, layers: Layers | null, selected: string) {
  const shown = useRef("");
  useEffect(() => {
    if (!engine || !layers) return;
    layers.outlines.set("chosen", selected);
    layers.outlines.changed();
    if (shown.current === selected) return;
    shown.current = selected;
    const shape = layers.outlines.getSource()?.getFeatureById(selected)?.getGeometry();
    const view = engine.map.getView();
    if (shape && !intersects(shape.getExtent(), view.calculateExtent(engine.map.getSize())))
      view.animate({ center: getCenter(shape.getExtent()), duration: 250 });
  }, [engine, layers, selected]);
}
function showSketch(layers: Layers | null, points: Point[], closed: boolean) {
  const source = layers?.drawn.getSource();
  if (!source) return;
  source.clear();
  if (!points.length) return;
  const geometry =
    closed && points.length > 2 ? new Polygon([[...points, points[0]]]) : new LineString(points);
  source.addFeature(new Feature({ geometry, vertices: new MultiPoint(points) }));
}
function useMapClicks(engine: PublishedMapEngine | null, layers: Layers | null, props: Props) {
  const latest = useRef(props);
  useEffect(() => {
    latest.current = props;
  }, [props]);
  useEffect(() => {
    if (!engine || !layers) return;
    // OpenLayers combines two rapid clicks into a double click and omits both
    // singleclick events. A sketch needs each vertex as it is placed.
    const draw = engine.map.on("click", (event) => {
      if (latest.current.drawing) latest.current.place([event.coordinate[0], event.coordinate[1]]);
    });
    const zoom = engine.map.on("dblclick", () => !latest.current.drawing);
    const click = engine.map.on("singleclick", (event) => {
      const { drawing, select } = latest.current;
      if (drawing) return;
      // Shapes overlap, so the smallest one under the click is the one meant.
      const under: { id: string; area: number }[] = [];
      engine.map.forEachFeatureAtPixel(
        event.pixel,
        (feature) => {
          const area = getArea(feature.getGeometry()?.getExtent() ?? [0, 0, 0, 0]);
          under.push({ id: String(feature.getId()), area });
        },
        { layerFilter: (layer) => layer === layers.outlines, hitTolerance: 4 }
      );
      under.sort((a, b) => a.area - b.area);
      if (under[0]) select(under[0].id);
    });
    return () => unByKey([draw, zoom, click]);
  }, [engine, layers]);
}
