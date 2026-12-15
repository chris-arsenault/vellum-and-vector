import { useCallback, useEffect, useState } from "react";
import {
  completeCognitoCallback,
  getValidAccessToken,
  readCognitoSession,
  startCognitoSignIn,
  startCognitoSignOut,
  type CognitoSession,
} from "./cognitoAuth";
import { readHostedConfig, type HostedRuntimeConfig } from "./hostedConfig";

export interface HostedAuthState {
  config: HostedRuntimeConfig | null;
  ready: boolean;
  session: CognitoSession | null;
  error: unknown;
  signIn(): void;
  signOut(): void;
  getAccessToken(): Promise<string | null>;
}

export function useHostedAuth(): HostedAuthState {
  const [config] = useState<HostedRuntimeConfig | null>(() => readHostedConfig());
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
    void startCognitoSignIn(config).catch(setError);
  }, [config]);

  const signOut = useCallback(() => {
    if (!config) return;
    startCognitoSignOut(config);
  }, [config]);

  const getAccessToken = useCallback(async () => {
    if (!config) return null;
    return getValidAccessToken(config);
  }, [config]);

  return {
    config,
    ready,
    session,
    error,
    signIn,
    signOut,
    getAccessToken,
  };
}
