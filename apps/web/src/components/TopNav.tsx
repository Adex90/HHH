"use client";

import React from "react";
import Link from "next/link";
import { usePathname } from "next/navigation";
import { ShieldCheck, Scale, Terminal, Search } from "lucide-react";
import { useAppContext } from "./AppContext";
import { t } from "@/lib/i18n";

export function TopNav() {
  const pathname = usePathname();
  const { locale, setLocale, health, adminKey } = useAppContext();

  const navItems = [
    { href: "/", label: t(locale, "navStatus"), icon: Search },
    { href: "/verify", label: t(locale, "navVerify"), icon: ShieldCheck },
    { href: "/governance", label: t(locale, "navGovernance"), icon: Scale },
    { href: "/console", label: t(locale, "navConsole"), icon: Terminal },
  ];

  const isActive = (href: string) => {
    if (href === "/") return pathname === "/";
    return pathname.startsWith(href);
  };

  return (
    <header className="border-b border-ink bg-surface sticky top-0 z-40">
      <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8">
        <div className="flex flex-col md:flex-row md:items-center md:justify-between py-3 gap-3">
          {/* Brand masthead */}
          <Link href="/" className="flex items-center gap-3 group">
            <svg
              width="28"
              height="28"
              viewBox="0 0 32 32"
              fill="none"
              className="shrink-0"
              aria-hidden="true"
            >
              <rect width="32" height="32" fill="#0B0D10" />
              <rect x="6" y="6" width="20" height="20" stroke="#F7F6F2" strokeWidth="1.5" />
              <line x1="16" y1="6" x2="16" y2="26" stroke="#F7F6F2" strokeWidth="1.2" />
              <line x1="6" y1="16" x2="26" y2="16" stroke="#F7F6F2" strokeWidth="1.2" />
              <rect x="18" y="8" width="6" height="6" fill="#7A1C3E" />
            </svg>
            <div className="leading-tight">
              <div className="font-mono text-sm font-bold tracking-[0.16em] text-ink uppercase">
                Deontology Clearing
              </div>
              <div className="text-[10px] font-mono uppercase tracking-[0.06em] text-ink-subtle">
                {t(locale, "brandSubtitle")}
              </div>
            </div>
          </Link>

          {/* Status & Language Controls */}
          <div className="flex flex-wrap items-center gap-2">
            <span
              className={`inline-flex items-center gap-1.5 border px-2.5 py-1 font-mono text-[10px] font-semibold uppercase tracking-[0.08em] ${
                health
                  ? "border-forest bg-forest-tint text-forest"
                  : "border-crimson-deep bg-crimson-tint text-crimson-deep"
              }`}
            >
              <span
                className={`h-1.5 w-1.5 ${health ? "bg-forest" : "bg-crimson-deep"}`}
              />
              {health ? t(locale, "nodeOnline") : t(locale, "nodeOffline")}
              {health && <span className="opacity-70">v{health.version}</span>}
            </span>

            {health && (
              <span
                className={`border px-2 py-1 font-mono text-[10px] font-semibold uppercase tracking-[0.08em] ${
                  health.demo_mode
                    ? "border-amber bg-amber-tint text-amber"
                    : "border-ink bg-ink text-paper"
                }`}
              >
                {health.demo_mode ? t(locale, "demoActive") : t(locale, "prodMode")}
              </span>
            )}

            {adminKey && (
              <span className="border border-crimson bg-crimson-tint px-2 py-1 font-mono text-[10px] font-semibold uppercase tracking-[0.08em] text-crimson">
                ADMIN
              </span>
            )}

            <div className="inline-flex border border-ink" role="group" aria-label="Language">
              <button
                type="button"
                onClick={() => setLocale("es")}
                className={`px-2 py-1 font-mono text-[10px] font-semibold tracking-[0.08em] transition-colors ${
                  locale === "es" ? "bg-ink text-paper" : "bg-surface text-ink-muted hover:text-ink"
                }`}
              >
                ES
              </button>
              <button
                type="button"
                onClick={() => setLocale("en")}
                className={`px-2 py-1 font-mono text-[10px] font-semibold tracking-[0.08em] transition-colors border-l border-ink ${
                  locale === "en" ? "bg-ink text-paper" : "bg-surface text-ink-muted hover:text-ink"
                }`}
              >
                EN
              </button>
            </div>
          </div>
        </div>

        {/* Navigation Row */}
        <nav className="flex overflow-x-auto border-t border-rule -mb-px">
          {navItems.map((item) => {
            const Icon = item.icon;
            const active = isActive(item.href);
            return (
              <Link
                key={item.href}
                href={item.href}
                className={`inline-flex items-center gap-2 whitespace-nowrap border-b-2 px-4 py-2.5 font-mono text-[11px] font-semibold uppercase tracking-[0.09em] transition-colors ${
                  active
                    ? "border-crimson text-ink bg-paper/60"
                    : "border-transparent text-ink-muted hover:text-ink hover:border-rule"
                }`}
              >
                <Icon className="h-3.5 w-3.5" />
                {item.label}
              </Link>
            );
          })}
        </nav>
      </div>
    </header>
  );
}
