"use client";

import React from "react";
import { t } from "@/lib/i18n";
import { useAppContext } from "./AppContext";

export function Footer() {
  const { locale } = useAppContext();
  return (
    <footer className="border-t border-rule bg-surface mt-16">
      <div className="mx-auto max-w-7xl px-4 sm:px-6 lg:px-8 py-5 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-2 text-[10px] font-mono text-ink-subtle uppercase tracking-[0.06em]">
        <span>{t(locale, "footerNote")}</span>
        <span>DEONTOLOGY CLEARING · MVP v0.1.0</span>
      </div>
    </footer>
  );
}
