use rust_decimal::Decimal;

/// Parameters injected into the standardized bilateral `[X]/[Y]/[Z]` opt-in arbitration
/// and Deontology Clearing reporting clause package.
pub struct ClauseParams<'a> {
    pub language_code: &'a str,
    pub client_lei: &'a str,
    pub counterparty_lei: &'a str,
    pub chamber_id: &'a str,
    pub chamber_name: &'a str,
    pub seat_jurisdiction_iso2: &'a str,
    pub governing_law: &'a str,
    pub currency_iso4217: &'a str,
    pub contract_value_usd: Decimal,
    pub term_days: i32,
    pub bond_pct: Decimal,
    pub arbitrator_count: i16,
}

/// Generates a deterministic bilingual (`en`/`es`) clause package referencing `[X]`, `[Y]`, `[Z]`.
pub fn build_optin_clause_text(p: &ClauseParams<'_>) -> String {
    let bond_percent_display = (p.bond_pct * Decimal::from(100u32)).round_dp(2);
    let bond_amount = (p.contract_value_usd * p.bond_pct).round_dp(2);

    if p.language_code == "es" {
        format!(
            "CLAUSULA ESTANDAR DE ARBITRAJE Y REGISTRO DEONTOLOGY CLEARING (v1.0.0)\n\
             Partes (LEGAL_ENTITY): {client} y {cp}.\n\
             [X] Camara Arbitral Acreditada: {chamber_name} ({chamber_id}), Sede: {seat}, Ley Aplicable: {law}, Idioma: es, Arbitros: {arbs}.\n\
             [Y] Garantia / Fianza Fuera de Balance: {bond_pct}% del valor contractual ({val} {ccy}, equivalente a {bond_amt} USD) por plazo de {term} dias.\n\
             [Z] Consentimiento Opt-In y Safe Harbor de 30 Dias: Las partes consienten expresamente que cualquier laudo definitivo e impago tras treinta (30) dias calendario desde su notificacion fehaciente sea inscrito en el registro criptografico append-only de Deontology Clearing bajo esquema 1.0.0.",
            client = p.client_lei,
            cp = p.counterparty_lei,
            chamber_name = p.chamber_name,
            chamber_id = p.chamber_id,
            seat = p.seat_jurisdiction_iso2,
            law = p.governing_law,
            arbs = p.arbitrator_count,
            bond_pct = bond_percent_display,
            val = p.contract_value_usd.round_dp(2),
            ccy = p.currency_iso4217,
            bond_amt = bond_amount,
            term = p.term_days,
        )
    } else {
        format!(
            "DEONTOLOGY CLEARING STANDARD ARBITRATION & REGISTRY CLAUSE (v1.0.0)\n\
             Parties (LEGAL_ENTITY): {client} and {cp}.\n\
             [X] Accredited Arbitration Chamber: {chamber_name} ({chamber_id}), Seat: {seat}, Governing Law: {law}, Language: en, Arbitrators: {arbs}.\n\
             [Y] Off-Balance-Sheet Performance Bond: {bond_pct}% of contract value ({val} {ccy}, {bond_amt} USD reference) over {term} days.\n\
             [Z] Explicit Opt-In & 30-Day Safe Harbor: Both legal entities expressly consent that any final arbitral award remaining unpaid thirty (30) calendar days after documented notice delivery may be recorded in the append-only Deontology Clearing cryptographic registry under schema 1.0.0.",
            client = p.client_lei,
            cp = p.counterparty_lei,
            chamber_name = p.chamber_name,
            chamber_id = p.chamber_id,
            seat = p.seat_jurisdiction_iso2,
            law = p.governing_law,
            arbs = p.arbitrator_count,
            bond_pct = bond_percent_display,
            val = p.contract_value_usd.round_dp(2),
            ccy = p.currency_iso4217,
            bond_amt = bond_amount,
            term = p.term_days,
        )
    }
}
