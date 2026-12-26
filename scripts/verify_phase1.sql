-- =============================================================================
-- Deontology Clearing — Phase 1 Database Invariant Self-Test
-- Run with:
--   docker exec -i deontology-postgres psql -v ON_ERROR_STOP=1 -U deontology_app -d deontology < scripts/verify_phase1.sql
-- Everything executes inside a single transaction and ends with ROLLBACK.
-- =============================================================================

BEGIN;

DO $$
DECLARE
    v_entity_id  UUID;
    v_entry1_id  UUID := '11111111-1111-4111-8111-111111111111';
    v_entry2_id  UUID := '22222222-2222-4222-8222-222222222222';
    v_hash_zero  CHAR(64) := repeat('0', 64);
    v_hash_a     CHAR(64) := repeat('a', 64);
    v_hash_b     CHAR(64) := repeat('b', 64);
    v_hash_c     CHAR(64) := repeat('c', 64);
    v_hash_d     CHAR(64) := repeat('d', 64);
    v_hash_e     CHAR(64) := repeat('e', 64);
    v_fake_jws   TEXT := 'eyJhbGciOiJFZERTQSIsImI2NCI6ZmFsc2UsImNyaXQiOlsiYjY0Il19..' || repeat('A', 86);
    v_blocked    BOOLEAN;
BEGIN
    -- 1. Seed minimal valid LEGAL_ENTITY, chamber, and active Ed25519 key
    INSERT INTO entities (lei, legal_name, jurisdiction_iso2, tax_id_salted_sha256)
    VALUES ('5493001KJTIIGC8Y1R12', 'Alpha Industrial AG', 'CH', v_hash_a)
    RETURNING id INTO v_entity_id;

    INSERT INTO chambers (chamber_id, legal_name, seat_jurisdiction_iso2, years_operating)
    VALUES ('CHAMBER-SG-001', 'Singapore Mercantile Arbitration Chamber', 'SG', 12);

    INSERT INTO chamber_keys (key_id, chamber_id, accreditation_epoch, public_key_b64url)
    VALUES ('chamber-sg-001-ed25519-2026', 'CHAMBER-SG-001', 1, repeat('B', 43));

    -- 2. Verify UNPAID_FINAL_AWARD with <30-day grace period is rejected
    v_blocked := false;
    BEGIN
        INSERT INTO attestations (
            entry_id, seq_number, prev_entry_sha256, entry_sha256, issued_at,
            subject_lei, subject_jurisdiction_iso2, tax_id_salted_sha256,
            chamber_id, accreditation_epoch, seat_jurisdiction_iso2,
            award_sha256, optin_clause_sha256, award_finalized_at, grace_period_expired_at,
            status, currency_iso4217, unpaid_band_usd, collateral_executed,
            merkle_root, notice_delivery_sha256, settlement_receipt_sha256,
            sig_key_id, sig_jws_detached, canonical_payload_text
        ) VALUES (
            v_entry1_id, 1, v_hash_zero, v_hash_b, now(),
            '5493001KJTIIGC8Y1R12', 'CH', v_hash_a,
            'CHAMBER-SG-001', 1, 'SG',
            v_hash_c, v_hash_d, now() - INTERVAL '29 days', now(),
            'UNPAID_FINAL_AWARD', 'USD', '50K_250K', false,
            v_hash_e, v_hash_c, NULL,
            'chamber-sg-001-ed25519-2026', v_fake_jws, '{}'
        );
    EXCEPTION WHEN check_violation THEN
        v_blocked := true;
    END;
    IF NOT v_blocked THEN
        RAISE EXCEPTION 'FAIL: UNPAID_FINAL_AWARD with <30d grace period was NOT rejected';
    END IF;
    RAISE NOTICE 'PASS 1/5: <30-day grace period rejected';

    -- 3. Verify SETTLED without settlement_receipt_sha256 is rejected
    v_blocked := false;
    BEGIN
        INSERT INTO attestations (
            entry_id, seq_number, prev_entry_sha256, entry_sha256, issued_at,
            subject_lei, subject_jurisdiction_iso2, tax_id_salted_sha256,
            chamber_id, accreditation_epoch, seat_jurisdiction_iso2,
            award_sha256, optin_clause_sha256, award_finalized_at, grace_period_expired_at,
            status, currency_iso4217, unpaid_band_usd, collateral_executed,
            merkle_root, notice_delivery_sha256, settlement_receipt_sha256,
            sig_key_id, sig_jws_detached, canonical_payload_text
        ) VALUES (
            v_entry1_id, 1, v_hash_zero, v_hash_b, now(),
            '5493001KJTIIGC8Y1R12', 'CH', v_hash_a,
            'CHAMBER-SG-001', 1, 'SG',
            v_hash_c, v_hash_d, now() - INTERVAL '40 days', now() - INTERVAL '5 days',
            'SETTLED', 'USD', 'NONE', false,
            v_hash_e, v_hash_c, NULL,
            'chamber-sg-001-ed25519-2026', v_fake_jws, '{}'
        );
    EXCEPTION WHEN check_violation THEN
        v_blocked := true;
    END;
    IF NOT v_blocked THEN
        RAISE EXCEPTION 'FAIL: SETTLED without receipt hash was NOT rejected';
    END IF;
    RAISE NOTICE 'PASS 2/5: SETTLED without receipt rejected';

    -- 4. Insert valid genesis CLEAN_RECORD
    INSERT INTO attestations (
        entry_id, seq_number, prev_entry_sha256, entry_sha256, issued_at,
        subject_lei, subject_jurisdiction_iso2, tax_id_salted_sha256,
        chamber_id, accreditation_epoch, seat_jurisdiction_iso2,
        award_sha256, optin_clause_sha256, award_finalized_at, grace_period_expired_at,
        status, currency_iso4217, unpaid_band_usd, collateral_executed,
        merkle_root, notice_delivery_sha256, settlement_receipt_sha256,
        sig_key_id, sig_jws_detached, canonical_payload_text
    ) VALUES (
        v_entry1_id, 1, v_hash_zero, v_hash_b, now(),
        '5493001KJTIIGC8Y1R12', 'CH', v_hash_a,
        'CHAMBER-SG-001', 1, 'SG',
        v_hash_c, v_hash_d, now() - INTERVAL '40 days', now() - INTERVAL '5 days',
        'CLEAN_RECORD', 'USD', 'NONE', false,
        v_hash_e, v_hash_c, NULL,
        'chamber-sg-001-ed25519-2026', v_fake_jws, '{"status":"CLEAN_RECORD"}'
    );

    -- 5. Verify UPDATE is blocked by trigger
    v_blocked := false;
    BEGIN
        UPDATE attestations SET status = 'ANNULLED' WHERE entry_id = v_entry1_id;
    EXCEPTION WHEN insufficient_privilege THEN
        v_blocked := true;
    END;
    IF NOT v_blocked THEN
        RAISE EXCEPTION 'FAIL: UPDATE on attestations was NOT blocked';
    END IF;
    RAISE NOTICE 'PASS 3/5: UPDATE blocked on append-only attestations';

    -- 6. Verify DELETE is blocked by trigger
    v_blocked := false;
    BEGIN
        DELETE FROM attestations WHERE entry_id = v_entry1_id;
    EXCEPTION WHEN insufficient_privilege THEN
        v_blocked := true;
    END;
    IF NOT v_blocked THEN
        RAISE EXCEPTION 'FAIL: DELETE on attestations was NOT blocked';
    END IF;
    RAISE NOTICE 'PASS 4/5: DELETE blocked on append-only attestations';

    -- 7. Verify tampered prev_entry_sha256 on seq_number = 2 is rejected
    v_blocked := false;
    BEGIN
        INSERT INTO attestations (
            entry_id, seq_number, prev_entry_sha256, entry_sha256, issued_at,
            subject_lei, subject_jurisdiction_iso2, tax_id_salted_sha256,
            chamber_id, accreditation_epoch, seat_jurisdiction_iso2,
            award_sha256, optin_clause_sha256, award_finalized_at, grace_period_expired_at,
            status, currency_iso4217, unpaid_band_usd, collateral_executed,
            merkle_root, notice_delivery_sha256, settlement_receipt_sha256,
            sig_key_id, sig_jws_detached, canonical_payload_text
        ) VALUES (
            v_entry2_id, 2, v_hash_a, v_hash_c, now(),
            '5493001KJTIIGC8Y1R12', 'CH', v_hash_a,
            'CHAMBER-SG-001', 1, 'SG',
            v_hash_c, v_hash_d, now() - INTERVAL '40 days', now() - INTERVAL '5 days',
            'CLEAN_RECORD', 'USD', 'NONE', false,
            v_hash_e, v_hash_c, NULL,
            'chamber-sg-001-ed25519-2026', v_fake_jws, '{"status":"CLEAN_RECORD"}'
        );
    EXCEPTION WHEN check_violation THEN
        v_blocked := true;
    END;
    IF NOT v_blocked THEN
        RAISE EXCEPTION 'FAIL: Tampered prev_entry_sha256 was NOT rejected';
    END IF;
    RAISE NOTICE 'PASS 5/5: Tampered prev_entry_sha256 rejected';
END $$;

ROLLBACK;
