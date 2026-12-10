import { Decoder, Encoder } from "cbor-x";
import { RpcMapEditing } from "./mapEditing";
import { cborOptions } from "./cbor";
import { cborHeaders, type TokenProvider } from "./httpAuth";

export function httpMapEditing(baseUrl: string, getAccessToken?: TokenProvider) {
  const encoder = new Encoder({ useRecords: false }),
    decoder = new Decoder(cborOptions);
  const endpoint = new URL("api/maps/editing", baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`);
  return new RpcMapEditing(async (call, options) => {
    const response = await fetch(endpoint, {
      method: "POST",
      signal: options?.signal,
      headers: await cborHeaders(getAccessToken),
      body: new Uint8Array(encoder.encode(call)),
    });
    if (!response.ok) {
      const error = (await response.json()) as { message?: string };
      throw new Error(error.message ?? `Map editing failed (${response.status}).`);
    }
    return decoder.decode(new Uint8Array(await response.arrayBuffer()));
  });
}
