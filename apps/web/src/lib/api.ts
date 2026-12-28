import type {
  ApiClientSummary,
  ApiErrorEnvelope,
  ChamberAnnualShareResponse,
  ChamberKeyResponse,
  ChamberResponse,
  ContractResponse,
  CreateApiClientRequest,
  CreateApiClientResponse,
  CreateChamberRequest,
  CreateContractRequest,
  CreateEntityRequest,
  DemoSeedResponse,
  EntityResponse,
  HealthResponse,
  InclusionProofResponse,
  IngestAttestationResponse,
  LedgerVerifyResponse,
  PublicEntityStatusResponse,
  RegisterChamberKeyRequest,
  RevenueMetricsResponse,
  RevokeApiClientResponse,
  StoredAttestationResponse,
} from "./types";

export class ApiClientError extends Error {
  public readonly status: number;
  public readonly code: string;

  constructor(status: number, code: string, message: string) {
    super(message);
    this.name = "ApiClientError";
    this.status = status;
    this.code = code;
  }
}

export const PROXY_BASE = "/api/backend";

export function getPublicApiDisplayBase(): string {
  return process.env.NEXT_PUBLIC_API_BASE_URL?.replace(/\/$/, "") || "http://localhost:8080";
}

interface RequestOptions {
  method?: "GET" | "POST" | "PATCH";
  body?: unknown;
  adminKey?: string;
  apiKey?: string;
  signal?: AbortSignal;
}

async function requestJson<T>(path: string, options: RequestOptions = {}): Promise<T> {
  const headers: Record<string, string> = {};
  if (options.body !== undefined) {
    headers["Content-Type"] = "application/json";
  }
  if (options.adminKey?.trim()) {
    headers["X-Admin-API-Key"] = options.adminKey.trim();
  }
  if (options.apiKey?.trim()) {
    headers["X-API-Key"] = options.apiKey.trim();
  }

  const normalized = path.startsWith("/") ? path : `/${path}`;
  const res = await fetch(`${PROXY_BASE}${normalized}`, {
    method: options.method ?? "GET",
    headers,
    body: options.body !== undefined ? JSON.stringify(options.body) : undefined,
    cache: "no-store",
    signal: options.signal,
  });

  const text = await res.text();
  let parsed: unknown = null;
  if (text) {
    try {
      parsed = JSON.parse(text);
    } catch {
      parsed = null;
    }
  }

  if (!res.ok) {
    const env = parsed as ApiErrorEnvelope | null;
    const code = env?.error?.code || `HTTP_${res.status}`;
    const message = env?.error?.message || text || res.statusText || "Request failed";
    throw new ApiClientError(res.status, code, message);
  }

  return parsed as T;
}

export interface ContractArtifactDownload {
  blob: Blob;
  filename: string;
  sha256: string | null;
  verified: boolean;
}

async function downloadBinary(
  path: string,
  adminKey: string,
  fallbackFilename: string
): Promise<ContractArtifactDownload> {
  const normalized = path.startsWith("/") ? path : `/${path}`;
  const res = await fetch(`${PROXY_BASE}${normalized}`, {
    method: "GET",
    headers: { "X-Admin-API-Key": adminKey.trim() },
    cache: "no-store",
  });

  if (!res.ok) {
    const text = await res.text();
    let code = `HTTP_${res.status}`;
    let message = text || res.statusText || "Download failed";
    try {
      const env = JSON.parse(text) as ApiErrorEnvelope;
      if (env?.error?.code) code = env.error.code;
      if (env?.error?.message) message = env.error.message;
    } catch {
      // keep raw text
    }
    throw new ApiClientError(res.status, code, message);
  }

  const cd = res.headers.get("content-disposition") || "";
  const match = cd.match(/filename="([^"]+)"/i);
  return {
    blob: await res.blob(),
    filename: match?.[1] || fallbackFilename,
    sha256: res.headers.get("x-optin-clause-sha256"),
    verified: res.headers.get("x-optin-clause-verified") === "true",
  };
}

export const api = {
  health: () => requestJson<HealthResponse>("/health"),
  schema: () => requestJson<Record<string, unknown>>("/v1/schema"),

  // Public Status API (data-minimized)
  getStatusByLei: (lei: string, apiKey?: string) =>
    requestJson<PublicEntityStatusResponse>(
      `/v1/status/${encodeURIComponent(lei.trim().toUpperCase())}`,
      { apiKey }
    ),

  // Public Cryptographic Proofs & Ledger Audit
  verifyLedger: () => requestJson<LedgerVerifyResponse>("/v1/ledger/verify"),
  getMerkleProof: (entryId: string, atSeq?: number) => {
    const suffix = atSeq && atSeq > 0 ? `?at_seq=${encodeURIComponent(String(atSeq))}` : "";
    return requestJson<InclusionProofResponse>(
      `/v1/proofs/${encodeURIComponent(entryId.trim())}${suffix}`
    );
  },

  // Public Governance Transparency
  listChambers: () => requestJson<ChamberResponse[]>("/v1/chambers"),
  getChamberShares: () =>
    requestJson<ChamberAnnualShareResponse[]>("/v1/governance/chamber-share"),

  // Admin: Demo Seeding
  seedDemo: (adminKey: string) =>
    requestJson<DemoSeedResponse>("/v1/demo/seed", { method: "POST", adminKey }),

  // Admin: Chambers & Ed25519 Key Lifecycle
  createChamber: (adminKey: string, payload: CreateChamberRequest) =>
    requestJson<ChamberResponse>("/v1/chambers", {
      method: "POST",
      adminKey,
      body: payload,
    }),
  registerChamberKey: (
    adminKey: string,
    chamberId: string,
    payload: RegisterChamberKeyRequest
  ) =>
    requestJson<ChamberKeyResponse>(
      `/v1/chambers/${encodeURIComponent(chamberId)}/keys`,
      { method: "POST", adminKey, body: payload }
    ),
  revokeChamberKey: (adminKey: string, chamberId: string, keyId: string, reason: string) =>
    requestJson<ChamberKeyResponse>(
      `/v1/chambers/${encodeURIComponent(chamberId)}/keys/${encodeURIComponent(keyId)}/revoke`,
      { method: "POST", adminKey, body: { reason } }
    ),

  // Admin: Legal Entities (KYB — LEGAL_ENTITY only)
  listEntities: (adminKey: string, jurisdictionIso2?: string) => {
    const qs = jurisdictionIso2?.trim()
      ? `?jurisdiction_iso2=${encodeURIComponent(jurisdictionIso2.trim().toUpperCase())}`
      : "";
    return requestJson<EntityResponse[]>(`/v1/entities${qs}`, { adminKey });
  },
  createEntity: (adminKey: string, payload: CreateEntityRequest) =>
    requestJson<EntityResponse>("/v1/entities", {
      method: "POST",
      adminKey,
      body: payload,
    }),

  // Admin: Commercial Contracts & Off-Balance-Sheet Collateral
  listContracts: (adminKey: string) =>
    requestJson<ContractResponse[]>("/v1/contracts", { adminKey }),
  createContract: (adminKey: string, payload: CreateContractRequest) =>
    requestJson<ContractResponse>("/v1/contracts", {
      method: "POST",
      adminKey,
      body: payload,
    }),
  updateCollateralStatus: (
    adminKey: string,
    contractId: string,
    collateralStatus: string
  ) =>
    requestJson<ContractResponse>(
      `/v1/contracts/${encodeURIComponent(contractId)}/collateral`,
      {
        method: "PATCH",
        adminKey,
        body: { collateral_status: collateralStatus },
      }
    ),
  downloadContractPdf: (adminKey: string, contractId: string) =>
    downloadBinary(
      `/v1/contracts/${encodeURIComponent(contractId)}/pdf`,
      adminKey,
      `contract-${contractId.slice(0, 8)}.pdf`
    ),
  downloadContractClause: (adminKey: string, contractId: string) =>
    downloadBinary(
      `/v1/contracts/${encodeURIComponent(contractId)}/clause`,
      adminKey,
      `contract-${contractId.slice(0, 8)}-optin-clause.txt`
    ),

  // Admin: Layer 1 API Clients & Revenue Telemetry
  listApiClients: (adminKey: string) =>
    requestJson<ApiClientSummary[]>("/v1/api-clients", { adminKey }),
  createApiClient: (adminKey: string, payload: CreateApiClientRequest) =>
    requestJson<CreateApiClientResponse>("/v1/api-clients", {
      method: "POST",
      adminKey,
      body: payload,
    }),
  revokeApiClient: (adminKey: string, apiClientId: string) =>
    requestJson<RevokeApiClientResponse>(
      `/v1/api-clients/${encodeURIComponent(apiClientId.trim())}/revoke`,
      { method: "POST", adminKey }
    ),
  getRevenueMetrics: (adminKey: string) =>
    requestJson<RevenueMetricsResponse>("/v1/metrics/revenue", { adminKey }),

  // Admin: Signed Attestation Inspection & Ingestion
  getAttestation: (adminKey: string, entryId: string) =>
    requestJson<StoredAttestationResponse>(
      `/v1/attestations/${encodeURIComponent(entryId.trim())}`,
      { adminKey }
    ),
  ingestAttestation: (
    payload: Record<string, unknown>,
    options?: { governanceQuarantine?: boolean; adminKey?: string }
  ) => {
    const qs = options?.governanceQuarantine ? "?governance_quarantine=true" : "";
    return requestJson<IngestAttestationResponse>(`/v1/attestations${qs}`, {
      method: "POST",
      body: payload,
      adminKey: options?.governanceQuarantine ? options.adminKey : undefined,
    });
  },
};
