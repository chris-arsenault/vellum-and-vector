import { Decoder, Encoder } from "cbor-x";
import { RpcMapNavigation } from "./mapNavigation";
import { cborOptions } from "./cbor";
import { cborHeaders, type TokenProvider } from "./httpAuth";

export function httpMapNavigation(baseUrl: string, getAccessToken?: TokenProvider) {
  const encoder = new Encoder({ useRecords: false }),
    decoder = new Decoder(cborOptions);
  const endpoint = new URL("api/maps/navigation", baseUrl.endsWith("/") ? baseUrl : `${baseUrl}/`);
  return new RpcMapNavigation(async (call, options) => {
    const response = await fetch(endpoint, {
      method: "POST",
      signal: options?.signal,
      headers: await cborHeaders(getAccessToken),
      body: new Uint8Array(encoder.encode(call)),
    });
    if (!response.ok) {
      const error = (await response.json()) as { message?: string };
      throw new Error(error.message ?? `Map navigation failed (${response.status}).`);
    }
    return decoder.decode(new Uint8Array(await response.arrayBuffer()));
  });
}
