use crate::error::ApiError;

pub fn validate_lei(lei: &str) -> Result<String, ApiError> {
    let normalized = lei.trim().to_ascii_uppercase();
    let bytes = normalized.as_bytes();
    let valid = bytes.len() == 20
        && bytes[..18]
            .iter()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit())
        && bytes[18..].iter().all(|b| b.is_ascii_digit());
    if !valid {
        return Err(ApiError::unprocessable(
            "INVALID_LEI",
            "LEI must match ^[A-Z0-9]{18}[0-9]{2}$",
        ));
    }
    Ok(normalized)
}

pub fn validate_iso2(code: &str, field: &str) -> Result<String, ApiError> {
    let normalized = code.trim().to_ascii_uppercase();
    if normalized.len() != 2 || !normalized.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(ApiError::unprocessable(
            "INVALID_ISO2",
            format!("{field} must be exactly 2 uppercase ASCII letters"),
        ));
    }
    Ok(normalized)
}

pub fn validate_iso4217(code: &str) -> Result<String, ApiError> {
    let normalized = code.trim().to_ascii_uppercase();
    if normalized.len() != 3 || !normalized.bytes().all(|b| b.is_ascii_uppercase()) {
        return Err(ApiError::unprocessable(
            "INVALID_CURRENCY",
            "currency_iso4217 must be exactly 3 uppercase ASCII letters",
        ));
    }
    Ok(normalized)
}

pub fn validate_len_range(
    value: &str,
    field: &str,
    min: usize,
    max: usize,
) -> Result<String, ApiError> {
    let trimmed = value.trim().to_string();
    let count = trimmed.chars().count();
    if !(min..=max).contains(&count) {
        return Err(ApiError::unprocessable(
            "INVALID_LENGTH",
            format!("{field} length must be between {min} and {max} characters"),
        ));
    }
    Ok(trimmed)
}

pub fn validate_collateral_status(status: &str) -> Result<&'static str, ApiError> {
    match status.trim().to_ascii_uppercase().as_str() {
        "PENDING" => Ok("PENDING"),
        "COVERED" => Ok("COVERED"),
        "RELEASED" => Ok("RELEASED"),
        "EXECUTED" => Ok("EXECUTED"),
        "EXPIRED" => Ok("EXPIRED"),
        other => Err(ApiError::unprocessable(
            "INVALID_COLLATERAL_STATUS",
            format!(
                "collateral_status '{other}' must be one of PENDING, COVERED, RELEASED, EXECUTED, EXPIRED"
            ),
        )),
    }
}
