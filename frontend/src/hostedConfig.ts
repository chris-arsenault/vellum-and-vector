export interface HostedRuntimeConfig {
  apiBaseUrl: string;
  cognitoDomain: string;
  cognitoUserPoolId: string;
  cognitoClientId: string;
  mcpUrl: string;
}

declare global {
  interface Window {
    __APP_CONFIG__?: Partial<HostedRuntimeConfig>;
  }
}

export function readHostedConfig(): HostedRuntimeConfig | null {
  const raw = window.__APP_CONFIG__;
  if (!raw?.apiBaseUrl || !raw.cognitoClientId || !raw.cognitoDomain) return null;
  return {
    apiBaseUrl: raw.apiBaseUrl,
    cognitoDomain: raw.cognitoDomain,
    cognitoUserPoolId: raw.cognitoUserPoolId ?? "",
    cognitoClientId: raw.cognitoClientId,
    mcpUrl: raw.mcpUrl ?? "",
  };
}

export function readRequestedMapId(): string | null {
  const value = new URLSearchParams(window.location.search).get("map")?.trim();
  return value ? value : null;
}

export function syncMapUrl(mapId: string | null) {
  const url = new URL(window.location.href);
  if (mapId) url.searchParams.set("map", mapId);
  else url.searchParams.delete("map");
  window.history.replaceState(null, "", url.pathname + url.search + url.hash);
}
