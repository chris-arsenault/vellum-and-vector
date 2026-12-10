import { useCallback, useEffect, useState } from "react";
import {
  completeCognitoCallback,
  getValidAccessToken,
  readCognitoSession,
  startCognitoSignIn,
  startCognitoSignOut,
  type CognitoSession,
} from "./cognitoAuth";
import {
  prefersLocalMode,
  readHostedConfig,
  setPreferLocalMode,
  type HostedRuntimeConfig,
} from "./hostedConfig";

export interface HostedAuthState {
  config: HostedRuntimeConfig | null;
  ready: boolean;
  preferLocal: boolean;
  session: CognitoSession | null;
  error: unknown;
  signIn(): void;
  signOut(): void;
  toggleLocalMode(preferLocal: boolean): void;
  getAccessToken(): Promise<string | null>;
}

export function useHostedAuth(): HostedAuthState {
  const [config] = useState<HostedRuntimeConfig | null>(() => readHostedConfig());
  const [preferLocal, setPreferLocal] = useState<boolean>(() => prefersLocalMode());
  const [session, setSession] = useState<CognitoSession | null>(() => readCognitoSession());
  const [ready, setReady] = useState<boolean>(() => config === null);
  const [error, setError] = useState<unknown>(null);

  useEffect(() => {
    if (!config) return;
    let active = true;
    void completeCognitoCallback(config)
      .then((resolved) => {
        if (!active) return;
        setSession(resolved);
        setReady(true);
      })
      .catch((err: unknown) => {
        if (!active) return;
        setError(err);
        setReady(true);
      });
    return () => {
      active = false;
    };
  }, [config]);

  const signIn = useCallback(() => {
    if (!config) return;
    setPreferLocalMode(false);
    void startCognitoSignIn(config).catch(setError);
  }, [config]);

  const signOut = useCallback(() => {
    if (!config) return;
    startCognitoSignOut(config);
  }, [config]);

  const toggleLocalMode = useCallback((nextLocal: boolean) => {
    setPreferLocalMode(nextLocal);
    setPreferLocal(nextLocal);
  }, []);

  const getAccessToken = useCallback(async () => {
    if (!config) return null;
    return getValidAccessToken(config);
  }, [config]);

  return {
    config,
    ready,
    preferLocal,
    session,
    error,
    signIn,
    signOut,
    toggleLocalMode,
    getAccessToken,
  };
}
