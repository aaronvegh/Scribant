//! What a server sends the relay, and how it is signed (spec 5.10, decision 0143).
//!
//! A server has a key of its own, Ed25519, which names it to the relay. It registers the key
//! once, then signs every request with it. The signature covers the path, the time and the
//! body's digest, under a context of its own, so a request cannot be moved to another path,
//! sent again later, or changed. The relay keeps a request's signature for as long as its time
//! is accepted, and refuses it a second time.
//!
//! A push names a device's token, the push environment the app was built for, and two ids: the
//! account's and the notification's. Nothing else crosses, so the relay is given no content.

use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::rand::SystemRandom;
use ring::signature::{ED25519, Ed25519KeyPair, KeyPair as _, UnparsedPublicKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest as _, Sha256};
use uuid::Uuid;

/// Where a server registers its key.
pub const REGISTER_PATH: &str = "/v1/register";
/// Where a server sends a push.
pub const PUSH_PATH: &str = "/v1/push";

/// The header naming the server: its public key, base64url without padding.
pub const INSTANCE_HEADER: &str = "coldline-instance";
/// The header with the request's time, in seconds since 1970.
pub const DATE_HEADER: &str = "coldline-date";
/// The header with the signature, base64url without padding.
pub const SIGNATURE_HEADER: &str = "coldline-signature";

/// The most a request's body may hold. A push is under 300 bytes.
pub const MAX_BODY: usize = 1024;
/// How far a request's time may be from the relay's, either way, in seconds.
pub const MAX_SKEW_SECS: u64 = 300;

/// What every signature covers before the request's own parts.
const CONTEXT: &[u8] = b"coldline-push-request-v1\n";

/// The shortest and longest device token, in bytes. Apple's are 32 bytes now, and Apple says
/// they may grow, to at most 100.
const TOKEN_BYTES: std::ops::RangeInclusive<usize> = 32..=100;

/// Why a request was refused.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum Refused {
    /// A header was missing, or was not what it must be.
    #[error("the request's {0} header is missing or malformed")]
    Header(&'static str),
    /// The body was too large, or not a request of the kind its path names.
    #[error("the request's body is malformed")]
    Body,
    /// The request's time is too far from now.
    #[error("the request's time is too far from now")]
    Stale,
    /// The signature does not verify with the named key.
    #[error("the request's signature does not verify")]
    Signature,
}

/// A server's public key, as the relay knows it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct InstanceId(pub [u8; 32]);

impl InstanceId {
    /// The key as its header writes it.
    #[must_use]
    pub fn encode(&self) -> String {
        URL_SAFE_NO_PAD.encode(self.0)
    }

    /// The key from its header.
    ///
    /// # Errors
    /// If it is not 32 bytes in base64url without padding.
    pub fn decode(text: &str) -> Result<Self, Refused> {
        let bytes = URL_SAFE_NO_PAD
            .decode(text)
            .map_err(|_| Refused::Header(INSTANCE_HEADER))?;
        Ok(Self(
            bytes
                .try_into()
                .map_err(|_| Refused::Header(INSTANCE_HEADER))?,
        ))
    }
}

/// A server's signing key.
pub struct InstanceKey(Ed25519KeyPair);

impl std::fmt::Debug for InstanceKey {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("InstanceKey").field(&self.id()).finish()
    }
}

impl InstanceKey {
    /// A new key, as PKCS#8 bytes to keep.
    ///
    /// # Errors
    /// If the system's random numbers fail.
    pub fn generate() -> Result<Vec<u8>, ring::error::Unspecified> {
        Ok(Ed25519KeyPair::generate_pkcs8(&SystemRandom::new())?
            .as_ref()
            .to_vec())
    }

    /// The key kept as PKCS#8 bytes.
    ///
    /// # Errors
    /// If they are not an Ed25519 key.
    pub fn from_pkcs8(pkcs8: &[u8]) -> Result<Self, ring::error::KeyRejected> {
        Ed25519KeyPair::from_pkcs8(pkcs8).map(Self)
    }

    /// The key's public half, which names the server.
    #[must_use]
    pub fn id(&self) -> InstanceId {
        let mut id = [0; 32];
        id.copy_from_slice(self.0.public_key().as_ref());
        InstanceId(id)
    }

    /// The headers that sign `body` for `path` at `date`, as name and value.
    #[must_use]
    pub fn sign(&self, path: &str, date: u64, body: &[u8]) -> [(&'static str, String); 3] {
        let signature = self.0.sign(&signed_bytes(path, date, body));
        [
            (INSTANCE_HEADER, self.id().encode()),
            (DATE_HEADER, date.to_string()),
            (SIGNATURE_HEADER, URL_SAFE_NO_PAD.encode(signature.as_ref())),
        ]
    }
}

/// The bytes a signature covers.
fn signed_bytes(path: &str, date: u64, body: &[u8]) -> Vec<u8> {
    let digest = Sha256::digest(body);
    let mut bytes = Vec::with_capacity(CONTEXT.len() + path.len() + 64);
    bytes.extend_from_slice(CONTEXT);
    bytes.extend_from_slice(path.as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(date.to_string().as_bytes());
    bytes.push(b'\n');
    bytes.extend_from_slice(&digest);
    bytes
}

/// A request's three headers, as they arrived.
#[derive(Debug, Default, Clone, Copy)]
pub struct Headers<'a> {
    /// The instance header's value.
    pub instance: Option<&'a str>,
    /// The date header's value.
    pub date: Option<&'a str>,
    /// The signature header's value.
    pub signature: Option<&'a str>,
}

/// A request whose signature verified: who sent it, and its signature, which the relay keeps
/// for as long as the request's time is accepted.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Signed {
    /// The server that signed it.
    pub instance: InstanceId,
    /// Its time.
    pub date: u64,
    /// The signature, which makes it unique.
    pub signature: [u8; 64],
}

/// Checks a request's signature for `path`, at `now`.
///
/// # Errors
/// If a header is missing or malformed, the body is too large, the time is too far from `now`,
/// or the signature does not verify.
pub fn verify(path: &str, headers: Headers<'_>, body: &[u8], now: u64) -> Result<Signed, Refused> {
    let instance = InstanceId::decode(headers.instance.ok_or(Refused::Header(INSTANCE_HEADER))?)?;
    let date_text = headers.date.ok_or(Refused::Header(DATE_HEADER))?;
    if date_text.is_empty()
        || date_text.len() > 12
        || !date_text.bytes().all(|b| b.is_ascii_digit())
    {
        return Err(Refused::Header(DATE_HEADER));
    }
    let date: u64 = date_text
        .parse()
        .map_err(|_| Refused::Header(DATE_HEADER))?;
    let signature: [u8; 64] = URL_SAFE_NO_PAD
        .decode(headers.signature.ok_or(Refused::Header(SIGNATURE_HEADER))?)
        .map_err(|_| Refused::Header(SIGNATURE_HEADER))?
        .try_into()
        .map_err(|_| Refused::Header(SIGNATURE_HEADER))?;
    if body.len() > MAX_BODY {
        return Err(Refused::Body);
    }
    if date.abs_diff(now) > MAX_SKEW_SECS {
        return Err(Refused::Stale);
    }
    UnparsedPublicKey::new(&ED25519, instance.0)
        .verify(&signed_bytes(path, date, body), &signature)
        .map_err(|_| Refused::Signature)?;
    Ok(Signed {
        instance,
        date,
        signature,
    })
}

/// Which of Apple's push services a device's token belongs to: the app as the App Store and
/// `TestFlight` give it, or as Xcode builds it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Environment {
    /// The App Store and `TestFlight`.
    Production,
    /// A build from Xcode.
    Development,
}

/// A device's push token, as hex.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DeviceToken(String);

impl DeviceToken {
    /// The token as Apple's path names it: lowercase hex.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl TryFrom<String> for DeviceToken {
    type Error = Refused;

    fn try_from(text: String) -> Result<Self, Refused> {
        let bytes = text.len() / 2;
        if !text.len().is_multiple_of(2)
            || !TOKEN_BYTES.contains(&bytes)
            || !text.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
        {
            return Err(Refused::Body);
        }
        Ok(Self(text))
    }
}

impl From<DeviceToken> for String {
    fn from(token: DeviceToken) -> Self {
        token.0
    }
}

/// A push: wake this device for this account's notification.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Push {
    /// The device's token.
    pub token: DeviceToken,
    /// Which push service the token belongs to.
    pub environment: Environment,
    /// The account on the device the notification is for.
    pub account: Uuid,
    /// The notification, which the device fetches.
    pub notification: Uuid,
}

/// A registration: the key that signs it is the one registered. It says nothing more.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Register {}

/// Reads a body of type `T`.
///
/// # Errors
/// If it is too large or not a `T`.
pub fn read_body<T: for<'de> Deserialize<'de>>(body: &[u8]) -> Result<T, Refused> {
    if body.len() > MAX_BODY {
        return Err(Refused::Body);
    }
    serde_json::from_slice(body).map_err(|_| Refused::Body)
}

/// What the relay answers a push, as its status says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    /// Apple took it.
    Sent,
    /// Apple says the token is no longer the app's: the server forgets it.
    Gone,
    /// The server, or this device, has sent too many: try again after so many seconds.
    Limited {
        /// Seconds to wait.
        retry_after: u64,
    },
    /// The relay does not know this server's key.
    Unregistered,
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use proptest::prelude::*;

    use super::*;

    fn key() -> InstanceKey {
        InstanceKey::from_pkcs8(&InstanceKey::generate().unwrap()).unwrap()
    }

    fn headers<'a>(signed: &'a [(&'static str, String); 3]) -> Headers<'a> {
        Headers {
            instance: Some(&signed[0].1),
            date: Some(&signed[1].1),
            signature: Some(&signed[2].1),
        }
    }

    #[test]
    fn a_signed_request_verifies_once_for_its_path_body_and_time() {
        let key = key();
        let body = br#"{"x":1}"#;
        let signed = key.sign(PUSH_PATH, 1_000_000, body);
        let ok = verify(PUSH_PATH, headers(&signed), body, 1_000_100).unwrap();
        assert_eq!(ok.instance, key.id());

        assert_eq!(
            verify(REGISTER_PATH, headers(&signed), body, 1_000_100),
            Err(Refused::Signature)
        );
        assert_eq!(
            verify(PUSH_PATH, headers(&signed), br#"{"x":2}"#, 1_000_100),
            Err(Refused::Signature)
        );
        assert_eq!(
            verify(PUSH_PATH, headers(&signed), body, 1_000_301),
            Err(Refused::Stale)
        );
        assert_eq!(
            verify(PUSH_PATH, headers(&signed), body, 999_699),
            Err(Refused::Stale)
        );
        let other = super::tests::key().id().encode();
        let moved = Headers {
            instance: Some(&other),
            ..headers(&signed)
        };
        assert_eq!(
            verify(PUSH_PATH, moved, body, 1_000_000),
            Err(Refused::Signature)
        );
    }

    #[test]
    fn a_missing_or_malformed_header_is_named() {
        let key = key();
        let signed = key.sign(PUSH_PATH, 5, b"{}");
        let mut h = headers(&signed);
        h.date = Some("+5");
        assert_eq!(
            verify(PUSH_PATH, h, b"{}", 5),
            Err(Refused::Header(DATE_HEADER))
        );
        h = headers(&signed);
        h.signature = None;
        assert_eq!(
            verify(PUSH_PATH, h, b"{}", 5),
            Err(Refused::Header(SIGNATURE_HEADER))
        );
        h = headers(&signed);
        h.instance = Some("AAAA");
        assert_eq!(
            verify(PUSH_PATH, h, b"{}", 5),
            Err(Refused::Header(INSTANCE_HEADER))
        );
    }

    #[test]
    fn a_push_holds_a_token_an_environment_and_two_ids_and_nothing_more() {
        let token = "ab".repeat(32);
        let body = format!(
            r#"{{"token":"{token}","environment":"production","account":"0193a9b4-0000-7000-8000-000000000001","notification":"0193a9b4-0000-7000-8000-000000000002"}}"#
        );
        let push: Push = read_body(body.as_bytes()).unwrap();
        assert_eq!(push.token.as_str(), token);
        let extra = body.replace('}', r#","text":"hello"}"#);
        assert_eq!(read_body::<Push>(extra.as_bytes()), Err(Refused::Body));
        for bad in [
            "AB".repeat(32),
            "ab".repeat(31),
            "ab".repeat(101),
            format!("{}a", "ab".repeat(32)),
        ] {
            assert!(DeviceToken::try_from(bad).is_err());
        }
    }

    proptest! {
        #[test]
        fn a_push_reads_back_as_written(
            token in proptest::collection::vec(any::<u8>(), 32..=100),
            production in any::<bool>(),
            account in any::<u128>(),
            notification in any::<u128>(),
        ) {
            let hex: String = token.iter().fold(String::new(), |mut s, b| {
                use std::fmt::Write as _;
                let _ = write!(s, "{b:02x}");
                s
            });
            let push = Push {
                token: DeviceToken::try_from(hex).unwrap(),
                environment: if production { Environment::Production } else { Environment::Development },
                account: Uuid::from_u128(account),
                notification: Uuid::from_u128(notification),
            };
            let body = serde_json::to_vec(&push).unwrap();
            prop_assert!(body.len() <= MAX_BODY);
            prop_assert_eq!(read_body::<Push>(&body).unwrap(), push);
        }
    }
}
