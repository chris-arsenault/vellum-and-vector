import type { CatalogueListing, ItemOdds, OddsRequest } from "./generatedCatalogues";
import type { ReadOptions } from "./services";

/** The engine's authored catalogues, read on whichever host the atlas runs on; no map is
 * needed (ADR 0027). */
export interface CatalogueReader {
  list(options?: ReadOptions): Promise<CatalogueListing[]>;
  /** Each item's weight and share for the inputs a reader set. */
  odds(request: OddsRequest, options?: ReadOptions): Promise<ItemOdds[]>;
}
