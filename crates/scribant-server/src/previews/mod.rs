//! External link previews (spec 8.1, decision 0055): the server fetches a page for whoever
//! asks, so that no recipient's address reaches the site, and gives back its title,
//! description, site name and image.
//!
//! The fetcher reaches only public addresses ([`address`]), checked on every address a name
//! resolves to and on every redirect. It follows at most [`MAX_REDIRECTS`] redirects, reads at
//! most [`MAX_PAGE`] of a page and [`MAX_IMAGE`] of an image, and gives up after
//! [`DEADLINE`]. It sends no cookies or credentials and names no org. A page is read by a small
//! scanner of its head ([`html`]), and an image is decoded within limits and encoded again by
//! the file service's thumbnailer, so no byte of the site's image reaches a client.

pub(crate) mod address;
pub(crate) mod html;

use std::future::Future;
use std::io;
use std::net::SocketAddr;
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http::{Request, StatusCode, header};
use http_body_util::{BodyExt as _, Empty};
use hyper_rustls::HttpsConnector;
use hyper_util::client::legacy::Client;
use hyper_util::client::legacy::connect::HttpConnector;
use hyper_util::client::legacy::connect::dns::Name;
use hyper_util::rt::TokioExecutor;
use serde::{Deserialize, Serialize};
use tokio::sync::Semaphore;
use url::Url;

/// The most redirects followed for one fetch.
pub(crate) const MAX_REDIRECTS: usize = 3;
/// The most of a page read, in bytes. Its head is near the start.
pub(crate) const MAX_PAGE: usize = 512 * 1024;
/// The largest image fetched, in bytes.
pub(crate) const MAX_IMAGE: usize = 4 * 1024 * 1024;
/// The largest remote image in mail fetched, in bytes (decision 0098).
pub(crate) const MAX_MAIL_IMAGE: usize = 10 * 1024 * 1024;

/// How long fetching a remote image in mail may take.
const MAIL_IMAGE_DEADLINE: Duration = Duration::from_secs(30);

/// How long a whole fetch, page and image, may take.
pub(crate) const DEADLINE: Duration = Duration::from_secs(8);
/// How long a connection may take to open.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
/// How many fetches run at once, across the server; others wait their turn.
const AT_ONCE: usize = 16;
/// What the fetcher calls itself. It names no org and no version.
const USER_AGENT: &str = "Scribant link preview";

/// A page's preview, as kept and sent.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Preview {
    /// The page's address, after redirects.
    pub(crate) url: String,
    /// The site's name.
    pub(crate) site_name: Option<String>,
    /// The page's title.
    pub(crate) title: String,
    /// Its description.
    pub(crate) description: Option<String>,
    /// The media type of its image, if it has one: `image/png` or `image/jpeg`.
    pub(crate) image_type: Option<String>,
    /// The image's width and height before it was made smaller, for its shape.
    pub(crate) image_size: Option<(u32, u32)>,
}

/// A preview with its image, encoded again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Fetched {
    pub(crate) preview: Preview,
    pub(crate) image: Option<Vec<u8>>,
}

/// A remote image in mail, as fetched: its bytes untouched, and the media type they are, which
/// is all the reader's view loads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct MailImage {
    pub(crate) media_type: &'static str,
    pub(crate) bytes: Vec<u8>,
}

/// The media type `bytes` begin as, of the raster images mail may show: PNG, JPEG, GIF or
/// WebP. Never SVG, which can hold scripts, and never what the site claims.
pub(crate) fn raster_type(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if bytes.starts_with(&[0xff, 0xd8, 0xff]) {
        Some("image/jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("image/gif")
    } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
        Some("image/webp")
    } else {
        None
    }
}

/// Resolves names for the fetcher, refusing a name if any address it has is not public.
#[derive(Debug, Clone, Copy)]
struct PublicResolver {
    /// For tests only: loopback addresses are allowed too.
    loopback: bool,
}

impl tower_service::Service<Name> for PublicResolver {
    type Response = std::vec::IntoIter<SocketAddr>;
    type Error = io::Error;
    type Future = Pin<Box<dyn Future<Output = io::Result<Self::Response>> + Send>>;

    fn poll_ready(&mut self, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn call(&mut self, name: Name) -> Self::Future {
        let loopback = self.loopback;
        Box::pin(async move {
            let found: Vec<SocketAddr> =
                tokio::net::lookup_host((name.as_str(), 0)).await?.collect();
            let allowed =
                |a: &SocketAddr| address::is_public(a.ip()) || loopback && a.ip().is_loopback();
            if found.is_empty() || !found.iter().all(allowed) {
                return Err(io::Error::new(
                    io::ErrorKind::PermissionDenied,
                    "the name has an address that is not public",
                ));
            }
            Ok(found.into_iter())
        })
    }
}

type HttpClient = Client<HttpsConnector<HttpConnector<PublicResolver>>, Empty<Bytes>>;

/// Which addresses a fetcher reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reach {
    /// Public ones: the server's own fetcher.
    Public,
    /// Public ones and loopback, for tests against a local site.
    #[cfg_attr(not(any(test, feature = "fuzzing")), allow(dead_code))]
    Loopback,
    /// None, so that fuzzing never reaches the network.
    #[cfg_attr(not(feature = "fuzzing"), allow(dead_code))]
    Nothing,
}

/// Fetches previews of external links.
#[derive(Clone)]
pub(crate) struct Fetcher {
    client: HttpClient,
    slots: Arc<Semaphore>,
    reach: Reach,
}

impl std::fmt::Debug for Fetcher {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Fetcher").finish_non_exhaustive()
    }
}

/// What is fetched: a page or an image.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Page,
    Image,
    /// A remote image in mail: `https` only, on every hop, and larger.
    MailImage,
}

impl Fetcher {
    /// A fetcher trusting `tls`'s roots.
    pub(crate) fn new(tls: rustls::ClientConfig) -> Self {
        Self::build(tls, Reach::Public)
    }

    /// A fetcher that may also reach loopback addresses, for tests against a local server.
    #[cfg(test)]
    pub(crate) fn for_tests(tls: rustls::ClientConfig) -> Self {
        Self::build(tls, Reach::Loopback)
    }

    /// A fetcher that reaches nothing, for fuzzing.
    #[cfg(feature = "fuzzing")]
    pub(crate) fn offline(tls: rustls::ClientConfig) -> Self {
        Self::build(tls, Reach::Nothing)
    }

    fn build(tls: rustls::ClientConfig, reach: Reach) -> Self {
        let loopback = reach == Reach::Loopback;
        let mut http = HttpConnector::new_with_resolver(PublicResolver { loopback });
        http.enforce_http(false);
        http.set_connect_timeout(Some(CONNECT_TIMEOUT));
        http.set_nodelay(true);
        let connector = hyper_rustls::HttpsConnectorBuilder::new()
            .with_tls_config(tls)
            .https_or_http()
            .enable_http1()
            .wrap_connector(http);
        let client = Client::builder(TokioExecutor::new())
            .pool_idle_timeout(Duration::from_secs(30))
            .pool_max_idle_per_host(1)
            .build(connector);
        Self {
            client,
            slots: Arc::new(Semaphore::new(AT_ONCE)),
            reach,
        }
    }

    /// Whether `url` may be fetched at all.
    pub(crate) fn allowed(&self, url: &Url) -> bool {
        match (address::check(url), self.reach) {
            (_, Reach::Nothing) | (Err(_), Reach::Public) => false,
            (Ok(()), _) => true,
            (Err(_), Reach::Loopback) => url
                .host()
                .is_some_and(|h| matches!(h, url::Host::Ipv4(ip) if ip.is_loopback())),
        }
    }

    /// The preview of the page at `url`, or none if there is nothing to show: it is not a page,
    /// has no title, may not be fetched, or did not answer in time.
    pub(crate) async fn fetch(&self, url: &Url) -> Option<Fetched> {
        let Ok(_slot) = self.slots.acquire().await else {
            return None;
        };
        let found = tokio::time::timeout(DEADLINE, self.fetch_now(url)).await;
        if found.is_err() {
            tracing::debug!(%url, "a link preview took too long");
        }
        found.ok().flatten()
    }

    /// The remote image at `url`, for mail (decision 0098), or none if it may not be fetched,
    /// is not `https` at every hop, is larger than [`MAX_MAIL_IMAGE`], is not a raster image,
    /// or did not come in time.
    pub(crate) async fn mail_image(&self, url: &Url) -> Option<MailImage> {
        let Ok(_slot) = self.slots.acquire().await else {
            return None;
        };
        let got = tokio::time::timeout(MAIL_IMAGE_DEADLINE, self.get(url, Kind::MailImage)).await;
        let Ok(Some((_, _, bytes))) = got else {
            tracing::debug!(%url, "a remote image in mail was not fetched");
            return None;
        };
        let media_type = raster_type(&bytes)?;
        Some(MailImage { media_type, bytes })
    }

    async fn fetch_now(&self, url: &Url) -> Option<Fetched> {
        let (page_url, content_type, body) = self.get(url, Kind::Page).await?;
        let text = decode_page(&body, &content_type);
        let head = html::head(&text);
        let title = head.title?;
        let mut preview = Preview {
            url: page_url.to_string(),
            site_name: head.site_name,
            title,
            description: head.description,
            image_type: None,
            image_size: None,
        };
        let mut image = None;
        if let Some(src) = head.image.and_then(|src| page_url.join(&src).ok())
            && let Some((_, _, bytes)) = self.get(&src, Kind::Image).await
        {
            match scribant_files::thumbnail::thumbnail(&bytes) {
                Ok(t) => {
                    preview.image_type = Some(t.media_type.to_owned());
                    preview.image_size = Some((t.width, t.height));
                    image = Some(t.bytes);
                }
                Err(error) => {
                    tracing::debug!(%src, %error, "a link preview's image was not used");
                }
            }
        }
        Some(Fetched { preview, image })
    }

    /// Fetches `url`, following redirects: the address it ended at, its media type and its
    /// body, or none if it may not be fetched, failed, or is not the kind wanted.
    async fn get(&self, url: &Url, kind: Kind) -> Option<(Url, String, Vec<u8>)> {
        let mut url = url.clone();
        url.set_fragment(None);
        for _ in 0..=MAX_REDIRECTS {
            if !self.allowed(&url) || kind == Kind::MailImage && url.scheme() != "https" {
                tracing::debug!(%url, "a link preview's address is not allowed");
                return None;
            }
            let accept = match kind {
                Kind::Page => "text/html, application/xhtml+xml",
                Kind::Image | Kind::MailImage => "image/png, image/jpeg, image/gif, image/webp",
            };
            let request = Request::get(url.as_str())
                .header(header::USER_AGENT, USER_AGENT)
                .header(header::ACCEPT, accept)
                .header(header::ACCEPT_ENCODING, "identity")
                .body(Empty::<Bytes>::new())
                .ok()?;
            let response = match self.client.request(request).await {
                Ok(r) => r,
                Err(error) => {
                    tracing::debug!(%url, %error, "a link preview could not be fetched");
                    return None;
                }
            };
            let status = response.status();
            if status.is_redirection() {
                let next = response
                    .headers()
                    .get(header::LOCATION)
                    .and_then(|l| l.to_str().ok())
                    .and_then(|l| url.join(l).ok())?;
                url = next;
                url.set_fragment(None);
                continue;
            }
            if status != StatusCode::OK {
                return None;
            }
            let content_type = response
                .headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let media = content_type.split(';').next().unwrap_or_default().trim();
            let wanted = match kind {
                Kind::Page => media == "text/html" || media == "application/xhtml+xml",
                Kind::Image | Kind::MailImage => media.starts_with("image/"),
            };
            if !wanted {
                return None;
            }
            let limit = match kind {
                Kind::Page => MAX_PAGE,
                Kind::Image => MAX_IMAGE,
                Kind::MailImage => MAX_MAIL_IMAGE,
            };
            let body = read_limited(response.into_body(), limit, kind == Kind::Page).await?;
            return Some((url, content_type, body));
        }
        None
    }
}

/// Reads at most `limit` bytes of `body`. Past the limit, a page keeps what it has, since its
/// head is near the start; an image is refused.
async fn read_limited(
    mut body: hyper::body::Incoming,
    limit: usize,
    truncate: bool,
) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    while let Some(frame) = body.frame().await {
        let Ok(frame) = frame else { return None };
        let Ok(data) = frame.into_data() else {
            continue;
        };
        if out.len() + data.len() > limit {
            if !truncate {
                return None;
            }
            out.extend_from_slice(&data[..limit - out.len()]);
            break;
        }
        out.extend_from_slice(&data);
    }
    Some(out)
}

/// A page's text: Latin-1 when its media type says so, otherwise UTF-8, with any bad
/// sequence replaced.
pub(crate) fn decode_page(body: &[u8], content_type: &str) -> String {
    let latin = content_type.split(';').skip(1).any(|p| {
        let p = p.trim();
        p.strip_prefix("charset=")
            .map(|c| c.trim_matches('"'))
            .is_some_and(|c| matches!(c, "iso-8859-1" | "latin1" | "windows-1252" | "us-ascii"))
    });
    if latin {
        body.iter().map(|b| char::from(*b)).collect()
    } else {
        String::from_utf8_lossy(body).into_owned()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use std::convert::Infallible;
    use std::net::Ipv4Addr;

    use http::Response;
    use http_body_util::Full;
    use hyper::service::service_fn;
    use hyper_util::rt::TokioIo;
    use tower_service::Service as _;

    use super::*;

    /// A tiny site on loopback: each path answers as the test says.
    async fn site(answer: fn(&str) -> Response<Full<Bytes>>) -> SocketAddr {
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                tokio::spawn(async move {
                    let service = service_fn(move |r: Request<hyper::body::Incoming>| async move {
                        Ok::<_, Infallible>(answer(r.uri().path()))
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        at
    }

    fn reply(status: u16, content_type: &str, body: impl Into<Bytes>) -> Response<Full<Bytes>> {
        Response::builder()
            .status(status)
            .header(header::CONTENT_TYPE, content_type)
            .body(Full::new(body.into()))
            .unwrap()
    }

    fn png() -> Vec<u8> {
        let mut bytes = Vec::new();
        image::RgbImage::from_pixel(40, 20, image::Rgb([200, 30, 30]))
            .write_to(&mut io::Cursor::new(&mut bytes), image::ImageFormat::Png)
            .unwrap();
        bytes
    }

    fn answer(path: &str) -> Response<Full<Bytes>> {
        match path {
            "/page" => reply(
                200,
                "text/html; charset=utf-8",
                r#"<head><meta property="og:title" content="A page"><meta property="og:description" content="About it">
                <meta property="og:image" content="/img.png"></head>"#,
            ),
            "/img.png" => reply(200, "image/png", png()),
            "/moved" => Response::builder()
                .status(301)
                .header(header::LOCATION, "/page#top")
                .body(Full::new(Bytes::new()))
                .unwrap(),
            "/loop" => Response::builder()
                .status(302)
                .header(header::LOCATION, "/loop")
                .body(Full::new(Bytes::new()))
                .unwrap(),
            "/json" => reply(200, "application/json", "{}"),
            "/untitled" => reply(200, "text/html", "<head></head><body>hi</body>"),
            "/latin" => reply(
                200,
                "text/html; charset=ISO-8859-1",
                b"<title>Caf\xe9</title>".to_vec(),
            ),
            "/big" => reply(
                200,
                "text/html",
                format!("<title>Big</title>{}", "x".repeat(MAX_PAGE * 2)),
            ),
            _ => reply(404, "text/plain", "no"),
        }
    }

    /// The same site over TLS, at its IP address, and a fetcher trusting its certificate.
    async fn tls_site(
        answer: fn(&str) -> Response<Full<Bytes>>,
        dir: &std::path::Path,
    ) -> (SocketAddr, Fetcher) {
        let made = rcgen::generate_simple_self_signed(vec!["127.0.0.1".into()]).unwrap();
        let ca = dir.join("site.pem");
        std::fs::write(&ca, made.cert.pem()).unwrap();
        let (certs, key) = crate::own_tls::read(
            made.cert.pem().as_bytes(),
            made.signing_key.serialize_pem().as_bytes(),
        )
        .unwrap();
        let config = rustls::ServerConfig::builder_with_provider(Arc::new(
            rustls::crypto::ring::default_provider(),
        ))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .unwrap();
        let acceptor = tokio_rustls::TlsAcceptor::from(Arc::new(config));
        let listener = tokio::net::TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
            .await
            .unwrap();
        let at = listener.local_addr().unwrap();
        tokio::spawn(async move {
            loop {
                let Ok((stream, _)) = listener.accept().await else {
                    return;
                };
                let acceptor = acceptor.clone();
                tokio::spawn(async move {
                    let Ok(stream) = acceptor.accept(stream).await else {
                        return;
                    };
                    let service = service_fn(move |r: Request<hyper::body::Incoming>| async move {
                        Ok::<_, Infallible>(answer(r.uri().path()))
                    });
                    let _ = hyper::server::conn::http1::Builder::new()
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        let fetcher = Fetcher::for_tests(crate::https::client_config(Some(&ca)).unwrap());
        (at, fetcher)
    }

    fn mail_answer(path: &str) -> Response<Full<Bytes>> {
        match path {
            "/logo.png" => reply(200, "image/png", png()),
            "/lies.png" => reply(200, "image/png", "<svg onload=steal()></svg>"),
            "/vector.svg" => reply(200, "image/svg+xml", "<svg></svg>"),
            "/page" => reply(200, "text/html", "<title>x</title>"),
            "/huge.png" => {
                let mut bytes = png();
                bytes.resize(MAX_MAIL_IMAGE + 1, 0);
                reply(200, "image/png", bytes)
            }
            "/moved" => Response::builder()
                .status(302)
                .header(header::LOCATION, "/logo.png")
                .body(Full::new(Bytes::new()))
                .unwrap(),
            "/to-plain" => Response::builder()
                .status(302)
                .header(header::LOCATION, "http://127.0.0.1:1/logo.png")
                .body(Full::new(Bytes::new()))
                .unwrap(),
            _ => reply(404, "text/plain", "no"),
        }
    }

    #[tokio::test]
    async fn mail_images_are_https_raster_images_within_the_limit() {
        let dir = tempfile::tempdir().unwrap();
        let (site, fetcher) = tls_site(mail_answer, dir.path()).await;
        let url = |path: &str| Url::parse(&format!("https://{site}{path}")).unwrap();
        let got = fetcher.mail_image(&url("/logo.png")).await.unwrap();
        assert_eq!((got.media_type, got.bytes), ("image/png", png()));
        assert!(fetcher.mail_image(&url("/moved")).await.is_some());
        for refused in [
            "/lies.png",
            "/vector.svg",
            "/page",
            "/huge.png",
            "/to-plain",
            "/gone",
        ] {
            assert!(
                fetcher.mail_image(&url(refused)).await.is_none(),
                "{refused}"
            );
        }
        // Plain http is never fetched for mail, though previews may use it.
        let plain = site_at_plain().await;
        assert!(fetcher.mail_image(&at(plain, "/img.png")).await.is_none());
        assert!(
            fetcher
                .get(&at(plain, "/img.png"), Kind::Image)
                .await
                .is_some()
        );
    }

    #[tokio::test]
    async fn the_real_fetcher_fetches_no_mail_image_from_inside_the_network() {
        let fetcher = Fetcher::new(crate::https::client_config(None).unwrap());
        for inside in [
            "https://127.0.0.1/logo.png",
            "https://localhost/logo.png",
            "https://10.0.0.1/logo.png",
            "https://169.254.169.254/latest/meta-data",
            "https://[::1]/logo.png",
        ] {
            assert!(
                fetcher
                    .mail_image(&Url::parse(inside).unwrap())
                    .await
                    .is_none(),
                "{inside}"
            );
        }
    }

    #[test]
    fn raster_types_are_read_from_the_bytes() {
        assert_eq!(raster_type(&png()), Some("image/png"));
        assert_eq!(raster_type(&[0xff, 0xd8, 0xff, 0xe0]), Some("image/jpeg"));
        assert_eq!(raster_type(b"GIF89a.."), Some("image/gif"));
        assert_eq!(raster_type(b"RIFF\0\0\0\0WEBPVP8 "), Some("image/webp"));
        for not in [&b"<svg/>"[..], b"RIFF\0\0\0\0WAVE", b"", b"GIF8"] {
            assert_eq!(raster_type(not), None);
        }
    }

    async fn site_at_plain() -> SocketAddr {
        site(answer).await
    }

    fn fetcher() -> Fetcher {
        Fetcher::for_tests(crate::https::client_config(None).unwrap())
    }

    fn at(site: SocketAddr, path: &str) -> Url {
        Url::parse(&format!("http://{site}{path}")).unwrap()
    }

    #[tokio::test]
    async fn a_page_gives_its_title_description_and_an_image_encoded_again() {
        let site = site(answer).await;
        let found = fetcher().fetch(&at(site, "/moved")).await.unwrap();
        assert_eq!(
            found.preview.url,
            at(site, "/page").to_string(),
            "after the redirect"
        );
        assert_eq!(found.preview.title, "A page");
        assert_eq!(found.preview.description.as_deref(), Some("About it"));
        assert_eq!(found.preview.image_size, Some((40, 20)));
        let image = found.image.unwrap();
        assert_ne!(image, png(), "encoded again, never passed on");
        assert!(found.preview.image_type.is_some());
        let latin = fetcher().fetch(&at(site, "/latin")).await.unwrap();
        assert_eq!(latin.preview.title, "Café");
        let big = fetcher().fetch(&at(site, "/big")).await.unwrap();
        assert_eq!(big.preview.title, "Big", "read up to the limit");
    }

    #[tokio::test]
    async fn what_is_not_a_titled_page_has_nothing_to_show() {
        let site = site(answer).await;
        let f = fetcher();
        for path in ["/loop", "/json", "/untitled", "/missing"] {
            assert_eq!(f.fetch(&at(site, path)).await, None, "{path}");
        }
    }

    #[tokio::test]
    async fn the_real_fetcher_never_reaches_loopback() {
        let site = site(answer).await;
        let f = Fetcher::new(crate::https::client_config(None).unwrap());
        assert!(!f.allowed(&at(site, "/page")));
        assert_eq!(f.fetch(&at(site, "/page")).await, None);
        // A name is checked once resolved: `localhost` resolves to loopback.
        let mut resolver = PublicResolver { loopback: false };
        let name: Name = "localhost".parse().unwrap();
        assert!(resolver.call(name).await.is_err());
    }

    #[test]
    fn pages_are_read_as_their_charset_says() {
        assert_eq!(
            decode_page(b"caf\xe9", "text/html; charset=\"windows-1252\""),
            "café"
        );
        assert_eq!(decode_page("café".as_bytes(), "text/html"), "café");
        assert_eq!(decode_page(b"caf\xe9", "text/html"), "caf\u{fffd}");
    }
}
