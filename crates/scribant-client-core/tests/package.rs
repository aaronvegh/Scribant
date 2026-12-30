//! Phase 1 step 10: the Compose package, from nothing (spec 6.9, decision 0040).
//!
//! It installs the package with `init`, starts it, creates the org, and writes data from a
//! client, as the app runs it. It upgrades the install to this build and writes again. It
//! backs the install up, restores the backup into a second install, and moves the port over.
//! The device enrolled at the start reconnects and finds its data. A device enrolled after the
//! restore downloads the file and gets the same bytes. On the way, `init-mail` turns on the
//! SMTP gateway, which then greets on its port and offers STARTTLS (decision 0101), and
//! `init-mailgun` has the server take Mailgun's signed events (decision 0102). After the upgrade,
//! a PDF gets its thumbnail from the preview converter, in its own container with no network
//! (decision 0110).
//!
//! Phase 4 step 6: the installer (decisions 0163, 0188). Run from this build's image with
//! Docker's socket and its six questions answered, it writes an install, starts the server and
//! creates the org, and a device enrols as the first Owner from the link on its last screen.
//! Run without the socket, it writes the install and stops, and the two commands it names do
//! the rest.
//!
//! Phase 4 step 7: the upgrade (decision 0189). An install is upgraded with `./upgrade` to a
//! release that a feed the test signs names by digest, in a registry of the test's own: a
//! backup is taken and checked first, the device reconnects, and its data is there. A feed
//! signed with another key changes nothing. A release that will not start is undone, and the
//! version before runs again. The same goes for an Owner who asks from Admin (decision 0200):
//! the helper installs the release the feed names, and undoes one that does not start.
//!
//! The demo servers (decision 0198): with `deploy/demo`, a visitor starts a demo as the Try page
//! does, and joins it from the link as the Owner of a company with work in it. The place it runs
//! in reaches nothing outside. Ended, nothing answers there, and the next visitor to have the
//! place finds another company.
//!
//! It drives Docker Compose with `deploy/compose.yaml` and needs images built already, so it
//! is ignored by default. CI runs it with:
//!
//! - `SCRIBANT_PACKAGE_IMAGE`: the image of this build;
//! - `SCRIBANT_PACKAGE_PREVIOUS_IMAGE`: the image to install first and upgrade from, such as
//!   the last one published from `main`. Without it, the install starts on this build;
//! - `SCRIBANT_PACKAGE_CONVERTER_IMAGE`: the preview converter's image of this build.
//!
//! `cargo test -p scribant-client-core --test package -- --ignored`

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use scribant_client_core::admin::{BackupPlace, BackupSettings, BackupWarning, Backups};
use scribant_client_core::live::LiveQuery;
use scribant_client_core::secrets::{MemorySecrets, SecretStore};
use scribant_client_core::view::ConnectionView;
use scribant_client_core::{Account, Client, ClientConfig, EnrolRequest, KeyVault, SoftwareVault};

/// The org's address. The client connects to 127.0.0.1 and checks this name.
const HOST: &str = "scribant.test";
const FILE: &str = "plans.bin";

/// How long anything may take to arrive. Starting a server includes its migrations.
const PATIENCE: Duration = Duration::from_mins(2);

/// One install of the package: a directory with `compose.yaml`, and a Compose project.
struct Install {
    dir: PathBuf,
    project: String,
    /// What the settings' variables begin with: `SCRIBANT`, or an earlier name for an install
    /// from before the rename (decision 0196).
    variables: String,
    /// The preview converter's image.
    converter: String,
}

impl Install {
    fn new(root: &Path, name: &str) -> Self {
        let compose = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/compose.yaml");
        let compose = std::fs::read_to_string(compose).unwrap();
        Self::of(root, name, &compose, "SCRIBANT".into(), converter_image())
    }

    /// An install from before the rename, made under the name `was`, with the `compose.yaml`
    /// that its server's image holds.
    fn from_before_the_rename(root: &Path, was: &str, image: &str, converter: String) -> Self {
        let output = Command::new("docker")
            .args(["run", "--rm", image, "compose-file"])
            .output()
            .unwrap();
        assert!(output.status.success(), "{image} gives no compose.yaml");
        let compose = String::from_utf8(output.stdout).unwrap();
        Self::of(root, was, &compose, was.to_uppercase(), converter)
    }

    fn of(root: &Path, name: &str, compose: &str, variables: String, converter: String) -> Self {
        let dir = root.join(name);
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("compose.yaml"), compose).unwrap();
        let project = format!("scribant-package-{name}-{}", std::process::id());
        Self {
            dir,
            project,
            variables,
            converter,
        }
    }

    /// Runs `docker compose` here with `image`, and returns its standard output. Fails the
    /// test if it fails.
    fn compose(&self, image: &str, args: &[&str]) -> String {
        let output = tokio::task::block_in_place(|| {
            Command::new("docker")
                .arg("compose")
                .arg("--project-name")
                .arg(&self.project)
                .args(args)
                .current_dir(&self.dir)
                .env(format!("{}_IMAGE", self.variables), image)
                .env(
                    format!("{}_CONVERTER_IMAGE", self.variables),
                    &self.converter,
                )
                .output()
                .unwrap()
        });
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "docker compose {} failed\n--- stdout\n{stdout}\n--- stderr\n{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    }

    fn logs(&self) -> String {
        Command::new("docker")
            .args([
                "compose",
                "--project-name",
                &self.project,
                "logs",
                "--no-color",
            ])
            .current_dir(&self.dir)
            .output()
            .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
            .unwrap_or_default()
    }
}

impl Drop for Install {
    fn drop(&mut self) {
        if std::thread::panicking() {
            eprintln!("--- logs of {}\n{}", self.project, self.logs());
        }
        let _ = Command::new("docker")
            .args([
                "compose",
                "--project-name",
                &self.project,
                "--profile",
                "setup",
            ])
            .args(["down", "--volumes", "--remove-orphans"])
            .current_dir(&self.dir)
            .env(format!("{}_IMAGE", self.variables), "unused")
            .env(format!("{}_CONVERTER_IMAGE", self.variables), "unused")
            .output();
    }
}

/// The preview converter's image of this build.
fn converter_image() -> String {
    std::env::var("SCRIBANT_PACKAGE_CONVERTER_IMAGE")
        .expect("set SCRIBANT_PACKAGE_CONVERTER_IMAGE to the converter's image of this build")
}

/// A one-page PDF, 300 by 400 points.
const PDF: &[u8] = b"%PDF-1.4\n\
1 0 obj <</Type /Catalog /Pages 2 0 R>> endobj\n\
2 0 obj <</Type /Pages /Kids [3 0 R] /Count 1>> endobj\n\
3 0 obj <</Type /Page /Parent 2 0 R /MediaBox [0 0 300 400]>> endobj\n\
trailer <</Root 1 0 R>>\n%%EOF\n";

/// The value after `label` on the line that starts with it.
fn field<'a>(output: &'a str, label: &str) -> &'a str {
    output
        .lines()
        .find_map(|line| line.strip_prefix(label))
        .unwrap_or_else(|| panic!("no {label:?} in:\n{output}"))
        .trim()
}

/// The passphrase `init` printed: the first line after it says so that is not empty.
fn passphrase(output: &str) -> String {
    output
        .lines()
        .skip_while(|line| !line.contains("passphrase is:"))
        .skip(1)
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or_else(|| panic!("no passphrase in:\n{output}"))
        .to_owned()
}

fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// One device: a client with its own data folder and keystore.
struct Device {
    client: Client,
}

impl Device {
    fn start(data_dir: PathBuf) -> Self {
        let secrets = Arc::new(MemorySecrets::default());
        let vault = Arc::new(SoftwareVault::new(
            Arc::clone(&secrets) as Arc<dyn SecretStore>
        ));
        let client = Client::start(ClientConfig {
            data_dir,
            secrets: secrets as Arc<dyn SecretStore>,
            vault: vault as Arc<dyn KeyVault>,
            on_change: Arc::new(|_| {}),
            push_accounts: None,
        })
        .unwrap();
        Self { client }
    }

    /// Enrols with `code`, once the server answers, checking the org key's fingerprint
    /// against the one `setup` printed.
    async fn enrol(&self, port: u16, root: &[u8], code: &str, fingerprint: &str) -> Account {
        let address = format!("{HOST}:{port}");
        let connect_to = SocketAddr::from(([127, 0, 0, 1], port));
        let preview = eventually("the server to answer", || async {
            self.client
                .preview(&address, vec![root.to_vec()], Some(connect_to))
                .await
                .ok()
        })
        .await;
        assert_eq!(preview.name, "Package");
        assert_eq!(
            preview.fingerprint.replace(' ', "").to_lowercase(),
            fingerprint.replace(' ', "").to_lowercase(),
            "the fingerprint the client shows is the one setup printed"
        );
        let view = self
            .client
            .enrol(EnrolRequest {
                address,
                fingerprint: preview.fingerprint,
                code: code.to_owned(),
                device_name: "A Mac".into(),
                extra_roots: vec![root.to_vec()],
                connect_to: Some(connect_to),
            })
            .await
            .unwrap();
        let account = self.client.account(&view.id).unwrap();
        // The directory names the org root, where spaces are made.
        spaces(&account, 0).await;
        account
    }
}

/// Waits until `check` passes, or fails the test after [`PATIENCE`].
async fn eventually<T, F, Fut>(what: &str, mut check: F) -> T
where
    F: FnMut() -> Fut,
    Fut: Future<Output = Option<T>>,
{
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        if let Some(value) = check().await {
            return value;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "timed out waiting for {what}"
        );
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// What the SMTP gateway at `port` says to a greeting: its banner and `EHLO` reply, once it
/// answers.
async fn smtp_greeting(port: u16) -> String {
    use tokio::io::{AsyncBufReadExt as _, AsyncWriteExt as _, BufReader};
    eventually("the SMTP gateway's greeting", || async {
        let stream = tokio::net::TcpStream::connect(("127.0.0.1", port))
            .await
            .ok()?;
        let (read, mut write) = stream.into_split();
        let mut lines = BufReader::new(read).lines();
        let banner = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
            .await
            .ok()?
            .ok()??;
        write.write_all(b"EHLO package.test\r\n").await.ok()?;
        let mut said = banner + "\n";
        loop {
            let line = tokio::time::timeout(Duration::from_secs(10), lines.next_line())
                .await
                .ok()?
                .ok()??;
            let last = line.starts_with("250 ");
            said.push_str(&line);
            said.push('\n');
            if last {
                break;
            }
        }
        write.write_all(b"QUIT\r\n").await.ok()?;
        Some(said)
    })
    .await
}

/// The Mailgun signing key the install is given.
const MAILGUN_KEY: &str = "key-package-test";

/// Posts a Mailgun event signed with `key` to the server at `port`, over TLS trusting `root`,
/// and gives back the response's status line.
async fn post_mailgun(port: u16, root: &[u8], key: &str) -> String {
    use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let token = format!("package-{timestamp}-{key}").replace(' ', "-");
    let signature = ring::hmac::sign(
        &ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key.as_bytes()),
        format!("{timestamp}{token}").as_bytes(),
    );
    let hex = signature.as_ref().iter().fold(String::new(), |mut hex, b| {
        std::fmt::Write::write_fmt(&mut hex, format_args!("{b:02x}")).unwrap();
        hex
    });
    let body = serde_json::json!({
        "signature": { "timestamp": timestamp.to_string(), "token": token, "signature": hex },
        "event-data": {
            "event": "failed",
            "severity": "permanent",
            "recipient": "nobody@outside.example",
            "message": { "headers": { "message-id": "not-scribants@mailgun.example" } },
        },
    })
    .to_string();
    let mut roots = rustls::RootCertStore::empty();
    roots.add(root.to_vec().into()).unwrap();
    let tls = rustls::ClientConfig::builder_with_provider(std::sync::Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_root_certificates(roots)
    .with_no_client_auth();
    let tcp = tokio::net::TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap();
    let mut stream = tokio_rustls::TlsConnector::from(std::sync::Arc::new(tls))
        .connect(HOST.try_into().unwrap(), tcp)
        .await
        .unwrap();
    stream
        .write_all(
            format!(
                "POST /mail/relay/mailgun HTTP/1.1\r\nHost: {HOST}\r\nContent-Type: application/json\r\n\
                 Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .as_bytes(),
        )
        .await
        .unwrap();
    let mut response = Vec::new();
    // The server may end TLS without close_notify once it has answered.
    let _ = stream.read_to_end(&mut response).await;
    let response = String::from_utf8_lossy(&response).into_owned();
    response.lines().next().unwrap_or_default().to_owned()
}

/// Waits until the account is connected and has sent every change.
async fn settled(account: &Account) {
    eventually("the account to be live with nothing to send", || async {
        let view = account.view().await.ok()?;
        let uploads = account.uploads().await.ok()?;
        (view.connection == ConnectionView::Live && view.pending == 0 && uploads.is_empty())
            .then_some(())
    })
    .await;
}

/// The spaces the directory names in the org root, by id and name: the device keeps a space
/// only once it is opened (decision 0184).
async fn named_spaces(account: &Account) -> Option<Vec<(String, String)>> {
    let directory = account.directory().await.ok()??;
    let root = directory.root()?.to_owned();
    Some(
        directory
            .navigation
            .into_iter()
            .filter(|e| {
                e.parent.as_deref() == Some(root.as_str()) && e.type_name == "coldline.space"
            })
            .map(|e| (e.id, e.name))
            .collect(),
    )
}

/// The names of the spaces in the org root, sorted, once `want` of them have arrived.
async fn spaces(account: &Account, want: usize) -> Vec<String> {
    eventually("the spaces to arrive", || async {
        let mut names: Vec<String> = named_spaces(account)
            .await?
            .into_iter()
            .map(|(_, name)| name)
            .collect();
        names.sort();
        (names.len() >= want).then_some(names)
    })
    .await
}

/// The id of the space named `name` in the org root.
async fn space(account: &Account, name: &str) -> String {
    eventually("the space to arrive", || async {
        named_spaces(account)
            .await?
            .into_iter()
            .find(|(_, n)| n == name)
            .map(|(id, _)| id)
    })
    .await
}

/// The id of the file named [`FILE`] in `space`, once the space is opened, as a screen opens
/// it, and the file has arrived by sync (decision 0184).
async fn the_file(account: &Account, space: &str) -> String {
    let opened = LiveQuery::Holding {
        id: space.to_owned(),
    };
    account.watch(opened).await.unwrap();
    eventually("the file to arrive", || async {
        account
            .children(space, false)
            .await
            .ok()?
            .into_iter()
            .find(|o| o.type_name == "coldline.files.file" && o.body["name"] == FILE)
            .map(|o| o.id)
    })
    .await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and the package's images; CI runs it"]
async fn the_package_installs_upgrades_backs_up_and_restores_elsewhere() {
    let image = std::env::var("SCRIBANT_PACKAGE_IMAGE")
        .expect("set SCRIBANT_PACKAGE_IMAGE to the image of this build");
    let previous = std::env::var("SCRIBANT_PACKAGE_PREVIOUS_IMAGE").unwrap_or(image.clone());
    let scratch = tempfile::tempdir().unwrap();
    let port = free_port();
    let port_arg = port.to_string();

    // The org's certificate, which the client is told to trust.
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let root = generated.cert.der().to_vec();
    let own_tls = |install: &Install| {
        std::fs::write(install.dir.join("cert.pem"), generated.cert.pem()).unwrap();
        std::fs::write(
            install.dir.join("key.pem"),
            generated.signing_key.serialize_pem(),
        )
        .unwrap();
    };
    let init = [
        "run", "--rm", "setup", "init", "--domain", HOST, "--tls", "own", "--cert", "cert.pem",
        "--key", "key.pem", "--port", &port_arg,
    ];

    // Install the previous build from nothing, and create the org.
    let first = Install::new(scratch.path(), "first");
    own_tls(&first);
    let made = first.compose(&previous, &init);
    let words = passphrase(&made);
    first.compose(&previous, &["up", "--detach", "--wait"]);
    let set_up = first.compose(
        &previous,
        &[
            "run",
            "--rm",
            "scribant",
            "setup",
            "--host",
            HOST,
            "--org-name",
            "Package",
            "--owner-name",
            "Ada",
        ],
    );
    let fingerprint = field(&set_up, "signing key fingerprint:").to_owned();
    let owner = field(&set_up, "owner:").to_owned();

    // A device enrols and writes: a space, and a file of two parts.
    let ada = Device::start(scratch.path().join("ada"));
    let account = ada
        .enrol(port, &root, field(&set_up, "enrolment code:"), &fingerprint)
        .await;
    let plans = account.create_space("Plans", None, false).await.unwrap();
    settled(&account).await;
    let content: Vec<u8> = (0..9 * 1024 * 1024_usize)
        .map(|i| (i.wrapping_mul(131) ^ (i >> 11)).to_le_bytes()[0])
        .collect();
    let local = scratch.path().join(FILE);
    std::fs::write(&local, &content).unwrap();
    account
        .upload_file(
            &plans,
            local.to_str().unwrap(),
            Some("application/octet-stream"),
        )
        .await
        .unwrap();
    the_file(&account, &plans).await;
    settled(&account).await;

    // Upgrade to this build. The device reconnects, and the upgraded server takes writes.
    first.compose(
        &image,
        &["up", "--detach", "--wait", "--force-recreate", "scribant"],
    );
    account
        .create_space("After the upgrade", None, false)
        .await
        .unwrap();
    settled(&account).await;
    // A PDF gets a thumbnail of its first page from the converter, which has no network.
    let page = scratch.path().join("page.pdf");
    std::fs::write(&page, PDF).unwrap();
    account
        .upload_file(&plans, page.to_str().unwrap(), Some("application/pdf"))
        .await
        .unwrap();
    let pdf = eventually("the PDF's thumbnail", || async {
        account
            .children(&plans, false)
            .await
            .ok()?
            .into_iter()
            .find(|o| o.body["name"] == "page.pdf" && o.body["thumbnail"] == true)
    })
    .await;
    let (width, height) = (
        pdf.body["width"].as_u64().unwrap(),
        pdf.body["height"].as_u64().unwrap(),
    );
    assert!(
        (width * 4).abs_diff(height * 3) <= 4,
        "the page drawn in its shape, 3 by 4: {width} by {height}"
    );
    let thumbnail = account
        .open_file(
            &pdf.id,
            None,
            scribant_client_core::cache::Rendition::Thumbnail,
        )
        .await
        .unwrap();
    assert!(thumbnail.thumbnail && thumbnail.size > 0);
    // The upgraded server also gave the org its home, an open space named for it, which the
    // release before had not (decision 0061).
    assert_eq!(
        spaces(&account, 3).await,
        ["After the upgrade", "Package", "Plans"],
        "the data from before the upgrade is there, and the org's home"
    );

    // Mail with the outside world: init-mail turns the gateway on, without ClamAV, whose
    // signatures take minutes to download, and the server greets on its port. The install's
    // own certificate names the host, which init-mail is told. Mail would go out through a
    // relay, though none is sent here.
    let smtp_port = free_port().to_string();
    std::fs::write(first.dir.join("relay-password.txt"), "relay password\n").unwrap();
    let mailed = first.compose(
        &image,
        &[
            "run",
            "--rm",
            "setup",
            "init-mail",
            "--hostname",
            HOST,
            "--port",
            &smtp_port,
            "--spf-include",
            "mailgun.org",
            "--relay-host",
            "smtp.mailgun.invalid",
            "--relay-username",
            "postmaster@package.invalid",
            "--relay-password-file",
            "relay-password.txt",
            "--no-clamav",
        ],
    );
    assert!(
        mailed.contains(&format!("greets other servers as {HOST}")),
        "{mailed}"
    );
    // And Mailgun's events, with their signing key.
    std::fs::write(
        first.dir.join("signing-key.txt"),
        format!("{MAILGUN_KEY}\n"),
    )
    .unwrap();
    let mailgun = first.compose(
        &image,
        &[
            "run",
            "--rm",
            "setup",
            "init-mailgun",
            "--signing-key-file",
            "signing-key.txt",
        ],
    );
    assert!(mailgun.contains("compose.mailgun.yaml"), "{mailgun}");
    first.compose(
        &image,
        &["up", "--detach", "--wait", "--force-recreate", "scribant"],
    );
    let greeting = smtp_greeting(smtp_port.parse().unwrap()).await;
    assert!(greeting.starts_with(&format!("220 {HOST}")), "{greeting}");
    assert!(greeting.contains("STARTTLS"), "{greeting}");
    // The server takes Mailgun's events with the key it was given, and no other.
    let forged = post_mailgun(port, &root, "someone else's key").await;
    assert!(forged.starts_with("HTTP/1.1 401"), "{forged}");
    let genuine = post_mailgun(port, &root, MAILGUN_KEY).await;
    assert!(genuine.starts_with("HTTP/1.1 200"), "{genuine}");
    settled(&account).await;

    // Back up the running install.
    let backed_up = first.compose(
        &image,
        &["run", "--rm", "scribant", "backup", "--to", "/backups"],
    );
    let name = field(&backed_up, "backed up to").to_owned();
    assert!(name.starts_with("scribant-backup-"), "{backed_up}");

    // Restore it elsewhere: a second install, with no master key of its own, reading the
    // first install's backups.
    let second = Install::new(scratch.path(), "second");
    own_tls(&second);
    std::fs::write(second.dir.join("passphrase.txt"), format!("{words}\n")).unwrap();
    let mut restore_init = init.to_vec();
    restore_init.extend(["--restore-passphrase-file", "passphrase.txt"]);
    second.compose(&image, &restore_init);
    std::fs::remove_file(second.dir.join("passphrase.txt")).unwrap();
    let backups = format!("{}:/from:ro", first.dir.join("backups").display());
    let restored = second.compose(
        &image,
        &[
            "run", "--rm", "--volume", &backups, "scribant", "restore", "--from", "/from",
            "--name", &name,
        ],
    );
    assert!(restored.contains(&name), "{restored}");

    // Move the port over: the first install stops, and the second starts in its place.
    first.compose(&image, &["down"]);
    second.compose(&image, &["up", "--detach", "--wait"]);

    // The device enrolled at the start reconnects to the restored install, as it was.
    account
        .create_space("After the restore", None, false)
        .await
        .unwrap();
    settled(&account).await;
    assert_eq!(
        spaces(&account, 4).await,
        ["After the restore", "After the upgrade", "Package", "Plans"]
    );

    // A device enrolled after the restore downloads the file, and gets the same bytes.
    let code = second.compose(
        &image,
        &[
            "run",
            "--rm",
            "scribant",
            "owner-code",
            "--host",
            HOST,
            "--owner",
            &owner,
        ],
    );
    let laptop = Device::start(scratch.path().join("laptop"));
    let fresh = laptop
        .enrol(port, &root, field(&code, "enrolment code:"), &fingerprint)
        .await;
    let plans = space(&fresh, "Plans").await;
    let file = the_file(&fresh, &plans).await;
    let downloaded = fresh
        .read_file(
            &file,
            None,
            scribant_client_core::cache::Rendition::Content,
            0..content.len() as u64,
        )
        .await
        .unwrap();
    assert!(downloaded == content, "the restored file has its content");
}

/// An install the installer wrote, taken down with its volumes when the test is done.
struct Installed {
    dir: PathBuf,
    project: String,
}

impl Installed {
    /// Runs `docker compose` in the install, which names its own project and images in
    /// `.env`, and returns what it printed.
    fn compose(&self, args: &[&str]) -> String {
        let output = tokio::task::block_in_place(|| {
            Command::new("docker")
                .arg("compose")
                .args(args)
                .current_dir(&self.dir)
                .output()
                .unwrap()
        });
        let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
        assert!(
            output.status.success(),
            "docker compose {} failed\n--- stdout\n{stdout}\n--- stderr\n{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr)
        );
        stdout
    }
}

impl Drop for Installed {
    fn drop(&mut self) {
        if std::thread::panicking() {
            let logs = Command::new("docker")
                .args([
                    "compose",
                    "--project-name",
                    &self.project,
                    "logs",
                    "--no-color",
                ])
                .current_dir(&self.dir)
                .output()
                .map(|o| String::from_utf8_lossy(&o.stdout).into_owned())
                .unwrap_or_default();
            eprintln!("--- logs of {}\n{logs}", self.project);
        }
        let _ = Command::new("docker")
            .args(["compose", "--project-name", &self.project])
            .args(["down", "--volumes", "--remove-orphans"])
            .current_dir(&self.dir)
            .output();
    }
}

/// Runs the installer of `image` in `dir`, answers its questions with `answers` and then the
/// last word of the passphrase it shows, and returns everything it printed.
fn install(image: &str, dir: &Path, project: &str, socket: bool, answers: &str) -> String {
    install_with(image, dir, project, socket, answers, &["install"])
}

/// The passphrase an installer's screen shows: eight words, alone on their line.
fn shown_passphrase(screen: &str) -> String {
    screen
        .lines()
        .map(str::trim)
        .find(|line| {
            let words: Vec<&str> = line.split('-').collect();
            words.len() == 8
                && words
                    .iter()
                    .all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase()))
        })
        .unwrap_or_else(|| panic!("no passphrase in:\n{screen}"))
        .to_owned()
}

/// Runs the image's installer as `install` does, with `args` as its command: `install`, or
/// `install --restore`.
fn install_with(
    image: &str,
    dir: &Path,
    project: &str,
    socket: bool,
    answers: &str,
    args: &[&str],
) -> String {
    use std::io::{BufRead as _, Write as _};
    let mut command = Command::new("docker");
    command
        .args(["run", "--rm", "--interactive"])
        .arg("--volume")
        .arg(format!("{}:/install", dir.display()))
        .args(["--env", &format!("SCRIBANT_INSTALL_PROJECT={project}")])
        .args(["--env", &format!("SCRIBANT_IMAGE={image}")])
        .args([
            "--env",
            &format!("SCRIBANT_CONVERTER_IMAGE={}", converter_image()),
        ]);
    if socket {
        command.args(["--volume", "/var/run/docker.sock:/var/run/docker.sock"]);
    }
    let mut child = command
        .arg(image)
        .args(args)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(answers.as_bytes()).unwrap();
    let mut printed = String::new();
    let mut said_last_word = false;
    for line in std::io::BufReader::new(child.stdout.take().unwrap()).lines() {
        let line = line.unwrap();
        // The passphrase, alone on its line: its last word is asked for next.
        let words: Vec<&str> = line.trim().split('-').collect();
        if !said_last_word
            && words.len() == 8
            && words
                .iter()
                .all(|w| !w.is_empty() && w.chars().all(|c| c.is_ascii_lowercase()))
        {
            writeln!(stdin, "{}", words[7]).unwrap();
            said_last_word = true;
        }
        printed.push_str(&line);
        printed.push('\n');
    }
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(
        output.status.success(),
        "the installer failed\n--- stdout\n{printed}\n--- stderr\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    printed
}

/// The code and the org key's fingerprint in the link a screen ends with.
fn link(screen: &str) -> (String, String) {
    let link = screen
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("scribant://enrol?"))
        .unwrap_or_else(|| panic!("no link in:\n{screen}"));
    let part = |name: &str| {
        link.split(['?', '&'])
            .find_map(|part| part.strip_prefix(name))
            .unwrap_or_else(|| panic!("no {name} in {link}"))
            .to_owned()
    };
    (part("code="), part("fingerprint="))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and the package's images; CI runs it"]
async fn the_installer_sets_up_a_server_and_its_first_owner() {
    let image = std::env::var("SCRIBANT_PACKAGE_IMAGE")
        .expect("set SCRIBANT_PACKAGE_IMAGE to the image of this build");
    let scratch = tempfile::tempdir().unwrap();
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let root = generated.cert.der().to_vec();

    for socket in [true, false] {
        let name = if socket { "installed" } else { "by-hand" };
        let port = free_port();
        let installed = Installed {
            dir: scratch.path().join(name),
            project: format!("scribant-installer-{name}-{}", std::process::id()),
        };
        std::fs::create_dir(&installed.dir).unwrap();
        std::fs::write(installed.dir.join("cert.pem"), generated.cert.pem()).unwrap();
        std::fs::write(
            installed.dir.join("key.pem"),
            generated.signing_key.serialize_pem(),
        )
        .unwrap();
        // The address, which has no DNS record, so twice; a certificate of our own, by the
        // names the installer offers, on a free port; files in the volume; the org and its
        // Owner. The passphrase's last word follows, once it is shown.
        let answers = format!("{HOST}\n{HOST}\n3\n\n\n{port}\n1\nPackage\nAda\n1\n");
        let screen = tokio::task::block_in_place(|| {
            install(&image, &installed.dir, &installed.project, socket, &answers)
        });
        for said in [
            "It asks six questions.",
            "1. The server's address",
            "! Going on without a DNS record for scribant.test.",
            "5. Upgrades",
            "6. The master key's passphrase",
            "Writing the settings",
        ] {
            assert!(screen.contains(said), "{said:?} in:\n{screen}");
        }
        let screen = if socket {
            // With the socket the port was tried: it is free, and the name leads nowhere.
            assert!(
                screen.contains(&format!(
                    "! Port {port} is free, but scribant.test did not reach this machine"
                )),
                "{screen}"
            );
            assert!(screen.contains("Starting the server"), "{screen}");
            screen
        } else {
            // Without it, the installer stops, and names the two commands that do the rest.
            for said in [
                "was not given Docker's socket",
                "docker compose up -d",
                "docker compose run --rm scribant setup --first",
            ] {
                assert!(screen.contains(said), "{said:?} in:\n{screen}");
            }
            assert!(!screen.contains("scribant://enrol?"), "{screen}");
            installed.compose(&["up", "--detach", "--wait"]);
            installed.compose(&["run", "--rm", "--no-TTY", "scribant", "setup", "--first"])
        };
        for said in [
            "Creating Package",
            &format!("Scribant is running at https://{HOST}:{port}"),
            "Join as Package's first Owner",
            "It works once, in the next",
            "The org's key:",
        ] {
            assert!(screen.contains(said), "{said:?} in:\n{screen}");
        }

        // A device enrols from the link, as the first Owner, who may make a space.
        let (code, fingerprint) = link(&screen);
        let device = Device::start(scratch.path().join(format!("{name}-device")));
        let account = device.enrol(port, &root, &code, &fingerprint).await;
        account
            .create_space("From the installer", None, false)
            .await
            .unwrap();
        settled(&account).await;

        // Run again, the installer refuses: it never replaces an install. So does the org's
        // creation.
        let again = Command::new("docker")
            .args(["run", "--rm", "--interactive", "--volume"])
            .arg(format!("{}:/install", installed.dir.display()))
            .args([&image, "install"])
            .output()
            .unwrap();
        assert!(!again.status.success());
        assert!(
            String::from_utf8_lossy(&again.stderr).contains("never replaces one"),
            "{}",
            String::from_utf8_lossy(&again.stderr)
        );
    }
}

/// The backups as the server tells them, once `ready` says so.
async fn backups_when(what: &str, account: &Account, ready: impl Fn(&Backups) -> bool) -> Backups {
    eventually(what, || async {
        account.backups().await.ok().filter(|b| ready(b))
    })
    .await
}

/// Step 8 (decision 0190): an install takes its own backups, on the schedule its Owner sets
/// and when the Owner asks, and its newest backup is restored onto a new machine with one
/// command, where the Owner's device goes on as it was.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and the package's images; CI runs it"]
async fn an_install_backs_itself_up_and_is_restored_with_one_command() {
    let image = std::env::var("SCRIBANT_PACKAGE_IMAGE")
        .expect("set SCRIBANT_PACKAGE_IMAGE to the image of this build");
    let scratch = tempfile::tempdir().unwrap();
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let root = generated.cert.der().to_vec();
    let port = free_port();
    let own_certificate = |dir: &Path| {
        std::fs::create_dir(dir).unwrap();
        std::fs::write(dir.join("cert.pem"), generated.cert.pem()).unwrap();
        std::fs::write(dir.join("key.pem"), generated.signing_key.serialize_pem()).unwrap();
    };

    let first = Installed {
        dir: scratch.path().join("first"),
        project: format!("scribant-backups-first-{}", std::process::id()),
    };
    own_certificate(&first.dir);
    let answers = format!("{HOST}\n{HOST}\n3\n\n\n{port}\n1\nPackage\nAda\n1\n");
    let screen =
        tokio::task::block_in_place(|| install(&image, &first.dir, &first.project, true, &answers));
    let words = shown_passphrase(&screen);
    let (code, fingerprint) = link(&screen);
    let device = Device::start(scratch.path().join("device"));
    let account = device.enrol(port, &root, &code, &fingerprint).await;
    account
        .create_space("Before the backup", None, false)
        .await
        .unwrap();
    settled(&account).await;

    // The backup service runs beside the server from the start. Nothing is set, so nothing
    // is taken, and the Owner is told so.
    let nothing = backups_when("the backup service to look", &account, |b| {
        b.service_running() && b.kept.is_some()
    })
    .await;
    assert_eq!(nothing.settings.every_hours, 0);
    assert_eq!(nothing.settings.place, BackupPlace::Folder);
    assert_eq!(
        nothing.warnings(),
        [BackupWarning::NoGoodBackup, BackupWarning::NoSchedule]
    );

    // A schedule that is not one is refused; a nightly one takes the first backup at once.
    let nightly = |time_zone: &str| BackupSettings {
        every_hours: 24,
        at_hour: 3,
        time_zone: time_zone.to_owned(),
        keep_days: 7,
        place: BackupPlace::Folder,
    };
    assert!(
        account
            .set_backups(nightly("Mars/Olympus_Mons"), None)
            .await
            .is_err()
    );
    account
        .set_backups(nightly("America/Toronto"), None)
        .await
        .unwrap();
    let scheduled = backups_when("the first backup", &account, |b| {
        b.last_good.is_some() && b.kept.is_some_and(|kept| kept.count == 1)
    })
    .await;
    let first_backup = scheduled.last_good.clone().unwrap();
    assert!(!first_backup.asked && first_backup.bytes > 0);
    assert_eq!(first_backup.place, "folder");
    assert_eq!(scheduled.warnings(), []);
    assert_eq!(scheduled.settings, nightly("America/Toronto"));

    // One asked for holds what was made since, and both are kept.
    account
        .create_space("In the second backup", None, false)
        .await
        .unwrap();
    settled(&account).await;
    account.back_up_now().await.unwrap();
    let asked = backups_when("the backup asked for", &account, |b| {
        b.last_good.as_ref().is_some_and(|good| good.asked)
            && b.kept.is_some_and(|kept| kept.count == 2)
    })
    .await;
    let name = asked.last_good.unwrap().name.unwrap();
    assert_ne!(Some(&name), first_backup.name.as_ref());
    // The command says the same, and the newest backup passes the check a person can run.
    let told = first.compose(&[
        "run",
        "--rm",
        "--no-TTY",
        "scribant",
        "backup-check",
        "--from",
        "/backups",
    ]);
    assert!(told.contains(&format!("checked {name}")), "{told}");

    // A new machine: a directory that holds only the backup's folder, copied there by a
    // person, so not the server's to read yet.
    let second = Installed {
        dir: scratch.path().join("second"),
        project: format!("scribant-backups-second-{}", std::process::id()),
    };
    own_certificate(&second.dir);
    let copied = tokio::task::block_in_place(|| {
        Command::new("docker")
            .args(["run", "--rm", "--entrypoint", "sh", "--volume"])
            .arg(format!("{}:/from:ro", first.dir.join("backups").display()))
            .arg("--volume")
            .arg(format!("{}:/to", second.dir.display()))
            .arg(&image)
            .arg("-c")
            .arg(format!(
                "mkdir /to/backups && cp -r /from/{name} /to/backups/ && chown -R 0:0 /to/backups"
            ))
            .output()
            .unwrap()
    });
    assert!(
        copied.status.success(),
        "{}",
        String::from_utf8_lossy(&copied.stderr)
    );
    // The first machine is gone; its port is the new one's.
    first.compose(&["down"]);

    // One command restores it: the address, the certificate and where files are kept, as
    // before, then the passphrase, which is checked against the backup: a wrong one first.
    let answers = format!("{HOST}\n{HOST}\n3\n\n\n{port}\n1\nnot-the-passphrase\n{words}\n");
    let screen = tokio::task::block_in_place(|| {
        install_with(
            &image,
            &second.dir,
            &second.project,
            true,
            &answers,
            &["install", "--restore"],
        )
    });
    for said in [
        &format!("from {name}, the newest backup in its backups folder. It asks four questions."),
        "4. The master key's passphrase",
        "The backup does not open with that passphrase.",
        "Restoring the backup",
        "Starting the server",
        &format!("The server is restored at {HOST}:{port}."),
        "turn it on again now, with `init-mail`",
    ] {
        assert!(screen.contains(said), "{said:?} in:\n{screen}");
    }
    assert!(!screen.contains("Your org"), "{screen}");
    assert!(!second.dir.join("config/first-org.toml").exists());

    // The Owner's device goes on as it was, with what the backup held.
    account
        .create_space("After the restore", None, false)
        .await
        .unwrap();
    settled(&account).await;
    assert_eq!(
        spaces(&account, 4).await,
        [
            "After the restore",
            "Before the backup",
            "In the second backup",
            "Package"
        ]
    );
    // The backups' settings came with the backup, and the new machine's service keeps them:
    // it counts the backup that was copied here.
    let restored = backups_when("the new machine's backup service", &account, |b| {
        // The backup was taken while it was being taken: only a service started here says
        // that none is now.
        b.service_running() && b.running_since.is_none()
    })
    .await;
    assert_eq!(restored.settings, nightly("America/Toronto"));
    assert!(restored.kept.is_some_and(|kept| kept.count >= 1));
}

/// A registry of the test's own on this machine, removed when the test is done.
struct Registry {
    name: String,
    port: u16,
}

impl Registry {
    fn start() -> Self {
        let port = free_port();
        let name = format!("scribant-test-registry-{}", std::process::id());
        let started = Command::new("docker")
            .args(["run", "--detach", "--rm", "--name", &name])
            .args([
                "--publish",
                &format!("127.0.0.1:{port}:5000"),
                "registry:2.8.3",
            ])
            .output()
            .unwrap();
        assert!(
            started.status.success(),
            "{}",
            String::from_utf8_lossy(&started.stderr)
        );
        Self { name, port }
    }

    /// Pushes `image` as `name`, and returns it named by its digest there.
    fn push(&self, image: &str, name: &str) -> String {
        let there = format!("localhost:{}/{name}", self.port);
        let docker = |args: &[&str]| {
            let mut output = None;
            // The registry may not be listening the moment its container has started.
            for _ in 0..20 {
                let tried = Command::new("docker").args(args).output().unwrap();
                let ok = tried.status.success();
                output = Some(tried);
                if ok {
                    break;
                }
                std::thread::sleep(Duration::from_secs(1));
            }
            let output = output.unwrap();
            assert!(
                output.status.success(),
                "docker {} failed: {}",
                args.join(" "),
                String::from_utf8_lossy(&output.stderr)
            );
            String::from_utf8_lossy(&output.stdout).into_owned()
        };
        docker(&["tag", image, &format!("{there}:test")]);
        docker(&["push", "--quiet", &format!("{there}:test")]);
        let digests = docker(&[
            "image",
            "inspect",
            "--format",
            "{{range .RepoDigests}}{{println .}}{{end}}",
            &format!("{there}:test"),
        ]);
        digests
            .lines()
            .find(|line| line.starts_with(&format!("{there}@sha256:")))
            .unwrap_or_else(|| panic!("no digest of {there} in:\n{digests}"))
            .to_owned()
    }
}

impl Drop for Registry {
    fn drop(&mut self) {
        let _ = Command::new("docker")
            .args(["rm", "--force", "--volumes", &self.name])
            .output();
    }
}

/// Writes a feed with one release into an install, signed with `key`, as `<name>` and
/// `<name>.sig`.
fn write_feed(
    dir: &Path,
    name: &str,
    key: &p256::ecdsa::SigningKey,
    version: &str,
    server: &str,
    converter: &str,
) {
    use base64::Engine as _;
    use p256::ecdsa::signature::Signer as _;
    let feed = serde_json::to_vec(&serde_json::json!({
        "format": 1,
        "releases": [{
            "version": version,
            "published": "2026-12-23",
            "summary": "A release of the test's own.",
            "changes": ["It is upgraded to with one command."],
            "server": server,
            "converter": converter,
        }]
    }))
    .unwrap();
    let signature: p256::ecdsa::Signature = key.sign(&feed);
    std::fs::write(dir.join(name), &feed).unwrap();
    std::fs::write(
        dir.join(format!("{name}.sig")),
        base64::engine::general_purpose::STANDARD.encode(signature.to_der().as_bytes()),
    )
    .unwrap();
}

/// Runs the install's `upgrade` command, and returns whether it succeeded and what it printed
/// and complained of.
fn upgrade(dir: &Path, args: &[&str]) -> (bool, String, String) {
    let output = tokio::task::block_in_place(|| {
        Command::new(dir.join("upgrade"))
            .args(args)
            .current_dir(dir)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    });
    (
        output.status.success(),
        String::from_utf8_lossy(&output.stdout).into_owned(),
        String::from_utf8_lossy(&output.stderr).into_owned(),
    )
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker and the package's images; CI runs it"]
async fn an_install_is_upgraded_at_its_machine_and_from_admin_and_goes_back_when_it_must() {
    use p256::pkcs8::EncodePublicKey as _;
    let image = std::env::var("SCRIBANT_PACKAGE_IMAGE")
        .expect("set SCRIBANT_PACKAGE_IMAGE to the image of this build");
    let scratch = tempfile::tempdir().unwrap();
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let root = generated.cert.der().to_vec();
    let port = free_port();
    let installed = Installed {
        dir: scratch.path().join("upgraded"),
        project: format!("scribant-upgrade-{}", std::process::id()),
    };
    std::fs::create_dir(&installed.dir).unwrap();
    std::fs::write(installed.dir.join("cert.pem"), generated.cert.pem()).unwrap();
    std::fs::write(
        installed.dir.join("key.pem"),
        generated.signing_key.serialize_pem(),
    )
    .unwrap();

    // An install of this build, by the installer, with a device and something in it.
    let answers = format!("{HOST}\n{HOST}\n3\n\n\n{port}\n1\nPackage\nAda\n2\n");
    let screen = tokio::task::block_in_place(|| {
        install(&image, &installed.dir, &installed.project, true, &answers)
    });
    let (code, fingerprint) = link(&screen);
    let device = Device::start(scratch.path().join("device"));
    let account = device.enrol(port, &root, &code, &fingerprint).await;
    account
        .create_space("Before the upgrade", None, false)
        .await
        .unwrap();
    settled(&account).await;

    // The same build as a release, in a registry of the test's own, named by its digest in a
    // feed the test signs. Another release is an image whose server cannot start.
    let registry = Registry::start();
    let (server, converter, broken) = tokio::task::block_in_place(|| {
        let server = registry.push(&image, "scribant-server");
        let converter = registry.push(&converter_image(), "scribant-converter");
        let built = Command::new("docker")
            .args([
                "build",
                "--quiet",
                "--tag",
                "scribant-server:broken-for-the-test",
                "-",
            ])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .and_then(|mut child| {
                use std::io::Write as _;
                child.stdin.take().unwrap().write_all(
                    format!("FROM {image}\nENV SCRIBANT_CONFIG=/nowhere/server.toml\n").as_bytes(),
                )?;
                child.wait_with_output()
            })
            .unwrap();
        assert!(
            built.status.success(),
            "{}",
            String::from_utf8_lossy(&built.stderr)
        );
        let broken = registry.push(
            "scribant-server:broken-for-the-test",
            "scribant-server-broken",
        );
        (server, converter, broken)
    });
    let ours = p256::ecdsa::SigningKey::from_slice(&[7; 32]).unwrap();
    let theirs = p256::ecdsa::SigningKey::from_slice(&[8; 32]).unwrap();
    let pem = |key: &p256::ecdsa::SigningKey| {
        key.verifying_key()
            .to_public_key_pem(p256::pkcs8::LineEnding::LF)
            .unwrap()
    };
    std::fs::write(installed.dir.join("ours.pub"), pem(&ours)).unwrap();
    std::fs::write(installed.dir.join("theirs.pub"), pem(&theirs)).unwrap();
    write_feed(
        &installed.dir,
        "feed.json",
        &ours,
        "9.0.0",
        &server,
        &converter,
    );
    let env = || std::fs::read_to_string(installed.dir.join(".env")).unwrap();
    let before = env();
    // What the installer wrote for the person is theirs, not root's, who wrote it.
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let owner = std::fs::metadata(&installed.dir).unwrap().uid();
        for theirs in ["compose.yaml", ".env", "upgrade"] {
            let file = std::fs::metadata(installed.dir.join(theirs)).unwrap();
            assert_eq!(
                file.uid(),
                owner,
                "{theirs} belongs to the directory's owner"
            );
        }
    }

    // A feed that another signed changes nothing.
    let (ok, out, err) = upgrade(
        &installed.dir,
        &["--feed", "feed.json", "--key", "theirs.pub", "--yes"],
    );
    assert!(!ok && err.contains("signature is not ours"), "{out}{err}");
    assert_eq!(env(), before);

    // Ours upgrades it: a backup first, checked, then the release by its digest.
    let (ok, out, err) = upgrade(
        &installed.dir,
        &["--feed", "feed.json", "--key", "ours.pub", "--yes"],
    );
    assert!(ok, "{out}{err}");
    for said in [
        "Scribant 9.0.0 is here, published 2026-12-23.",
        "  A release of the test's own.",
        "Backing up",
        "Checking the backup",
        "Fetching 9.0.0",
        "Writing the settings",
        "Starting 9.0.0",
        "Scribant 9.0.0 is running.",
        "The backup taken before it is backups/scribant-backup-",
    ] {
        assert!(out.contains(said), "{said:?} in:\n{out}");
    }
    let after = env();
    assert!(
        after.contains(&format!("SCRIBANT_IMAGE={server}\n")),
        "{after}"
    );
    assert!(
        after.contains(&format!("SCRIBANT_CONVERTER_IMAGE={converter}\n")),
        "{after}"
    );
    assert!(
        after.contains(&format!("COMPOSE_PROJECT_NAME={}", installed.project)),
        "{after}"
    );
    assert_eq!(
        std::fs::read_to_string(installed.dir.join(".env.before-9.0.0")).unwrap(),
        before
    );
    let running = installed.compose(&["ps", "--format", "{{.Image}}", "scribant"]);
    assert_eq!(
        running.trim(),
        server,
        "the server runs the release's image"
    );
    // The device reconnects to it, finds what it made, and makes more.
    account
        .create_space("After the upgrade", None, false)
        .await
        .unwrap();
    settled(&account).await;
    let names = spaces(&account, 2).await;
    assert!(
        names.contains(&"Before the upgrade".to_owned()),
        "{names:?}"
    );

    // A release that will not start is undone: the version before runs again, by itself.
    write_feed(
        &installed.dir,
        "broken.json",
        &ours,
        "9.1.0",
        &broken,
        &converter,
    );
    let (ok, out, err) = upgrade(
        &installed.dir,
        &["--feed", "broken.json", "--key", "ours.pub", "--yes"],
    );
    assert!(!ok, "{out}{err}");
    for said in [
        "Starting 9.1.0",
        "failed",
        "Going back to",
        "Scribant 9.1.0 did not start, so this server runs",
    ] {
        assert!(out.contains(said), "{said:?} in:\n{out}\n{err}");
    }
    assert_eq!(env(), after);
    let log = std::fs::read_to_string(installed.dir.join("upgrade.log")).unwrap();
    assert!(log.contains("Scribant 9.1.0 did not start"), "{log}");
    account
        .create_space("After going back", None, false)
        .await
        .unwrap();
    settled(&account).await;

    // From Admin, the server and the helper each read the feed at the address in the settings.
    let feed_at = serve_directory(&installed.dir);
    std::fs::write(
        installed.dir.join("more.toml"),
        format!(
            "\n[releases]\nfeed = \"http://{feed_at}/releases.json\"\nkey_file = \"/etc/scribant/ours.pub\"\ndelay_seconds = 0\n"
        ),
    )
    .unwrap();
    // The settings are the server's own user's.
    let appended = tokio::task::block_in_place(|| {
        Command::new("docker")
            .args(["run", "--rm", "--volume"])
            .arg(format!("{}:/install", installed.dir.display()))
            .args(["--entrypoint", "sh", &image, "-c"])
            .arg("cat /install/more.toml >> /install/config/server.toml && install -m 0644 /install/ours.pub /install/config/ours.pub")
            .output()
            .unwrap()
    });
    assert!(appended.status.success(), "{appended:?}");
    write_feed(
        &installed.dir,
        "releases.json",
        &ours,
        "9.1.0",
        &broken,
        &converter,
    );
    installed.compose(&["restart", "scribant"]);

    // An Owner asks for the one that will not start. It is undone, and Admin says so.
    waits(&account, "9.1.0").await;
    account.upgrade_server("9.1.0").await.unwrap();
    // What the server finds when it starts again.
    let run = ended(&account, "9.1.0").await;
    assert_eq!(run.outcome.as_deref(), Some("undone"), "{run:?}");
    assert!(
        run.error
            .unwrap()
            .starts_with("The new version did not answer")
    );
    assert!(run.backup_at.is_some() && run.away_from.is_some());
    assert_eq!(env(), after);

    // Then one that starts.
    write_feed(
        &installed.dir,
        "releases.json",
        &ours,
        "9.2.0",
        &server,
        &converter,
    );
    installed.compose(&["restart", "scribant"]);
    waits(&account, "9.2.0").await;
    account.upgrade_server("9.2.0").await.unwrap();
    let run = ended(&account, "9.2.0").await;
    assert_eq!(run.outcome.as_deref(), Some("done"), "{run:?}");
    assert_eq!(run.error, None);
    account
        .create_space("After Admin's upgrade", None, false)
        .await
        .unwrap();
    settled(&account).await;
    let names = spaces(&account, 4).await;
    assert!(names.contains(&"After going back".to_owned()), "{names:?}");

    // The helper takes nothing but a version: what a server taken over might write in the
    // database is refused, and nothing is run.
    let forged = "9.3.0 --feed http://evil.example";
    installed.compose(&[
        "exec",
        "-T",
        "postgres",
        "psql",
        "--username=postgres",
        "--dbname=scribant",
        "--command",
        &format!(
            "INSERT INTO upgrades (id, org_id, asked_by, asked_at, from_version, version) \
             SELECT gen_random_uuid(), org_id, asked_by, now(), from_version, '{forged}' FROM upgrades LIMIT 1"
        ),
    ]);
    let run = ended(&account, forged).await;
    assert_eq!(run.outcome.as_deref(), Some("stopped"), "{run:?}");
    assert_eq!(
        run.error.as_deref(),
        Some("What was asked for is not a version.")
    );
}

/// Waits until the server says that `version` waits, and that it can be upgraded from Admin.
async fn waits(account: &Account, version: &str) {
    let deadline = tokio::time::Instant::now() + PATIENCE;
    loop {
        let said = account.server_version().await;
        if let Ok(said) = &said
            && said.can_upgrade
            && said.waiting.as_ref().is_some_and(|w| w.version == version)
        {
            return;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{version} is not waiting: {said:?}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Waits until the upgrade to `version` that was asked for has ended, through the server's
/// being away.
async fn ended(account: &Account, version: &str) -> scribant_client_core::admin::UpgradeRun {
    let deadline = tokio::time::Instant::now() + PATIENCE * 5;
    loop {
        let said = account.server_version().await;
        if let Ok(said) = &said
            && let Some(run) = &said.upgrade
            && run.version == version
            && run.outcome.is_some()
        {
            return run.clone();
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "the upgrade to {version} has not ended: {said:?}"
        );
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// Serves the feed in `dir` over plain HTTP, as it is when it is asked for. Returns the
/// address that containers reach it at.
fn serve_directory(dir: &Path) -> String {
    use std::io::{Read as _, Write as _};
    let listener = std::net::TcpListener::bind("0.0.0.0:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let dir = dir.to_owned();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let mut request = [0u8; 2048];
            let read = stream.read(&mut request).unwrap_or(0);
            let request = String::from_utf8_lossy(&request[..read]).into_owned();
            let name = if request.starts_with("GET /releases.json.sig ") {
                "releases.json.sig"
            } else {
                "releases.json"
            };
            let content = std::fs::read(dir.join(name)).unwrap_or_default();
            let head = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
                content.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&content);
        }
    });
    // Docker Desktop's containers know this machine by a name; on Linux it is their gateway.
    let host = if cfg!(target_os = "macos") {
        "host.docker.internal".to_owned()
    } else {
        let gateway = Command::new("docker")
            .args([
                "network",
                "inspect",
                "bridge",
                "--format",
                "{{(index .IPAM.Config 0).Gateway}}",
            ])
            .output()
            .unwrap();
        String::from_utf8_lossy(&gateway.stdout).trim().to_owned()
    };
    format!("{host}:{port}")
}

/// Runs `deploy/move-install` as root in `new`'s directory, moving `old` across, and
/// returns what it printed. The images are named as each install names them.
fn move_across(old: &Install, new: &Install, old_image: &str, image: &str) -> String {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/move-install");
    let mut command = Command::new("sudo");
    command.args(["--non-interactive", "env"]);
    let (old_server, old_converter) = (
        format!("{}_IMAGE", old.variables),
        format!("{}_CONVERTER_IMAGE", old.variables),
    );
    for (name, value) in [
        ("MOVE_OLD_PROJECT", old.project.as_str()),
        ("MOVE_NEW_PROJECT", new.project.as_str()),
        (old_server.as_str(), old_image),
        (old_converter.as_str(), old.converter.as_str()),
        ("SCRIBANT_IMAGE", image),
        ("SCRIBANT_CONVERTER_IMAGE", new.converter.as_str()),
    ] {
        command.arg(format!("{name}={value}"));
    }
    // The job's own Docker settings (scripts/ci/job-docker-config.sh), and its PATH.
    for name in ["DOCKER_CONFIG", "DOCKER_HOST", "PATH"] {
        if let Ok(value) = std::env::var(name) {
            command.arg(format!("{name}={value}"));
        }
    }
    let output = tokio::task::block_in_place(|| {
        command
            .arg("sh")
            .arg(script)
            .arg(&old.dir)
            .current_dir(&new.dir)
            .output()
            .unwrap()
    });
    let stdout = String::from_utf8_lossy(&output.stdout).into_owned();
    assert!(
        output.status.success(),
        "move-install failed\n--- stdout\n{stdout}\n--- stderr\n{}",
        String::from_utf8_lossy(&output.stderr)
    );
    stdout
}

/// Our own instance's move from before the rename (decision 0196): an install made under the
/// earlier name, with an org, a device, its data and mail turned on, is moved by
/// `move-install` into a Scribant install beside it. The device reconnects and finds its
/// data, and the backup the script made with the old server restores into a third install.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "needs Docker, sudo, and the images of this build and of the last one under the earlier name; CI runs it"]
async fn an_install_from_before_the_rename_moves_across() {
    let image = std::env::var("SCRIBANT_PACKAGE_IMAGE")
        .expect("set SCRIBANT_PACKAGE_IMAGE to the image of this build");
    let old_image = std::env::var("MOVE_OLD_IMAGE")
        .expect("set MOVE_OLD_IMAGE to the last server image under the earlier name");
    // `registry/owner/NAME-server:tag`.
    let was = old_image
        .rsplit('/')
        .next()
        .and_then(|image| image.split_once("-server"))
        .expect("the image is named for the product")
        .0
        .to_owned();
    let old_converter = std::env::var("MOVE_OLD_CONVERTER_IMAGE")
        .expect("set MOVE_OLD_CONVERTER_IMAGE to the converter's image that goes with it");
    let scratch = tempfile::tempdir().unwrap();
    let port = free_port();
    let port_arg = port.to_string();
    let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
    let root = generated.cert.der().to_vec();

    // The old install, as `init`, `init-mail` and `init-mailgun` of that release make it.
    let old = Install::from_before_the_rename(scratch.path(), &was, &old_image, old_converter);
    std::fs::write(old.dir.join("cert.pem"), generated.cert.pem()).unwrap();
    std::fs::write(
        old.dir.join("key.pem"),
        generated.signing_key.serialize_pem(),
    )
    .unwrap();
    let made = old.compose(
        &old_image,
        &[
            "run", "--rm", "setup", "init", "--domain", HOST, "--tls", "own", "--cert", "cert.pem",
            "--key", "key.pem", "--port", &port_arg,
        ],
    );
    let words = passphrase(&made);
    let smtp_port = free_port().to_string();
    std::fs::write(old.dir.join("relay-password.txt"), "relay password\n").unwrap();
    old.compose(
        &old_image,
        &[
            "run",
            "--rm",
            "setup",
            "init-mail",
            "--hostname",
            HOST,
            "--port",
            &smtp_port,
            "--spf-include",
            "mailgun.org",
            "--relay-host",
            "smtp.mailgun.invalid",
            "--relay-username",
            "postmaster@package.invalid",
            "--relay-password-file",
            "relay-password.txt",
            "--no-clamav",
        ],
    );
    std::fs::write(old.dir.join("signing-key.txt"), format!("{MAILGUN_KEY}\n")).unwrap();
    old.compose(
        &old_image,
        &[
            "run",
            "--rm",
            "setup",
            "init-mailgun",
            "--signing-key-file",
            "signing-key.txt",
        ],
    );
    old.compose(&old_image, &["up", "--detach", "--wait"]);
    let set_up = old.compose(
        &old_image,
        &[
            "run",
            "--rm",
            &was,
            "setup",
            "--host",
            HOST,
            "--org-name",
            "Package",
            "--owner-name",
            "Ada",
        ],
    );
    let fingerprint = field(&set_up, "signing key fingerprint:").to_owned();

    // A device enrols and writes a space and a file.
    let ada = Device::start(scratch.path().join("ada"));
    let account = ada
        .enrol(port, &root, field(&set_up, "enrolment code:"), &fingerprint)
        .await;
    let plans = account.create_space("Plans", None, false).await.unwrap();
    let content: Vec<u8> = (0..300 * 1024_usize)
        .map(|i| (i.wrapping_mul(131) ^ (i >> 7)).to_le_bytes()[0])
        .collect();
    let local = scratch.path().join(FILE);
    std::fs::write(&local, &content).unwrap();
    account
        .upload_file(
            &plans,
            local.to_str().unwrap(),
            Some("application/octet-stream"),
        )
        .await
        .unwrap();
    the_file(&account, &plans).await;
    settled(&account).await;

    // The move, into a directory holding only this release's compose.yaml.
    let new = Install::new(scratch.path(), "scribant");
    let moved = move_across(&old, &new, &old_image, &image);
    let backup = moved
        .lines()
        .find_map(|line| line.trim().strip_prefix("backed up to "))
        .unwrap_or_else(|| panic!("no backup named in:\n{moved}"))
        .trim()
        .to_owned();
    assert!(backup.starts_with(&format!("{was}-backup-")), "{moved}");

    // The same device reconnects to the new install and finds everything as it was.
    account
        .create_space("After the move", None, false)
        .await
        .unwrap();
    settled(&account).await;
    assert_eq!(
        spaces(&account, 3).await,
        ["After the move", "Package", "Plans"]
    );
    let file = the_file(&account, &plans).await;
    let read = account
        .read_file(
            &file,
            None,
            scribant_client_core::cache::Rendition::Content,
            0..content.len() as u64,
        )
        .await
        .unwrap();
    assert!(read == content, "the file has its content after the move");
    // The settings, renamed, hold: the mail gateway greets on its port.
    let greeting = smtp_greeting(smtp_port.parse().unwrap()).await;
    assert!(greeting.starts_with(&format!("220 {HOST}")), "{greeting}");

    // The old server's backup, named as before the rename, restores into a new install.
    let third = Install::new(scratch.path(), "restored");
    std::fs::write(third.dir.join("cert.pem"), generated.cert.pem()).unwrap();
    std::fs::write(
        third.dir.join("key.pem"),
        generated.signing_key.serialize_pem(),
    )
    .unwrap();
    std::fs::write(third.dir.join("passphrase.txt"), format!("{words}\n")).unwrap();
    third.compose(
        &image,
        &[
            "run",
            "--rm",
            "setup",
            "init",
            "--domain",
            HOST,
            "--tls",
            "own",
            "--cert",
            "cert.pem",
            "--key",
            "key.pem",
            "--port",
            &free_port().to_string(),
            "--restore-passphrase-file",
            "passphrase.txt",
        ],
    );
    let backups = format!("{}:/from:ro", new.dir.join("backups").display());
    let restored = third.compose(
        &image,
        &[
            "run", "--rm", "--volume", &backups, "scribant", "restore", "--from", "/from",
            "--name", &backup,
        ],
    );
    assert!(restored.contains(&backup), "{restored}");

    // The files the move wrote as root go with the scratch directory.
    drop((old, new, third));
    let _ = Command::new("sudo")
        .args(["--non-interactive", "rm", "-rf", "--"])
        .arg(scratch.path())
        .output();
}

/// The demo servers' package, with two places at free ports, and a certificate of the test's.
struct Demos {
    install: Install,
    desk: u16,
    root: Vec<u8>,
}

/// The site the demos' desk takes requests from.
const SITE: &str = "http://site.test";

impl Demos {
    fn new(dir: &Path) -> Self {
        let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../deploy/demo");
        let compose = std::fs::read_to_string(from.join("compose.yaml")).unwrap();
        let install = Install::of(dir, "demo", &compose, "SCRIBANT".into(), "unused".into());
        // Three ports side by side: one for each place, and the desk's.
        let first = std::iter::repeat_with(free_port)
            .find(|p| {
                *p < 65000
                    && (1..=2).all(|n| std::net::TcpListener::bind(("127.0.0.1", p + n)).is_ok())
            })
            .unwrap();
        let desk = first + 2;
        let settings = std::fs::read_to_string(from.join("demo.toml")).unwrap();
        let (head, tail) = settings.split_once("[tls]").unwrap();
        let limits = tail.split_once("[limits]").unwrap().1;
        let mut settings = format!(
            "{head}[tls]\nmode = \"builtin\"\ncert = \"/tls/cert.pem\"\nkey = \"/tls/key.pem\"\n[limits]{limits}"
        );
        for (was, now) in [
            ("https://scribant.app", SITE.to_owned()),
            ("host = \"demo.scribant.app\"", format!("host = \"{HOST}\"")),
            ("first_port = 9001", format!("first_port = {first}")),
            ("places = 10", "places = 2".to_owned()),
            ("reserved = 2", "reserved = 0".to_owned()),
        ] {
            assert_eq!(settings.matches(was).count(), 1, "{was} in demo.toml");
            settings = settings.replace(was, &now);
        }
        let generated = rcgen::generate_simple_self_signed(vec![HOST.to_owned()]).unwrap();
        for folder in ["secrets", "tls"] {
            std::fs::create_dir(install.dir.join(folder)).unwrap();
        }
        for (file, contents) in [
            ("demo.toml", settings),
            (
                "secrets/postgres_password",
                "a-password-for-the-test".into(),
            ),
            ("secrets/review_key", "a-review-key-for-the-test".into()),
            ("tls/cert.pem", generated.cert.pem()),
            ("tls/key.pem", generated.signing_key.serialize_pem()),
            (
                "compose.override.yaml",
                format!(
                    "services:\n  desk:\n    ports: !override\n      - \"127.0.0.1:{desk}:8080\"\n      - \"127.0.0.1:{first}-{last}:{first}-{last}\"\n    volumes:\n      - ./tls:/tls:ro\n",
                    last = first + 1
                ),
            ),
        ] {
            std::fs::write(install.dir.join(file), contents).unwrap();
        }
        Self {
            install,
            desk,
            root: generated.cert.der().to_vec(),
        }
    }

    /// Asks the desk as the Try page does; none while it does not answer.
    async fn ask(&self, method: &str, token: Option<&str>) -> Option<serde_json::Value> {
        use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
        let mut stream = tokio::net::TcpStream::connect(("127.0.0.1", self.desk))
            .await
            .ok()?;
        let token = token.map_or_else(String::new, |t| format!("Authorization: Bearer {t}\r\n"));
        let request = format!(
            "{method} /try/demo HTTP/1.1\r\nHost: site.test\r\nOrigin: {SITE}\r\n{token}Connection: close\r\nContent-Length: 0\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).await.ok()?;
        let mut answer = String::new();
        stream.read_to_string(&mut answer).await.ok()?;
        serde_json::from_str(answer.split_once("\r\n\r\n")?.1).ok()
    }

    /// A demo, as soon as there is one to have.
    async fn start(&self) -> (scribant_model::EnrolmentLink, String, String) {
        let deadline = tokio::time::Instant::now() + Duration::from_mins(8);
        let given = loop {
            if let Some(answer) = self.ask("POST", None).await
                && answer["demo"].is_object()
            {
                break answer;
            }
            assert!(tokio::time::Instant::now() < deadline, "no demo was ready");
            tokio::time::sleep(Duration::from_secs(3)).await;
        };
        let text = |v: &serde_json::Value| v.as_str().unwrap().to_owned();
        let link = scribant_model::EnrolmentLink::parse(&text(&given["demo"]["link"])).unwrap();
        (link, text(&given["demo"]["endsAt"]), text(&given["token"]))
    }

    /// Joins the demo `link` leads to, as the app does.
    async fn join(&self, device: &Device, link: &scribant_model::EnrolmentLink) -> Account {
        let port = link.address().rsplit_once(':').unwrap().1.parse().unwrap();
        let view = device
            .client
            .enrol(EnrolRequest {
                address: link.address().to_owned(),
                fingerprint: link.fingerprint_hex(),
                code: link.code().to_string(),
                device_name: "A phone".into(),
                extra_roots: vec![self.root.clone()],
                connect_to: Some(SocketAddr::from(([127, 0, 0, 1], port))),
            })
            .await
            .unwrap();
        let account = device.client.account(&view.id).unwrap();
        settled(&account).await;
        account
    }
}

#[tokio::test(flavor = "multi_thread")]
#[ignore = "needs Docker and the package's images; CI runs it"]
async fn a_visitor_has_a_demo_of_their_own_which_reaches_nothing_and_leaves_nothing() {
    let image = std::env::var("SCRIBANT_PACKAGE_IMAGE").unwrap();
    let dir = std::env::temp_dir().join(format!("scribant-demos-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let demos = Demos::new(&dir);
    demos.install.compose(
        &image,
        &["up", "--detach", "desk", "postgres", "place-1", "place-2"],
    );

    // A visitor joins: the company is there, with work in it, and they own it.
    let (link, ends_at, token) = demos.start().await;
    let device = Device::start(dir.join("visitor"));
    let account = demos.join(&device, &link).await;
    let view = account.view().await.unwrap();
    assert_eq!(view.org_name, "Foundation Inc.");
    assert_eq!(view.user_name, "Ada");
    let told = eventually("the app to know when it ends", || async {
        account.view().await.unwrap().ends_at
    })
    .await;
    let read = |at: &str| {
        time::OffsetDateTime::parse(at, &time::format_description::well_known::Rfc3339).unwrap()
    };
    assert_eq!(read(&told), read(&ends_at));
    let directory = account.directory().await.unwrap().unwrap();
    assert!(directory.my_org_roles.contains(&"owner".to_owned()));
    assert!(directory.people.len() > 5 && directory.navigation.len() > 5);
    account.create_space("Theirs", None, false).await.unwrap();
    settled(&account).await;
    space(&account, "Theirs").await;

    // The place that runs it reaches the desk's network, and nothing past it.
    let port: u16 = link.address().rsplit_once(':').unwrap().1.parse().unwrap();
    let place = (1..=2)
        .map(|n| format!("place-{n}"))
        .find(|place| {
            demos
                .install
                .compose(
                    &image,
                    &["exec", "-T", place, "sh", "-c", "ls /places/*/data"],
                )
                .contains("running")
        })
        .expect("a place that runs a server");
    let reach = |target: &str| {
        let script =
            format!("timeout 5 bash -c 'exec 3<>/dev/tcp/{target}' && echo yes || echo no");
        demos
            .install
            .compose(&image, &["exec", "-T", &place, "sh", "-c", &script])
            .trim()
            .to_owned()
    };
    assert_eq!(reach("postgres/5432"), "yes");
    for outside in ["1.1.1.1/443", "host.docker.internal/80", "172.17.0.1/22"] {
        assert_eq!(reach(outside), "no", "a place reaches {outside}");
    }

    // Ended, nothing answers for it any more.
    let ended = demos.ask("DELETE", Some(&token)).await.unwrap();
    assert_eq!(ended["ended"], true);
    assert_eq!(
        demos.ask("GET", Some(&token)).await.unwrap()["reason"],
        "ended"
    );
    eventually("the visitor's app to be cut off", || async {
        matches!(
            account.view().await.unwrap().connection,
            ConnectionView::Offline { .. }
        )
        .then_some(())
    })
    .await;

    // The place is given out again with another company in it. The other place goes first.
    let next = loop {
        let (next, _, _) = demos.start().await;
        if next.address() == link.address() {
            break next;
        }
    };
    assert_eq!(next.address().rsplit_once(':').unwrap().1, port.to_string());
    assert_ne!(next.fingerprint_hex(), link.fingerprint_hex());
    let device = Device::start(dir.join("next"));
    let account = demos.join(&device, &next).await;
    let names: Vec<String> = named_spaces(&account)
        .await
        .unwrap()
        .into_iter()
        .map(|(_, name)| name)
        .collect();
    assert!(
        !names.is_empty() && !names.contains(&"Theirs".to_owned()),
        "{names:?}"
    );
    drop(demos);
    // What the containers wrote is theirs: it is left for the runner's own cleaning.
    let _ = std::fs::remove_dir_all(&dir);
}
