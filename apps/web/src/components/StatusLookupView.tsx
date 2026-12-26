"use client";

import React, { useCallback, useEffect, useState } from "react";
import Link from "next/link";
import { ArrowRight, Lock, RefreshCw, Search, ShieldCheck } from "lucide-react";
import { api, ApiClientError, getPublicApiDisplayBase } from "@/lib/api";
import { formatDateTime, formatUsd, isValidLei, truncateHash } from "@/lib/format";
import { t } from "@/lib/i18n";
import {
  DEMO_SAMPLE_ENTITIES,
  FORBIDDEN_PUBLIC_FIELDS,
  type ChamberAnnualShareResponse,
  type LedgerVerifyResponse,
  type PublicEntityStatusResponse,
} from "@/lib/types";
import { useAppContext } from "./AppContext";
import { CopyButton, KpiCell, NoticeBanner, SectionHeader, StatusBadge } from "./UiPrimitives";

export function StatusLookupView() {
  const { locale, health } = useAppContext();
  const [ledger, setLedger] = useState<LedgerVerifyResponse | null>(null);
  const [shares, setShares] = useState<ChamberAnnualShareResponse[]>([]);
  const [lei, setLei] = useState<string>("5493008H4K3J9L2M1N34");
  const [apiKey, setApiKey] = useState<string>("");
  const [loading, setLoading] = useState(false);
  const [result, setResult] = useState<PublicEntityStatusResponse | null>(null);
  const [error, setError] = useState<{ code: string; message: string } | null>(null);
  const [showRaw, setShowRaw] = useState(false);

  const loadTelemetry = useCallback(async () => {
    try {
      const [lv, sh] = await Promise.all([api.verifyLedger(), api.getChamberShares()]);
      setLedger(lv);
      setShares(sh);
    } catch {
      // ignore if node offline; banner shows status
    }
  }, []);

  useEffect(() => {
    void loadTelemetry();
  }, [loadTelemetry]);

  const runLookup = useCallback(
    async (targetLei?: string) => {
      const normalized = (targetLei ?? lei).trim().toUpperCase();
      setLei(normalized);
      setError(null);
      setResult(null);

      if (!isValidLei(normalized)) {
        setError({ code: "INVALID_LEI", message: t(locale, "lookupInvalidLei") });
        return;
      }

      setLoading(true);
      try {
        const res = await api.getStatusByLei(normalized, apiKey);
        setResult(res);
        void loadTelemetry();
      } catch (err) {
        if (err instanceof ApiClientError) {
          setError({ code: err.code, message: err.message });
        } else {
          setError({
            code: "NETWORK_ERROR",
            message: err instanceof Error ? err.message : "Failed to query API",
          });
        }
      } finally {
        setLoading(false);
      }
    },
    [lei, apiKey, locale, loadTelemetry]
  );

  const leakedFields = result
    ? FORBIDDEN_PUBLIC_FIELDS.filter((field) =>
        JSON.stringify(result).includes(`"${field}"`)
      )
    : [];

  const capBreaches = shares.filter((s) => s.exceeds_35pct_cap);

  const integrityLabel = !ledger
    ? "—"
    : ledger.entries_checked === 0
    ? t(locale, "integrityEmpty")
    : ledger.valid
    ? t(locale, "integrityValid")
    : t(locale, "integrityInvalid");

  const integrityTone = !ledger
    ? "default"
    : ledger.entries_checked === 0
    ? "warn"
    : ledger.valid
    ? "ok"
    : "alert";

  const curlBase = getPublicApiDisplayBase();
  const curlCmd = apiKey.trim()
    ? `curl -sS -H "X-API-Key: <API_KEY>" "${curlBase}/v1/status/${lei.trim().toUpperCase() || "<LEI>"}"`
    : `curl -sS "${curlBase}/v1/status/${lei.trim().toUpperCase() || "<LEI>"}"`;

  return (
    <div className="space-y-8">
      <SectionHeader
        eyebrow={t(locale, "heroEyebrow")}
        title={t(locale, "heroTitle")}
        description={t(locale, "heroDesc")}
        actions={
          <button
            type="button"
            onClick={() => void loadTelemetry()}
            className="btn-ghost"
          >
            <RefreshCw className="h-3.5 w-3.5" />
            {t(locale, "refresh")}
          </button>
        }
      />

      {/* Swiss KPI Strip */}
      <div className="grid grid-cols-2 lg:grid-cols-4 border border-rule divide-y lg:divide-y-0 lg:divide-x divide-rule bg-surface">
        <KpiCell
          label={t(locale, "kpiNode")}
          value={health ? "OK" : "OFFLINE"}
          sub={health ? `db=${health.db} · v${health.version}` : "Check deontology-api"}
          tone={health ? "ok" : "alert"}
        />
        <KpiCell
          label={t(locale, "kpiEntries")}
          value={ledger ? String(ledger.entries_checked) : "—"}
          sub={
            ledger?.latest_seq_number
              ? `seq #${ledger.latest_seq_number}`
              : "0 attestations anchored"
          }
        />
        <KpiCell
          label={t(locale, "kpiIntegrity")}
          value={integrityLabel}
          sub={
            ledger?.latest_merkle_root
              ? truncateHash(ledger.latest_merkle_root, 8, 6)
              : "RFC 6962"
          }
          tone={integrityTone}
        />
        <KpiCell
          label={t(locale, "kpiCapAlert")}
          value={capBreaches.length > 0 ? t(locale, "capExceeded") : t(locale, "capOk")}
          sub={
            capBreaches.length > 0
              ? capBreaches.map((c) => `${c.chamber_id} (${c.share_pct}%)`).join(", ")
              : `${shares.length} chambers monitored`
          }
          tone={capBreaches.length > 0 ? "alert" : "ok"}
        />
      </div>

      {/* Empty ledger helper */}
      {health?.demo_mode && ledger && ledger.entries_checked === 0 && (
        <NoticeBanner variant="warn" title={t(locale, "seedPromptTitle")}>
          <div className="flex flex-col sm:flex-row sm:items-center sm:justify-between gap-3">
            <span>{t(locale, "seedPromptBody")}</span>
            <Link href="/console" className="btn-secondary shrink-0">
              {t(locale, "openConsole")}
              <ArrowRight className="h-3.5 w-3.5" />
            </Link>
          </div>
        </NoticeBanner>
      )}

      {/* Main Lookup Panel */}
      <div className="panel-swiss">
        <div className="border-b border-rule px-5 py-3.5 bg-paper/60 flex items-center justify-between">
          <h2 className="font-mono text-xs font-semibold uppercase tracking-[0.12em] text-ink">
            {t(locale, "lookupHeading")}
          </h2>
          <span className="font-mono text-[10px] text-ink-subtle">
            GET /v1/status/:lei
          </span>
        </div>

        <form
          className="p-5 space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            void runLookup();
          }}
        >
          <div className="grid grid-cols-1 md:grid-cols-12 gap-4 items-end">
            <div className="md:col-span-5">
              <label className="block font-mono text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-subtle mb-1.5">
                {t(locale, "lookupLeiLabel")}
              </label>
              <input
                type="text"
                value={lei}
                onChange={(e) => setLei(e.target.value.toUpperCase())}
                maxLength={20}
                placeholder="5493008H4K3J9L2M1N34"
                className="input-swiss font-mono tracking-wider uppercase"
              />
            </div>

            <div className="md:col-span-4">
              <label className="block font-mono text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-subtle mb-1.5">
                {t(locale, "lookupApiKeyLabel")}
              </label>
              <input
                type="password"
                value={apiKey}
                onChange={(e) => setApiKey(e.target.value)}
                placeholder={t(locale, "lookupApiKeyPlaceholder")}
                className="input-swiss font-mono"
              />
            </div>

            <div className="md:col-span-3">
              <button type="submit" disabled={loading} className="btn-primary w-full h-[38px]">
                <Search className="h-3.5 w-3.5" />
                {loading ? "..." : t(locale, "lookupSubmit")}
              </button>
            </div>
          </div>

          {/* Demo Sample Chips */}
          <div className="flex flex-wrap items-center gap-2 pt-1">
            <span className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
              {t(locale, "lookupQuickDemo")}
            </span>
            {DEMO_SAMPLE_ENTITIES.map((ent) => (
              <button
                key={ent.lei}
                type="button"
                onClick={() => void runLookup(ent.lei)}
                className="border border-rule bg-paper px-2.5 py-1 text-left hover:border-ink transition-colors"
              >
                <span className="font-mono text-[11px] font-semibold text-ink">
                  {ent.name}
                </span>
                <span className="ml-2 font-mono text-[10px] text-ink-subtle">
                  {ent.jurisdiction} · {locale === "es" ? ent.hintEs : ent.hintEn}
                </span>
              </button>
            ))}
          </div>
        </form>

        {/* Results Area */}
        <div className="border-t border-rule p-5 space-y-5">
          {error && (
            <NoticeBanner variant="error" title={error.code}>
              <span className="font-mono">{error.message}</span>
            </NoticeBanner>
          )}

          {!result && !error && (
            <p className="text-xs text-ink-muted font-mono py-4">
              {t(locale, "lookupEmptyState")}
            </p>
          )}

          {result && (
            <div className="space-y-5">
              {/* Data Minimization Audit Banner */}
              <NoticeBanner
                variant={leakedFields.length === 0 ? "ok" : "error"}
                title={
                  leakedFields.length === 0
                    ? "DATA MINIMIZATION PASS"
                    : "MINIMIZATION VIOLATION"
                }
              >
                <div className="flex items-center gap-2">
                  <Lock className="h-3.5 w-3.5 shrink-0" />
                  <span>
                    {leakedFields.length === 0
                      ? t(locale, "resultMinimizationOk")
                      : `${t(locale, "resultMinimizationFail")} ${leakedFields.join(", ")}`}
                  </span>
                </div>
              </NoticeBanner>

              {/* Status Dossier */}
              <div className="grid grid-cols-1 md:grid-cols-3 border border-rule divide-y md:divide-y-0 md:divide-x divide-rule">
                <div className="p-4 space-y-1.5">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                    LEI
                  </p>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-sm font-semibold text-ink">
                      {result.lei}
                    </span>
                    <CopyButton text={result.lei} compact />
                  </div>
                </div>
                <div className="p-4 space-y-1.5">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                    {t(locale, "labelStatus")}
                  </p>
                  <StatusBadge value={result.status} />
                </div>
                <div className="p-4 space-y-1.5">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                    {t(locale, "labelUnpaidBand")}
                  </p>
                  <p className="font-mono text-sm font-semibold text-ink">
                    {result.unpaid_band_usd}
                  </p>
                </div>
              </div>

              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-3 border border-rule border-t-0 divide-y sm:divide-y-0 sm:grid-flow-row">
                <div className="p-4 border-b border-rule sm:border-r">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle mb-1">
                    {t(locale, "labelCollateralExec")}
                  </p>
                  <p className="font-mono text-sm text-ink">
                    {result.collateral_executed ? t(locale, "yes") : t(locale, "no")}
                  </p>
                </div>
                <div className="p-4 border-b border-rule lg:border-r">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle mb-1">
                    {t(locale, "labelSeq")}
                  </p>
                  <p className="font-mono text-sm font-semibold tabular-nums text-ink">
                    #{result.seq_number}
                  </p>
                </div>
                <div className="p-4 border-b border-rule">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle mb-1">
                    {t(locale, "labelLastVerified")}
                  </p>
                  <p className="font-mono text-xs text-ink">
                    {formatDateTime(result.last_verified_at, locale)}
                  </p>
                </div>
                <div className="p-4 border-b sm:border-b-0 sm:border-r border-rule">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle mb-1">
                    {t(locale, "labelChamber")}
                  </p>
                  <p className="font-mono text-xs font-semibold text-ink">
                    {result.issuing_chamber_id}
                  </p>
                </div>
                <div className="p-4 border-b sm:border-b-0 lg:border-r border-rule">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle mb-1">
                    {t(locale, "labelKeyId")}
                  </p>
                  <p className="font-mono text-xs text-ink break-all">{result.key_id}</p>
                </div>
                <div className="p-4">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle mb-1">
                    {t(locale, "labelMetering")}
                  </p>
                  <p className="font-mono text-xs text-ink tabular-nums">
                    #{result.metering.query_id} ·{" "}
                    {result.metering.is_demo ? "DEMO" : "METERED"} ·{" "}
                    {formatUsd(result.metering.fee_charged_usd, locale)}
                  </p>
                </div>
              </div>

              <div className="border border-rule bg-paper/60 p-4 flex flex-col gap-3 md:flex-row md:items-center md:justify-between">
                <div className="min-w-0 space-y-1">
                  <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                    {t(locale, "labelEvidenceRoot")}
                  </p>
                  <div className="flex items-center gap-2">
                    <span className="font-mono text-xs text-ink break-all">
                      {result.evidence_merkle_root}
                    </span>
                    <CopyButton text={result.evidence_merkle_root} compact />
                  </div>
                </div>
                <Link
                  href={`/verify?entry_id=${encodeURIComponent(result.entry_id)}`}
                  className="btn-primary shrink-0"
                >
                  <ShieldCheck className="h-3.5 w-3.5" />
                  {t(locale, "verifyProofLink")}
                </Link>
              </div>

              {/* Raw JSON + curl */}
              <div className="space-y-3">
                <div className="flex flex-wrap gap-2">
                  <button
                    type="button"
                    onClick={() => setShowRaw((v) => !v)}
                    className="btn-ghost"
                  >
                    {t(locale, "rawJson")}
                  </button>
                </div>

                {showRaw && (
                  <pre className="border border-rule bg-ink text-paper p-4 text-[11px] font-mono overflow-x-auto leading-relaxed">
                    {JSON.stringify(result, null, 2)}
                  </pre>
                )}

                <div className="border border-rule bg-paper p-3 flex items-center justify-between gap-3">
                  <code className="font-mono text-[11px] text-ink-muted overflow-x-auto whitespace-nowrap">
                    {curlCmd}
                  </code>
                  <CopyButton text={curlCmd} compact />
                </div>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
