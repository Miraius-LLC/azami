//! Recognize common credential shapes without a provider-specific catalog.

use std::sync::LazyLock;

use regex::Regex;

use serde_json::Value;

use super::{LedgerError, NewLedgerEvent};

/// Check caller-supplied envelope fields and the text persisted by the codec.
pub(super) fn validate(
    entry: &NewLedgerEvent,
    actor_fields: [Option<&str>; 4],
    encoded: &str,
) -> Result<(), LedgerError> {
    let envelope = [
        Some(entry.event_id.as_str()),
        Some(entry.event.run.0.as_str()),
        entry.node_id.as_deref(),
        entry.command_id.as_deref(),
        entry.causation_id.as_deref(),
    ];
    let payload = serde_json::from_str(encoded).map_err(|_| LedgerError::Write)?;
    if envelope
        .into_iter()
        .chain(actor_fields)
        .flatten()
        .any(contains_secret)
        || contains_ledger_secret(&payload)
    {
        return Err(LedgerError::ContainsSecret);
    }
    Ok(())
}

/// Apply Ledger credential screening to decoded JSON before persisting it.
pub fn contains_ledger_secret(value: &Value) -> bool {
    match value {
        Value::String(text) => contains_secret(text),
        Value::Array(elements) => elements.iter().any(contains_ledger_secret),
        Value::Object(fields) => fields
            .iter()
            .any(|(name, value)| contains_secret(name) || contains_ledger_secret(value)),
        Value::Bool(_) | Value::Null | Value::Number(_) => false,
    }
}

static LABELED_VALUE: LazyLock<Regex> = LazyLock::new(|| {
    // Use the generic credential-label and entropy approach from Gitleaks.
    Regex::new(
        r#"(?i:\b(?:[a-z0-9]+[_.-])*?(?:api[_. -]?key|access[_. -]?key|credential|password|passwd|secret|token)\b)["'` \t]*[=:][ \t"'`]*([A-Za-z0-9_./+~=-]{10,})"#,
    )
    .expect("valid credential-label pattern")
});

static CREDENTIAL_SHAPE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(concat!(
        r"-----BEGIN (?:[A-Z0-9]+ )*PRIVATE KEY-----",
        r"|(?i:\bbearer)[ \t]+[A-Za-z0-9_./+~-]{16,}={0,2}",
        r"|\beyJ[A-Za-z0-9_-]*\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\b",
    ))
    .expect("valid credential-shape pattern")
});

pub(super) fn contains_secret(text: &str) -> bool {
    CREDENTIAL_SHAPE.is_match(text)
        || LABELED_VALUE.captures_iter(text).any(|capture| {
            let value = capture[1].trim_end_matches('.');
            value.len() >= 10
                && value.bytes().any(|byte| byte.is_ascii_digit())
                && entropy(value) >= 3.5
        })
}

fn entropy(value: &str) -> f64 {
    let mut counts = [0_u32; 256];
    for byte in value.bytes() {
        counts[usize::from(byte)] += 1;
    }
    let length = f64::from(counts.iter().sum::<u32>());
    counts
        .into_iter()
        .filter(|count| *count > 0)
        .map(|count| {
            let frequency = f64::from(count) / length;
            -frequency * frequency.log2()
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use azami_formation::{RunEvent, RunId, RunTransition};

    use super::{LedgerError, NewLedgerEvent, contains_secret, validate};

    #[test]
    fn rejects_credentials_in_the_persisted_actor_fields() {
        let entry = NewLedgerEvent {
            event_id: "event".into(),
            occurred_at: 1,
            source_at: None,
            actor: Default::default(),
            node_id: None,
            command_id: None,
            causation_id: None,
            event: RunEvent {
                run: RunId("run".into()),
                transition: RunTransition::SeatingPlanApplied { entries: 1 },
            },
        };
        let token = ["eyJfixture", "example", "signature"].join(".");
        for field in 0..4 {
            let mut actor = [None; 4];
            actor[field] = Some(token.as_str());
            assert_eq!(
                validate(&entry, actor, "{}"),
                Err(LedgerError::ContainsSecret)
            );
        }
    }

    #[test]
    fn recognizes_private_key_headers_and_signed_tokens() {
        let private_key_header = ["-----BEGIN OPENSSH ", "PRIVATE KEY-----"].concat();
        assert!(contains_secret(&private_key_header));
        let token = ["eyJfixture", "example", "signature"].join(".");
        assert!(contains_secret(&token));
    }

    #[test]
    fn accepts_unicode_text_without_panicking() {
        let sample: String = ('A'..='Z').collect();
        assert!(!contains_secret(&format!("API_TOKEN: K{sample}9")));
    }

    #[test]
    fn accepts_instructions_to_use_a_credential() {
        assert!(!contains_secret("Set API_TOKEN: `configured_token`."));
        assert!(!contains_secret(
            "Use a bearer token from the credential store."
        ));
        assert!(!contains_secret(
            "Read the public key and verify the signature."
        ));
    }
}
