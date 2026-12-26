"use client";

import React, { createContext, useCallback, useContext, useEffect, useState } from "react";
import { api } from "@/lib/api";
import type { HealthResponse, Locale } from "@/lib/types";

interface AppContextValue {
  locale: Locale;
  setLocale: (loc: Locale) => void;
  adminKey: string;
  setAdminKey: (key: string) => void;
  rememberAdminSession: boolean;
  setRememberAdminSession: (remember: boolean) => void;
  clearAdminKey: () => void;
  health: HealthResponse | null;
  healthError: string | null;
  refreshHealth: () => Promise<void>;
}

const AppContext = createContext<AppContextValue | null>(null);

const LOCALE_STORAGE_KEY = "dc_locale";
const ADMIN_SESSION_KEY = "dc_admin_key_session";

export function AppProvider({ children }: { children: React.ReactNode }) {
  const [locale, setLocaleState] = useState<Locale>("es");
  const [adminKey, setAdminKeyState] = useState<string>("");
  const [rememberAdminSession, setRememberState] = useState<boolean>(false);
  const [health, setHealth] = useState<HealthResponse | null>(null);
  const [healthError, setHealthError] = useState<string | null>(null);

  useEffect(() => {
    try {
      const savedLocale = window.localStorage.getItem(LOCALE_STORAGE_KEY);
      if (savedLocale === "en" || savedLocale === "es") {
        setLocaleState(savedLocale);
      }
      const savedSessionKey = window.sessionStorage.getItem(ADMIN_SESSION_KEY);
      if (savedSessionKey) {
        setAdminKeyState(savedSessionKey);
        setRememberState(true);
      }
    } catch {
      // Storage unavailable
    }
  }, []);

  const setLocale = useCallback((loc: Locale) => {
    setLocaleState(loc);
    try {
      window.localStorage.setItem(LOCALE_STORAGE_KEY, loc);
    } catch {
      // ignore
    }
  }, []);

  const setAdminKey = useCallback(
    (key: string) => {
      setAdminKeyState(key);
      try {
        if (rememberAdminSession && key.trim()) {
          window.sessionStorage.setItem(ADMIN_SESSION_KEY, key.trim());
        } else {
          window.sessionStorage.removeItem(ADMIN_SESSION_KEY);
        }
      } catch {
        // ignore
      }
    },
    [rememberAdminSession]
  );

  const setRememberAdminSession = useCallback(
    (remember: boolean) => {
      setRememberState(remember);
      try {
        if (remember && adminKey.trim()) {
          window.sessionStorage.setItem(ADMIN_SESSION_KEY, adminKey.trim());
        } else {
          window.sessionStorage.removeItem(ADMIN_SESSION_KEY);
        }
      } catch {
        // ignore
      }
    },
    [adminKey]
  );

  const clearAdminKey = useCallback(() => {
    setAdminKeyState("");
    setRememberState(false);
    try {
      window.sessionStorage.removeItem(ADMIN_SESSION_KEY);
    } catch {
      // ignore
    }
  }, []);

  const refreshHealth = useCallback(async () => {
    try {
      const data = await api.health();
      setHealth(data);
      setHealthError(null);
    } catch (err) {
      setHealth(null);
      setHealthError(err instanceof Error ? err.message : "offline");
    }
  }, []);

  useEffect(() => {
    void refreshHealth();
    const timer = window.setInterval(() => {
      void refreshHealth();
    }, 30000);
    return () => window.clearInterval(timer);
  }, [refreshHealth]);

  return (
    <AppContext.Provider
      value={{
        locale,
        setLocale,
        adminKey,
        setAdminKey,
        rememberAdminSession,
        setRememberAdminSession,
        clearAdminKey,
        health,
        healthError,
        refreshHealth,
      }}
    >
      {children}
    </AppContext.Provider>
  );
}

export function useAppContext(): AppContextValue {
  const ctx = useContext(AppContext);
  if (!ctx) {
    throw new Error("useAppContext must be used inside AppProvider");
  }
  return ctx;
}
