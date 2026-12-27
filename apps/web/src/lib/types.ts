export type Locale = "es" | "en";

export type AttestationStatus =
  | "CLEAN_RECORD"
  | "UNPAID_FINAL_AWARD"
  | "BOND_EXECUTED"
  | "DISPUTED_EXECUTION"
  | "SETTLED"
  | "ANNULLED";

export type UnpaidBandUsd = "NONE" | "LT_50K" | "50K_250K" | "250K_1M" | "GT_1M";

export type CollateralStatus =
  | "PENDING"
  | "COVERED"
  | "RELEASED"
  | "EXECUTED"
  | "EXPIRED";

export type ChamberKeyStatus = "ACTIVE" | "ROTATED" | "REVOKED";

export interface ApiErrorEnvelope {
  error: {
    code: string;
    message: string;
  };
}

export interface HealthResponse {
  status: string;
  service: string;
  version: string;
  db: string;
  demo_mode: boolean;
}

export interface EntityResponse {
  id: string;
  entity_type: string;
  lei: string;
  legal_name: string;
  jurisdiction_iso2: string;
  tax_id_salted_sha256: string;
  created_at: string;
}

export interface CreateEntityRequest {
  entity_type?: string;
  lei: string;
  legal_name: string;
  jurisdiction_iso2: string;
  tax_id: string;
}

export interface ChamberKeyResponse {
  key_id: string;
  chamber_id: string;
  accreditation_epoch: number;
  algorithm: string;
  public_key_b64url: string;
  status: ChamberKeyStatus | string;
  activated_at: string;
  revoked_at: string | null;
  revocation_reason: string | null;
}

export interface ChamberResponse {
  chamber_id: string;
  legal_name: string;
  seat_jurisdiction_iso2: string;
  years_operating: number;
  is_governance_signer: boolean;
  accreditation_active: boolean;
  created_at: string;
  keys: ChamberKeyResponse[];
}

export interface CreateChamberRequest {
  chamber_id: string;
  legal_name: string;
  seat_jurisdiction_iso2: string;
  years_operating: number;
  is_governance_signer?: boolean;
}

export interface RegisterChamberKeyRequest {
  key_id: string;
  accreditation_epoch: number;
  public_key_b64url: string;
  rotate_active?: boolean;
}

export interface ChamberAnnualShareResponse {
  chamber_id: string;
  seat_jurisdiction_iso2: string;
  accreditation_active: boolean;
  annual_attestations: number;
  total_annual: number;
  share_pct: string;
  exceeds_35pct_cap: boolean;
}

export interface ContractResponse {
  contract_id: string;
  client_entity_id: string;
  counterparty_entity_id: string;
  chamber_id: string;
  seat_jurisdiction_iso2: string;
  language_code: string;
  governing_law: string;
  currency_iso4217: string;
  contract_value_usd: string;
  term_days: number;
  bond_pct: string;
  clearing_fee_rate: string;
  actuarial_fee_rate: string;
  arbitrator_count: number;
  optin_clause_sha256: string;
  clause_package_text: string;
  collateral_status: CollateralStatus | string;
  collateral_updated_at: string;
  created_at: string;
  bond_amount_usd: string;
  avg_simultaneous_exposure_usd: string;
  estimated_clearing_fee_usd: string;
  estimated_actuarial_fee_usd: string;
}

export interface CreateContractRequest {
  client_entity_id: string;
  counterparty_entity_id: string;
  chamber_id: string;
  seat_jurisdiction_iso2?: string;
  language_code?: string;
  governing_law: string;
  currency_iso4217?: string;
  contract_value_usd: string;
  term_days?: number;
  bond_pct?: string;
  clearing_fee_rate?: string;
  actuarial_fee_rate?: string;
  clause_package_text?: string;
}

export interface ApiClientSummary {
  api_client_id: string;
  entity_id: string;
  annual_base_fee_usd: string;
  included_queries_per_year: number;
  extra_query_fee_usd: string;
  active: boolean;
  queries_last_365d: number;
  billable_extra_queries_last_365d: number;
  created_at: string;
}

export interface CreateApiClientRequest {
  entity_id: string;
  annual_base_fee_usd?: string;
  included_queries_per_year?: number;
  extra_query_fee_usd?: string;
}

export interface CreateApiClientResponse {
  api_client_id: string;
  entity_id: string;
  api_key: string;
  annual_base_fee_usd: string;
  included_queries_per_year: number;
  extra_query_fee_usd: string;
  active: boolean;
  created_at: string;
}

export interface RevokeApiClientResponse {
  api_client_id: string;
  entity_id: string;
  active: boolean;
  already_revoked: boolean;
}

export interface RevenueMetricsResponse {
  api_base_annual_usd: string;
  api_extra_queries_usd: string;
  layer1_total_usd: string;
  total_contracts: number;
  total_contract_volume_usd: string;
  avg_simultaneous_exposure_usd: string;
  layer2_clearing_usd: string;
  layer3_actuarial_usd: string;
  total_accrued_revenue_usd: string;
  total_demo_queries: number;
}

export interface MeteringSummary {
  query_id: number;
  is_demo: boolean;
  is_billable_extra: boolean;
  fee_charged_usd: string;
}

export interface PublicEntityStatusResponse {
  lei: string;
  status: AttestationStatus | string;
  unpaid_band_usd: UnpaidBandUsd | string;
  collateral_executed: boolean;
  last_verified_at: string;
  entry_id: string;
  seq_number: number;
  evidence_merkle_root: string;
  issuing_chamber_id: string;
  key_id: string;
  metering: MeteringSummary;
}

export type ProofSide = "LEFT" | "RIGHT";

export interface ProofNode {
  side: ProofSide;
  hash_hex: string;
}

export interface MerkleInclusionProof {
  leaf_index: number;
  tree_size: number;
  leaf_hash_hex: string;
  root_hex: string;
  audit_path: ProofNode[];
}

export interface InclusionProofResponse {
  entry_id: string;
  seq_number: number;
  prev_entry_sha256: string;
  entry_sha256: string;
  evidence_merkle_root: string;
  anchored_seq_number: number;
  anchored_merkle_root: string;
  verified_server_side: boolean;
  proof: MerkleInclusionProof;
}

export interface LedgerVerificationIssue {
  entry_id: string | null;
  seq_number: number;
  check: string;
  message: string;
}

export interface LedgerVerifyResponse {
  valid: boolean;
  entries_checked: number;
  merkle_roots_checked: number;
  latest_seq_number: number | null;
  latest_entry_sha256: string | null;
  latest_merkle_root: string | null;
  historical_non_active_key_entries: number;
  failures: LedgerVerificationIssue[];
}

export interface StoredAttestationResponse {
  entry_id: string;
  seq_number: number;
  prev_entry_sha256: string;
  entry_sha256: string;
  evidence_merkle_root: string;
  ledger_merkle_root: string;
  is_governance_quarantine: boolean;
  ingested_at: string;
  attestation: Record<string, unknown>;
}

export interface IngestAttestationResponse {
  entry_id: string;
  seq_number: number;
  prev_entry_sha256: string;
  entry_sha256: string;
  evidence_merkle_root: string;
  ledger_merkle_root: string;
  status: AttestationStatus | string;
  is_governance_quarantine: boolean;
  chamber_id: string;
  key_id: string;
}

export interface DemoSeedResponse {
  already_seeded: boolean;
  entities_seeded: number;
  chambers_seeded: number;
  contracts_seeded: number;
  attestations_seeded: number;
  demo_api_key: string | null;
  signing_key_custody_note: string;
  sample_leis: string[];
}

export const DEMO_SAMPLE_ENTITIES = [
  {
    lei: "5493001KJTIIGC8Y1R12",
    name: "Alpha Industrial AG",
    jurisdiction: "CH",
    hintEs: "CLEAN_RECORD",
    hintEn: "CLEAN_RECORD",
  },
  {
    lei: "5493008H4K3J9L2M1N34",
    name: "Meridian Supply S.A. de C.V.",
    jurisdiction: "MX",
    hintEs: "SETTLED (reemplaza impago)",
    hintEn: "SETTLED (supersedes unpaid)",
  },
  {
    lei: "5493007P2Q5R8S1T4U56",
    name: "Helios Logistics Pte. Ltd.",
    jurisdiction: "SG",
    hintEs: "BOND_EXECUTED",
    hintEn: "BOND_EXECUTED",
  },
] as const;

export const FORBIDDEN_PUBLIC_FIELDS = [
  "case_reference",
  "award_sha256",
  "optin_clause_sha256",
  "tax_id_salted_sha256",
  "canonical_payload_text",
] as const;
