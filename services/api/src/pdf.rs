use std::fmt::Write as _;

/// Input data required to render a verifiable bilingual `[X]/[Y]/[Z]` contract PDF.
pub struct ContractPdfData {
    pub contract_id: String,
    pub language_code: String,
    pub client_name: String,
    pub client_lei: String,
    pub counterparty_name: String,
    pub counterparty_lei: String,
    pub chamber_id: String,
    pub chamber_name: String,
    pub seat_jurisdiction_iso2: String,
    pub governing_law: String,
    pub currency_iso4217: String,
    pub contract_value_usd: String,
    pub term_days: i32,
    pub bond_pct_display: String,
    pub bond_amount_usd: String,
    pub arbitrator_count: i16,
    pub clearing_fee_rate: String,
    pub estimated_clearing_fee_usd: String,
    pub actuarial_fee_rate: String,
    pub estimated_actuarial_fee_usd: String,
    pub avg_simultaneous_exposure_usd: String,
    pub collateral_status: String,
    pub created_at_rfc3339: String,
    pub optin_clause_sha256: String,
    pub clause_package_text: String,
}

const PAGE_WIDTH: f32 = 595.0;
const PAGE_HEIGHT: f32 = 842.0;
const MARGIN_X: f32 = 50.0;
const CONTENT_WIDTH: f32 = PAGE_WIDTH - (MARGIN_X * 2.0);
const TOP_Y: f32 = 792.0;
const BOTTOM_Y: f32 = 64.0;

#[derive(Clone, Copy)]
enum FontKey {
    Regular,
    Bold,
    Mono,
}

impl FontKey {
    fn resource_name(self) -> &'static str {
        match self {
            FontKey::Regular => "/F1",
            FontKey::Bold => "/F2",
            FontKey::Mono => "/F3",
        }
    }
}

fn push_ascii_fallback(out: &mut Vec<u8>, ch: char) {
    match ch {
        '\r' => {}
        '\t' => out.extend_from_slice(b"    "),
        '\u{2194}' => out.extend_from_slice(b"<->"),
        '\u{2192}' => out.extend_from_slice(b"->"),
        '\u{2190}' => out.extend_from_slice(b"<-"),
        '\u{2264}' => out.extend_from_slice(b"<="),
        '\u{2265}' => out.extend_from_slice(b">="),
        '\u{2260}' => out.extend_from_slice(b"!="),
        _ => out.push(char_to_winansi(ch)),
    }
}

fn char_to_winansi(ch: char) -> u8 {
    let cp = ch as u32;
    match cp {
        0x20..=0x7E => cp as u8,
        0xA0..=0xFF => cp as u8,
        0x20AC => 0x80, // EUR
        0x201A => 0x82,
        0x0192 => 0x83,
        0x201E => 0x84,
        0x2026 => 0x85, // ellipsis
        0x2020 => 0x86,
        0x2021 => 0x87,
        0x2030 => 0x89,
        0x0160 => 0x8A,
        0x2039 => 0x8B,
        0x0152 => 0x8C,
        0x017D => 0x8E,
        0x2018 => 0x91,
        0x2019 => 0x92,
        0x201C => 0x93,
        0x201D => 0x94,
        0x2022 => 0x95, // bullet
        0x2013 => 0x96, // en dash
        0x2014 => 0x97, // em dash
        0x2122 => 0x99,
        0x0161 => 0x9A,
        0x203A => 0x9B,
        0x0153 => 0x9C,
        0x017E => 0x9E,
        0x0178 => 0x9F,
        _ => b'?',
    }
}

fn escape_pdf_literal(text: &str) -> String {
    let mut raw = Vec::with_capacity(text.len());
    for ch in text.chars() {
        push_ascii_fallback(&mut raw, ch);
    }

    let mut escaped = String::with_capacity(raw.len() + 8);
    for b in raw {
        match b {
            b'\\' => escaped.push_str("\\\\"),
            b'(' => escaped.push_str("\\("),
            b')' => escaped.push_str("\\)"),
            0x20..=0x7E => escaped.push(b as char),
            0x80..=0xFF => {
                let _ = write!(escaped, "\\{:03o}", b);
            }
            _ => escaped.push(' '),
        }
    }
    escaped
}

fn estimate_char_width(ch: char, font: FontKey, size: f32) -> f32 {
    if matches!(font, FontKey::Mono) {
        return size * 0.60;
    }
    let ratio = match ch {
        ' ' | '.' | ',' | ':' | ';' | '!' | '|' | 'i' | 'l' | 'I' | '\'' => 0.28,
        'f' | 'j' | 'r' | 't' | '(' | ')' | '[' | ']' => 0.34,
        'm' | 'w' | 'M' | 'W' => 0.85,
        'A'..='Z' | '\u{00C0}'..='\u{00DD}' => 0.68,
        '0'..='9' => 0.56,
        _ => 0.55,
    };
    size * ratio
}

fn estimate_width(text: &str, font: FontKey, size: f32) -> f32 {
    text.chars()
        .map(|ch| estimate_char_width(ch, font, size))
        .sum()
}

fn split_long_token(token: &str, font: FontKey, size: f32, max_width: f32) -> Vec<String> {
    let mut parts = Vec::new();
    let mut current = String::new();
    let mut width = 0.0_f32;
    for ch in token.chars() {
        let cw = estimate_char_width(ch, font, size);
        if !current.is_empty() && width + cw > max_width {
            parts.push(std::mem::take(&mut current));
            width = 0.0;
        }
        current.push(ch);
        width += cw;
    }
    if !current.is_empty() {
        parts.push(current);
    }
    parts
}

fn wrap_text(text: &str, font: FontKey, size: f32, max_width: f32) -> Vec<String> {
    let mut lines = Vec::new();
    for raw_line in text.split('\n') {
        let trimmed_right = raw_line.trim_end_matches('\r');
        if trimmed_right.trim().is_empty() {
            lines.push(String::new());
            continue;
        }

        let mut current = String::new();
        for word in trimmed_right.split_whitespace() {
            if current.is_empty() {
                if estimate_width(word, font, size) <= max_width {
                    current.push_str(word);
                } else {
                    let chunks = split_long_token(word, font, size, max_width);
                    let len = chunks.len();
                    for (idx, ch) in chunks.into_iter().enumerate() {
                        if idx + 1 < len {
                            lines.push(ch);
                        } else {
                            current = ch;
                        }
                    }
                }
            } else {
                let candidate_width = estimate_width(&current, font, size)
                    + estimate_char_width(' ', font, size)
                    + estimate_width(word, font, size);
                if candidate_width <= max_width {
                    current.push(' ');
                    current.push_str(word);
                } else {
                    lines.push(std::mem::take(&mut current));
                    if estimate_width(word, font, size) <= max_width {
                        current.push_str(word);
                    } else {
                        let chunks = split_long_token(word, font, size, max_width);
                        let len = chunks.len();
                        for (idx, ch) in chunks.into_iter().enumerate() {
                            if idx + 1 < len {
                                lines.push(ch);
                            } else {
                                current = ch;
                            }
                        }
                    }
                }
            }
        }
        if !current.is_empty() {
            lines.push(current);
        }
    }
    lines
}

fn draw_text(ops: &mut String, font: FontKey, size: f32, x: f32, y: f32, text: &str) {
    let esc = escape_pdf_literal(text);
    let _ = writeln!(
        ops,
        "BT {} {:.2} Tf {:.2} {:.2} Td ({}) Tj ET",
        font.resource_name(),
        size,
        x,
        y,
        esc
    );
}

fn draw_rgb_fill(ops: &mut String, r: f32, g: f32, b: f32) {
    let _ = writeln!(ops, "{:.3} {:.3} {:.3} rg", r, g, b);
}

fn draw_rgb_stroke(ops: &mut String, r: f32, g: f32, b: f32) {
    let _ = writeln!(ops, "{:.3} {:.3} {:.3} RG", r, g, b);
}

fn draw_rule(ops: &mut String, x1: f32, y: f32, x2: f32, width: f32) {
    let _ = writeln!(
        ops,
        "{:.2} w {:.2} {:.2} m {:.2} {:.2} l S",
        width, x1, y, x2, y
    );
}

fn draw_box(ops: &mut String, x: f32, y: f32, w: f32, h: f32) {
    let _ = writeln!(ops, "{:.2} {:.2} {:.2} {:.2} re B", x, y, w, h);
}

fn draw_filled_rect(ops: &mut String, x: f32, y: f32, w: f32, h: f32) {
    let _ = writeln!(ops, "{:.2} {:.2} {:.2} {:.2} re f", x, y, w, h);
}

fn draw_page_chrome(ops: &mut String, is_es: bool, short_id: &str, page_num: usize, is_first: bool) {
    // Top Swiss crimson accent strip
    draw_rgb_fill(ops, 0.58, 0.11, 0.11);
    draw_filled_rect(ops, MARGIN_X, 810.0, CONTENT_WIDTH, 3.0);

    draw_rgb_fill(ops, 0.09, 0.09, 0.09);
    if !is_first {
        let header_lbl = if is_es {
            format!("DEONTOLOGY CLEARING  |  CONTRATO {}  |  CLAUSULA [X]/[Y]/[Z]", short_id)
        } else {
            format!("DEONTOLOGY CLEARING  |  CONTRACT {}  |  OPT-IN CLAUSE [X]/[Y]/[Z]", short_id)
        };
        draw_text(ops, FontKey::Mono, 7.5, MARGIN_X, 796.0, &header_lbl);
        draw_rgb_stroke(ops, 0.72, 0.72, 0.70);
        draw_rule(ops, MARGIN_X, 789.0, PAGE_WIDTH - MARGIN_X, 0.5);
    }
    let _ = page_num;
}

/// Renders a multi-page PDF 1.4 document with contract metadata, full `[X]/[Y]/[Z]` opt-in
/// clause text, and cryptographic SHA-256 verification footer.
pub fn render_contract_pdf(data: &ContractPdfData) -> Vec<u8> {
    let is_es = data.language_code.eq_ignore_ascii_case("es");
    let short_id: String = data.contract_id.chars().take(8).collect();

    let mut pages: Vec<String> = Vec::new();
    let mut ops = String::new();
    let mut y = TOP_Y;

    // --- Page 1 Header ---
    draw_page_chrome(&mut ops, is_es, &short_id, 1, true);

    draw_rgb_fill(&mut ops, 0.09, 0.09, 0.09);
    draw_text(&mut ops, FontKey::Bold, 14.0, MARGIN_X, y, "DEONTOLOGY CLEARING");
    let badge = if is_es {
        "REGISTRO MERCANTIL CRIPTOGRAFICO - SOLO ENTIDADES JURIDICAS"
    } else {
        "CRYPTOGRAPHIC COMMERCIAL REGISTRY - LEGAL ENTITIES ONLY"
    };
    draw_rgb_fill(&mut ops, 0.35, 0.35, 0.35);
    draw_text(&mut ops, FontKey::Mono, 7.2, MARGIN_X, y - 12.0, badge);

    let doc_title = if is_es {
        "Anexo Contractual y Clausula de Adhesion Arbitral [X]/[Y]/[Z]"
    } else {
        "Contract Schedule and Arbitration Opt-In Clause [X]/[Y]/[Z]"
    };
    draw_rgb_fill(&mut ops, 0.09, 0.09, 0.09);
    draw_text(&mut ops, FontKey::Bold, 11.5, MARGIN_X, y - 32.0, doc_title);
    draw_rgb_stroke(&mut ops, 0.09, 0.09, 0.09);
    draw_rule(&mut ops, MARGIN_X, y - 39.0, PAGE_WIDTH - MARGIN_X, 0.8);
    y -= 54.0;

    // --- Metadata Box ---
    let meta_rows: Vec<(&str, String)> = if is_es {
        vec![
            ("Contrato ID", data.contract_id.clone()),
            ("Fecha de registro", data.created_at_rfc3339.clone()),
            ("Cliente (Parte A)", format!("{} (LEI: {})", data.client_name, data.client_lei)),
            ("Contraparte (Parte B)", format!("{} (LEI: {})", data.counterparty_name, data.counterparty_lei)),
            ("Camara acreditada", format!("{} - {} (Sede: {})", data.chamber_id, data.chamber_name, data.seat_jurisdiction_iso2)),
            ("Ley aplicable", data.governing_law.clone()),
            ("Valor / Plazo / Arbitros", format!("{} {}  |  {} dias  |  {} arbitro(s)", data.currency_iso4217, data.contract_value_usd, data.term_days, data.arbitrator_count)),
            ("Garantia fuera de balance", format!("{}% ({} {})  |  Estado: {}", data.bond_pct_display, data.currency_iso4217, data.bond_amount_usd, data.collateral_status)),
            ("Exposicion media / Cuotas", format!("Exp: {}  |  Clearing ({}): {}  |  Actuarial ({}): {}", data.avg_simultaneous_exposure_usd, data.clearing_fee_rate, data.estimated_clearing_fee_usd, data.actuarial_fee_rate, data.estimated_actuarial_fee_usd)),
        ]
    } else {
        vec![
            ("Contract ID", data.contract_id.clone()),
            ("Registered at", data.created_at_rfc3339.clone()),
            ("Client (Party A)", format!("{} (LEI: {})", data.client_name, data.client_lei)),
            ("Counterparty (Party B)", format!("{} (LEI: {})", data.counterparty_name, data.counterparty_lei)),
            ("Accredited chamber", format!("{} - {} (Seat: {})", data.chamber_id, data.chamber_name, data.seat_jurisdiction_iso2)),
            ("Governing law", data.governing_law.clone()),
            ("Value / Term / Arbitrators", format!("{} {}  |  {} days  |  {} arbitrator(s)", data.currency_iso4217, data.contract_value_usd, data.term_days, data.arbitrator_count)),
            ("Off-balance collateral", format!("{}% ({} {})  |  Status: {}", data.bond_pct_display, data.currency_iso4217, data.bond_amount_usd, data.collateral_status)),
            ("Avg. exposure / Est. fees", format!("Exp: {}  |  Clearing ({}): {}  |  Actuarial ({}): {}", data.avg_simultaneous_exposure_usd, data.clearing_fee_rate, data.estimated_clearing_fee_usd, data.actuarial_fee_rate, data.estimated_actuarial_fee_usd)),
        ]
    };

    let mut wrapped_meta: Vec<(&str, Vec<String>)> = Vec::with_capacity(meta_rows.len());
    let mut total_meta_lines = 0usize;
    for (k, v) in &meta_rows {
        let lines = wrap_text(v, FontKey::Regular, 8.2, CONTENT_WIDTH - 138.0);
        total_meta_lines += lines.len().max(1);
        wrapped_meta.push((*k, lines));
    }
    let meta_box_h = 16.0 + (total_meta_lines as f32) * 12.2 + 8.0;
    let meta_bottom = y - meta_box_h;

    draw_rgb_fill(&mut ops, 0.965, 0.962, 0.955);
    draw_rgb_stroke(&mut ops, 0.72, 0.72, 0.70);
    let _ = writeln!(ops, "0.50 w");
    draw_box(&mut ops, MARGIN_X, meta_bottom, CONTENT_WIDTH, meta_box_h);

    let mut my = y - 16.0;
    for (label, lines) in wrapped_meta {
        draw_rgb_fill(&mut ops, 0.30, 0.30, 0.30);
        draw_text(&mut ops, FontKey::Bold, 7.7, MARGIN_X + 10.0, my, label);
        draw_rgb_fill(&mut ops, 0.09, 0.09, 0.09);
        for (idx, line) in lines.iter().enumerate() {
            draw_text(&mut ops, FontKey::Regular, 8.2, MARGIN_X + 128.0, my - (idx as f32) * 12.2, line);
        }
        my -= (lines.len().max(1) as f32) * 12.2;
    }

    y = meta_bottom - 22.0;

    // --- Opt-in Clause Section ---
    let clause_heading = if is_es {
        "TEXTO INTEGRO DE LA CLAUSULA DE ADHESION ARBITRAL [X]/[Y]/[Z]"
    } else {
        "FULL TEXT OF ARBITRATION OPT-IN CLAUSE [X]/[Y]/[Z]"
    };
    draw_rgb_fill(&mut ops, 0.58, 0.11, 0.11);
    draw_text(&mut ops, FontKey::Mono, 8.0, MARGIN_X, y, clause_heading);
    draw_rgb_stroke(&mut ops, 0.75, 0.75, 0.73);
    draw_rule(&mut ops, MARGIN_X, y - 5.0, PAGE_WIDTH - MARGIN_X, 0.5);
    y -= 20.0;

    draw_rgb_fill(&mut ops, 0.09, 0.09, 0.09);
    let clause_lines = wrap_text(&data.clause_package_text, FontKey::Regular, 9.2, CONTENT_WIDTH - 4.0);
    let line_height = 13.4;

    for line in clause_lines {
        let needed = if line.is_empty() { 7.0 } else { line_height };
        if y - needed < BOTTOM_Y {
            pages.push(ops);
            ops = String::new();
            let page_num = pages.len() + 1;
            draw_page_chrome(&mut ops, is_es, &short_id, page_num, false);
            draw_rgb_fill(&mut ops, 0.09, 0.09, 0.09);
            y = 770.0;
        }

        if line.is_empty() {
            y -= 7.0;
        } else {
            draw_text(&mut ops, FontKey::Regular, 9.2, MARGIN_X, y, &line);
            y -= line_height;
        }
    }

    // --- Cryptographic Verification Box ---
    let verify_box_h = 98.0;
    if y - 18.0 - verify_box_h < BOTTOM_Y {
        pages.push(ops);
        ops = String::new();
        let page_num = pages.len() + 1;
        draw_page_chrome(&mut ops, is_es, &short_id, page_num, false);
        y = 770.0;
    } else {
        y -= 18.0;
    }

    let vbox_bottom = y - verify_box_h;
    draw_rgb_fill(&mut ops, 0.96, 0.975, 0.96);
    draw_rgb_stroke(&mut ops, 0.16, 0.39, 0.25);
    let _ = writeln!(ops, "0.75 w");
    draw_box(&mut ops, MARGIN_X, vbox_bottom, CONTENT_WIDTH, verify_box_h);

    let v_title = if is_es {
        "VERIFICACION CRIPTOGRAFICA DE CLAUSULA (INMUTABLE / SHA-256 VERIFICADO EN SERVIDOR)"
    } else {
        "CRYPTOGRAPHIC CLAUSE VERIFICATION (IMMUTABLE / SERVER-SIDE SHA-256 VERIFIED)"
    };
    draw_rgb_fill(&mut ops, 0.12, 0.32, 0.20);
    draw_text(&mut ops, FontKey::Bold, 8.0, MARGIN_X + 12.0, y - 18.0, v_title);

    draw_rgb_fill(&mut ops, 0.09, 0.09, 0.09);
    draw_text(&mut ops, FontKey::Mono, 7.6, MARGIN_X + 12.0, y - 34.0, "optin_clause_sha256:");
    draw_text(&mut ops, FontKey::Mono, 8.0, MARGIN_X + 12.0, y - 47.0, &data.optin_clause_sha256);

    let note1 = if is_es {
        "Este hash corresponde exactamente a los bytes UTF-8 de clause_package_text en el registro inmutable."
    } else {
        "This digest matches the exact UTF-8 bytes of clause_package_text stored in the immutable registry."
    };
    let note2 = if is_es {
        "Para verificarlo de forma independiente, descargue el anexo .txt desde /console y ejecute: sha256sum <archivo>.txt"
    } else {
        "To verify independently, download the companion .txt clause from /console and run: sha256sum <file>.txt"
    };
    let note3 = if is_es {
        "Nota: Deontology Clearing no custodia fondos ni garantias; solo registra evidencia verificable y hash criptografico."
    } else {
        "Note: Deontology Clearing holds zero custody of funds or collateral; it records verifiable evidence and hashes only."
    };
    draw_rgb_fill(&mut ops, 0.26, 0.26, 0.26);
    draw_text(&mut ops, FontKey::Regular, 7.5, MARGIN_X + 12.0, y - 63.0, note1);
    draw_text(&mut ops, FontKey::Regular, 7.5, MARGIN_X + 12.0, y - 75.0, note2);
    draw_text(&mut ops, FontKey::Regular, 7.2, MARGIN_X + 12.0, y - 87.0, note3);

    pages.push(ops);

    // Append page footers now that total page count is known
    let total_pages = pages.len();
    for (idx, content) in pages.iter_mut().enumerate() {
        draw_rgb_stroke(content, 0.78, 0.78, 0.76);
        draw_rule(content, MARGIN_X, 46.0, PAGE_WIDTH - MARGIN_X, 0.5);
        draw_rgb_fill(content, 0.38, 0.38, 0.38);
        let left_footer = format!("Deontology Clearing  |  {}  |  SHA-256: {}...", data.contract_id, &data.optin_clause_sha256[..data.optin_clause_sha256.len().min(16)]);
        let right_footer = if is_es {
            format!("Pagina {} / {}", idx + 1, total_pages)
        } else {
            format!("Page {} / {}", idx + 1, total_pages)
        };
        draw_text(content, FontKey::Mono, 7.0, MARGIN_X, 34.0, &left_footer);
        draw_text(content, FontKey::Mono, 7.0, PAGE_WIDTH - MARGIN_X - 58.0, 34.0, &right_footer);
    }

    // --- Assemble PDF 1.4 binary with exact byte-offset xref table ---
    let num_pages = pages.len();
    let total_objects = 5 + (num_pages * 2);
    let mut offsets = vec![0usize; total_objects + 1];
    let mut pdf = Vec::with_capacity(8192);

    pdf.extend_from_slice(b"%PDF-1.4\n%\xe2\xe3\xcf\xd3\n");

    let mut write_obj = |id: usize, body: &[u8]| {
        offsets[id] = pdf.len();
        pdf.extend_from_slice(format!("{id} 0 obj\n").as_bytes());
        pdf.extend_from_slice(body);
        pdf.extend_from_slice(b"\nendobj\n");
    };

    write_obj(1, b"<< /Type /Catalog /Pages 2 0 R >>");

    let mut kids = String::new();
    for i in 0..num_pages {
        let page_obj_id = 7 + (i * 2);
        if i > 0 {
            kids.push(' ');
        }
        let _ = write!(kids, "{page_obj_id} 0 R");
    }
    let pages_dict = format!("<< /Type /Pages /Kids [ {kids} ] /Count {num_pages} >>");
    write_obj(2, pages_dict.as_bytes());

    write_obj(3, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>");
    write_obj(4, b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>");
    write_obj(5, b"<< /Type /Font /Subtype /Type1 /BaseFont /Courier /Encoding /WinAnsiEncoding >>");

    for (i, content) in pages.iter().enumerate() {
        let content_id = 6 + (i * 2);
        let page_id = 7 + (i * 2);
        let stream_bytes = content.as_bytes();
        let mut content_obj = Vec::with_capacity(stream_bytes.len() + 64);
        content_obj.extend_from_slice(format!("<< /Length {} >>\nstream\n", stream_bytes.len()).as_bytes());
        content_obj.extend_from_slice(stream_bytes);
        content_obj.extend_from_slice(b"\nendstream");
        write_obj(content_id, &content_obj);

        let page_dict = format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R >> >> /Contents {content_id} 0 R >>"
        );
        write_obj(page_id, page_dict.as_bytes());
    }

    let xref_offset = pdf.len();
    pdf.extend_from_slice(format!("xref\n0 {}\n", total_objects + 1).as_bytes());
    pdf.extend_from_slice(b"0000000000 65535 f \n");
    for off in offsets.iter().skip(1) {
        pdf.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    pdf.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_offset}\n%%EOF\n",
            total_objects + 1
        )
        .as_bytes(),
    );

    pdf
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_data(clause: String, lang: &str) -> ContractPdfData {
        ContractPdfData {
            contract_id: "11111111-2222-4333-8444-555555555555".to_string(),
            language_code: lang.to_string(),
            client_name: "Alpha Industrial AG".to_string(),
            client_lei: "5493001KJTIIGC8Y1R12".to_string(),
            counterparty_name: "Meridian Supply S.A. de C.V.".to_string(),
            counterparty_lei: "5493008H4K3J9L2M1N34".to_string(),
            chamber_id: "CHAMBER-CH-001".to_string(),
            chamber_name: "Zurich Cross-Border Commercial Chamber".to_string(),
            seat_jurisdiction_iso2: "CH".to_string(),
            governing_law: "Codigo Suizo de Obligaciones".to_string(),
            currency_iso4217: "USD".to_string(),
            contract_value_usd: "650000.00".to_string(),
            term_days: 120,
            bond_pct_display: "20.00".to_string(),
            bond_amount_usd: "130000.00".to_string(),
            arbitrator_count: 3,
            clearing_fee_rate: "0.00350".to_string(),
            estimated_clearing_fee_usd: "2275.00".to_string(),
            actuarial_fee_rate: "0.01000".to_string(),
            estimated_actuarial_fee_usd: "433.33".to_string(),
            avg_simultaneous_exposure_usd: "43333.33".to_string(),
            collateral_status: "COVERED".to_string(),
            created_at_rfc3339: "2026-12-27T00:00:00Z".to_string(),
            optin_clause_sha256: "ab".repeat(32),
            clause_package_text: clause,
        }
    }

    #[test]
    fn generates_valid_pdf_xref_and_winansi_spanish() {
        let clause = "Cláusula arbitral: resolución definitiva conforme a la cámara acreditada.\n¿Aceptan las partes? ¡Sí! Año 2026 — garantía «off-balance».".to_string();
        let pdf = render_contract_pdf(&sample_data(clause, "es"));
        let text = String::from_utf8_lossy(&pdf);

        assert!(pdf.starts_with(b"%PDF-1.4\n"));
        assert!(pdf.ends_with(b"%%EOF\n"));
        assert!(text.contains(&"ab".repeat(32)));
        assert!(text.contains("\\341")); // 'á' in WinAnsi octal
        assert!(text.contains("\\361")); // 'ñ' in WinAnsi octal

        // Verify every xref entry points to the exact "N 0 obj" offset
        let xref_pos = text.find("xref\n").expect("xref missing");
        let xref_lines: Vec<&str> = text[xref_pos..].lines().collect();
        let count: usize = xref_lines[1].split_whitespace().nth(1).unwrap().parse().unwrap();
        for id in 1..count {
            let offset: usize = xref_lines[2 + id][..10].parse().unwrap();
            let expected = format!("{id} 0 obj\n");
            assert_eq!(
                &pdf[offset..offset + expected.len()],
                expected.as_bytes(),
                "xref offset mismatch for object {id}"
            );
        }
    }

    #[test]
    fn paginates_long_clauses_across_multiple_pages() {
        let long_para = "Seccion de adhesion arbitral vinculante entre entidades juridicas con verificacion criptografica SHA-256 y sin custodia de fondos. ".repeat(6);
        let clause = (0..18).map(|i| format!("Art. {}: {long_para}", i + 1)).collect::<Vec<_>>().join("\n\n");
        let pdf = render_contract_pdf(&sample_data(clause, "es"));
        let text = String::from_utf8_lossy(&pdf);

        assert!(text.contains("/Count 2") || text.contains("/Count 3") || text.contains("/Count 4"));
        assert!(text.contains("Pagina 1 /"));
        assert!(text.contains("Pagina 2 /"));
    }
}