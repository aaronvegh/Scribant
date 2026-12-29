//! Mail from outside that the gateway held in quarantine (decision 0098), and what the
//! mailbox's people do with it (decision 0100): let it through, or delete it. Also the domains
//! whose remote images a person loads without asking.

use scribant_sdk::input;
use scribant_sdk::{Error, Result, Sdk, Value, json};

use crate::names::{DISCARDED, IMAGES, RELEASED};

/// The longest domain name (RFC 1035).
const MAX_DOMAIN: usize = 253;

/// A held item the user can read: anyone who can read it is one of its mailboxes' people,
/// since nobody else is granted it (decision 0098).
async fn held(sdk: &Sdk, input: &Value) -> Result<scribant_sdk::Object> {
    let item = crate::item(sdk, input, "item").await?;
    if item.body.get("quarantine").is_none_or(Value::is_null) {
        return Err(Error::Refused("this mail is not in quarantine".into()));
    }
    if item.created_by == sdk.context().user {
        return Err(Error::Denied {
            action: "decide on mail held for others".into(),
        });
    }
    Ok(item)
}

/// `held.release`: lets held mail through, for everyone it reached; it arrives as if it had
/// just come. Once, and audited.
pub(crate) async fn release(sdk: &Sdk, input: &Value) -> Result<Value> {
    let item = held(sdk, input).await?;
    let at = crate::now(sdk)?;
    let kept = sdk
        .annotations()
        .set(item.id, &crate::name(RELEASED)?, "", json!({ "at": at }))
        .await?;
    tracing::info!(item = %item.id, "held mail released");
    Ok(json!({ "released": kept }))
}

/// `held.delete`: deletes held mail for everyone it reached, without letting it through.
/// Audited.
pub(crate) async fn delete(sdk: &Sdk, input: &Value) -> Result<Value> {
    let item = held(sdk, input).await?;
    let at = crate::now(sdk)?;
    let kept = sdk
        .annotations()
        .set(item.id, &crate::name(DISCARDED)?, "", json!({ "at": at }))
        .await?;
    tracing::info!(item = %item.id, "held mail deleted");
    Ok(json!({ "deleted": kept }))
}

/// `images.always`, `images.ask`: whether the user loads remote images in mail from `domain`
/// without asking.
pub(crate) async fn images(sdk: &Sdk, input: &Value, always: bool) -> Result<Value> {
    let domain = domain(input::text(input, "domain")?)?;
    if always {
        crate::settings::keep(sdk, IMAGES, &domain, json!({})).await
    } else {
        crate::settings::drop_kept(sdk, IMAGES, &domain).await
    }
}

/// `given` as a domain name, in lower case.
fn domain(given: &str) -> Result<String> {
    let domain = given.trim().trim_end_matches('.').to_ascii_lowercase();
    let label_ok = |l: &str| {
        !l.is_empty()
            && l.len() <= 63
            && !l.starts_with('-')
            && !l.ends_with('-')
            && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    };
    if domain.len() > MAX_DOMAIN || !domain.contains('.') || !domain.split('.').all(label_ok) {
        return Err(Error::Invalid(vec![format!(
            "`domain`: {given:?} is not a domain"
        )]));
    }
    Ok(domain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn domains_are_checked_and_lowered() {
        assert_eq!(domain("Northwind.Example.").unwrap(), "northwind.example");
        assert_eq!(
            domain("xn--bcher-kva.example").unwrap(),
            "xn--bcher-kva.example"
        );
        for bad in [
            "",
            "localhost",
            "a..example",
            "-a.example",
            "a b.example",
            "ü.example",
        ] {
            assert!(domain(bad).is_err(), "{bad}");
        }
    }
}
