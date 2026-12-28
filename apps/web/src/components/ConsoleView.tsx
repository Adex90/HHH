"use client";

import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Database,
  Download,
  FileText,
  KeyRound,
  Lock,
  Plus,
  RefreshCw,
  Scale,
  ShieldAlert,
  ShieldCheck,
  TrendingUp,
  Unlock,
} from "lucide-react";
import { api, ApiClientError } from "@/lib/api";
import {
  formatDateTime,
  formatRatioAsPercent,
  formatUsd,
  isValidLei,
  isValidUuid,
  toNumeric,
  truncateHash,
} from "@/lib/format";
import { t } from "@/lib/i18n";
import type {
  ApiClientSummary,
  ChamberResponse,
  CollateralStatus,
  ContractResponse,
  CreateApiClientResponse,
  DemoSeedResponse,
  EntityResponse,
  IngestAttestationResponse,
  RevenueMetricsResponse,
  StoredAttestationResponse,
} from "@/lib/types";
import { useAppContext } from "./AppContext";
import { CopyButton, KpiCell, NoticeBanner, SectionHeader, StatusBadge } from "./UiPrimitives";

type ConsoleTab = "revenue" | "entities" | "contracts" | "chambers" | "clients" | "attestations";

const COLLATERAL_OPTIONS: CollateralStatus[] = [
  "PENDING",
  "COVERED",
  "RELEASED",
  "EXECUTED",
  "EXPIRED",
];

export function ConsoleView() {
  const {
    locale,
    adminKey,
    setAdminKey,
    rememberAdminSession,
    setRememberAdminSession,
    clearAdminKey,
    health,
    refreshHealth,
  } = useAppContext();

  const [keyInput, setKeyInput] = useState(adminKey);
  const [tab, setTab] = useState<ConsoleTab>("revenue");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [success, setSuccess] = useState<string | null>(null);

  // Loaded data
  const [revenue, setRevenue] = useState<RevenueMetricsResponse | null>(null);
  const [entities, setEntities] = useState<EntityResponse[]>([]);
  const [chambers, setChambers] = useState<ChamberResponse[]>([]);
  const [contracts, setContracts] = useState<ContractResponse[]>([]);
  const [clients, setClients] = useState<ApiClientSummary[]>([]);
  const [isoFilter, setIsoFilter] = useState("");

  // Demo seed state
  const [seedResult, setSeedResult] = useState<DemoSeedResponse | null>(null);

  // Entity creation form
  const [entityForm, setEntityForm] = useState({
    lei: "",
    legal_name: "",
    jurisdiction_iso2: "MX",
    tax_id: "",
  });

  // Contract creation form
  const [contractForm, setContractForm] = useState({
    client_entity_id: "",
    counterparty_entity_id: "",
    chamber_id: "",
    language_code: "es",
    governing_law: "Codigo de Comercio / Reglas de Arbitraje Privado",
    currency_iso4217: "USD",
    contract_value_usd: "650000.00",
    term_days: "120",
    bond_pct: "0.2000",
    clearing_fee_rate: "0.00350",
    actuarial_fee_rate: "0.01000",
  });
  const [expandedClauseId, setExpandedClauseId] = useState<string | null>(null);
  const [clauseChecks, setClauseChecks] = useState<
    Record<string, "MATCH" | "MISMATCH" | "UNAVAILABLE">
  >({});

  // Chambers & Ed25519 key lifecycle (admin)
  const [showChamberForm, setShowChamberForm] = useState(false);
  const [newChamberForm, setNewChamberForm] = useState({
    chamber_id: "",
    legal_name: "",
    seat_jurisdiction_iso2: "CH",
    years_operating: "5",
    is_governance_signer: false,
  });
  const [keyTargetChamber, setKeyTargetChamber] = useState<string | null>(null);
  const [newKeyForm, setNewKeyForm] = useState({
    key_id: "",
    accreditation_epoch: "1",
    public_key_b64url: "",
    rotate_active: true,
  });

  // API Client creation form
  const [clientForm, setClientForm] = useState({
    entity_id: "",
    annual_base_fee_usd: "3000.00",
    included_queries_per_year: "100",
    extra_query_fee_usd: "25.00",
  });
  const [provisionedClient, setProvisionedClient] = useState<CreateApiClientResponse | null>(
    null
  );

  // Attestation inspection & ingestion
  const [inspectId, setInspectId] = useState("");
  const [inspectedAtt, setInspectedAtt] = useState<StoredAttestationResponse | null>(null);
  const [ingestJson, setIngestJson] = useState("");
  const [govQuarantine, setGovQuarantine] = useState(false);
  const [ingestResult, setIngestResult] = useState<IngestAttestationResponse | null>(null);

  useEffect(() => {
    setKeyInput(adminKey);
  }, [adminKey]);

  const entityMap = useMemo(() => {
    const map = new Map<string, EntityResponse>();
    for (const ent of entities) map.set(ent.id, ent);
    return map;
  }, [entities]);

  const eligibleChambers = useMemo(
    () => chambers.filter((c) => !c.is_governance_signer && c.accreditation_active),
    [chambers]
  );

  const loadAllAdmin = useCallback(
    async (activeKey?: string, filterIso?: string) => {
      const key = (activeKey ?? adminKey).trim();
      if (!key) return;
      const effectiveIso = (filterIso ?? "").trim().toUpperCase();
      setLoading(true);
      setError(null);
      try {
        const [rev, ents, chs, ctrs, clis] = await Promise.all([
          api.getRevenueMetrics(key),
          api.listEntities(key, effectiveIso.length === 2 ? effectiveIso : undefined),
          api.listChambers(),
          api.listContracts(key),
          api.listApiClients(key),
        ]);
        setRevenue(rev);
        setEntities(ents);
        setChambers(chs);
        setContracts(ctrs);
        setClients(clis);

        // Pre-populate dropdown defaults without overwriting user picks
        const firstEligible = chs.find((c) => !c.is_governance_signer && c.accreditation_active);
        setContractForm((prev) => ({
          ...prev,
          client_entity_id: prev.client_entity_id || ents[0]?.id || "",
          counterparty_entity_id:
            prev.counterparty_entity_id || ents[1]?.id || ents[0]?.id || "",
          chamber_id: prev.chamber_id || firstEligible?.chamber_id || "",
        }));
        setClientForm((prev) => ({
          ...prev,
          entity_id: prev.entity_id || ents[0]?.id || "",
        }));
      } catch (err) {
        if (err instanceof ApiClientError) {
          setError(`${err.code} (${err.status}): ${err.message}`);
        } else {
          setError(err instanceof Error ? err.message : "Failed to load admin data");
        }
      } finally {
        setLoading(false);
      }
    },
    [adminKey]
  );

  useEffect(() => {
    if (adminKey) {
      void loadAllAdmin(adminKey);
    }
  }, [adminKey, loadAllAdmin]);

  const handleUnlock = async (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = keyInput.trim();
    if (!trimmed) return;
    setSuccess(null);
    setAdminKey(trimmed);
    await loadAllAdmin(trimmed);
  };

  const handleLock = () => {
    clearAdminKey();
    setKeyInput("");
    setRevenue(null);
    setEntities([]);
    setContracts([]);
    setClients([]);
    setSeedResult(null);
    setProvisionedClient(null);
    setInspectedAtt(null);
    setIngestResult(null);
    setError(null);
    setSuccess(null);
  };

  const handleSeedDemo = async () => {
    if (!adminKey) return;
    setLoading(true);
    setError(null);
    setSuccess(null);
    try {
      const res = await api.seedDemo(adminKey);
      setSeedResult(res);
      setSuccess(
        res.already_seeded
          ? "Database already contains attestations; state preserved."
          : `Seeded ${res.entities_seeded} entities, ${res.chambers_seeded} chambers, ${res.contracts_seeded} contracts, ${res.attestations_seeded} attestations.`
      );
      await refreshHealth();
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Seed failed");
    } finally {
      setLoading(false);
    }
  };

  const handleCreateEntity = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    const normalizedLei = entityForm.lei.trim().toUpperCase();
    if (!isValidLei(normalizedLei)) {
      setError(t(locale, "lookupInvalidLei"));
      return;
    }
    try {
      const created = await api.createEntity(adminKey, {
        entity_type: "LEGAL_ENTITY",
        lei: normalizedLei,
        legal_name: entityForm.legal_name.trim(),
        jurisdiction_iso2: entityForm.jurisdiction_iso2.trim().toUpperCase(),
        tax_id: entityForm.tax_id.trim(),
      });
      setSuccess(`Entity onboarded: ${created.legal_name} (${created.lei})`);
      setEntityForm({ lei: "", legal_name: "", jurisdiction_iso2: "MX", tax_id: "" });
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Failed to create entity");
    }
  };

  const handleCreateContract = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    try {
      const created = await api.createContract(adminKey, {
        client_entity_id: contractForm.client_entity_id,
        counterparty_entity_id: contractForm.counterparty_entity_id,
        chamber_id: contractForm.chamber_id,
        language_code: contractForm.language_code,
        governing_law: contractForm.governing_law.trim(),
        currency_iso4217: contractForm.currency_iso4217.trim().toUpperCase(),
        contract_value_usd: contractForm.contract_value_usd.trim(),
        term_days: Number.parseInt(contractForm.term_days, 10) || 90,
        bond_pct: contractForm.bond_pct.trim(),
        clearing_fee_rate: contractForm.clearing_fee_rate.trim(),
        actuarial_fee_rate: contractForm.actuarial_fee_rate.trim(),
      });
      setSuccess(
        `Contract registered: ${truncateHash(created.contract_id, 8, 4)} (${created.arbitrator_count} arb.)`
      );
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Failed to create contract");
    }
  };

  const handleCollateralChange = async (contractId: string, nextStatus: string) => {
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    try {
      await api.updateCollateralStatus(adminKey, contractId, nextStatus);
      setSuccess(`Collateral updated to ${nextStatus}`);
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Collateral update failed");
    }
  };

  const handleCreateClient = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    setProvisionedClient(null);
    try {
      const created = await api.createApiClient(adminKey, {
        entity_id: clientForm.entity_id,
        annual_base_fee_usd: clientForm.annual_base_fee_usd.trim(),
        included_queries_per_year:
          Number.parseInt(clientForm.included_queries_per_year, 10) || 100,
        extra_query_fee_usd: clientForm.extra_query_fee_usd.trim(),
      });
      setProvisionedClient(created);
      setSuccess(`Layer 1 API client provisioned: ${truncateHash(created.api_client_id, 8, 4)}`);
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Client creation failed");
    }
  };

  const triggerBlobDownload = (blob: Blob, filename: string) => {
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    a.href = url;
    a.download = filename;
    document.body.appendChild(a);
    a.click();
    a.remove();
    window.setTimeout(() => URL.revokeObjectURL(url), 1000);
  };

  const handleDownloadContractPdf = async (contract: ContractResponse) => {
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    try {
      const artifact = await api.downloadContractPdf(adminKey, contract.contract_id);
      triggerBlobDownload(artifact.blob, artifact.filename);
      setSuccess(
        locale === "es"
          ? `PDF generado: ${artifact.filename} (optin_clause_sha256 ${artifact.verified ? "verificado" : "recibido"}: ${truncateHash(artifact.sha256 ?? contract.optin_clause_sha256, 10, 6)})`
          : `PDF generated: ${artifact.filename} (optin_clause_sha256 ${artifact.verified ? "verified" : "received"}: ${truncateHash(artifact.sha256 ?? contract.optin_clause_sha256, 10, 6)})`
      );
    } catch (err) {
      setError(
        err instanceof ApiClientError ? `${err.code}: ${err.message}` : "PDF download failed"
      );
    }
  };

  const handleDownloadContractClause = async (contract: ContractResponse) => {
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    try {
      const artifact = await api.downloadContractClause(adminKey, contract.contract_id);
      triggerBlobDownload(artifact.blob, artifact.filename);
      setSuccess(
        locale === "es"
          ? `Clausula UTF-8 descargada: ${artifact.filename} (${artifact.verified ? "SHA-256 verificado" : "listo"})`
          : `UTF-8 clause downloaded: ${artifact.filename} (${artifact.verified ? "SHA-256 verified" : "ready"})`
      );
    } catch (err) {
      setError(
        err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Clause download failed"
      );
    }
  };

  const handleVerifyClauseHash = async (contract: ContractResponse) => {
    if (typeof window === "undefined" || !window.crypto?.subtle) {
      setClauseChecks((prev) => ({ ...prev, [contract.contract_id]: "UNAVAILABLE" }));
      return;
    }
    const bytes = new TextEncoder().encode(contract.clause_package_text);
    const digest = await window.crypto.subtle.digest("SHA-256", bytes);
    const hex = Array.from(new Uint8Array(digest))
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("");
    const ok = hex === contract.optin_clause_sha256.toLowerCase();
    setClauseChecks((prev) => ({
      ...prev,
      [contract.contract_id]: ok ? "MATCH" : "MISMATCH",
    }));
  };

  const handleCreateChamber = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey) return;
    setError(null);
    setSuccess(null);
    try {
      const created = await api.createChamber(adminKey, {
        chamber_id: newChamberForm.chamber_id.trim(),
        legal_name: newChamberForm.legal_name.trim(),
        seat_jurisdiction_iso2: newChamberForm.seat_jurisdiction_iso2.trim().toUpperCase(),
        years_operating: Number.parseInt(newChamberForm.years_operating, 10) || 0,
        is_governance_signer: newChamberForm.is_governance_signer,
      });
      setSuccess(
        locale === "es"
          ? `Camara acreditada: ${created.chamber_id}`
          : `Chamber accredited: ${created.chamber_id}`
      );
      setShowChamberForm(false);
      setNewChamberForm({
        chamber_id: "",
        legal_name: "",
        seat_jurisdiction_iso2: "CH",
        years_operating: "5",
        is_governance_signer: false,
      });
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(
        err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Chamber creation failed"
      );
    }
  };

  const handleRegisterChamberKey = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey || !keyTargetChamber) return;
    setError(null);
    setSuccess(null);
    try {
      const created = await api.registerChamberKey(adminKey, keyTargetChamber, {
        key_id: newKeyForm.key_id.trim(),
        accreditation_epoch: Number.parseInt(newKeyForm.accreditation_epoch, 10) || 1,
        public_key_b64url: newKeyForm.public_key_b64url.trim(),
        rotate_active: newKeyForm.rotate_active,
      });
      setSuccess(
        locale === "es"
          ? `Llave registrada (${created.status}): ${created.key_id} — epoch #${created.accreditation_epoch}`
          : `Key registered (${created.status}): ${created.key_id} — epoch #${created.accreditation_epoch}`
      );
      setKeyTargetChamber(null);
      setNewKeyForm({
        key_id: "",
        accreditation_epoch: "1",
        public_key_b64url: "",
        rotate_active: true,
      });
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(
        err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Key registration failed"
      );
    }
  };

  const handleRevokeChamberKey = async (chamberId: string, keyId: string) => {
    if (!adminKey) return;
    const reason = window.prompt(t(locale, "revokeReasonPrompt"));
    if (!reason || reason.trim().length < 3) return;
    setError(null);
    setSuccess(null);
    try {
      const res = await api.revokeChamberKey(adminKey, chamberId, keyId, reason.trim());
      setSuccess(
        locale === "es"
          ? `Llave revocada: ${res.key_id}. Nota: si hubo entradas en ventana de 90 dias, firme y envie DISPUTED_EXECUTION con una camara de gobernanza.`
          : `Key revoked: ${res.key_id}. Note: for entries within 90 days, sign and submit DISPUTED_EXECUTION with a governance signer.`
      );
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(
        err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Key revocation failed"
      );
    }
  };

  const handleRevokeClient = async (apiClientId: string) => {
    if (!adminKey) return;
    const confirmed = window.confirm(
      locale === "es"
        ? `Revocar permanentemente el cliente API ${truncateHash(apiClientId, 8, 4)}?`
        : `Permanently revoke API client ${truncateHash(apiClientId, 8, 4)}?`
    );
    if (!confirmed) return;
    setError(null);
    setSuccess(null);
    try {
      const res = await api.revokeApiClient(adminKey, apiClientId);
      setSuccess(
        res.already_revoked
          ? locale === "es"
            ? `Cliente API ya estaba revocado: ${truncateHash(res.api_client_id, 8, 4)}`
            : `API client was already revoked: ${truncateHash(res.api_client_id, 8, 4)}`
          : locale === "es"
            ? `Cliente API revocado: ${truncateHash(res.api_client_id, 8, 4)}`
            : `API client revoked: ${truncateHash(res.api_client_id, 8, 4)}`
      );
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(
        err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Client revocation failed"
      );
    }
  };

  const handleInspectAttestation = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!adminKey) return;
    setError(null);
    setInspectedAtt(null);
    if (!isValidUuid(inspectId)) {
      setError("entry_id must be a valid UUID.");
      return;
    }
    try {
      const res = await api.getAttestation(adminKey, inspectId);
      setInspectedAtt(res);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Inspection failed");
    }
  };

  const handleIngestAttestation = async (e: React.FormEvent) => {
    e.preventDefault();
    setError(null);
    setSuccess(null);
    setIngestResult(null);
    let parsed: Record<string, unknown>;
    try {
      parsed = JSON.parse(ingestJson) as Record<string, unknown>;
    } catch {
      setError("Invalid JSON payload for attestation.");
      return;
    }
    try {
      const res = await api.ingestAttestation(parsed, {
        governanceQuarantine: govQuarantine,
        adminKey,
      });
      setIngestResult(res);
      setSuccess(`Attestation ingested at seq #${res.seq_number}`);
      await loadAllAdmin(adminKey, isoFilter);
    } catch (err) {
      setError(err instanceof ApiClientError ? `${err.code}: ${err.message}` : "Ingestion failed");
    }
  };

  // Live contract preview calculation (mirrors services/api/src/routes/contracts.rs)
  const previewVal = toNumeric(contractForm.contract_value_usd);
  const previewTerm = Math.max(1, Number.parseInt(contractForm.term_days, 10) || 90);
  const previewBondPct = toNumeric(contractForm.bond_pct);
  const previewClearingRate = toNumeric(contractForm.clearing_fee_rate);
  const previewActuarialRate = toNumeric(contractForm.actuarial_fee_rate);
  const previewArbitrators = previewVal <= 500000 ? 1 : 3;
  const previewBondUsd = previewVal * previewBondPct;
  const previewExposure = (previewVal * previewBondPct * previewTerm) / 360;
  const previewClearingFee = previewVal * previewClearingRate;
  const previewActuarialFee = previewExposure * previewActuarialRate;

  // Stacked revenue bar proportions
  const l1 = toNumeric(revenue?.layer1_total_usd);
  const l2 = toNumeric(revenue?.layer2_clearing_usd);
  const l3 = toNumeric(revenue?.layer3_actuarial_usd);
  const revSum = Math.max(0.01, l1 + l2 + l3);
  const p1 = (l1 / revSum) * 100;
  const p2 = (l2 / revSum) * 100;
  const p3 = (l3 / revSum) * 100;

  const tabs: { id: ConsoleTab; label: string; icon: React.ComponentType<{ className?: string }> }[] =
    [
      { id: "revenue", label: t(locale, "tabRevenue"), icon: TrendingUp },
      { id: "entities", label: t(locale, "tabEntities"), icon: Database },
      { id: "contracts", label: t(locale, "tabContracts"), icon: FileText },
      {
        id: "chambers",
        label: locale === "es" ? "Cámaras y Llaves" : "Chambers & Keys",
        icon: Scale,
      },
      { id: "clients", label: t(locale, "tabClients"), icon: KeyRound },
      { id: "attestations", label: t(locale, "tabAttestations"), icon: ShieldAlert },
    ];

  return (
    <div className="space-y-8">
      <SectionHeader
        eyebrow={t(locale, "consoleEyebrow")}
        title={t(locale, "consoleTitle")}
        description={t(locale, "consoleDesc")}
        actions={
          adminKey && (
            <button
              type="button"
              onClick={() => void loadAllAdmin(adminKey, isoFilter)}
              disabled={loading}
              className="btn-ghost"
            >
              <RefreshCw className={`h-3.5 w-3.5 ${loading ? "animate-spin" : ""}`} />
              {t(locale, "refresh")}
            </button>
          )
        }
      />

      {/* Admin Key Vault */}
      <div className="panel-swiss">
        <form onSubmit={(e) => void handleUnlock(e)} className="p-5 space-y-4">
          <div className="grid grid-cols-1 md:grid-cols-12 gap-4 items-end">
            <div className="md:col-span-6">
              <label className="block font-mono text-[10px] font-semibold uppercase tracking-[0.1em] text-ink-subtle mb-1.5">
                {t(locale, "adminVaultLabel")}
              </label>
              <input
                type="password"
                value={keyInput}
                onChange={(e) => setKeyInput(e.target.value)}
                placeholder={t(locale, "adminVaultPlaceholder")}
                className="input-swiss font-mono text-xs"
              />
            </div>

            <div className="md:col-span-6 flex flex-wrap gap-2">
              <button type="submit" disabled={loading} className="btn-primary h-[38px]">
                <Unlock className="h-3.5 w-3.5" />
                {t(locale, "unlockBtn")}
              </button>
              {adminKey && (
                <button
                  type="button"
                  onClick={handleLock}
                  className="btn-secondary h-[38px]"
                >
                  <Lock className="h-3.5 w-3.5" />
                  {t(locale, "lockBtn")}
                </button>
              )}
              {adminKey && health?.demo_mode && (
                <button
                  type="button"
                  onClick={() => void handleSeedDemo()}
                  disabled={loading}
                  className="btn-ghost h-[38px] border-amber text-amber"
                >
                  <Plus className="h-3.5 w-3.5" />
                  {t(locale, "seedDemoBtn")}
                </button>
              )}
            </div>
          </div>

          <label className="inline-flex items-center gap-2 text-xs text-ink-muted cursor-pointer">
            <input
              type="checkbox"
              checked={rememberAdminSession}
              onChange={(e) => setRememberAdminSession(e.target.checked)}
            />
            {t(locale, "rememberSession")}
          </label>
        </form>
      </div>

      {error && <NoticeBanner variant="error">{error}</NoticeBanner>}
      {success && <NoticeBanner variant="ok">{success}</NoticeBanner>}

      {seedResult?.demo_api_key && (
        <NoticeBanner variant="warn" title={t(locale, "oneTimeKeyBanner")}>
          <div className="flex flex-wrap items-center gap-2 font-mono text-xs">
            <code className="bg-surface border border-rule px-2 py-1 break-all">
              {seedResult.demo_api_key}
            </code>
            <CopyButton text={seedResult.demo_api_key} />
          </div>
        </NoticeBanner>
      )}

      {!adminKey ? (
        <NoticeBanner variant="info">{t(locale, "consoleLockedMsg")}</NoticeBanner>
      ) : (
        <div className="space-y-6">
          {/* Sub-navigation Tabs */}
          <div className="flex overflow-x-auto border-b border-ink">
            {tabs.map((item) => {
              const Icon = item.icon;
              const active = tab === item.id;
              return (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  className={`inline-flex items-center gap-2 whitespace-nowrap px-4 py-2.5 font-mono text-[11px] font-semibold uppercase tracking-[0.08em] border-b-2 transition-colors ${
                    active
                      ? "border-crimson bg-surface text-ink"
                      : "border-transparent text-ink-muted hover:text-ink"
                  }`}
                >
                  <Icon className="h-3.5 w-3.5" />
                  {item.label}
                </button>
              );
            })}
          </div>

          {/* TAB 1: Revenue Telemetry (3 Layers) */}
          {tab === "revenue" && revenue && (
            <div className="space-y-6">
              <div className="grid grid-cols-1 sm:grid-cols-2 lg:grid-cols-4 border border-rule divide-y sm:divide-y-0 lg:divide-x divide-rule">
                <KpiCell
                  label={t(locale, "layer1Title")}
                  value={formatUsd(revenue.layer1_total_usd, locale)}
                  sub={`${t(locale, "apiBaseLabel")}: ${formatUsd(revenue.api_base_annual_usd, locale)}`}
                />
                <KpiCell
                  label={t(locale, "layer2Title")}
                  value={formatUsd(revenue.layer2_clearing_usd, locale)}
                  sub={`${t(locale, "contractVolLabel")}: ${formatUsd(revenue.total_contract_volume_usd, locale, 0)}`}
                />
                <KpiCell
                  label={t(locale, "layer3Title")}
                  value={formatUsd(revenue.layer3_actuarial_usd, locale)}
                  sub={`${t(locale, "avgExposureLabel")}: ${formatUsd(revenue.avg_simultaneous_exposure_usd, locale, 0)}`}
                />
                <KpiCell
                  label={t(locale, "totalAccruedTitle")}
                  value={formatUsd(revenue.total_accrued_revenue_usd, locale)}
                  sub={`${t(locale, "totalContractsLabel")}: ${revenue.total_contracts}`}
                  tone="ok"
                />
              </div>

              <div className="panel-swiss p-5 space-y-4">
                <div className="flex items-center justify-between text-xs font-mono">
                  <span className="uppercase tracking-[0.1em] text-ink-subtle">
                    Revenue Mix (L1 / L2 / L3)
                  </span>
                  <span className="tabular-nums text-ink">
                    {t(locale, "demoQueriesLabel")}: {revenue.total_demo_queries}
                  </span>
                </div>

                <div className="h-7 w-full flex border border-ink overflow-hidden bg-paper">
                  <div
                    className="bg-ink h-full transition-all"
                    style={{ width: `${p1}%` }}
                    title={`Layer 1: ${formatUsd(revenue.layer1_total_usd, locale)}`}
                  />
                  <div
                    className="bg-crimson h-full transition-all"
                    style={{ width: `${p2}%` }}
                    title={`Layer 2: ${formatUsd(revenue.layer2_clearing_usd, locale)}`}
                  />
                  <div
                    className="bg-forest h-full transition-all"
                    style={{ width: `${p3}%` }}
                    title={`Layer 3: ${formatUsd(revenue.layer3_actuarial_usd, locale)}`}
                  />
                </div>

                <div className="grid grid-cols-1 sm:grid-cols-3 gap-4 pt-2 font-mono text-[11px]">
                  <div className="flex items-center gap-2">
                    <span className="h-3 w-3 bg-ink shrink-0" />
                    <span>
                      L1 ({p1.toFixed(1)}%) — {t(locale, "apiExtraLabel")}:{" "}
                      {formatUsd(revenue.api_extra_queries_usd, locale)}
                    </span>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="h-3 w-3 bg-crimson shrink-0" />
                    <span>L2 ({p2.toFixed(1)}%) — Clearing</span>
                  </div>
                  <div className="flex items-center gap-2">
                    <span className="h-3 w-3 bg-forest shrink-0" />
                    <span>L3 ({p3.toFixed(1)}%) — Actuarial</span>
                  </div>
                </div>

                <p className="border-t border-rule pt-3 text-xs text-ink-muted">
                  {t(locale, "zeroCustodyFootnote")}
                </p>
              </div>
            </div>
          )}

          {/* TAB 2: Entities (KYB — LEGAL_ENTITY only) */}
          {tab === "entities" && (
            <div className="space-y-6">
              <form
                onSubmit={(e) => void handleCreateEntity(e)}
                className="panel-swiss p-5 space-y-4"
              >
                <div className="flex items-center justify-between">
                  <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
                    {t(locale, "newEntityHeading")}
                  </h3>
                  <span className="border border-ink bg-paper px-2 py-0.5 font-mono text-[10px]">
                    LEGAL_ENTITY ONLY
                  </span>
                </div>
                <div className="grid grid-cols-1 md:grid-cols-12 gap-3">
                  <input
                    required
                    maxLength={20}
                    placeholder="LEI (20 chars)"
                    value={entityForm.lei}
                    onChange={(e) =>
                      setEntityForm({ ...entityForm, lei: e.target.value.toUpperCase() })
                    }
                    className="input-swiss font-mono text-xs md:col-span-3 uppercase"
                  />
                  <input
                    required
                    placeholder="Legal Name"
                    value={entityForm.legal_name}
                    onChange={(e) =>
                      setEntityForm({ ...entityForm, legal_name: e.target.value })
                    }
                    className="input-swiss text-xs md:col-span-4"
                  />
                  <input
                    required
                    maxLength={2}
                    placeholder="ISO2"
                    value={entityForm.jurisdiction_iso2}
                    onChange={(e) =>
                      setEntityForm({
                        ...entityForm,
                        jurisdiction_iso2: e.target.value.toUpperCase(),
                      })
                    }
                    className="input-swiss font-mono text-xs md:col-span-1 uppercase"
                  />
                  <input
                    required
                    placeholder="Tax ID (hashed w/ pepper)"
                    value={entityForm.tax_id}
                    onChange={(e) =>
                      setEntityForm({ ...entityForm, tax_id: e.target.value })
                    }
                    className="input-swiss font-mono text-xs md:col-span-2"
                  />
                  <button type="submit" className="btn-primary md:col-span-2 h-[38px]">
                    {t(locale, "submit")}
                  </button>
                </div>
              </form>

              <div className="panel-swiss overflow-x-auto">
                <div className="border-b border-rule px-4 py-3 bg-paper/40 flex items-center justify-between gap-3">
                  <span className="font-mono text-[10px] uppercase tracking-[0.1em] text-ink-subtle">
                    {entities.length} LEGAL_ENTITY records
                  </span>
                  <div className="flex items-center gap-2">
                    <input
                      maxLength={2}
                      placeholder={t(locale, "filterIso2")}
                      value={isoFilter}
                      onChange={(e) => setIsoFilter(e.target.value.toUpperCase())}
                      className="input-swiss font-mono text-[11px] w-28 py-1 uppercase"
                    />
                    <button
                      type="button"
                      onClick={() => void loadAllAdmin(adminKey, isoFilter)}
                      className="btn-ghost"
                    >
                      {t(locale, "refresh")}
                    </button>
                  </div>
                </div>
                <table className="w-full text-left font-mono text-[11px]">
                  <thead className="border-b border-ink bg-paper text-[10px] uppercase text-ink-subtle">
                    <tr>
                      <th className="px-4 py-2.5">LEI</th>
                      <th className="px-4 py-2.5">Legal Name</th>
                      <th className="px-4 py-2.5">ISO-2</th>
                      <th className="px-4 py-2.5">tax_id_salted_sha256</th>
                      <th className="px-4 py-2.5">Created</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-rule bg-surface">
                    {entities.map((ent) => (
                      <tr key={ent.id}>
                        <td className="px-4 py-2.5 font-semibold whitespace-nowrap">
                          {ent.lei}
                        </td>
                        <td className="px-4 py-2.5 font-sans text-xs">{ent.legal_name}</td>
                        <td className="px-4 py-2.5">{ent.jurisdiction_iso2}</td>
                        <td className="px-4 py-2.5">
                          <div className="flex items-center gap-1.5">
                            <span title={ent.tax_id_salted_sha256}>
                              {truncateHash(ent.tax_id_salted_sha256, 10, 6)}
                            </span>
                            <CopyButton text={ent.tax_id_salted_sha256} compact />
                          </div>
                        </td>
                        <td className="px-4 py-2.5 whitespace-nowrap text-ink-muted">
                          {formatDateTime(ent.created_at, locale)}
                        </td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {/* TAB 3: Contracts & Off-Balance-Sheet Collateral */}
          {tab === "contracts" && (
            <div className="space-y-6">
              <form
                onSubmit={(e) => void handleCreateContract(e)}
                className="panel-swiss p-5 space-y-4"
              >
                <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
                  {t(locale, "newContractHeading")}
                </h3>

                <div className="grid grid-cols-1 md:grid-cols-3 gap-3">
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Client Entity
                    </label>
                    <select
                      required
                      value={contractForm.client_entity_id}
                      onChange={(e) =>
                        setContractForm({ ...contractForm, client_entity_id: e.target.value })
                      }
                      className="input-swiss text-xs"
                    >
                      {entities.map((ent) => (
                        <option key={ent.id} value={ent.id}>
                          {ent.legal_name} ({ent.lei.slice(0, 8)}…)
                        </option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Counterparty Entity
                    </label>
                    <select
                      required
                      value={contractForm.counterparty_entity_id}
                      onChange={(e) =>
                        setContractForm({
                          ...contractForm,
                          counterparty_entity_id: e.target.value,
                        })
                      }
                      className="input-swiss text-xs"
                    >
                      {entities.map((ent) => (
                        <option key={ent.id} value={ent.id}>
                          {ent.legal_name} ({ent.lei.slice(0, 8)}…)
                        </option>
                      ))}
                    </select>
                  </div>
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Accredited Chamber
                    </label>
                    <select
                      required
                      value={contractForm.chamber_id}
                      onChange={(e) =>
                        setContractForm({ ...contractForm, chamber_id: e.target.value })
                      }
                      className="input-swiss font-mono text-xs"
                    >
                      {eligibleChambers.map((ch) => (
                        <option key={ch.chamber_id} value={ch.chamber_id}>
                          {ch.chamber_id} ({ch.seat_jurisdiction_iso2})
                        </option>
                      ))}
                    </select>
                  </div>
                </div>

                <div className="grid grid-cols-2 md:grid-cols-6 gap-3">
                  <div className="col-span-2">
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Governing Law
                    </label>
                    <input
                      required
                      value={contractForm.governing_law}
                      onChange={(e) =>
                        setContractForm({ ...contractForm, governing_law: e.target.value })
                      }
                      className="input-swiss text-xs"
                    />
                  </div>
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Lang
                    </label>
                    <select
                      value={contractForm.language_code}
                      onChange={(e) =>
                        setContractForm({ ...contractForm, language_code: e.target.value })
                      }
                      className="input-swiss font-mono text-xs"
                    >
                      <option value="es">es</option>
                      <option value="en">en</option>
                    </select>
                  </div>
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Value (USD)
                    </label>
                    <input
                      required
                      value={contractForm.contract_value_usd}
                      onChange={(e) =>
                        setContractForm({
                          ...contractForm,
                          contract_value_usd: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs tabular-nums"
                    />
                  </div>
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Term (days)
                    </label>
                    <input
                      required
                      type="number"
                      min={1}
                      max={3650}
                      value={contractForm.term_days}
                      onChange={(e) =>
                        setContractForm({ ...contractForm, term_days: e.target.value })
                      }
                      className="input-swiss font-mono text-xs tabular-nums"
                    />
                  </div>
                  <div>
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Bond %
                    </label>
                    <input
                      required
                      value={contractForm.bond_pct}
                      onChange={(e) =>
                        setContractForm({ ...contractForm, bond_pct: e.target.value })
                      }
                      className="input-swiss font-mono text-xs tabular-nums"
                    />
                  </div>
                </div>

                <div className="border border-rule bg-paper/60 p-3 flex flex-wrap items-center justify-between gap-4 font-mono text-[11px]">
                  <div className="flex flex-wrap gap-5 tabular-nums">
                    <span>
                      <strong>{t(locale, "arbitratorsLabel")}:</strong> {previewArbitrators} (
                      {previewVal <= 500000 ? "≤$500k" : ">$500k"})
                    </span>
                    <span>
                      <strong>{t(locale, "bondAmountLabel")}:</strong>{" "}
                      {formatUsd(previewBondUsd, locale)}
                    </span>
                    <span>
                      <strong>{t(locale, "clearingFeeEstLabel")}:</strong>{" "}
                      {formatUsd(previewClearingFee, locale)}
                    </span>
                    <span>
                      <strong>{t(locale, "actuarialFeeEstLabel")}:</strong>{" "}
                      {formatUsd(previewActuarialFee, locale)}
                    </span>
                  </div>
                  <button type="submit" className="btn-primary">
                    {t(locale, "submit")}
                  </button>
                </div>
              </form>

              <div className="space-y-4">
                {contracts.map((c) => {
                  const clientName =
                    entityMap.get(c.client_entity_id)?.legal_name ?? c.client_entity_id.slice(0, 8);
                  const counterName =
                    entityMap.get(c.counterparty_entity_id)?.legal_name ??
                    c.counterparty_entity_id.slice(0, 8);
                  const isOpen = expandedClauseId === c.contract_id;
                  return (
                    <div key={c.contract_id} className="panel-swiss">
                      <div className="p-4 flex flex-col lg:flex-row lg:items-center lg:justify-between gap-4">
                        <div className="space-y-1.5 min-w-0">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className="font-mono text-xs font-bold text-ink">
                              {clientName} ↔ {counterName}
                            </span>
                            <span className="border border-rule bg-paper px-1.5 py-0.5 font-mono text-[10px] uppercase">
                              {c.chamber_id}
                            </span>
                            <span className="border border-ink bg-surface px-1.5 py-0.5 font-mono text-[10px] font-semibold">
                              {c.arbitrator_count} ARB
                            </span>
                            <span className="border border-rule bg-paper px-1.5 py-0.5 font-mono text-[10px] uppercase">
                              {c.language_code}
                            </span>
                          </div>
                          <div className="flex flex-wrap gap-x-4 gap-y-1 font-mono text-[11px] text-ink-muted tabular-nums">
                            <span>Value: {formatUsd(c.contract_value_usd, locale)}</span>
                            <span>Term: {c.term_days}d</span>
                            <span>Bond: {formatUsd(c.bond_amount_usd, locale)}</span>
                            <span>
                              Clear ({formatRatioAsPercent(c.clearing_fee_rate)}):{" "}
                              {formatUsd(c.estimated_clearing_fee_usd, locale)}
                            </span>
                            <span>
                              Act ({formatRatioAsPercent(c.actuarial_fee_rate)}):{" "}
                              {formatUsd(c.estimated_actuarial_fee_usd, locale)}
                            </span>
                          </div>
                        </div>

                        <div className="flex flex-wrap items-center gap-2 shrink-0">
                          <StatusBadge value={c.collateral_status} />
                          <select
                            aria-label="Update collateral status"
                            value={c.collateral_status}
                            onChange={(e) =>
                              void handleCollateralChange(c.contract_id, e.target.value)
                            }
                            className="input-swiss font-mono text-[11px] w-32 py-1"
                          >
                            {COLLATERAL_OPTIONS.map((st) => (
                              <option key={st} value={st}>
                                {st}
                              </option>
                            ))}
                          </select>
                          <button
                            type="button"
                            onClick={() => void handleDownloadContractPdf(c)}
                            className="btn-ghost"
                            title={locale === "es" ? "Descargar PDF verificable" : "Download verifiable PDF"}
                          >
                            <Download className="h-3.5 w-3.5" />
                            PDF
                          </button>
                          <button
                            type="button"
                            onClick={() =>
                              setExpandedClauseId(isOpen ? null : c.contract_id)
                            }
                            className="btn-ghost"
                          >
                            {isOpen ? t(locale, "hideClause") : t(locale, "viewClause")}
                          </button>
                        </div>
                      </div>

                      {isOpen && (
                        <div className="border-t border-rule bg-paper/50 p-4 space-y-3">
                          <div className="flex flex-wrap items-center justify-between gap-2">
                            <div className="flex flex-wrap items-center gap-2 font-mono text-[10px] text-ink-subtle">
                              <span>optin_clause_sha256:</span>
                              <code className="text-ink break-all">{c.optin_clause_sha256}</code>
                              <CopyButton text={c.optin_clause_sha256} compact />
                              {clauseChecks[c.contract_id] === "MATCH" && (
                                <span className="border border-forest bg-forest-tint px-1.5 py-0.5 text-forest font-semibold">
                                  SHA-256 OK
                                </span>
                              )}
                              {clauseChecks[c.contract_id] === "MISMATCH" && (
                                <span className="border border-crimson bg-crimson-tint px-1.5 py-0.5 text-crimson font-semibold">
                                  SHA-256 MISMATCH
                                </span>
                              )}
                              {clauseChecks[c.contract_id] === "UNAVAILABLE" && (
                                <span className="border border-amber bg-paper px-1.5 py-0.5 text-amber font-semibold">
                                  {locale === "es" ? "Solo contexto seguro" : "HTTPS/localhost only"}
                                </span>
                              )}
                            </div>
                            <div className="flex flex-wrap gap-2">
                              <button
                                type="button"
                                onClick={() => void handleVerifyClauseHash(c)}
                                className="btn-ghost"
                              >
                                <ShieldCheck className="h-3.5 w-3.5" />
                                {locale === "es" ? "Verificar SHA-256" : "Verify SHA-256"}
                              </button>
                              <button
                                type="button"
                                onClick={() => void handleDownloadContractClause(c)}
                                className="btn-ghost"
                              >
                                <Download className="h-3.5 w-3.5" />
                                .TXT
                              </button>
                            </div>
                          </div>
                          <pre className="border border-rule bg-surface p-3 text-xs font-serif whitespace-pre-wrap leading-relaxed text-ink">
                            {c.clause_package_text}
                          </pre>
                        </div>
                      )}
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* TAB: Accredited Chambers & Ed25519 Key Rotation / Revocation */}
          {tab === "chambers" && (
            <div className="space-y-6">
              <div className="flex flex-wrap items-center justify-between gap-3">
                <p className="text-xs text-ink-muted">
                  {locale === "es"
                    ? "Alta de cámaras acreditadas, rotación de épocas Ed25519 y revocación permanente. La revocación no emite DISPUTED_EXECUTION automáticamente."
                    : "Accredit chambers, rotate Ed25519 epochs, and permanently revoke keys. Revocation does not auto-emit DISPUTED_EXECUTION entries."}
                </p>
                <button
                  type="button"
                  onClick={() => setShowChamberForm((v) => !v)}
                  className="btn-secondary"
                >
                  <Plus className="h-3.5 w-3.5" />
                  {t(locale, "registerChamber")}
                </button>
              </div>

              {showChamberForm && (
                <form
                  onSubmit={(e) => void handleCreateChamber(e)}
                  className="panel-swiss p-5 space-y-4"
                >
                  <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
                    {t(locale, "registerChamber")} (POST /v1/chambers)
                  </h3>
                  <div className="grid grid-cols-1 md:grid-cols-12 gap-3">
                    <input
                      required
                      placeholder="CHAMBER-XX-002"
                      value={newChamberForm.chamber_id}
                      onChange={(e) =>
                        setNewChamberForm({ ...newChamberForm, chamber_id: e.target.value })
                      }
                      className="input-swiss font-mono text-xs md:col-span-3"
                    />
                    <input
                      required
                      placeholder={locale === "es" ? "Razón social" : "Legal Name"}
                      value={newChamberForm.legal_name}
                      onChange={(e) =>
                        setNewChamberForm({ ...newChamberForm, legal_name: e.target.value })
                      }
                      className="input-swiss text-xs md:col-span-5"
                    />
                    <input
                      required
                      maxLength={2}
                      placeholder="ISO2"
                      value={newChamberForm.seat_jurisdiction_iso2}
                      onChange={(e) =>
                        setNewChamberForm({
                          ...newChamberForm,
                          seat_jurisdiction_iso2: e.target.value.toUpperCase(),
                        })
                      }
                      className="input-swiss font-mono text-xs md:col-span-2 uppercase"
                    />
                    <input
                      required
                      type="number"
                      min={0}
                      placeholder={locale === "es" ? "Años" : "Years"}
                      value={newChamberForm.years_operating}
                      onChange={(e) =>
                        setNewChamberForm({
                          ...newChamberForm,
                          years_operating: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs md:col-span-2 tabular-nums"
                    />
                  </div>
                  <div className="flex items-center justify-between">
                    <label className="inline-flex items-center gap-2 text-xs text-ink-muted">
                      <input
                        type="checkbox"
                        checked={newChamberForm.is_governance_signer}
                        onChange={(e) =>
                          setNewChamberForm({
                            ...newChamberForm,
                            is_governance_signer: e.target.checked,
                          })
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

              <div className="space-y-4">
                {chambers.map((ch) => {
                  const maxEpoch = ch.keys.reduce(
                    (acc, k) => Math.max(acc, k.accreditation_epoch),
                    0
                  );
                  return (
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
                              value={ch.accreditation_active ? "ACTIVE" : "INACTIVE"}
                            />
                          </div>
                          <p className="text-xs text-ink-muted">
                            {ch.legal_name} ·{" "}
                            <span className="font-mono tabular-nums">
                              {ch.years_operating} {t(locale, "yearsOperating")}
                            </span>
                          </p>
                        </div>

                        <button
                          type="button"
                          onClick={() => {
                            if (keyTargetChamber === ch.chamber_id) {
                              setKeyTargetChamber(null);
                            } else {
                              setKeyTargetChamber(ch.chamber_id);
                              setNewKeyForm({
                                key_id: "",
                                accreditation_epoch: String(maxEpoch + 1),
                                public_key_b64url: "",
                                rotate_active: true,
                              });
                            }
                          }}
                          className="btn-ghost shrink-0"
                        >
                          <KeyRound className="h-3.5 w-3.5" />
                          {locale === "es" ? "Registrar / Rotar llave" : "Register / Rotate Key"}
                        </button>
                      </div>

                      {keyTargetChamber === ch.chamber_id && (
                        <form
                          onSubmit={(e) => void handleRegisterChamberKey(e)}
                          className="p-4 bg-paper border-b border-rule space-y-3"
                        >
                          <div className="grid grid-cols-1 md:grid-cols-12 gap-3">
                            <input
                              required
                              placeholder="key_id (8-64 chars)"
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
                              placeholder={locale === "es" ? "Época" : "Epoch"}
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
                          <div className="flex flex-wrap items-center justify-between gap-2">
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
                              {locale === "es"
                                ? "rotate_active (marcar llave previa como ROTATED)"
                                : "rotate_active (mark previous active key as ROTATED)"}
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
                                <th className="pb-2 pr-4">{locale === "es" ? "Estado" : "Status"}</th>
                                <th className="pb-2 pr-4">{t(locale, "publicKeyLabel")}</th>
                                <th className="pb-2 pr-4">{locale === "es" ? "Activada" : "Activated"}</th>
                                <th className="pb-2 text-right">{locale === "es" ? "Acciones" : "Actions"}</th>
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
                                  <td className="py-2.5 pr-4">
                                    <StatusBadge value={k.status} />
                                  </td>
                                  <td className="py-2.5 pr-4">
                                    <div className="flex items-center gap-1.5">
                                      <span
                                        className="truncate max-w-[180px]"
                                        title={k.public_key_b64url}
                                      >
                                        {k.public_key_b64url}
                                      </span>
                                      <CopyButton text={k.public_key_b64url} compact />
                                    </div>
                                  </td>
                                  <td className="py-2.5 pr-4 whitespace-nowrap text-ink-muted">
                                    {formatDateTime(k.activated_at, locale)}
                                    {k.revoked_at && (
                                      <div className="text-[10px] text-crimson-deep">
                                        {locale === "es" ? "Revocada" : "Revoked"}: {k.revocation_reason}
                                      </div>
                                    )}
                                  </td>
                                  <td className="py-2.5 text-right">
                                    {k.status === "ACTIVE" ? (
                                      <button
                                        type="button"
                                        onClick={() =>
                                          void handleRevokeChamberKey(ch.chamber_id, k.key_id)
                                        }
                                        disabled={loading}
                                        className="inline-flex items-center justify-center border border-crimson bg-transparent px-2.5 py-1 font-mono text-[10px] uppercase tracking-wider text-crimson transition-colors hover:bg-crimson hover:text-white disabled:cursor-not-allowed disabled:opacity-50"
                                      >
                                        {locale === "es" ? "Revocar" : "Revoke"}
                                      </button>
                                    ) : (
                                      <span className="text-ink-subtle">-</span>
                                    )}
                                  </td>
                                </tr>
                              ))}
                            </tbody>
                          </table>
                        )}
                      </div>
                    </div>
                  );
                })}
              </div>
            </div>
          )}

          {/* TAB 4: Layer 1 API Clients */}
          {tab === "clients" && (
            <div className="space-y-6">
              {provisionedClient && (
                <NoticeBanner variant="warn" title={t(locale, "oneTimeKeyBanner")}>
                  <div className="flex flex-wrap items-center gap-2 font-mono text-xs">
                    <code className="bg-surface border border-rule px-2 py-1 break-all">
                      {provisionedClient.api_key}
                    </code>
                    <CopyButton text={provisionedClient.api_key} />
                  </div>
                </NoticeBanner>
              )}

              <form
                onSubmit={(e) => void handleCreateClient(e)}
                className="panel-swiss p-5 space-y-4"
              >
                <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
                  {t(locale, "newClientHeading")}
                </h3>
                <div className="grid grid-cols-1 md:grid-cols-12 gap-3 items-end">
                  <div className="md:col-span-4">
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      {locale === "es" ? "Entidad" : "Entity"}
                    </label>
                    <select
                      required
                      value={clientForm.entity_id}
                      onChange={(e) =>
                        setClientForm({ ...clientForm, entity_id: e.target.value })
                      }
                      className="input-swiss text-xs"
                    >
                      {entities.map((ent) => (
                        <option key={ent.id} value={ent.id}>
                          {ent.legal_name} ({ent.jurisdiction_iso2})
                        </option>
                      ))}
                    </select>
                  </div>
                  <div className="md:col-span-2">
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      {locale === "es" ? "Cuota Base (USD)" : "Base Fee (USD)"}
                    </label>
                    <input
                      required
                      value={clientForm.annual_base_fee_usd}
                      onChange={(e) =>
                        setClientForm({
                          ...clientForm,
                          annual_base_fee_usd: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs tabular-nums"
                    />
                  </div>
                  <div className="md:col-span-2">
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      {locale === "es" ? "Incluidas / año" : "Included / yr"}
                    </label>
                    <input
                      required
                      type="number"
                      min={0}
                      value={clientForm.included_queries_per_year}
                      onChange={(e) =>
                        setClientForm({
                          ...clientForm,
                          included_queries_per_year: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs tabular-nums"
                    />
                  </div>
                  <div className="md:col-span-2">
                    <label className="block font-mono text-[10px] uppercase text-ink-subtle mb-1">
                      Extra ($15–$45)
                    </label>
                    <input
                      required
                      value={clientForm.extra_query_fee_usd}
                      onChange={(e) =>
                        setClientForm({
                          ...clientForm,
                          extra_query_fee_usd: e.target.value,
                        })
                      }
                      className="input-swiss font-mono text-xs tabular-nums"
                    />
                  </div>
                  <button type="submit" className="btn-primary md:col-span-2 h-[38px]">
                    {t(locale, "submit")}
                  </button>
                </div>
              </form>

              <div className="panel-swiss overflow-x-auto">
                <table className="w-full text-left font-mono text-[11px]">
                  <thead className="border-b border-ink bg-paper text-[10px] uppercase text-ink-subtle">
                    <tr>
                      <th className="px-4 py-2.5">{locale === "es" ? "ID Cliente" : "Client ID"}</th>
                      <th className="px-4 py-2.5">{locale === "es" ? "Entidad" : "Entity"}</th>
                      <th className="px-4 py-2.5">{locale === "es" ? "Base Anual" : "Annual Base"}</th>
                      <th className="px-4 py-2.5">{locale === "es" ? "Cuota / Usadas (365d)" : "Quota / Used (365d)"}</th>
                      <th className="px-4 py-2.5">{locale === "es" ? "Cuota Extra" : "Overage Fee"}</th>
                      <th className="px-4 py-2.5">{locale === "es" ? "Estado" : "Status"}</th>
                      <th className="px-4 py-2.5">{locale === "es" ? "Acciones" : "Actions"}</th>
                    </tr>
                  </thead>
                  <tbody className="divide-y divide-rule bg-surface">
                    {clients.map((cli) => {
                      const entName =
                        entityMap.get(cli.entity_id)?.legal_name ?? cli.entity_id.slice(0, 8);
                      return (
                        <tr key={cli.api_client_id}>
                          <td className="px-4 py-2.5">{truncateHash(cli.api_client_id, 8, 4)}</td>
                          <td className="px-4 py-2.5 font-sans text-xs">{entName}</td>
                          <td className="px-4 py-2.5 tabular-nums">
                            {formatUsd(cli.annual_base_fee_usd, locale)}
                          </td>
                          <td className="px-4 py-2.5 tabular-nums">
                            {cli.queries_last_365d} / {cli.included_queries_per_year} (
                            {cli.billable_extra_queries_last_365d} extra)
                          </td>
                          <td className="px-4 py-2.5 tabular-nums">
                            {formatUsd(cli.extra_query_fee_usd, locale)}
                          </td>
                          <td className="px-4 py-2.5">
                            <StatusBadge value={cli.active ? "ACTIVE" : "REVOKED"} />
                          </td>
                          <td className="px-4 py-2.5">
                            {cli.active ? (
                              <button
                                type="button"
                                onClick={() => void handleRevokeClient(cli.api_client_id)}
                                disabled={loading}
                                className="inline-flex items-center justify-center border border-crimson bg-transparent px-2.5 py-1 font-mono text-[10px] uppercase tracking-wider text-crimson transition-colors hover:bg-crimson hover:text-white disabled:cursor-not-allowed disabled:opacity-50"
                              >
                                {locale === "es" ? "Revocar" : "Revoke"}
                              </button>
                            ) : (
                              <span className="text-ink-subtle">-</span>
                            )}
                          </td>
                        </tr>
                      );
                    })}
                  </tbody>
                </table>
              </div>
            </div>
          )}

          {/* TAB 5: Signed Attestations Inspector & Ingestor */}
          {tab === "attestations" && (
            <div className="space-y-6">
              <form
                onSubmit={(e) => void handleInspectAttestation(e)}
                className="panel-swiss p-5 space-y-4"
              >
                <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
                  {t(locale, "inspectAttHeading")}
                </h3>
                <div className="flex flex-col sm:flex-row gap-3">
                  <input
                    required
                    value={inspectId}
                    onChange={(e) => setInspectId(e.target.value)}
                    placeholder="entry_id (UUID)"
                    className="input-swiss font-mono text-xs flex-1"
                  />
                  <button type="submit" className="btn-primary shrink-0">
                    {t(locale, "submit")}
                  </button>
                </div>
                {inspectedAtt && (
                  <pre className="bg-ink text-paper p-4 text-[11px] font-mono overflow-x-auto max-h-[380px]">
                    {JSON.stringify(inspectedAtt, null, 2)}
                  </pre>
                )}
              </form>

              <form
                onSubmit={(e) => void handleIngestAttestation(e)}
                className="panel-swiss p-5 space-y-4"
              >
                <h3 className="font-mono text-xs font-semibold uppercase tracking-[0.12em]">
                  {t(locale, "ingestAttHeading")}
                </h3>
                <textarea
                  required
                  rows={10}
                  value={ingestJson}
                  onChange={(e) => setIngestJson(e.target.value)}
                  placeholder='{"schema_version":"1.0.0", ...}'
                  className="input-swiss font-mono text-[11px] leading-relaxed"
                />
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <label className="inline-flex items-center gap-2 text-xs text-ink-muted">
                    <input
                      type="checkbox"
                      checked={govQuarantine}
                      onChange={(e) => setGovQuarantine(e.target.checked)}
                    />
                    {t(locale, "govQuarantineCheck")}
                  </label>
                  <button type="submit" className="btn-primary">
                    {t(locale, "submit")}
                  </button>
                </div>
                {ingestResult && (
                  <pre className="bg-forest-tint border border-forest p-4 text-[11px] font-mono overflow-x-auto text-ink">
                    {JSON.stringify(ingestResult, null, 2)}
                  </pre>
                )}
              </form>
            </div>
          )}
        </div>
      )}
    </div>
  );
}
