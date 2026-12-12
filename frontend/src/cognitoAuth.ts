import type { HostedRuntimeConfig } from "./hostedConfig";

export interface CognitoSession {
  accessToken: string;
  idToken: string;
  refreshToken: string;
  expiresAt: number;
  email: string | null;
}

const SESSION_KEY = "vv.cognito.session";
const PKCE_KEY = "vv.cognito.pkce";

interface PendingPkce {
  verifier: string;
  state: string;
  returnSearch: string;
}

function cognitoBase(domain: string): string {
  const clean = domain.replace(/\/+$/, "");
  return clean.startsWith("http://") || clean.startsWith("https://") ? clean : `https://${clean}`;
}

function redirectUri(): string {
  return `${window.location.origin}/`;
}

function base64Url(bytes: Uint8Array): string {
  let binary = "";
  for (const b of bytes) binary += String.fromCharCode(b);
  return btoa(binary).replace(/\+/g, "-").replace(/\//g, "_").replace(/=+$/, "");
}

function randomToken(byteCount: number): string {
  const bytes = new Uint8Array(byteCount);
  crypto.getRandomValues(bytes);
  return base64Url(bytes);
}

async function sha256Challenge(verifier: string): Promise<string> {
  const digest = await crypto.subtle.digest("SHA-256", new TextEncoder().encode(verifier));
  return base64Url(new Uint8Array(digest));
}

function decodeEmail(idToken: string): string | null {
  try {
    const payload = idToken.split(".")[1];
    if (!payload) return null;
    const normalized = payload.replace(/-/g, "+").replace(/_/g, "/");
    const parsed = JSON.parse(atob(normalized)) as { email?: string; "cognito:username"?: string };
    return parsed.email ?? parsed["cognito:username"] ?? null;
  } catch {
    return null;
  }
}

// The session lives in localStorage so it survives closing the tab: the
// refresh token lasts 30 days, the managed login cookie about an hour.
export function readCognitoSession(): CognitoSession | null {
  const raw = window.localStorage.getItem(SESSION_KEY);
  if (!raw) return null;
  try {
    const parsed = JSON.parse(raw) as CognitoSession;
    return parsed.accessToken ? parsed : null;
  } catch {
    return null;
  }
}

function saveSession(session: CognitoSession | null) {
  if (session) window.localStorage.setItem(SESSION_KEY, JSON.stringify(session));
  else window.localStorage.removeItem(SESSION_KEY);
}

export async function startCognitoSignIn(config: HostedRuntimeConfig) {
  const verifier = randomToken(32);
  const state = randomToken(16);
  const challenge = await sha256Challenge(verifier);
  const pending: PendingPkce = { verifier, state, returnSearch: window.location.search };
  window.sessionStorage.setItem(PKCE_KEY, JSON.stringify(pending));
  const params = new URLSearchParams({
    client_id: config.cognitoClientId,
    response_type: "code",
    scope: "openid email profile",
    redirect_uri: redirectUri(),
    code_challenge: challenge,
    code_challenge_method: "S256",
    state,
  });
  window.location.assign(`${cognitoBase(config.cognitoDomain)}/oauth2/authorize?${params}`);
}

export function startCognitoSignOut(config: HostedRuntimeConfig) {
  saveSession(null);
  const params = new URLSearchParams({
    client_id: config.cognitoClientId,
    logout_uri: redirectUri(),
  });
  window.location.assign(`${cognitoBase(config.cognitoDomain)}/logout?${params}`);
}

async function exchangeToken(
  config: HostedRuntimeConfig,
  body: URLSearchParams,
  fallbackRefresh = ""
): Promise<CognitoSession> {
  const response = await fetch(`${cognitoBase(config.cognitoDomain)}/oauth2/token`, {
    method: "POST",
    headers: { "Content-Type": "application/x-www-form-urlencoded" },
    body,
  });
  if (!response.ok) throw new Error(`Sign-in token exchange failed (${response.status}).`);
  const data = (await response.json()) as {
    access_token: string;
    id_token?: string;
    refresh_token?: string;
    expires_in?: number;
  };
  const idToken = data.id_token ?? "";
  const session: CognitoSession = {
    accessToken: data.access_token,
    idToken,
    refreshToken: data.refresh_token ?? fallbackRefresh,
    expiresAt: Date.now() + (data.expires_in ?? 3600) * 1000,
    email: decodeEmail(idToken),
  };
  saveSession(session);
  return session;
}

export async function completeCognitoCallback(
  config: HostedRuntimeConfig
): Promise<CognitoSession | null> {
  const params = new URLSearchParams(window.location.search);
  const code = params.get("code");
  const state = params.get("state");
  if (!code) return readCognitoSession();

  const rawPending = window.sessionStorage.getItem(PKCE_KEY);
  window.sessionStorage.removeItem(PKCE_KEY);
  if (!rawPending) throw new Error("Sign-in state expired. Please try signing in again.");
  const pending = JSON.parse(rawPending) as PendingPkce;
  if (pending.state !== state) throw new Error("Sign-in state mismatch. Please try again.");

  const session = await exchangeToken(
    config,
    new URLSearchParams({
      grant_type: "authorization_code",
      client_id: config.cognitoClientId,
      code,
      redirect_uri: redirectUri(),
      code_verifier: pending.verifier,
    })
  );
  window.history.replaceState(null, "", window.location.pathname + pending.returnSearch);
  return session;
}

export async function getValidAccessToken(config: HostedRuntimeConfig): Promise<string | null> {
  const session = readCognitoSession();
  if (!session) return null;
  if (Date.now() < session.expiresAt - 60_000) return session.accessToken;
  if (!session.refreshToken) {
    saveSession(null);
    return null;
  }
  const refreshed = await exchangeToken(
    config,
    new URLSearchParams({
      grant_type: "refresh_token",
      client_id: config.cognitoClientId,
      refresh_token: session.refreshToken,
    }),
    session.refreshToken
  );
  return refreshed.accessToken;
}
