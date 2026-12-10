export type TokenProvider = () => Promise<string | null>;

/** Build standard CBOR request headers, attaching an OAuth Bearer token when signed in. */
export async function cborHeaders(getAccessToken?: TokenProvider): Promise<Record<string, string>> {
  const headers: Record<string, string> = {
    "Content-Type": "application/cbor",
    Accept: "application/cbor",
  };
  const token = await getAccessToken?.();
  if (token) headers.Authorization = `Bearer ${token}`;
  return headers;
}

/** Build JSON request headers, attaching an OAuth Bearer token when signed in. */
export async function jsonHeaders(
  getAccessToken?: TokenProvider,
  hasBody = false
): Promise<Record<string, string>> {
  const headers: Record<string, string> = { Accept: "application/json" };
  if (hasBody) headers["Content-Type"] = "application/json";
  const token = await getAccessToken?.();
  if (token) headers.Authorization = `Bearer ${token}`;
  return headers;
}
