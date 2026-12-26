"use client";

import React, { useCallback, useEffect, useRef, useState } from "react";
import { useSearchParams } from "next/navigation";
import { CheckCircle2, FileCode2, RefreshCw, ShieldCheck, XCircle } from "lucide-react";
import { api, ApiClientError } from "@/lib/api";
import { isValidUuid, truncateHash } from "@/lib/format";
import { t } from "@/lib/i18n";
import {
  verifyMerkleProofClientSide,
  type ClientMerkleVerificationResult,
} from "@/lib/merkle";
import type { InclusionProofResponse, LedgerVerifyResponse } from "@/lib/types";
import { useAppContext } from "./AppContext";
import { CopyButton, KpiCell, NoticeBanner, SectionHeader } from "./UiPrimitives";

export function VerifyView() {
  const { locale } = useAppContext();
  const searchParams = useSearchParams();

  const [audit, setAudit] = useState<LedgerVerifyResponse | null>(null);
  const [auditLoading, setAuditLoading] = useState(false);
  const [auditError, setAuditError] = useState<string | null>(null);

  const [entryId, setEntryId] = useState("");
  const [atSeq, setAtSeq] = useState("");
  const [proofLoading, setProofLoading] = useState(false);
  const [proofError, setProofError] = useState<string | null>(null);
  const [proofRes, setProofRes] = useState<InclusionProofResponse | null>(null);
  const [clientCheck, setClientCheck] = useState<ClientMerkleVerificationResult | null>(null);

  const [schema, setSchema] = useState<Record<string, unknown> | null>(null);
  const [schemaOpen, setSchemaOpen] = useState(false);
  const autoLoadedEntryRef = useRef<string | null>(null);

  const runAudit = useCallback(async () => {
    setAuditLoading(true);
    setAuditError(null);
    try {
      const res = await api.verifyLedger();
      setAudit(res);
    } catch (err) {
      setAuditError(
        err instanceof ApiClientError
          ? `${err.code}: ${err.message}`
          : err instanceof Error
          ? err.message
          : "Failed to verify ledger"
      );
    } finally {
      setAuditLoading(false);
    }
  }, []);

  const runProofVerification = useCallback(
    async (targetEntryId?: string) => {
      const id = (targetEntryId ?? entryId).trim();
      setEntryId(id);
      setProofError(null);
      setProofRes(null);
      setClientCheck(null);

      if (!isValidUuid(id)) {
        setProofError("entry_id must be a valid UUID v4.");
        return;
      }

      const parsedSeq = atSeq.trim() ? Number.parseInt(atSeq.trim(), 10) : undefined;
      if (atSeq.trim() && (!parsedSeq || parsedSeq < 1)) {
        setProofError("at_seq must be a positive integer.");
        return;
      }

      setProofLoading(true);
      try {
        const res = await api.getMerkleProof(id, parsedSeq);
        setProofRes(res);
        const verified = await verifyMerkleProofClientSide(
          res.proof,
          res.anchored_merkle_root
        );
        setClientCheck(verified);
      } catch (err) {
        setProofError(
          err instanceof ApiClientError
            ? `${err.code}: ${err.message}`
            : err instanceof Error
            ? err.message
            : "Proof fetch failed"
        );
      } finally {
        setProofLoading(false);
      }
    },
    [entryId, atSeq]
  );

  useEffect(() => {
    void runAudit();
  }, [runAudit]);

  useEffect(() => {
    const paramId = searchParams.get("entry_id");
    if (paramId && isValidUuid(paramId) && autoLoadedEntryRef.current !== paramId) {
      autoLoadedEntryRef.current = paramId;
      setEntryId(paramId);
      void runProofVerification(paramId);
    }
    // Intentionally omit runProofVerification so editing entryId/atSeq never resets from URL.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [searchParams]);

  const toggleSchema = async () => {
    if (!schema) {
      try {
        const data = await api.schema();
        setSchema(data);
      } catch (err) {
        setAuditError(err instanceof Error ? err.message : "Failed to load schema");
        return;
      }
    }
    setSchemaOpen((v) => !v);
  };

  return (
    <div className="space-y-8">
      <SectionHeader
        eyebrow={t(locale, "verifyEyebrow")}
        title={t(locale, "verifyTitle")}
        description={t(locale, "verifyDesc")}
        actions={
          <button
            type="button"
            onClick={() => void runAudit()}
            disabled={auditLoading}
            className="btn-primary"
          >
            <RefreshCw className={`h-3.5 w-3.5 ${auditLoading ? "animate-spin" : ""}`} />
            {t(locale, "runLedgerAudit")}
          </button>
        }
      />

      {auditError && <NoticeBanner variant="error">{auditError}</NoticeBanner>}

      {/* Full Ledger Audit Section */}
      {audit && (
        <div className="space-y-4">
          <NoticeBanner
            variant={audit.valid ? "ok" : "error"}
            title={audit.valid ? "VALID=TRUE" : "VALID=FALSE"}
          >
            {audit.valid ? t(locale, "ledgerValidBanner") : t(locale, "ledgerInvalidBanner")}
          </NoticeBanner>

          <div className="grid grid-cols-2 lg:grid-cols-4 border border-rule divide-y lg:divide-y-0 lg:divide-x divide-rule">
            <KpiCell
              label={t(locale, "checkedEntries")}
              value={String(audit.entries_checked)}
              tone={audit.entries_checked > 0 ? "ok" : "warn"}
            />
            <KpiCell
              label={t(locale, "checkedRoots")}
              value={String(audit.merkle_roots_checked)}
            />
            <KpiCell
              label={t(locale, "latestSeq")}
              value={audit.latest_seq_number !== null ? `#${audit.latest_seq_number}` : "—"}
            />
            <KpiCell
              label={t(locale, "nonActiveKeys")}
              value={String(audit.historical_non_active_key_entries)}
              tone={audit.historical_non_active_key_entries > 0 ? "warn" : "default"}
            />
          </div>

          <div className="grid grid-cols-1 lg:grid-cols-2 border border-rule divide-y lg:divide-y-0 lg:divide-x divide-rule bg-surface">
            <div className="p-4 space-y-1">
              <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                {t(locale, "latestEntryHash")}
              </p>
              <div className="flex items-center gap-2">
                <code className="font-mono text-[11px] break-all text-ink">
                  {audit.latest_entry_sha256 ?? "—"}
                </code>
                {audit.latest_entry_sha256 && (
                  <CopyButton text={audit.latest_entry_sha256} compact />
                )}
              </div>
            </div>
            <div className="p-4 space-y-1">
              <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                {t(locale, "latestMerkleRoot")}
              </p>
              <div className="flex items-center gap-2">
                <code className="font-mono text-[11px] break-all text-ink">
                  {audit.latest_merkle_root ?? "—"}
                </code>
                {audit.latest_merkle_root && (
                  <CopyButton text={audit.latest_merkle_root} compact />
                )}
              </div>
            </div>
          </div>

          {audit.failures.length > 0 && (
            <div className="panel-swiss overflow-x-auto">
              <table className="w-full text-left font-mono text-xs">
                <thead className="border-b border-ink bg-paper">
                  <tr>
                    <th className="px-4 py-2 text-[10px] uppercase">Seq</th>
                    <th className="px-4 py-2 text-[10px] uppercase">Check</th>
                    <th className="px-4 py-2 text-[10px] uppercase">Message</th>
                  </tr>
                </thead>
                <tbody className="divide-y divide-rule">
                  {audit.failures.map((f, idx) => (
                    <tr key={`${f.check}-${f.seq_number}-${idx}`}>
                      <td className="px-4 py-2">#{f.seq_number}</td>
                      <td className="px-4 py-2 text-crimson-deep font-semibold">{f.check}</td>
                      <td className="px-4 py-2">{f.message}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
        </div>
      )}

      {/* RFC 6962 Proof Verifier */}
      <div className="panel-swiss">
        <div className="border-b border-rule px-5 py-3.5 bg-paper/60 flex items-center justify-between">
          <h2 className="font-mono text-xs font-semibold uppercase tracking-[0.12em] text-ink">
            {t(locale, "proofHeading")}
          </h2>
          <span className="font-mono text-[10px] text-ink-subtle">
            GET /v1/proofs/:entry_id
          </span>
        </div>

        <form
          className="p-5 space-y-4"
          onSubmit={(e) => {
            e.preventDefault();
            void runProofVerification();
          }}
        >
          <div className="grid grid-cols-1 md:grid-cols-12 gap-4 items-end">
            <div className="md:col-span-7">
              <label className="block font-mono text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-subtle mb-1.5">
                {t(locale, "entryIdLabel")}
              </label>
              <input
                type="text"
                value={entryId}
                onChange={(e) => setEntryId(e.target.value)}
                placeholder="xxxxxxxx-xxxx-xxxx-xxxx-xxxxxxxxxxxx"
                className="input-swiss font-mono text-xs"
              />
            </div>
            <div className="md:col-span-2">
              <label className="block font-mono text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-subtle mb-1.5">
                {t(locale, "atSeqLabel")}
              </label>
              <input
                type="number"
                min={1}
                value={atSeq}
                onChange={(e) => setAtSeq(e.target.value)}
                placeholder="latest"
                className="input-swiss font-mono tabular-nums"
              />
            </div>
            <div className="md:col-span-3">
              <button
                type="submit"
                disabled={proofLoading}
                className="btn-primary w-full h-[38px]"
              >
                <ShieldCheck className="h-3.5 w-3.5" />
                {proofLoading ? "..." : t(locale, "verifyProofBtn")}
              </button>
            </div>
          </div>
        </form>

        <div className="border-t border-rule p-5 space-y-5">
          {proofError && <NoticeBanner variant="error">{proofError}</NoticeBanner>}

          {proofRes && clientCheck && (
            <div className="space-y-5">
              {/* Dual verification summary */}
              <div className="grid grid-cols-1 md:grid-cols-2 gap-4">
                <div
                  className={`border p-4 flex items-center justify-between ${
                    proofRes.verified_server_side
                      ? "border-forest bg-forest-tint"
                      : "border-crimson-deep bg-crimson-tint"
                  }`}
                >
                  <div>
                    <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                      {t(locale, "serverVerified")}
                    </p>
                    <p className="font-mono text-sm font-semibold text-ink">
                      verified_server_side = {String(proofRes.verified_server_side)}
                    </p>
                  </div>
                  {proofRes.verified_server_side ? (
                    <CheckCircle2 className="h-5 w-5 text-forest" />
                  ) : (
                    <XCircle className="h-5 w-5 text-crimson-deep" />
                  )}
                </div>

                <div
                  className={`border p-4 flex items-center justify-between ${
                    clientCheck.valid
                      ? "border-forest bg-forest-tint"
                      : "border-crimson-deep bg-crimson-tint"
                  }`}
                >
                  <div>
                    <p className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                      {t(locale, "clientVerified")}
                    </p>
                    <p className="font-mono text-sm font-semibold text-ink">
                      SHA-256(0x01‖L‖R) = {clientCheck.valid ? "MATCH" : "MISMATCH"}
                    </p>
                    {clientCheck.error && (
                      <p className="text-[11px] text-crimson-deep mt-1">{clientCheck.error}</p>
                    )}
                  </div>
                  {clientCheck.valid ? (
                    <CheckCircle2 className="h-5 w-5 text-forest" />
                  ) : (
                    <XCircle className="h-5 w-5 text-crimson-deep" />
                  )}
                </div>
              </div>

              {/* Metadata grid */}
              <div className="grid grid-cols-2 lg:grid-cols-4 border border-rule divide-y lg:divide-y-0 lg:divide-x divide-rule">
                <KpiCell label="seq_number" value={`#${proofRes.seq_number}`} />
                <KpiCell
                  label="leaf_index / tree_size"
                  value={`${proofRes.proof.leaf_index} / ${proofRes.proof.tree_size}`}
                />
                <KpiCell
                  label="anchored_seq_number"
                  value={`#${proofRes.anchored_seq_number}`}
                />
                <KpiCell
                  label="audit_path depth"
                  value={String(proofRes.proof.audit_path.length)}
                />
              </div>

              {/* Step-by-step Derivation */}
              <div className="border border-rule overflow-x-auto">
                <table className="w-full text-left font-mono text-[11px]">
                  <thead className="border-b border-ink bg-paper">
                    <tr>
                      <th className="px-3 py-2 text-[10px] uppercase">{t(locale, "proofStepCol")}</th>
                      <th className="px-3 py-2 text-[10px] uppercase">{t(locale, "proofOrientCol")}</th>
                      <th className="px-3 py-2 text-[10px] uppercase">{t(locale, "proofGeometryCol")}</th>
                      <th className="px-3 py-2 text-[10px] uppercase">{t(locale, "proofSiblingCol")}</th>
                      <th className="px-3 py-2 text-[10px] uppercase">{t(locale, "proofOutputCol")}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-rule bg-surface">
                    <tr className="bg-paper/40">
                      <td className="px-3 py-2 font-semibold">0</td>
                      <td className="px-3 py-2 text-ink-subtle">LEAF</td>
                      <td className="px-3 py-2 text-forest">0x00</td>
                      <td className="px-3 py-2 text-ink-subtle">—</td>
                      <td className="px-3 py-2">
                        <span title={proofRes.proof.leaf_hash_hex}>
                          {truncateHash(proofRes.proof.leaf_hash_hex, 14, 10)}
                        </span>
                      </td>
                    </tr>
                    {clientCheck.steps.map((s) => (
                      <tr key={s.step}>
                        <td className="px-3 py-2 font-semibold">{s.step}</td>
                        <td className="px-3 py-2">
                          <span className="border border-rule bg-paper px-1.5 py-0.5 text-[10px]">
                            {s.side}
                          </span>
                        </td>
                        <td className="px-3 py-2">
                          {s.sideMatchesGeometry ? (
                            <span className="text-forest">OK ({s.expectedSide})</span>
                          ) : (
                            <span className="text-crimson-deep">
                              ERR ({s.expectedSide})
                            </span>
                          )}
                        </td>
                        <td className="px-3 py-2" title={s.siblingHashHex}>
                          {truncateHash(s.siblingHashHex, 12, 8)}
                        </td>
                        <td className="px-3 py-2 font-semibold" title={s.outputHashHex}>
                          {truncateHash(s.outputHashHex, 14, 10)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>

              <div className="grid grid-cols-1 lg:grid-cols-2 border border-rule divide-y lg:divide-y-0 lg:divide-x divide-rule bg-paper/40">
                <div className="p-3 space-y-1">
                  <p className="font-mono text-[10px] uppercase text-ink-subtle">
                    Recomputed Root (Browser)
                  </p>
                  <code className="font-mono text-[11px] break-all text-ink">
                    {clientCheck.recomputedRootHex}
                  </code>
                </div>
                <div className="p-3 space-y-1">
                  <p className="font-mono text-[10px] uppercase text-ink-subtle">
                    Anchored Merkle Root (Ledger)
                  </p>
                  <code className="font-mono text-[11px] break-all text-ink">
                    {proofRes.anchored_merkle_root}
                  </code>
                </div>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Canonical JSON Schema Viewer */}
      <div className="panel-swiss">
        <div className="px-5 py-3.5 flex items-center justify-between bg-paper/60">
          <div className="flex items-center gap-2">
            <FileCode2 className="h-4 w-4 text-ink-muted" />
            <h2 className="font-mono text-xs font-semibold uppercase tracking-[0.12em] text-ink">
              {t(locale, "schemaHeading")}
            </h2>
          </div>
          <button type="button" onClick={() => void toggleSchema()} className="btn-ghost">
            {schemaOpen ? "−" : "+"} {t(locale, "loadSchema")}
          </button>
        </div>
        {schemaOpen && schema && (
          <div className="border-t border-rule">
            <pre className="bg-ink text-paper p-4 text-[11px] font-mono overflow-x-auto max-h-[420px] leading-relaxed">
              {JSON.stringify(schema, null, 2)}
            </pre>
          </div>
        )}
      </div>
    </div>
  );
}
