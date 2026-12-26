"use client";

import React, { useCallback, useEffect, useState } from "react";
import { AlertTriangle, KeyRound, Plus, RefreshCw } from "lucide-react";
import { api, ApiClientError } from "@/lib/api";
import { formatDateTime, formatPercent, toNumeric } from "@/lib/format";
import { t } from "@/lib/i18n";
import type { ChamberAnnualShareResponse, ChamberResponse } from "@/lib/types";
import { useAppContext } from "./AppContext";
import { CopyButton, NoticeBanner, SectionHeader, StatusBadge } from "./UiPrimitives";

export function GovernanceView() {
  const { locale, adminKey } = useAppContext();
  const [shares, setShares] = useState<ChamberAnnualShareResponse[]>([]);
  const [chambers, setChambers] = useState<ChamberResponse[]>([]);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [actionMsg, setActionMsg] = useState<string | null>(null);

  // Admin: register chamber form
  const [showChamberForm, setShowChamberForm] = useState(false);
  const [newChamber, setNewChamber] = useState({
    chamber_id: "",
    legal_name: "",
    seat_jurisdiction_iso2: "CH",
    years_operating: "5",
    is_governance_signer: false,
  });

  // Admin: register key form
  const [keyTargetChamber, setKeyTargetChamber] = useState<string | null>(null);
  const [newKeyForm, setNewKeyForm] = useState({
    key_id: "",
    accreditation_epoch: "1",
    public_key_b64url: "",
    rotate_active: true,
  });

  const loadData = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const [s, c] = await Promise.all([api.getChamberShares(), api.listChambers()]);
      setShares(s);
      setChambers(c);
    } catch (err) {
      setError(
        err instanceof ApiClientError
          ? `${err.code}: ${err.message}`
          : err instanceof Error
          ? err.message
          : "Failed to load governance data"
      );
    } finally {
      setLoading(false);
    }
  }, []);

  useEffect(() => {
    void loadData();
  }, [loadData]);

  const handleCreateChamber = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey) return;
    setError(null);
    setActionMsg(null);
    try {
      const created = await api.createChamber(adminKey, {
        chamber_id: newChamber.chamber_id.trim(),
        legal_name: newChamber.legal_name.trim(),
        seat_jurisdiction_iso2: newChamber.seat_jurisdiction_iso2.trim().toUpperCase(),
        years_operating: Number.parseInt(newChamber.years_operating, 10) || 0,
        is_governance_signer: newChamber.is_governance_signer,
      });
      setActionMsg(`Chamber accredited: ${created.chamber_id}`);
      setShowChamberForm(false);
      setNewChamber({
        chamber_id: "",
        legal_name: "",
        seat_jurisdiction_iso2: "CH",
        years_operating: "5",
        is_governance_signer: false,
      });
      await loadData();
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Create failed");
    }
  };

  const handleRegisterKey = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey || !keyTargetChamber) return;
    setError(null);
    setActionMsg(null);
    try {
      const created = await api.registerChamberKey(adminKey, keyTargetChamber, {
        key_id: newKeyForm.key_id.trim(),
        accreditation_epoch: Number.parseInt(newKeyForm.accreditation_epoch, 10) || 1,
        public_key_b64url: newKeyForm.public_key_b64url.trim(),
        rotate_active: newKeyForm.rotate_active,
      });
      setActionMsg(`Key registered (${created.status}): ${created.key_id}`);
      setKeyTargetChamber(null);
      setNewKeyForm({
        key_id: "",
        accreditation_epoch: "1",
        public_key_b64url: "",
        rotate_active: true,
      });
      await loadData();
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Key registration failed");
    }
  };

  const handleRevokeKey = async (chamberId: string, keyId: string) => {
    if (!adminKey) return;
    const reason = window.prompt(t(locale, "revokeReasonPrompt"));
    if (!reason || reason.trim().length < 3) return;
    setError(null);
    setActionMsg(null);
    try {
      const res = await api.revokeChamberKey(adminKey, chamberId, keyId, reason.trim());
      setActionMsg(`Key revoked: ${res.key_id}`);
      await loadData();
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Revoke failed");
    }
  };

  return (
    <div className="space-y-8">
      <SectionHeader
        eyebrow={t(locale, "govEyebrow")}
        title={t(locale, "govTitle")}
        description={t(locale, "govDesc")}
        actions={
          <>
            {adminKey && (
              <button
                type="button"
                onClick={() => setShowChamberForm((v) => !v)}
                className="btn-secondary"
              >
                <Plus className="h-3.5 w-3.5" />
                {t(locale, "registerChamber")}
              </button>
            )}
            <button type="button" onClick={() => void loadData()} className="btn-ghost">
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
              {t(locale, "refresh")}
            </button>
          </>
        }
      />

      {error && <NoticeBanner variant="error">{error}</NoticeBanner>}
      {actionMsg && <NoticeBanner variant="ok">{actionMsg}</NoticeBanner>}

      {!adminKey && (
        <NoticeBanner variant="info">{t(locale, "adminUnlockHint")}</NoticeBanner>
      )}

      {/* Admin: Accredit Chamber Form */}
      {adminKey && showChamberForm && (
        <form onSubmit={(e) => void handleCreateChamber(e)} className="panel-swiss p-5 space-y-4">
          <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
            {t(locale, "registerChamber")} (POST /v1/chambers)
          </h3>
          <div className="grid grid-cols-1 md:grid-cols-4 gap-3">
            <input
              required
              placeholder="CHAMBER-XX-002"
              value={newChamber.chamber_id}
              onChange={(e) => setNewChamber({ ...newChamber, chamber_id: e.target.value })}
              className="input-swiss font-mono text-xs"
            />
            <input
              required
              placeholder="Legal Name"
              value={newChamber.legal_name}
              onChange={(e) => setNewChamber({ ...newChamber, legal_name: e.target.value })}
              className="input-swiss text-xs md:col-span-2"
            />
            <div className="grid grid-cols-2 gap-2">
              <input
                required
                maxLength={2}
                placeholder="ISO2"
                value={newChamber.seat_jurisdiction_iso2}
                onChange={(e) =>
                  setNewChamber({
                    ...newChamber,
                    seat_jurisdiction_iso2: e.target.value.toUpperCase(),
                  })
                }
                className="input-swiss font-mono text-xs uppercase"
              />
              <input
                required
                type="number"
                min={0}
                value={newChamber.years_operating}
                onChange={(e) =>
                  setNewChamber({ ...newChamber, years_operating: e.target.value })
                }
                className="input-swiss font-mono text-xs tabular-nums"
              />
            </div>
          </div>
          <div className="flex items-center justify-between">
            <label className="inline-flex items-center gap-2 text-xs text-ink-muted">
              <input
                type="checkbox"
                checked={newChamber.is_governance_signer}
                onChange={(e) =>
                  setNewChamber({ ...newChamber, is_governance_signer: e.target.checked })
                }
              />
              is_governance_signer
            </label>
            <button type="submit" className="btn-primary">
              {t(locale, "submit")}
            </button>
          </div>
        </form>
      )}

      {/* 35% Anti-Collusion Bar Chart */}
      <div className="panel-swiss">
        <div className="border-b border-rule px-5 py-3.5 bg-paper/60 flex items-center justify-between">
          <h2 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
            {t(locale, "shareChartHeading")}
          </h2>
          <span className="font-mono text-[10px] text-crimson-deep uppercase tracking-[0.1em]">
            {t(locale, "capLineLabel")}
          </span>
        </div>

        <div className="p-5 space-y-5">
          {shares.length === 0 ? (
            <p className="text-xs font-mono text-ink-subtle">—</p>
          ) : (
            <div className="space-y-4">
              {shares.map((row) => {
                const pct = Math.min(100, Math.max(0, toNumeric(row.share_pct)));
                return (
                  <div key={row.chamber_id} className="space-y-1.5">
                    <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                      <div className="flex items-center gap-2">
                        <span className="font-mono font-semibold text-ink">
                          {row.chamber_id}
                        </span>
                        <span className="font-mono text-[10px] text-ink-subtle">
                          ({row.seat_jurisdiction_iso2})
                        </span>
                        {row.exceeds_35pct_cap ? (
                          <span className="inline-flex items-center gap-1 border border-crimson-deep bg-crimson-tint px-1.5 py-0.5 font-mono text-[10px] font-semibold text-crimson-deep">
                            <AlertTriangle className="h-3 w-3" />
                            {t(locale, "exceedsCapBadge")}
                          </span>
                        ) : (
                          <span className="border border-forest bg-forest-tint px-1.5 py-0.5 font-mono text-[10px] font-semibold text-forest">
                            {t(locale, "withinCapBadge")}
                          </span>
                        )}
                      </div>
                      <div className="font-mono tabular-nums text-xs text-ink">
                        <span className="text-ink-subtle mr-2">
                          {row.annual_attestations} / {row.total_annual}
                        </span>
                        <strong
                          className={
                            row.exceeds_35pct_cap ? "text-crimson-deep" : "text-ink"
                          }
                        >
                          {formatPercent(row.share_pct)}
                        </strong>
                      </div>
                    </div>

                    {/* Track with 35% threshold marker */}
                    <div className="relative h-6 w-full bg-paper border border-rule">
                      <div
                        className={`h-full transition-all duration-300 ${
                          row.exceeds_35pct_cap ? "bg-crimson-deep" : "bg-ink"
                        }`}
                        style={{ width: `${pct}%` }}
                      />
                      <div
                        className="absolute top-0 bottom-0 border-l-2 border-dashed border-crimson-deep pointer-events-none"
                        style={{ left: "35%" }}
                        title="35% Anti-Collusion Cap"
                      />
                    </div>
                  </div>
                );
              })}

              <div className="relative h-4 text-[10px] font-mono text-ink-subtle">
                <span className="absolute left-0">0%</span>
                <span
                  className="absolute text-crimson-deep font-semibold -translate-x-1/2"
                  style={{ left: "35%" }}
                >
                  35% CAP
                </span>
                <span className="absolute right-0">100%</span>
              </div>
            </div>
          )}
        </div>
      </div>

      {/* Accredited Chambers & Keys Directory */}
      <div className="space-y-4">
        <h2 className="font-mono text-xs font-semibold uppercase tracking-[0.12em] text-ink">
          {t(locale, "chambersHeading")}
        </h2>

        <div className="space-y-4">
          {chambers.map((ch) => (
            <div key={ch.chamber_id} className="panel-swiss">
              <div className="p-4 border-b border-rule bg-paper/40 flex flex-col sm:flex-row sm:items-center sm:justify-between gap-3">
                <div className="space-y-1">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono text-sm font-bold text-ink">
                      {ch.chamber_id}
                    </span>
                    <span className="border border-rule bg-surface px-1.5 py-0.5 font-mono text-[10px]">
                      {ch.seat_jurisdiction_iso2}
                    </span>
                    {ch.is_governance_signer && (
                      <span className="border border-crimson bg-crimson-tint px-1.5 py-0.5 font-mono text-[10px] font-semibold text-crimson">
                        {t(locale, "govSignerBadge")}
                      </span>
                    )}
                    <StatusBadge
                      value={
                        ch.accreditation_active
                          ? t(locale, "accreditedBadge")
                          : t(locale, "inactiveBadge")
                      }
                    />
                  </div>
                  <p className="text-sm text-ink-muted">
                    {ch.legal_name} ·{" "}
                    <span className="font-mono text-xs tabular-nums">
                      {ch.years_operating} {t(locale, "yearsOperating")}
                    </span>
                  </p>
                </div>

                {adminKey && (
                  <button
                    type="button"
                    onClick={() =>
                      setKeyTargetChamber(
                        keyTargetChamber === ch.chamber_id ? null : ch.chamber_id
                      )
                    }
                    className="btn-ghost shrink-0"
                  >
                    <KeyRound className="h-3.5 w-3.5" />
                    {t(locale, "registerKey")}
                  </button>
                )}
              </div>

              {adminKey && keyTargetChamber === ch.chamber_id && (
                <form
                  onSubmit={(e) => void handleRegisterKey(e)}
                  className="p-4 bg-paper border-b border-rule space-y-3"
                >
                  <div className="grid grid-cols-1 md:grid-cols-12 gap-3">
                    <input
                      required
                      placeholder="key_id (8–64 chars)"
                      value={newKeyForm.key_id}
                      onChange={(e) =>
                        setNewKeyForm({ ...newKeyForm, key_id: e.target.value })
                      }
                      className="input-swiss font-mono text-xs md:col-span-4"
                    />
                    <input
                      required
                      type="number"
                      min={1}
                      placeholder="Epoch"
                      value={newKeyForm.accreditation_epoch}
                      onChange={(e) =>
                        setNewKeyForm({
                          ...newKeyForm,
                          accreditation_epoch: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs md:col-span-2"
                    />
                    <input
                      required
                      placeholder="Ed25519 pubkey (43-char Base64url)"
                      value={newKeyForm.public_key_b64url}
                      onChange={(e) =>
                        setNewKeyForm({
                          ...newKeyForm,
                          public_key_b64url: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs md:col-span-6"
                    />
                  </div>
                  <div className="flex items-center justify-between">
                    <label className="inline-flex items-center gap-2 text-xs text-ink-muted">
                      <input
                        type="checkbox"
                        checked={newKeyForm.rotate_active}
                        onChange={(e) =>
                          setNewKeyForm({
                            ...newKeyForm,
                            rotate_active: e.target.checked,
                          })
                        }
                      />
                      rotate_active
                    </label>
                    <button type="submit" className="btn-primary">
                      {t(locale, "submit")}
                    </button>
                  </div>
                </form>
              )}

              <div className="p-4 overflow-x-auto">
                {ch.keys.length === 0 ? (
                  <p className="text-xs font-mono text-ink-subtle">
                    {t(locale, "noKeysYet")}
                  </p>
                ) : (
                  <table className="w-full text-left font-mono text-[11px]">
                    <thead className="border-b border-rule text-[10px] uppercase text-ink-subtle">
                      <tr>
                        <th className="pb-2 pr-4">Key ID</th>
                        <th className="pb-2 pr-4">{t(locale, "epochLabel")}</th>
                        <th className="pb-2 pr-4">Alg</th>
                        <th className="pb-2 pr-4">Status</th>
                        <th className="pb-2 pr-4">{t(locale, "publicKeyLabel")}</th>
                        <th className="pb-2 pr-4">Activated</th>
                        {adminKey && <th className="pb-2 text-right">Action</th>}
                      </tr>
                    </thead>
                    <tbody className="divide-y divide-rule">
                      {ch.keys.map((k) => (
                        <tr key={k.key_id}>
                          <td className="py-2.5 pr-4 font-semibold text-ink">
                            {k.key_id}
                          </td>
                          <td className="py-2.5 pr-4 tabular-nums">
                            #{k.accreditation_epoch}
                          </td>
                          <td className="py-2.5 pr-4">{k.algorithm}</td>
                          <td className="py-2.5 pr-4">
                            <StatusBadge value={k.status} />
                          </td>
                          <td className="py-2.5 pr-4">
                            <div className="flex items-center gap-1.5">
                              <span className="truncate max-w-[180px]" title={k.public_key_b64url}>
                                {k.public_key_b64url}
                              </span>
                              <CopyButton text={k.public_key_b64url} compact />
                            </div>
                          </td>
                          <td className="py-2.5 pr-4 whitespace-nowrap text-ink-muted">
                            {formatDateTime(k.activated_at, locale)}
                            {k.revoked_at && (
                              <div className="text-[10px] text-crimson-deep">
                                Revoked: {k.revocation_reason}
                              </div>
                            )}
                          </td>
                          {adminKey && (
                            <td className="py-2.5 text-right">
                              {k.status === "ACTIVE" && (
                                <button
                                  type="button"
                                  onClick={() => void handleRevokeKey(ch.chamber_id, k.key_id)}
                                  className="text-[10px] uppercase tracking-wider font-semibold text-crimson-deep hover:underline"
                                >
                                  {t(locale, "revokeKey")}
                                </button>
                              )}
                            </td>
                          )}
                        </tr>
                      ))}
                    </tbody>
                  </table>
                )}
              </div>
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}
