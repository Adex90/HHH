import type { Locale } from "./types";

export function toNumeric(value: string | number | null | undefined): number {
  if (value === null || value === undefined) return 0;
  if (typeof value === "number") return Number.isFinite(value) ? value : 0;
  const parsed = Number.parseFloat(value);
  return Number.isFinite(parsed) ? parsed : 0;
}

export function formatUsd(
  value: string | number | null | undefined,
  locale: Locale = "es",
  decimals = 2
): string {
  const num = toNumeric(value);
  return new Intl.NumberFormat(locale === "es" ? "es-MX" : "en-US", {
    style: "currency",
    currency: "USD",
    minimumFractionDigits: decimals,
    maximumFractionDigits: decimals,
  }).format(num);
}

export function formatPercent(
  value: string | number | null | undefined,
  decimals = 2
): string {
  return `${toNumeric(value).toFixed(decimals)}%`;
}

export function formatRatioAsPercent(
  value: string | number | null | undefined,
  decimals = 3
): string {
  return `${(toNumeric(value) * 100).toFixed(decimals)}%`;
}

export function formatDateTime(iso: string | null | undefined, locale: Locale = "es"): string {
  if (!iso) return "—";
  const d = new Date(iso);
  if (Number.isNaN(d.getTime())) return iso;
  return new Intl.DateTimeFormat(locale === "es" ? "es-MX" : "en-US", {
    year: "numeric",
    month: "short",
    day: "2-digit",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
    timeZoneName: "short",
  }).format(d);
}

export function truncateHash(hash: string | null | undefined, head = 10, tail = 8): string {
  if (!hash) return "—";
  if (hash.length <= head + tail + 3) return hash;
  return `${hash.slice(0, head)}…${hash.slice(-tail)}`;
}

export function isValidLei(lei: string): boolean {
  return /^[A-Z0-9]{18}[0-9]{2}$/.test(lei.trim().toUpperCase());
}

export function isValidUuid(value: string): boolean {
  return /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i.test(
    value.trim()
  );
}

export function statusTone(status: string): "ok" | "alert" | "warn" | "neutral" {
  switch (status) {
    case "CLEAN_RECORD":
    case "SETTLED":
    case "ACTIVE":
    case "COVERED":
    case "RELEASED":
      return "ok";
    case "UNPAID_FINAL_AWARD":
    case "BOND_EXECUTED":
    case "EXECUTED":
    case "REVOKED":
      return "alert";
    case "DISPUTED_EXECUTION":
    case "PENDING":
    case "ROTATED":
    case "EXPIRED":
      return "warn";
    case "ANNULLED":
    default:
      return "neutral";
  }
}
