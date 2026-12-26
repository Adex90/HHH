import type { MerkleInclusionProof, ProofSide } from "./types";

const HEX_64_RE = /^[0-9a-f]{64}$/;

export interface ClientProofStep {
  step: number;
  side: ProofSide;
  expectedSide: ProofSide;
  sideMatchesGeometry: boolean;
  siblingHashHex: string;
  inputLeftHex: string;
  inputRightHex: string;
  outputHashHex: string;
}

export interface ClientMerkleVerificationResult {
  valid: boolean;
  geometryValid: boolean;
  rootMatchesDeclared: boolean;
  rootMatchesAnchored: boolean;
  recomputedRootHex: string;
  expectedSides: ProofSide[];
  steps: ClientProofStep[];
  error: string | null;
}

function hexToBytes(hex: string): Uint8Array {
  const clean = hex.trim().toLowerCase();
  const out = new Uint8Array(clean.length / 2);
  for (let i = 0; i < out.length; i++) {
    out[i] = Number.parseInt(clean.slice(i * 2, i * 2 + 2), 16);
  }
  return out;
}

function bytesToHex(bytes: Uint8Array): string {
  let s = "";
  for (let i = 0; i < bytes.length; i++) {
    s += bytes[i].toString(16).padStart(2, "0");
  }
  return s;
}

/**
 * Exact JS port of Rust's `largest_power_of_two_less_than(n)` from
 * `crates/crypto-core/src/merkle.rs` for `n >= 2`.
 */
function largestPowerOfTwoLessThan(n: number): number {
  return 1 << (31 - Math.clz32(n - 1));
}

function expectedPathSides(m: number, n: number, out: ProofSide[]): void {
  if (n <= 1) return;
  const k = largestPowerOfTwoLessThan(n);
  if (m < k) {
    expectedPathSides(m, k, out);
    out.push("RIGHT");
  } else {
    expectedPathSides(m - k, n - k, out);
    out.push("LEFT");
  }
}

async function hashNodeBytes(left: Uint8Array, right: Uint8Array): Promise<Uint8Array> {
  // RFC 6962 Section 2.1: SHA-256(0x01 || left || right)
  const buf = new Uint8Array(1 + left.length + right.length);
  buf[0] = 0x01;
  buf.set(left, 1);
  buf.set(right, 1 + left.length);
  const digest = await globalThis.crypto.subtle.digest("SHA-256", buf);
  return new Uint8Array(digest);
}

/**
 * Independently verifies an RFC 6962 Merkle inclusion proof in the browser
 * using Web Crypto SHA-256, validating split geometry and root equality.
 */
export async function verifyMerkleProofClientSide(
  proof: MerkleInclusionProof,
  anchoredMerkleRoot: string
): Promise<ClientMerkleVerificationResult> {
  const expectedSides: ProofSide[] = [];
  const anchoredClean = anchoredMerkleRoot.trim().toLowerCase();
  const declaredRootClean = proof.root_hex.trim().toLowerCase();
  const leafHashClean = proof.leaf_hash_hex.trim().toLowerCase();

  if (!globalThis.crypto?.subtle) {
    return {
      valid: false,
      geometryValid: false,
      rootMatchesDeclared: false,
      rootMatchesAnchored: false,
      recomputedRootHex: "",
      expectedSides,
      steps: [],
      error: "Web Crypto API (crypto.subtle) is unavailable in this browser context.",
    };
  }

  if (proof.tree_size <= 0 || proof.leaf_index < 0 || proof.leaf_index >= proof.tree_size) {
    return {
      valid: false,
      geometryValid: false,
      rootMatchesDeclared: false,
      rootMatchesAnchored: false,
      recomputedRootHex: "",
      expectedSides,
      steps: [],
      error: `Invalid proof bounds: leaf_index=${proof.leaf_index}, tree_size=${proof.tree_size}`,
    };
  }

  if (!HEX_64_RE.test(leafHashClean) || !HEX_64_RE.test(declaredRootClean) || !HEX_64_RE.test(anchoredClean)) {
    return {
      valid: false,
      geometryValid: false,
      rootMatchesDeclared: false,
      rootMatchesAnchored: false,
      recomputedRootHex: "",
      expectedSides,
      steps: [],
      error: "Leaf or root hash is not valid 64-character lowercase SHA-256 hex.",
    };
  }

  expectedPathSides(proof.leaf_index, proof.tree_size, expectedSides);
  if (proof.audit_path.length !== expectedSides.length) {
    return {
      valid: false,
      geometryValid: false,
      rootMatchesDeclared: false,
      rootMatchesAnchored: false,
      recomputedRootHex: "",
      expectedSides,
      steps: [],
      error: `Audit path length (${proof.audit_path.length}) does not match RFC 6962 expected depth (${expectedSides.length}).`,
    };
  }

  let acc = hexToBytes(leafHashClean);
  let geometryValid = true;
  const steps: ClientProofStep[] = [];

  for (let i = 0; i < proof.audit_path.length; i++) {
    const node = proof.audit_path[i];
    const expectedSide = expectedSides[i];
    const siblingClean = node.hash_hex.trim().toLowerCase();

    if (!HEX_64_RE.test(siblingClean)) {
      return {
        valid: false,
        geometryValid: false,
        rootMatchesDeclared: false,
        rootMatchesAnchored: false,
        recomputedRootHex: "",
        expectedSides,
        steps,
        error: `Audit path node #${i + 1} is not valid 64-character lowercase hex.`,
      };
    }

    const sideMatchesGeometry = node.side === expectedSide;
    if (!sideMatchesGeometry) geometryValid = false;

    const sibling = hexToBytes(siblingClean);
    const left = node.side === "LEFT" ? sibling : acc;
    const right = node.side === "LEFT" ? acc : sibling;
    const nextAcc = await hashNodeBytes(left, right);

    steps.push({
      step: i + 1,
      side: node.side,
      expectedSide,
      sideMatchesGeometry,
      siblingHashHex: siblingClean,
      inputLeftHex: bytesToHex(left),
      inputRightHex: bytesToHex(right),
      outputHashHex: bytesToHex(nextAcc),
    });
    acc = nextAcc;
  }

  const recomputedRootHex = bytesToHex(acc);
  const rootMatchesDeclared = recomputedRootHex === declaredRootClean;
  const rootMatchesAnchored = recomputedRootHex === anchoredClean;
  const valid = geometryValid && rootMatchesDeclared && rootMatchesAnchored;

  let error: string | null = null;
  if (!geometryValid) {
    error = "Audit path sibling orientation violates RFC 6962 split topology.";
  } else if (!rootMatchesDeclared) {
    error = "Recomputed root does not match proof.root_hex.";
  } else if (!rootMatchesAnchored) {
    error = "Recomputed root does not match anchored_merkle_root.";
  }

  return {
    valid,
    geometryValid,
    rootMatchesDeclared,
    rootMatchesAnchored,
    recomputedRootHex,
    expectedSides,
    steps,
    error,
  };
}
