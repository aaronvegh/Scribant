//! `scribant init`: the first step of a Compose install (spec 6.9, decision 0040).
//!
//! It runs once, as root, in the image's `setup` service, which mounts the install directory
//! (where `compose.yaml` is) at `/install`, and the data volume. It writes:
//!
//! - `config/server.toml`, the server's settings, with paths as the containers see them;
//! - `secrets/`, each file readable only by the one that reads it: the master key's
//!   passphrase and any S3 secret by the server's user, PostgreSQL's password by PostgreSQL's;
//! - `compose.override.yaml`: this install's ports, and `SeaweedFS` if it keeps files;
//! - `backups/`, for `scribant backup --to /backups`;
//! - the master key, in the data volume, unless the install is for a restore.
//!
//! It never replaces anything. It prints the passphrase once: keep it apart from backups.

use std::fmt::Write as _;
use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use anyhow::{Context as _, bail, ensure};
use scribant_server::Config;
use scribant_server::secrets::{MasterKey, Passphrase, random_secret};

/// The server's user in the image.
pub(crate) const SCRIBANT_UID: u32 = 10001;
/// PostgreSQL's user in its Debian image.
pub(crate) const POSTGRES_UID: u32 = 999;

/// Where the containers see things.
const DATA: &str = "/var/lib/scribant";
const CONFIG: &str = "/etc/scribant";
const SECRETS: &str = "/run/secrets";

/// The bundled `SeaweedFS`'s image, the same the tests run against (decision 0038).
const SEAWEEDFS_IMAGE: &str = "chrislusf/seaweedfs:4.53";

/// How the server gets its certificate. The ACME choices take the challenges' own names, as
/// the server's configuration does; the names without the hyphen are kept too.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum TlsChoice {
    /// From Let's Encrypt, proved on the server's own port 443.
    #[value(name = "tls-alpn-01", alias = "tls-alpn01")]
    TlsAlpn01,
    /// From Let's Encrypt, proved on port 80, which may be another web server's that forwards
    /// `/.well-known/acme-challenge/`.
    #[value(name = "http-01", alias = "http01")]
    Http01,
    /// The team's own certificate and key.
    Own,
}

/// Where file content is kept.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub(crate) enum StorageChoice {
    /// In the data volume.
    Volume,
    /// In a `SeaweedFS` that the package runs.
    Seaweedfs,
    /// In an S3 bucket of the team's own.
    S3,
}

/// What `scribant init` is told.
#[derive(Debug, clap::Args)]
#[allow(clippy::struct_excessive_bools, reason = "a command line's switches")]
pub(crate) struct Init {
    /// The install directory, where compose.yaml is.
    #[arg(long, default_value = "/install")]
    pub(crate) dir: PathBuf,
    /// The org address clients reach, such as scribant.example.org.
    #[arg(long)]
    pub(crate) domain: String,
    /// How TLS certificates are got.
    #[arg(long, value_enum, default_value_t = TlsChoice::TlsAlpn01)]
    pub(crate) tls: TlsChoice,
    /// An email address the certificate authority may write to.
    #[arg(long)]
    pub(crate) contact: Vec<String>,
    /// The host port clients connect to. TLS-ALPN-01 needs 443.
    #[arg(long, default_value_t = 443)]
    pub(crate) port: u16,
    /// For http-01: where on the host the challenge server listens. Port 80 of the domain
    /// must reach it.
    #[arg(long, default_value = "0.0.0.0:80")]
    pub(crate) http_bind: SocketAddr,
    /// For `--tls own`: the certificate chain, a PEM file in the install directory.
    #[arg(long)]
    pub(crate) cert: Option<PathBuf>,
    /// For `--tls own`: its private key, a PEM file in the install directory.
    #[arg(long)]
    pub(crate) key: Option<PathBuf>,
    /// Where file content is kept.
    #[arg(long, value_enum, default_value_t = StorageChoice::Volume)]
    pub(crate) storage: StorageChoice,
    /// For `--storage s3`: the bucket, which must exist.
    #[arg(long)]
    pub(crate) s3_bucket: Option<String>,
    /// For `--storage s3`: its region.
    #[arg(long, default_value = "us-east-1")]
    pub(crate) s3_region: String,
    /// For `--storage s3`: the service's URL, for services other than AWS.
    #[arg(long)]
    pub(crate) s3_endpoint: Option<String>,
    /// For `--storage s3`: the access key's id.
    #[arg(long)]
    pub(crate) s3_access_key_id: Option<String>,
    /// For `--storage s3`: a file in the install directory holding the secret access key.
    #[arg(long)]
    pub(crate) s3_secret_file: Option<PathBuf>,
    /// For an install that will restore a backup: the file, in the install directory, holding
    /// the backup's passphrase. No master key is made; the restore brings it.
    #[arg(long)]
    pub(crate) restore_passphrase_file: Option<PathBuf>,
    /// Where the data volume is, as this command sees it.
    #[arg(long, default_value = DATA, hide = true)]
    pub(crate) data_dir: PathBuf,
    /// Leave files owned by whoever runs this, for tests.
    #[arg(long, hide = true)]
    pub(crate) keep_owners: bool,
    /// The passphrase the installer made and showed (`scribant install`). No master key is made
    /// here: the server makes it, locked with this, the first time it starts.
    #[arg(skip)]
    pub(crate) passphrase: Option<String>,
}

/// What `init` made, for its report.
#[derive(Debug)]
pub(crate) struct Made {
    /// The master key's passphrase, to be kept apart from backups.
    pub(crate) passphrase: String,
    /// Whether a master key was made.
    pub(crate) made_key: bool,
}

impl Init {
    fn owner(&self, uid: u32) -> Option<u32> {
        (!self.keep_owners).then_some(uid)
    }

    /// A path the operator gave, inside the install directory.
    fn given(&self, path: &Path) -> anyhow::Result<PathBuf> {
        ensure!(
            path.is_relative()
                && path
                    .components()
                    .all(|c| matches!(c, std::path::Component::Normal(_))),
            "{} must be a file in the install directory, named relative to it",
            path.display()
        );
        Ok(self.dir.join(path))
    }
}

fn quoted(text: &str) -> String {
    toml::Value::String(text.to_owned()).to_string()
}

fn list(items: &[String]) -> String {
    let quoted: Vec<String> = items.iter().map(|i| quoted(i)).collect();
    format!("[{}]", quoted.join(", "))
}

/// Why an org address would not do as the settings' domain, if it would not: the server's own
/// parser decides, as it does for the whole of the settings.
pub(crate) fn domain_refused(domain: &str) -> Option<String> {
    let text = format!(
        "listen = \"0.0.0.0:8443\"\ndatabase_url = \"postgres://scribant:x@postgres:5432/scribant\"\n\
         master_key_file = \"{DATA}/master.key\"\nmaster_key_passphrase_file = \"{SECRETS}/master_key_passphrase\"\n\
         search_dir = \"{DATA}/search\"\nfiles_dir = \"{DATA}/files\"\n\n[tls]\nmode = \"acme\"\ndomains = {}\nstate_dir = \"{DATA}/acme\"\n",
        list(&[domain.to_owned()])
    );
    Config::parse(&text, Vec::<(String, String)>::new())
        .err()
        .map(|e| e.to_string())
}

/// The server's settings as text, with the database password `db_password`.
fn server_toml(init: &Init, db_password: &str) -> anyhow::Result<String> {
    let mut text = format!(
        "# Written by `scribant init` (decision 0040). The settings are in the README.\n\
         listen = \"0.0.0.0:8443\"\n\
         database_url = {}\n\
         master_key_file = \"{DATA}/master.key\"\n\
         master_key_passphrase_file = \"{SECRETS}/master_key_passphrase\"\n\
         search_dir = \"{DATA}/search\"\n",
        quoted(&format!(
            "postgres://scribant:{db_password}@postgres:5432/scribant"
        ))
    );
    match init.storage {
        StorageChoice::Volume => writeln!(text, "files_dir = \"{DATA}/files\"")?,
        StorageChoice::Seaweedfs => write!(
            text,
            "\n[files_s3]\nbucket = \"scribant\"\nendpoint = \"http://seaweedfs:8333\"\naccess_key_id = \"scribant\"\nsecret_access_key_file = \"{SECRETS}/s3_secret_access_key\"\n"
        )?,
        StorageChoice::S3 => {
            let bucket = init
                .s3_bucket
                .as_deref()
                .context("--storage s3 needs --s3-bucket")?;
            write!(
                text,
                "\n[files_s3]\nbucket = {}\nregion = {}\n",
                quoted(bucket),
                quoted(&init.s3_region)
            )?;
            if let Some(endpoint) = &init.s3_endpoint {
                writeln!(text, "endpoint = {}", quoted(endpoint))?;
            }
            match (&init.s3_access_key_id, &init.s3_secret_file) {
                (Some(id), Some(_)) => write!(
                    text,
                    "access_key_id = {}\nsecret_access_key_file = \"{SECRETS}/s3_secret_access_key\"\n",
                    quoted(id)
                )?,
                (None, None) => {}
                _ => bail!("give --s3-access-key-id and --s3-secret-file together"),
            }
        }
    }
    text.push_str("\n[tls]\n");
    match init.tls {
        TlsChoice::TlsAlpn01 | TlsChoice::Http01 => {
            write!(
                text,
                "mode = \"acme\"\ndomains = {}\nstate_dir = \"{DATA}/acme\"\n",
                list(std::slice::from_ref(&init.domain))
            )?;
            if !init.contact.is_empty() {
                writeln!(text, "contact = {}", list(&init.contact))?;
            }
            if init.tls == TlsChoice::Http01 {
                text.push_str("challenge = \"http-01\"\nhttp_listen = \"0.0.0.0:8080\"\n");
            }
        }
        TlsChoice::Own => write!(
            text,
            "mode = \"builtin\"\ncert = \"{CONFIG}/tls/cert.pem\"\nkey = \"{CONFIG}/tls/key.pem\"\n"
        )?,
    }
    // The server's own parser has the last word.
    Config::parse(&text, Vec::<(String, String)>::new())
        .map_err(|e| anyhow::anyhow!("the settings would not be valid: {e}"))?;
    Ok(text)
}

/// This install's ports, and the services and secrets its choices add.
fn override_yaml(init: &Init) -> anyhow::Result<String> {
    let mut ports = vec![format!("\"{}:8443\"", init.port)];
    if init.tls == TlsChoice::Http01 {
        ports.push(format!("\"{}:8080\"", init.http_bind));
    }
    let mut text = String::from(
        "# Written by `scribant init`: this install's ports and services (decision 0040).\n\
         services:\n  scribant:\n    ports:\n",
    );
    for port in &ports {
        writeln!(text, "      - {port}")?;
    }
    let s3_secret = init.storage == StorageChoice::Seaweedfs
        || (init.storage == StorageChoice::S3 && init.s3_secret_file.is_some());
    if s3_secret {
        text.push_str("    secrets:\n      - s3_secret_access_key\n");
    }
    if init.storage == StorageChoice::Seaweedfs {
        write!(
            text,
            "    depends_on:\n      seaweedfs-bucket:\n        condition: service_completed_successfully\n\
             \x20 seaweedfs:\n    image: {SEAWEEDFS_IMAGE}\n    restart: unless-stopped\n\
             \x20   command: [\"server\", \"-dir=/data\", \"-s3\", \"-s3.port=8333\", \"-s3.config=/etc/seaweedfs/s3.json\"]\n\
             \x20   volumes:\n      - seaweedfs-data:/data\n      - ./config/seaweedfs:/etc/seaweedfs:ro\n\
             \x20 seaweedfs-bucket:\n    image: {SEAWEEDFS_IMAGE}\n    depends_on: [seaweedfs]\n    restart: \"no\"\n\
             \x20   entrypoint: [\"sh\", \"-c\"]\n\
             \x20   command:\n      - |\n\
             \x20       until echo 's3.bucket.list' | weed shell -master=seaweedfs:9333 > /tmp/buckets 2>&1 && ! grep -q 'error\\|refused' /tmp/buckets; do sleep 1; done\n\
             \x20       grep -qw scribant /tmp/buckets || echo 's3.bucket.create -name scribant' | weed shell -master=seaweedfs:9333\n\
             volumes:\n  seaweedfs-data:\n"
        )?;
    }
    if s3_secret {
        text.push_str(
            "secrets:\n  s3_secret_access_key:\n    file: ./secrets/s3_secret_access_key\n",
        );
    }
    Ok(text)
}

/// Writes a new file, with `mode`, owned by `owner` when given. Never replaces one.
pub(crate) fn write_new(
    path: &Path,
    bytes: &[u8],
    mode: u32,
    owner: Option<u32>,
) -> anyhow::Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, mode);
    let mut file = options
        .open(path)
        .with_context(|| format!("writing {}", path.display()))?;
    file.write_all(bytes)?;
    file.sync_all()?;
    set_owner(path, owner)
}

fn make_dir(path: &Path, mode: u32, owner: Option<u32>) -> anyhow::Result<()> {
    let mut builder = std::fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, mode);
    builder
        .create(path)
        .with_context(|| format!("making {}", path.display()))?;
    set_owner(path, owner)
}

/// Gives a file of the install to whoever owns the install's directory: the files that are
/// theirs to read, copy and change, as `compose.yaml` and `.env` are (decisions 0188, 0189).
/// The installer and the upgrade run as root in a container, and what root writes into a
/// directory mounted from a Linux machine is root's there.
///
/// # Errors
/// If the directory or the file cannot be read, or the file cannot be given.
pub(crate) fn give_to_owner_of(dir: &Path, path: &Path) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let owner = std::fs::metadata(dir).with_context(|| format!("reading {}", dir.display()))?;
        let file =
            std::fs::metadata(path).with_context(|| format!("reading {}", path.display()))?;
        if (file.uid(), file.gid()) != (owner.uid(), owner.gid()) {
            std::os::unix::fs::chown(path, Some(owner.uid()), Some(owner.gid()))
                .with_context(|| format!("giving {} to its directory's owner", path.display()))?;
        }
    }
    #[cfg(not(unix))]
    let _ = (dir, path);
    Ok(())
}

pub(crate) fn set_owner(path: &Path, owner: Option<u32>) -> anyhow::Result<()> {
    #[cfg(unix)]
    if let Some(uid) = owner {
        std::os::unix::fs::chown(path, Some(uid), Some(uid))
            .with_context(|| format!("giving {} to user {uid}", path.display()))?;
    }
    #[cfg(not(unix))]
    let _ = (path, owner);
    Ok(())
}

/// Everything an install writes, made and checked before any of it is.
struct Plan {
    settings: String,
    ports: String,
    passphrase: String,
    postgres_password: String,
    s3_secret: Option<String>,
    seaweedfs: Option<String>,
    tls: Option<(Vec<u8>, Vec<u8>)>,
}

/// Reads a file the operator named in the install directory.
fn read_given(init: &Init, path: &Path) -> anyhow::Result<Vec<u8>> {
    std::fs::read(init.given(path)?).with_context(|| format!("reading {}", path.display()))
}

fn text_of(bytes: Vec<u8>, path: &Path) -> anyhow::Result<String> {
    let text = String::from_utf8(bytes)
        .map_err(|_| anyhow::anyhow!("{} is not UTF-8 text", path.display()))?;
    Ok(text
        .strip_suffix("\r\n")
        .or_else(|| text.strip_suffix('\n'))
        .unwrap_or(&text)
        .to_owned())
}

fn plan(init: &Init) -> anyhow::Result<Plan> {
    for taken in [
        init.dir.join("config/server.toml"),
        init.dir.join("secrets/master_key_passphrase"),
        init.dir.join("compose.override.yaml"),
    ] {
        ensure!(
            !taken.exists(),
            "{} exists: this directory holds an install already, and init never replaces one",
            taken.display()
        );
    }
    let tls = match (init.tls, &init.cert, &init.key) {
        (TlsChoice::Own, Some(cert), Some(key)) => {
            let (cert_pem, key_pem) = (read_given(init, cert)?, read_given(init, key)?);
            // Refused now, with what to do, rather than when the server starts.
            scribant_server::own_tls::read(&cert_pem, &key_pem).with_context(|| {
                format!("--cert {} and --key {}", cert.display(), key.display())
            })?;
            Some((cert_pem, key_pem))
        }
        (TlsChoice::Own, _, _) => bail!("--tls own needs --cert and --key"),
        (_, None, None) => None,
        _ => bail!("--cert and --key are only for --tls own"),
    };
    if init.tls == TlsChoice::TlsAlpn01 && init.port != 443 {
        bail!("TLS-ALPN-01 is proved on port 443; use --tls http-01 on another port");
    }
    let passphrase = if let Some(file) = &init.restore_passphrase_file {
        let text = text_of(read_given(init, file)?, file)?;
        Passphrase::new(text.clone())?;
        text
    } else if let Some(given) = &init.passphrase {
        Passphrase::new(given.clone())?;
        given.clone()
    } else {
        let key_file = init.data_dir.join("master.key");
        ensure!(
            !key_file.exists(),
            "{} exists: the data volume holds a master key already",
            key_file.display()
        );
        random_secret()?
    };
    let s3_secret = match (init.storage, &init.s3_secret_file) {
        (StorageChoice::Seaweedfs, None) => Some(random_secret()?),
        (StorageChoice::S3, Some(file)) => Some(text_of(read_given(init, file)?, file)?),
        (StorageChoice::S3 | StorageChoice::Volume, None) => None,
        (_, Some(_)) => bail!("--s3-secret-file is only for --storage s3"),
    };
    let seaweedfs = if let (StorageChoice::Seaweedfs, Some(secret)) = (init.storage, &s3_secret) {
        Some(
            serde_json::json!({
                "identities": [{
                    "name": "scribant",
                    "credentials": [{ "accessKey": "scribant", "secretKey": secret }],
                    "actions": ["Admin", "Read", "Write", "List", "Tagging"]
                }]
            })
            .to_string(),
        )
    } else {
        None
    };
    Ok(Plan {
        settings: server_toml(init, &random_secret()?)?,
        ports: override_yaml(init)?,
        passphrase,
        postgres_password: random_secret()?,
        s3_secret,
        seaweedfs,
        tls,
    })
}

/// Writes the install. See the module's documentation.
///
/// # Errors
/// If the choices do not fit together, the install directory already holds one, or a file
/// cannot be read or written. Every check is made before anything is written.
pub(crate) fn init(init: &Init) -> anyhow::Result<Made> {
    let plan = plan(init)?;
    let (config_dir, secrets_dir) = (init.dir.join("config"), init.dir.join("secrets"));
    let scribant = init.owner(SCRIBANT_UID);
    make_dir(&config_dir, 0o755, None)?;
    // Compose checks that secret files exist as the operator, so the directory can be listed;
    // each file is readable by its reader alone.
    make_dir(&secrets_dir, 0o755, None)?;
    make_dir(&init.dir.join("backups"), 0o700, scribant)?;
    write_new(
        &config_dir.join("server.toml"),
        plan.settings.as_bytes(),
        0o640,
        scribant,
    )?;
    write_new(
        &secrets_dir.join("master_key_passphrase"),
        format!("{}\n", plan.passphrase).as_bytes(),
        0o600,
        scribant,
    )?;
    write_new(
        &secrets_dir.join("postgres_password"),
        format!("{}\n", plan.postgres_password).as_bytes(),
        0o600,
        init.owner(POSTGRES_UID),
    )?;
    if let Some(secret) = &plan.s3_secret {
        write_new(
            &secrets_dir.join("s3_secret_access_key"),
            format!("{secret}\n").as_bytes(),
            0o600,
            scribant,
        )?;
    }
    if let Some(identities) = &plan.seaweedfs {
        make_dir(&config_dir.join("seaweedfs"), 0o700, None)?;
        write_new(
            &config_dir.join("seaweedfs/s3.json"),
            identities.as_bytes(),
            0o600,
            None,
        )?;
    }
    if let Some((cert, key)) = &plan.tls {
        make_dir(&config_dir.join("tls"), 0o755, None)?;
        write_new(&config_dir.join("tls/cert.pem"), cert, 0o644, None)?;
        write_new(&config_dir.join("tls/key.pem"), key, 0o600, scribant)?;
    }
    write_new(
        &init.dir.join("compose.override.yaml"),
        plan.ports.as_bytes(),
        0o644,
        None,
    )?;
    let made_key = init.restore_passphrase_file.is_none() && init.passphrase.is_none();
    if made_key {
        let key_file = init.data_dir.join("master.key");
        make_dir(&init.data_dir, 0o700, scribant)?;
        MasterKey::create(&key_file, &Passphrase::new(plan.passphrase.clone())?)?;
        set_owner(&key_file, scribant)?;
    }
    Ok(Made {
        passphrase: plan.passphrase,
        made_key,
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use super::*;

    #[test]
    fn tls_choices_take_the_challenges_names() {
        use clap::ValueEnum as _;
        for (name, choice) in [
            ("tls-alpn-01", TlsChoice::TlsAlpn01),
            ("tls-alpn01", TlsChoice::TlsAlpn01),
            ("http-01", TlsChoice::Http01),
            ("http01", TlsChoice::Http01),
            ("own", TlsChoice::Own),
        ] {
            assert_eq!(TlsChoice::from_str(name, false), Ok(choice), "{name}");
        }
        assert_eq!(
            TlsChoice::Http01.to_possible_value().unwrap().get_name(),
            "http-01"
        );
    }

    fn choices(dir: &Path) -> Init {
        Init {
            dir: dir.to_owned(),
            domain: "scribant.example.org".into(),
            tls: TlsChoice::TlsAlpn01,
            contact: vec!["ops@example.org".into()],
            port: 443,
            http_bind: "0.0.0.0:80".parse().unwrap(),
            cert: None,
            key: None,
            storage: StorageChoice::Volume,
            s3_bucket: None,
            s3_region: "us-east-1".into(),
            s3_endpoint: None,
            s3_access_key_id: None,
            s3_secret_file: None,
            restore_passphrase_file: None,
            data_dir: dir.join("data"),
            keep_owners: true,
            passphrase: None,
        }
    }

    fn mode(path: &Path) -> u32 {
        use std::os::unix::fs::PermissionsExt as _;
        std::fs::metadata(path).unwrap().permissions().mode() & 0o777
    }

    #[test]
    fn an_install_is_written_once_with_private_secrets() {
        let dir = tempfile::tempdir().unwrap();
        let made = init(&choices(dir.path())).unwrap();
        assert!(made.made_key);
        let config = Config::load(&dir.path().join("config/server.toml")).unwrap();
        assert_eq!(
            config.master_key_passphrase_file,
            PathBuf::from("/run/secrets/master_key_passphrase")
        );
        assert!(config.database_url.starts_with("postgres://scribant:"));
        assert_eq!(
            mode(&dir.path().join("secrets/master_key_passphrase")),
            0o600
        );
        assert_eq!(mode(&dir.path().join("secrets/postgres_password")), 0o600);
        assert_eq!(mode(&dir.path().join("config/server.toml")), 0o640);
        assert_eq!(mode(&dir.path().join("backups")), 0o700);
        let passphrase =
            Passphrase::read(&dir.path().join("secrets/master_key_passphrase")).unwrap();
        MasterKey::load(&dir.path().join("data/master.key"), &passphrase).unwrap();
        let ports = std::fs::read_to_string(dir.path().join("compose.override.yaml")).unwrap();
        assert!(ports.contains("\"443:8443\""), "{ports}");
        assert!(!ports.contains("8080"), "{ports}");

        let again = init(&choices(dir.path())).unwrap_err();
        assert!(format!("{again:#}").contains("never replaces"), "{again:#}");
    }

    #[test]
    fn http_01_on_its_own_port_with_seaweedfs() {
        let dir = tempfile::tempdir().unwrap();
        let mut choices = choices(dir.path());
        choices.tls = TlsChoice::Http01;
        choices.port = 8443;
        choices.http_bind = "127.0.0.1:8081".parse().unwrap();
        choices.storage = StorageChoice::Seaweedfs;
        init(&choices).unwrap();
        let config = Config::load(&dir.path().join("config/server.toml")).unwrap();
        let scribant_server::Tls::Acme(acme) = &config.tls else {
            panic!("not acme");
        };
        assert_eq!(acme.challenge, scribant_server::Challenge::Http01);
        assert_eq!(config.files_dir, None);
        assert_eq!(
            config.files_s3.unwrap().endpoint.as_deref(),
            Some("http://seaweedfs:8333")
        );
        let ports = std::fs::read_to_string(dir.path().join("compose.override.yaml")).unwrap();
        for wanted in [
            "\"8443:8443\"",
            "\"127.0.0.1:8081:8080\"",
            "seaweedfs-bucket",
            "s3_secret_access_key",
        ] {
            assert!(ports.contains(wanted), "{wanted} in {ports}");
        }
        let secret =
            std::fs::read_to_string(dir.path().join("secrets/s3_secret_access_key")).unwrap();
        let identities =
            std::fs::read_to_string(dir.path().join("config/seaweedfs/s3.json")).unwrap();
        assert!(identities.contains(secret.trim()));
    }

    #[test]
    fn choices_that_do_not_fit_are_refused_before_anything_is_written() {
        let dir = tempfile::tempdir().unwrap();
        for (adjust, why) in [
            (
                (|c: &mut Init| c.port = 8443) as fn(&mut Init),
                "tls-alpn-01 off port 443",
            ),
            (|c: &mut Init| c.tls = TlsChoice::Own, "own without files"),
            (
                |c: &mut Init| c.cert = Some("cert.pem".into()),
                "a certificate with ACME",
            ),
            (
                |c: &mut Init| c.storage = StorageChoice::S3,
                "s3 without a bucket",
            ),
            (
                |c: &mut Init| c.domain = "not a domain".into(),
                "a bad domain",
            ),
            (
                |c: &mut Init| c.domain = "x\"\nlog = \"trace".into(),
                "a domain that would inject a setting",
            ),
            (
                |c: &mut Init| {
                    c.tls = TlsChoice::Own;
                    c.cert = Some("/etc/shadow".into());
                    c.key = Some("key.pem".into());
                },
                "a file outside the install",
            ),
        ] {
            let mut choices = choices(dir.path());
            adjust(&mut choices);
            assert!(init(&choices).is_err(), "{why}");
            assert!(
                std::fs::read_dir(dir.path()).unwrap().next().is_none(),
                "{why}: something was written"
            );
        }
    }

    #[test]
    fn its_own_certificate_is_checked_before_anything_is_written() {
        let fixtures =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../scribant-server/testdata/own-tls");
        for (key, works) in [("named.key", true), ("spelled-out.key", false)] {
            let dir = tempfile::tempdir().unwrap();
            std::fs::copy(fixtures.join("named.pem"), dir.path().join("cert.pem")).unwrap();
            std::fs::copy(fixtures.join(key), dir.path().join("key.pem")).unwrap();
            let mut choices = choices(dir.path());
            choices.tls = TlsChoice::Own;
            choices.port = 8443;
            choices.cert = Some("cert.pem".into());
            choices.key = Some("key.pem".into());
            let done = init(&choices);
            if works {
                done.unwrap();
                assert!(dir.path().join("config/tls/key.pem").exists());
            } else {
                let why = format!("{:#}", done.unwrap_err());
                assert!(why.contains("--key key.pem"), "{why}");
                assert!(why.contains("openssl ecparam -name prime256v1"), "{why}");
                assert!(
                    !dir.path().join("config").exists(),
                    "{why}: something was written"
                );
            }
        }
    }

    #[test]
    fn an_install_for_a_restore_takes_the_backups_passphrase_and_makes_no_key() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("old-passphrase"),
            "the old install's passphrase\n",
        )
        .unwrap();
        let mut choices = choices(dir.path());
        choices.restore_passphrase_file = Some("old-passphrase".into());
        let made = init(&choices).unwrap();
        assert!(!made.made_key);
        assert!(!dir.path().join("data/master.key").exists());
        assert_eq!(
            std::fs::read_to_string(dir.path().join("secrets/master_key_passphrase")).unwrap(),
            "the old install's passphrase\n"
        );
    }
}
