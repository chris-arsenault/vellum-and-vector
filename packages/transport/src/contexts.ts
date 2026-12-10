import type {
  ContextManagement,
  ContextInventory,
  DeleteContext,
  StoredContext,
} from "@atlas/context";
import type { ReadOptions } from "@atlas/map";
import { Decoder, Encoder } from "cbor-x";
import { cborOptions } from "./cbor";
import { cborHeaders, type TokenProvider } from "./httpAuth";

export type ContextCall =
  { method: "maps" | "list" } | { method: "delete"; request: DeleteContext };
type Transport = (call: ContextCall, options?: ReadOptions) => Promise<unknown>;
export class RpcContextManagement implements ContextManagement {
  constructor(private send: Transport) {}
  async maps(options?: ReadOptions) {
    return (await this.send({ method: "maps" }, options)) as StoredContext[];
  }
  async list(options?: ReadOptions) {
    return (await this.send({ method: "list" }, options)) as ContextInventory;
  }
  async delete(request: DeleteContext, options?: ReadOptions) {
    return (await this.send({ method: "delete", request }, options)) as ContextInventory;
  }
}
export function httpContextManagement(
  baseUrl: string,
  getAccessToken?: TokenProvider
): ContextManagement {
  const endpoint = new URL("api/contexts", baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`);
  const encoder = new Encoder({ useRecords: false });
  const decoder = new Decoder(cborOptions);
  return new RpcContextManagement(async (call, options) => {
    const response = await fetch(endpoint, {
      method: "POST",
      signal: options?.signal,
      headers: await cborHeaders(getAccessToken),
      body: new Uint8Array(encoder.encode(call)),
    });
    if (!response.ok) {
      const error = (await response.json()) as { message?: string };
      throw new Error(error.message ?? `Context request failed (${response.status}).`);
    }
    return decoder.decode(new Uint8Array(await response.arrayBuffer()));
  });
}
