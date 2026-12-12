import type {
  CatalogueListing,
  CatalogueReader,
  ItemOdds,
  OddsRequest,
  ReadOptions,
} from "@atlas/map";
import { Decoder, Encoder } from "cbor-x";
import { cborOptions } from "./cbor";
import { cborHeaders, type TokenProvider } from "./httpAuth";

export type CatalogueCall = { method: "list" } | { method: "odds"; request: OddsRequest };
type Transport = (call: CatalogueCall, options?: ReadOptions) => Promise<unknown>;
export class RpcCatalogueReader implements CatalogueReader {
  constructor(private send: Transport) {}
  async list(options?: ReadOptions) {
    return (await this.send({ method: "list" }, options)) as CatalogueListing[];
  }
  async odds(request: OddsRequest, options?: ReadOptions) {
    return (await this.send({ method: "odds", request }, options)) as ItemOdds[];
  }
}
export function httpCatalogueReader(
  baseUrl: string,
  getAccessToken?: TokenProvider
): CatalogueReader {
  const endpoint = new URL("api/catalogues", baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`);
  const encoder = new Encoder({ useRecords: false });
  const decoder = new Decoder(cborOptions);
  return new RpcCatalogueReader(async (call, options) => {
    const response = await fetch(endpoint, {
      method: "POST",
      signal: options?.signal,
      headers: await cborHeaders(getAccessToken),
      body: new Uint8Array(encoder.encode(call)),
    });
    if (!response.ok) {
      const error = (await response.json()) as { message?: string };
      throw new Error(error.message ?? `Catalogue request failed (${response.status}).`);
    }
    return decoder.decode(new Uint8Array(await response.arrayBuffer()));
  });
}
