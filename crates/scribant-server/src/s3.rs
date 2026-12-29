//! File content in S3 or a service compatible with it (spec 6.9, decision 0038).
//!
//! The store is `object_store`'s, over our own HTTP client, which trusts the system's roots
//! or only the configured authority's certificate (see [`crate::https`]). What is stored is
//! sealed already (decision 0031), so the service learns nothing but sizes and timing.

use std::sync::Arc;
use std::time::Duration;

use anyhow::Context as _;
use http_body_util::BodyExt as _;
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::connect::HttpConnector as Http;
use object_store::ObjectStore;
use object_store::aws::AmazonS3Builder;
use object_store::client::{
    HttpClient, HttpConnector, HttpError, HttpErrorKind, HttpRequest, HttpRequestBody,
    HttpResponse, HttpResponseBody, HttpService,
};

use crate::config::S3Config;

/// How long a request may wait for its response to start, its body sent included. A part
/// is at most 8 MiB.
const RESPONSE_TIMEOUT: Duration = Duration::from_mins(1);

/// Opens the bucket in `config`, and checks that it can be listed.
///
/// # Errors
/// If the settings or the secret key file cannot be used, or the bucket cannot be reached.
pub(crate) async fn open(config: &S3Config) -> anyhow::Result<Arc<dyn ObjectStore>> {
    open_with(config, None).await
}

/// Opens the bucket in `config` with `secret` as its secret access key, when one is given and
/// not read from a file: the bucket backups go to, as set in the console (decision 0190).
///
/// # Errors
/// As [`open`].
pub(crate) async fn open_with(
    config: &S3Config,
    secret: Option<&str>,
) -> anyhow::Result<Arc<dyn ObjectStore>> {
    let connector = Connector {
        tls: crate::https::client_config(config.endpoint_ca.as_deref())?,
        allow_http: config
            .endpoint
            .as_deref()
            .is_some_and(|e| e.starts_with("http://")),
    };
    // Credentials left out of the settings come from the environment or the instance's
    // role, as other AWS clients find them.
    let mut builder = AmazonS3Builder::from_env()
        .with_bucket_name(&config.bucket)
        .with_region(&config.region)
        .with_allow_http(connector.allow_http)
        .with_http_connector(connector);
    if let Some(endpoint) = &config.endpoint {
        builder = builder.with_endpoint(endpoint);
    }
    if let (Some(id), Some(secret)) = (&config.access_key_id, secret) {
        builder = builder
            .with_access_key_id(id)
            .with_secret_access_key(secret);
    } else if let (Some(id), Some(file)) = (&config.access_key_id, &config.secret_access_key_file) {
        let secret = crate::secrets::read_secret(file)?;
        builder = builder
            .with_access_key_id(id)
            .with_secret_access_key(secret.as_str());
    }
    let store: Arc<dyn ObjectStore> = Arc::new(
        builder
            .build()
            .with_context(|| format!("the bucket {:?}", config.bucket))?,
    );
    let probe = object_store::path::Path::from("orgs");
    store
        .list_with_delimiter(Some(&probe))
        .await
        .with_context(|| format!("reaching the bucket {:?}", config.bucket))?;
    Ok(store)
}

/// Makes `object_store`'s HTTP clients from ours.
#[derive(Debug)]
struct Connector {
    tls: rustls::ClientConfig,
    allow_http: bool,
}

impl HttpConnector for Connector {
    fn connect(&self, _: &object_store::ClientOptions) -> object_store::Result<HttpClient> {
        let connector = crate::https::connector(self.tls.clone(), self.allow_http);
        Ok(HttpClient::new(Service(
            hyper_util::client::legacy::Client::builder(hyper_util::rt::TokioExecutor::new())
                .build(connector),
        )))
    }
}

#[derive(Debug)]
struct Service(hyper_util::client::legacy::Client<HttpsConnector<Http>, HttpRequestBody>);

#[async_trait::async_trait]
impl HttpService for Service {
    async fn call(&self, request: HttpRequest) -> Result<HttpResponse, HttpError> {
        let response = tokio::time::timeout(RESPONSE_TIMEOUT, self.0.request(request))
            .await
            .map_err(|e| HttpError::new(HttpErrorKind::Timeout, e))?
            .map_err(|e| {
                let kind = if e.is_connect() {
                    HttpErrorKind::Connect
                } else {
                    HttpErrorKind::Request
                };
                HttpError::new(kind, e)
            })?;
        Ok(response.map(|body| {
            HttpResponseBody::new(body.map_err(|e| HttpError::new(HttpErrorKind::Interrupted, e)))
        }))
    }
}
