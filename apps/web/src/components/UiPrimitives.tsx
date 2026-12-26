"use client";

import React, { useState } from "react";
import { Check, Copy, AlertTriangle, CheckCircle2, Info } from "lucide-react";
import { statusTone } from "@/lib/format";
import { t } from "@/lib/i18n";
import { useAppContext } from "./AppContext";

export function StatusBadge({ value }: { value: string }) {
  const tone = statusTone(value);
  const styles: Record<typeof tone, string> = {
    ok: "border-forest bg-forest-tint text-forest",
    alert: "border-crimson-deep bg-crimson-tint text-crimson-deep",
    warn: "border-amber bg-amber-tint text-amber",
    neutral: "border-rule bg-paper text-ink-muted",
  };
  return (
    <span
      className={`inline-flex items-center border px-2 py-0.5 font-mono text-[10px] font-semibold uppercase tracking-[0.06em] whitespace-nowrap ${styles[tone]}`}
    >
      {value}
    </span>
  );
}

export function CopyButton({ text, compact = false }: { text: string; compact?: boolean }) {
  const { locale } = useAppContext();
  const [copied, setCopied] = useState(false);

  const onCopy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    } catch {
      // ignore clipboard errors
    }
  };

  return (
    <button
      type="button"
      onClick={() => void onCopy()}
      className={`inline-flex items-center gap-1 border border-rule bg-surface text-ink-muted hover:border-ink hover:text-ink transition-colors ${
        compact ? "px-1.5 py-0.5 text-[10px]" : "px-2 py-1 text-[10px] uppercase tracking-[0.08em]"
      }`}
      title={copied ? t(locale, "copied") : t(locale, "copy")}
    >
      {copied ? <Check className="h-3 w-3 text-forest" /> : <Copy className="h-3 w-3" />}
      {!compact && <span>{copied ? t(locale, "copied") : t(locale, "copy")}</span>}
    </button>
  );
}

export function NoticeBanner({
  variant,
  title,
  children,
}: {
  variant: "ok" | "error" | "warn" | "info";
  title?: string;
  children: React.ReactNode;
}) {
  const styles = {
    ok: "border-forest bg-forest-tint text-forest",
    error: "border-crimson-deep bg-crimson-tint text-crimson-deep",
    warn: "border-amber bg-amber-tint text-amber",
    info: "border-ink bg-paper text-ink",
  };
  const Icon =
    variant === "ok"
      ? CheckCircle2
      : variant === "error" || variant === "warn"
      ? AlertTriangle
      : Info;

  return (
    <div className={`border px-4 py-3 text-sm ${styles[variant]}`}>
      <div className="flex items-start gap-2.5">
        <Icon className="h-4 w-4 shrink-0 mt-0.5" />
        <div className="min-w-0 flex-1 space-y-1">
          {title && <p className="font-semibold text-xs uppercase tracking-[0.08em]">{title}</p>}
          <div className="text-xs leading-relaxed text-ink">{children}</div>
        </div>
      </div>
    </div>
  );
}

export function SectionHeader({
  eyebrow,
  title,
  description,
  actions,
}: {
  eyebrow: string;
  title: string;
  description?: string;
  actions?: React.ReactNode;
}) {
  return (
    <div className="border-b border-ink pb-5 mb-6 flex flex-col gap-4 md:flex-row md:items-end md:justify-between">
      <div className="space-y-2 max-w-3xl">
        <p className="font-mono text-[11px] font-semibold uppercase tracking-[0.14em] text-crimson">
          {eyebrow}
        </p>
        <h1 className="font-serif text-2xl md:text-3xl font-normal tracking-tight text-ink leading-tight">
          {title}
        </h1>
        {description && (
          <p className="text-sm text-ink-muted leading-relaxed">{description}</p>
        )}
      </div>
      {actions && <div className="flex items-center gap-2 shrink-0">{actions}</div>}
    </div>
  );
}

export function KpiCell({
  label,
  value,
  sub,
  tone = "default",
}: {
  label: string;
  value: string;
  sub?: string;
  tone?: "default" | "ok" | "alert" | "warn";
}) {
  const valColor =
    tone === "ok"
      ? "text-forest"
      : tone === "alert"
      ? "text-crimson-deep"
      : tone === "warn"
      ? "text-amber"
      : "text-ink";

  return (
    <div className="p-4 bg-surface">
      <p className="font-mono text-[10px] font-semibold uppercase tracking-[0.12em] text-ink-subtle mb-2">
        {label}
      </p>
      <p className={`font-mono text-xl font-semibold tabular-nums leading-none ${valColor}`}>
        {value}
      </p>
      {sub && <p className="mt-2 text-[11px] text-ink-muted font-mono truncate">{sub}</p>}
    </div>
  );
}
