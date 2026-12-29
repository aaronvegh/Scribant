//! The team's own certificate and key, for `--tls own` (spec 6.9, decision 0037).
//!
//! `setup init` checks them before it writes an install, and the server checks them as it
//! starts, so a pair that cannot work is refused with what to do about it.
//!
//! One kind of key comes up often and fails with nothing but a parse error from the TLS
//! library. An elliptic-curve key can name its curve, or spell out the curve's parameters in
//! full. TLS libraries, rustls among them, accept only the first. `LibreSSL`, which is macOS's
//! `openssl`, writes the second from `openssl genpkey -algorithm EC` and
//! `openssl req -newkey ec`. A certificate made from such a key spells its public key out the
//! same way, and clients refuse it, so the key cannot just be rewritten: a new key is needed.

use anyhow::{Context as _, bail};
use rustls_pki_types::pem::PemObject as _;
use rustls_pki_types::{CertificateDer, PrivateKeyDer};
use x509_parser::asn1_rs::{Any, Class, FromDer as _, Sequence, Tag};

/// A command that makes a key naming its curve, with `LibreSSL` or `OpenSSL`.
const NAMED_KEY: &str =
    "openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt -out key.pem";

/// Reads a PEM certificate chain and its PEM private key, and checks that they can serve TLS:
/// both parse, neither spells out its curve, and the key is the certificate's.
///
/// # Errors
/// If not, saying why and, for a spelled-out curve, how to make a key that works.
pub fn read(
    cert_pem: &[u8],
    key_pem: &[u8],
) -> anyhow::Result<(Vec<CertificateDer<'static>>, PrivateKeyDer<'static>)> {
    let certs = CertificateDer::pem_slice_iter(cert_pem)
        .collect::<Result<Vec<_>, _>>()
        .context("the certificate file is not PEM")?;
    let Some(leaf) = certs.first() else {
        bail!("the certificate file holds no certificate");
    };
    let key = PrivateKeyDer::from_pem_slice(key_pem)
        .context("the key file does not hold a PEM private key")?;
    if key_spells_out_curve(&key) {
        bail!(
            "the private key spells out its curve's parameters instead of naming the curve, \
             and TLS libraries accept only a named curve. LibreSSL, macOS's openssl, writes \
             keys this way with `genpkey` and `req -newkey ec`. Make a key with \
             `{NAMED_KEY}`, then the certificate, or its signing request, from that key"
        );
    }
    if cert_spells_out_curve(leaf) {
        bail!(
            "the certificate's public key spells out its curve's parameters instead of naming \
             the curve, so clients refuse it. It was made from a key written that way: make a \
             key with `{NAMED_KEY}`, then the certificate again from that key"
        );
    }
    crate::net::tls_builder()?
        .with_no_client_auth()
        .with_single_cert(certs.clone(), key.clone_key())
        .context("the certificate and key cannot serve TLS together")?;
    Ok((certs, key))
}

/// The DNS names a PEM certificate gives its host, as it lists them, without wildcards: a
/// wildcard names no one host.
///
/// # Errors
/// If the file holds no certificate that parses.
pub fn names(cert_pem: &[u8]) -> anyhow::Result<Vec<String>> {
    let leaf = CertificateDer::pem_slice_iter(cert_pem)
        .next()
        .context("the certificate file holds no certificate")?
        .context("the certificate file is not PEM")?;
    let (_, cert) = x509_parser::parse_x509_certificate(&leaf)
        .map_err(|e| anyhow::anyhow!("the certificate does not parse: {e}"))?;
    let Some(names) = cert
        .subject_alternative_name()
        .map_err(|e| anyhow::anyhow!("the certificate's names do not parse: {e}"))?
    else {
        return Ok(Vec::new());
    };
    Ok(names
        .value
        .general_names
        .iter()
        .filter_map(|name| match name {
            x509_parser::extensions::GeneralName::DNSName(name) if !name.contains('*') => {
                Some(name.to_ascii_lowercase())
            }
            _ => None,
        })
        .collect())
}

/// Whether an elliptic-curve key spells out its curve: in PKCS#8's algorithm parameters, or
/// in the parameters of the SEC 1 key inside it or on its own. Anything that does not parse is
/// left for the TLS library to refuse.
fn key_spells_out_curve(key: &PrivateKeyDer<'_>) -> bool {
    match key {
        PrivateKeyDer::Pkcs8(pkcs8) => {
            // PrivateKeyInfo: version, algorithm { id, parameters }, privateKey, ...
            let Some(items) = items(pkcs8.secret_pkcs8_der()) else {
                return false;
            };
            let algorithm = items.get(1).and_then(|a| items_of(a.data));
            let spelled = algorithm
                .as_ref()
                .and_then(|a| a.get(1))
                .is_some_and(|p| p.tag() == Tag::Sequence);
            spelled
                || items
                    .get(2)
                    .filter(|k| k.tag() == Tag::OctetString)
                    .is_some_and(|k| sec1_spells_out_curve(k.data))
        }
        PrivateKeyDer::Sec1(sec1) => sec1_spells_out_curve(sec1.secret_sec1_der()),
        _ => false,
    }
}

/// `ECPrivateKey`: version, private key, [0] parameters, [1] public key. The parameters are a
/// curve's name or, spelled out, a sequence.
fn sec1_spells_out_curve(der: &[u8]) -> bool {
    items(der).is_some_and(|items| {
        items
            .iter()
            .filter(|i| i.class() == Class::ContextSpecific && i.tag() == Tag(0))
            .any(|p| Any::from_der(p.data).is_ok_and(|(_, inner)| inner.tag() == Tag::Sequence))
    })
}

/// Whether the certificate's public key spells out its curve.
fn cert_spells_out_curve(cert: &CertificateDer<'_>) -> bool {
    x509_parser::parse_x509_certificate(cert).is_ok_and(|(_, cert)| {
        cert.public_key()
            .algorithm
            .parameters
            .as_ref()
            .is_some_and(|p| p.tag() == Tag::Sequence)
    })
}

/// The items of the DER sequence `der`, or nothing if it is not one.
fn items(der: &[u8]) -> Option<Vec<Any<'_>>> {
    let (_, sequence) = Sequence::from_der(der).ok()?;
    match sequence.content {
        std::borrow::Cow::Borrowed(content) => items_of(content),
        std::borrow::Cow::Owned(_) => None,
    }
}

/// The items of a sequence's content, as [`items`] reads a whole sequence.
fn items_of(content: &[u8]) -> Option<Vec<Any<'_>>> {
    let mut rest = content;
    let mut found = Vec::new();
    while !rest.is_empty() {
        let (left, item) = Any::from_der(rest).ok()?;
        found.push(item);
        rest = left;
    }
    Some(found)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::{names, read};

    macro_rules! fixture {
        ($name:literal) => {
            include_bytes!(concat!("../testdata/own-tls/", $name)).as_slice()
        };
    }

    fn refusal(cert: &[u8], key: &[u8]) -> String {
        format!("{:#}", read(cert, key).unwrap_err())
    }

    #[test]
    fn a_certificates_names_are_those_of_one_host() {
        let named = |of: &[&str]| {
            let of: Vec<String> = of.iter().map(|&name| name.to_owned()).collect();
            let cert = rcgen::generate_simple_self_signed(of).unwrap().cert;
            names(cert.pem().as_bytes()).unwrap()
        };
        assert_eq!(named(&["Scribant.example.org"]), ["scribant.example.org"]);
        assert_eq!(
            named(&["a.example", "*.b.example", "c.example"]),
            ["a.example", "c.example"]
        );
        assert_eq!(named(&["10.0.0.1"]), Vec::<String>::new());
        assert!(names(b"not a certificate").is_err());
    }

    #[test]
    fn a_key_naming_its_curve_serves() {
        let (certs, _) = read(fixture!("named.pem"), fixture!("named.key")).unwrap();
        assert_eq!(certs.len(), 1);
    }

    #[test]
    fn a_key_spelling_out_its_curve_is_refused_with_what_to_do() {
        for key in [
            fixture!("spelled-out.key"),
            fixture!("spelled-out-sec1.key"),
            fixture!("named-spelled-out.key"),
        ] {
            let why = refusal(fixture!("named.pem"), key);
            assert!(why.contains("private key spells out"), "{why}");
            assert!(why.contains("openssl ecparam -name prime256v1"), "{why}");
        }
    }

    #[test]
    fn a_certificate_spelling_out_its_curve_is_refused() {
        let why = refusal(fixture!("spelled-out.pem"), fixture!("named.key"));
        assert!(why.contains("certificate's public key spells out"), "{why}");
    }

    #[test]
    fn a_key_that_is_not_the_certificates_is_refused() {
        let why = refusal(fixture!("named.pem"), fixture!("other.key"));
        assert!(why.contains("cannot serve TLS together"), "{why}");
    }

    #[test]
    fn files_that_are_not_pem_are_refused() {
        assert!(refusal(b"", fixture!("named.key")).contains("no certificate"));
        assert!(refusal(fixture!("named.pem"), b"not a key").contains("PEM private key"));
    }
}
