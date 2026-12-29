//! HTTPS to services the server calls: the ACME authority (decision 0037) and S3 storage
//! (decision 0038).
//!
//! Trust comes from the operating system's root certificates, which the operator controls,
//! or from one configured authority's certificate only. No root list is compiled in.

use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector;
use rustls_pki_types::CertificateDer;
use rustls_pki_types::pem::PemObject as _;

/// How long a connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// A TLS client configuration trusting the system's roots, or only the certificates in
/// `only_ca` when it is given.
///
/// # Errors
/// If `only_ca` cannot be read, or the system has no root certificates.
pub(crate) fn client_config(only_ca: Option<&Path>) -> anyhow::Result<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    if let Some(path) = only_ca {
        let read = || format!("reading {}", path.display());
        for cert in CertificateDer::pem_file_iter(path).with_context(read)? {
            roots
                .add(cert.with_context(read)?)
                .with_context(|| format!("trusting {}", path.display()))?;
        }
        anyhow::ensure!(!roots.is_empty(), "{} holds no certificate", path.display());
    } else {
        let found = rustls_native_certs::load_native_certs();
        for error in &found.errors {
            tracing::warn!(%error, "reading the system's root certificates");
        }
        let (added, _) = roots.add_parsable_certificates(found.certs);
        anyhow::ensure!(
            added > 0,
            "no root certificates were found on this system; install ca-certificates"
        );
    }
    Ok(rustls::ClientConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth())
}

/// A connector for `hyper_util`'s client over `tls`. Plain HTTP is refused unless
/// `allow_http`.
pub(crate) fn connector(
    tls: rustls::ClientConfig,
    allow_http: bool,
) -> HttpsConnector<HttpConnector> {
    let mut http = HttpConnector::new();
    http.enforce_http(false);
    http.set_connect_timeout(Some(CONNECT_TIMEOUT));
    http.set_nodelay(true);
    let builder = hyper_rustls::HttpsConnectorBuilder::new().with_tls_config(tls);
    if allow_http {
        builder.https_or_http().enable_http1().wrap_connector(http)
    } else {
        builder.https_only().enable_http1().wrap_connector(http)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn the_systems_roots_are_trusted() {
        client_config(None).unwrap();
    }

    #[test]
    fn a_file_without_certificates_is_refused() {
        let dir = std::env::temp_dir().join(format!("scribant-https-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("empty.pem");
        std::fs::write(&path, "").unwrap();
        assert!(client_config(Some(&path)).is_err());
    }
}
