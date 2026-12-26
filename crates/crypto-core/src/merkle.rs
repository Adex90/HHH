use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::error::CryptoCoreError;
use crate::hash::{ct_eq_bytes, parse_sha256_hex, sha256_bytes};

/// RFC 6962 Section 2.1 leaf domain separation byte.
pub const LEAF_PREFIX: u8 = 0x00;

/// RFC 6962 Section 2.1 interior node domain separation byte.
pub const NODE_PREFIX: u8 = 0x01;

/// Sibling position relative to the running accumulator hash during proof verification.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
pub enum ProofSide {
    Left,
    Right,
}

/// One step in an RFC 6962 Merkle audit inclusion path.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProofNode {
    pub side: ProofSide,
    pub hash_hex: String,
}

/// Self-contained RFC 6962 Merkle inclusion proof for a single leaf index.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MerkleInclusionProof {
    pub leaf_index: usize,
    pub tree_size: usize,
    pub leaf_hash_hex: String,
    pub root_hex: String,
    pub audit_path: Vec<ProofNode>,
}

/// Computes `SHA-256(0x00 || leaf_bytes)` per RFC 6962 Section 2.1.
pub fn hash_leaf(leaf_bytes: &[u8]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([LEAF_PREFIX]);
    hasher.update(leaf_bytes);
    hasher.finalize().into()
}

/// Computes `SHA-256(0x01 || left || right)` per RFC 6962 Section 2.1.
pub fn hash_node(left: &[u8; 32], right: &[u8; 32]) -> [u8; 32] {
    let mut hasher = Sha256::new();
    hasher.update([NODE_PREFIX]);
    hasher.update(left);
    hasher.update(right);
    hasher.finalize().into()
}

/// Computes the largest power of two strictly less than `n` (requires `n >= 2`).
fn largest_power_of_two_less_than(n: usize) -> usize {
    debug_assert!(n >= 2);
    1usize << ((usize::BITS - 1) - (n - 1).leading_zeros())
}

/// Computes the RFC 6962 Merkle Tree Hash `MTH(D[n])`.
pub fn compute_root(leaves: &[&[u8]]) -> [u8; 32] {
    match leaves.len() {
        0 => sha256_bytes(b""),
        1 => hash_leaf(leaves[0]),
        n => {
            let k = largest_power_of_two_less_than(n);
            let left = compute_root(&leaves[..k]);
            let right = compute_root(&leaves[k..]);
            hash_node(&left, &right)
        }
    }
}

/// Computes the RFC 6962 Merkle root as lowercase 64-character hex.
pub fn compute_root_hex(leaves: &[&[u8]]) -> String {
    hex::encode(compute_root(leaves))
}

/// Generates an RFC 6962 inclusion proof (`PATH(m, D[n])`) for `leaves[leaf_index]`.
pub fn generate_inclusion_proof(
    leaves: &[&[u8]],
    leaf_index: usize,
) -> Result<MerkleInclusionProof, CryptoCoreError> {
    let tree_size = leaves.len();
    if tree_size == 0 || leaf_index >= tree_size {
        return Err(CryptoCoreError::MerkleError(format!(
            "leaf_index {leaf_index} out of bounds for tree_size {tree_size}"
        )));
    }

    let mut audit_path = Vec::new();
    build_path(leaf_index, leaves, &mut audit_path);
    let leaf_hash = hash_leaf(leaves[leaf_index]);
    let root = compute_root(leaves);

    Ok(MerkleInclusionProof {
        leaf_index,
        tree_size,
        leaf_hash_hex: hex::encode(leaf_hash),
        root_hex: hex::encode(root),
        audit_path,
    })
}

fn build_path(m: usize, leaves: &[&[u8]], out: &mut Vec<ProofNode>) {
    let n = leaves.len();
    if n <= 1 {
        return;
    }
    let k = largest_power_of_two_less_than(n);
    if m < k {
        build_path(m, &leaves[..k], out);
        out.push(ProofNode {
            side: ProofSide::Right,
            hash_hex: hex::encode(compute_root(&leaves[k..])),
        });
    } else {
        build_path(m - k, &leaves[k..], out);
        out.push(ProofNode {
            side: ProofSide::Left,
            hash_hex: hex::encode(compute_root(&leaves[..k])),
        });
    }
}

fn expected_path_sides(m: usize, n: usize, out: &mut Vec<ProofSide>) {
    if n <= 1 {
        return;
    }
    let k = largest_power_of_two_less_than(n);
    if m < k {
        expected_path_sides(m, k, out);
        out.push(ProofSide::Right);
    } else {
        expected_path_sides(m - k, n - k, out);
        out.push(ProofSide::Left);
    }
}

/// Verifies an RFC 6962 inclusion proof against `leaf_bytes` and `expected_root_hex`.
///
/// Validates both the cryptographic root equality (constant-time) and the exact
/// RFC 6962 split topology for `(leaf_index, tree_size)`.
pub fn verify_inclusion_proof(
    leaf_bytes: &[u8],
    proof: &MerkleInclusionProof,
    expected_root_hex: &str,
) -> Result<(), CryptoCoreError> {
    if proof.tree_size == 0 || proof.leaf_index >= proof.tree_size {
        return Err(CryptoCoreError::MerkleError(format!(
            "invalid proof bounds: leaf_index {} for tree_size {}",
            proof.leaf_index, proof.tree_size
        )));
    }

    let expected_root = parse_sha256_hex(expected_root_hex)?;
    let declared_root = parse_sha256_hex(&proof.root_hex)?;
    if !ct_eq_bytes(&expected_root, &declared_root) {
        return Err(CryptoCoreError::MerkleError(
            "proof root_hex does not match expected_root_hex".to_string(),
        ));
    }

    let mut expected_sides = Vec::new();
    expected_path_sides(proof.leaf_index, proof.tree_size, &mut expected_sides);
    if proof.audit_path.len() != expected_sides.len() {
        return Err(CryptoCoreError::MerkleError(format!(
            "expected {} audit path nodes, got {}",
            expected_sides.len(),
            proof.audit_path.len()
        )));
    }

    let mut acc = hash_leaf(leaf_bytes);
    let declared_leaf = parse_sha256_hex(&proof.leaf_hash_hex)?;
    if !ct_eq_bytes(&acc, &declared_leaf) {
        return Err(CryptoCoreError::MerkleError(
            "leaf_hash_hex does not match hash_leaf(leaf_bytes)".to_string(),
        ));
    }

    for (node, expected_side) in proof.audit_path.iter().zip(expected_sides.into_iter()) {
        if node.side != expected_side {
            return Err(CryptoCoreError::MerkleError(
                "audit path sibling side violates RFC 6962 split geometry".to_string(),
            ));
        }
        let sibling = parse_sha256_hex(&node.hash_hex)?;
        acc = match node.side {
            ProofSide::Left => hash_node(&sibling, &acc),
            ProofSide::Right => hash_node(&acc, &sibling),
        };
    }

    if !ct_eq_bytes(&acc, &expected_root) {
        return Err(CryptoCoreError::MerkleError(
            "recomputed Merkle root does not match expected root".to_string(),
        ));
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_and_single_leaf_roots_follow_rfc6962() {
        assert_eq!(
            hex::encode(compute_root(&[])),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        let one = compute_root(&[b"leaf0"]);
        assert_eq!(one, hash_leaf(b"leaf0"));
    }

    #[test]
    fn odd_tree_five_leaves_roundtrip_all_proofs() {
        let raw: Vec<&[u8]> = vec![b"e1", b"e2", b"e3", b"e4", b"e5"];
        let root_hex = compute_root_hex(&raw);

        for (idx, leaf) in raw.iter().enumerate() {
            let proof = generate_inclusion_proof(&raw, idx).unwrap();
            assert!(verify_inclusion_proof(leaf, &proof, &root_hex).is_ok());
            assert!(verify_inclusion_proof(b"tampered", &proof, &root_hex).is_err());
        }
    }

    #[test]
    fn manual_three_leaf_split_matches_spec() {
        let leaves: Vec<&[u8]> = vec![b"a", b"b", b"c"];
        let h_a = hash_leaf(b"a");
        let h_b = hash_leaf(b"b");
        let h_c = hash_leaf(b"c");
        let left = hash_node(&h_a, &h_b);
        let expected = hash_node(&left, &h_c);
        assert_eq!(compute_root(&leaves), expected);
    }

    #[test]
    fn rejects_swapped_sibling_side() {
        let raw: Vec<&[u8]> = vec![b"x", b"y", b"z"];
        let root_hex = compute_root_hex(&raw);
        let mut proof = generate_inclusion_proof(&raw, 0).unwrap();
        proof.audit_path[0].side = ProofSide::Left;
        assert!(verify_inclusion_proof(b"x", &proof, &root_hex).is_err());
    }
}
