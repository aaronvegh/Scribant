//! `scribant` sets up an org whose first Owner can enrol with the code it prints (spec 5.3,
//! 6.9, decision 0011). Runs the real binary against a real PostgreSQL in Docker (CLAUDE.md).

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

use std::path::Path;
use std::process::Command;

use scribant_model::{EnrolmentCode, KeyKind, Platform, PrincipalId, PublicKey};
use scribant_store::{NewEnrolment, Store};
use sqlx::{Connection as _, PgConnection};
use testcontainers::ImageExt;
use testcontainers::runners::AsyncRunner;
use testcontainers_modules::postgres::Postgres;

fn scribant(args: &[&str]) -> (bool, String, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_scribant"))
        .args(args)
        .env_remove("SCRIBANT_DATABASE_URL")
        .env_remove("SCRIBANT_ADMIN_DATABASE_URL")
        .output()
        .unwrap();
    (
        output.status.success(),
        String::from_utf8(output.stdout).unwrap(),
        String::from_utf8(output.stderr).unwrap(),
    )
}

/// The value of `key: value` in `out`.
fn field<'a>(out: &'a str, key: &str) -> &'a str {
    out.lines()
        .find_map(|l| l.strip_prefix(&format!("{key}: ")))
        .unwrap_or_else(|| panic!("no {key} in:\n{out}"))
}

fn some_key() -> PublicKey {
    // The P-256 base point: a valid public key.
    let hex = "046b17d1f2e12c4247f8bce6e563a440f277037d812deb33a0f4a13945d898c2964fe342e2fe1a7f9b8ee7eb4a7c0f9e162bce33576b315ececbb6406837bf51f5";
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    PublicKey::from_sec1(&bytes).unwrap()
}

fn write_config(dir: &Path, url: &str) -> String {
    let path = dir.join("server.toml");
    std::fs::write(
        &path,
        format!(
            "database_url = {url:?}\nmaster_key_file = \"{}\"\nmaster_key_passphrase_file = \"{}\"\nfiles_dir = \"{}\"\nsearch_dir = \"{}\"\n[tls]\nmode = \"proxy\"\n",
            dir.join("master.key").display(),
            dir.join("passphrase").display(),
            dir.join("files").display(),
            dir.join("search").display()
        ),
    )
    .unwrap();
    path.to_str().unwrap().to_owned()
}

#[tokio::test]
async fn setup_creates_an_org_whose_owner_can_enrol() {
    let container = Postgres::default()
        .with_tag("18-alpine")
        .start()
        .await
        .expect("starting PostgreSQL in Docker");
    let host = container.get_host().await.unwrap();
    let port = container.get_host_port_ipv4(5432).await.unwrap();
    let base = format!("postgres://postgres:postgres@{host}:{port}");
    let mut admin = PgConnection::connect(&format!("{base}/postgres"))
        .await
        .unwrap();
    for sql in [
        "CREATE ROLE scribant LOGIN PASSWORD 'scribant'",
        "CREATE DATABASE scribant OWNER scribant",
    ] {
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    // Without the audit schema, the server refuses to start; the CLI installs it.
    assert!(!scribant(&["install-audit", "--role", "scribant"]).0);
    let output = Command::new(env!("CARGO_BIN_EXE_scribant"))
        .args(["install-audit", "--role", "scribant"])
        .env("SCRIBANT_ADMIN_DATABASE_URL", format!("{base}/scribant"))
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let url = format!("postgres://scribant:scribant@{host}:{port}/scribant");

    let dir = std::env::temp_dir().join(format!("scribant-cli-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let config = write_config(&dir, &url);
    let key_file = dir.join("master.key");
    let key_file = key_file.to_str().unwrap();

    // The passphrase lives in a file of its own, which only its owner may read.
    let secret = |name: &str, text: &str| {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o600))
            .unwrap();
        path.to_str().unwrap().to_owned()
    };
    let short = secret("short", "too short");
    let first = secret("first", "the first passphrase, long enough");
    let passphrase = secret("passphrase", "the passphrase the server reads");
    let (ok, _, err) = scribant(&[
        "master-key",
        "create",
        key_file,
        "--passphrase-file",
        &short,
    ]);
    assert!(!ok, "a short passphrase");
    assert!(err.contains("16 characters"), "{err}");
    let (ok, _, err) = scribant(&[
        "master-key",
        "create",
        key_file,
        "--passphrase-file",
        &first,
    ]);
    assert!(ok, "{err}");
    let (ok, _, err) = scribant(&[
        "master-key",
        "create",
        key_file,
        "--passphrase-file",
        &first,
    ]);
    assert!(!ok, "replaced the master key");
    assert!(err.contains("master.key"), "{err}");
    // Locked with another passphrase; the old one no longer opens it.
    let (ok, _, err) = scribant(&[
        "master-key",
        "change-passphrase",
        key_file,
        "--passphrase-file",
        &first,
        "--new-passphrase-file",
        &passphrase,
    ]);
    assert!(ok, "{err}");
    let (ok, _, err) = scribant(&[
        "master-key",
        "change-passphrase",
        key_file,
        "--passphrase-file",
        &first,
        "--new-passphrase-file",
        &passphrase,
    ]);
    assert!(!ok);
    assert!(err.contains("passphrase is wrong"), "{err}");

    let (ok, out, err) = scribant(&[
        "setup",
        "--config",
        &config,
        "--host",
        "Acme.Example",
        "--org-name",
        "Acme",
        "--owner-name",
        "Ada",
    ]);
    assert!(ok, "{err}");
    assert_eq!(field(&out, "host"), "acme.example");
    let owner: PrincipalId = field(&out, "owner").parse().unwrap();
    let code = EnrolmentCode::parse(field(&out, "enrolment code")).unwrap();
    assert_eq!(field(&out, "signing key fingerprint").len(), 79);

    // The host name is taken now.
    let (ok, _, _) = scribant(&[
        "setup",
        "--config",
        &config,
        "--host",
        "acme.example",
        "--org-name",
        "Other",
        "--owner-name",
        "Olu",
    ]);
    assert!(!ok);

    // The org exists, its key is the one printed, and Ada enrols with the code.
    let store = Store::connect(&url).await.unwrap();
    let public = store.public_org("acme.example").await.unwrap().unwrap();
    assert_eq!(public.name, "Acme");
    let fingerprint = public.signing_key.fingerprint_hex();
    assert_eq!(
        field(&out, "signing key fingerprint").replace(' ', ""),
        fingerprint
    );
    let laptop = || NewEnrolment {
        name: "Ada's Mac".into(),
        platform: Platform::MacOs,
        key_kind: KeyKind::Hardware,
        public_key: some_key(),
    };
    let device = store
        .enrol(public.org, &code.hash(), laptop())
        .await
        .unwrap();
    assert_eq!(device.user, owner);

    // Should Ada lose that device, the host issues her a new code; the old one is spent.
    let (ok, out, err) = scribant(&[
        "owner-code",
        "--config",
        &config,
        "--host",
        "acme.example",
        "--owner",
        &owner.to_string(),
    ]);
    assert!(ok, "{err}");
    let again = EnrolmentCode::parse(field(&out, "enrolment code")).unwrap();
    assert_ne!(again, code);
    let ctx = scribant_store::PermissionContext::new(public.org, owner);
    store.revoke_device(&ctx, device.id).await.unwrap();
    let mut second = laptop();
    second.public_key = PublicKey::from_sec1(
        &[
            &[4u8][..],
            // 2G, another valid point.
            &[
                0x7c, 0xf2, 0x7b, 0x18, 0x8d, 0x03, 0x4f, 0x7e, 0x8a, 0x52, 0x38, 0x03, 0x04, 0xb5,
                0x1a, 0xc3, 0xc0, 0x89, 0x69, 0xe2, 0x77, 0xf2, 0x1b, 0x35, 0xa6, 0x0b, 0x48, 0xfc,
                0x47, 0x66, 0x99, 0x78, 0x07, 0x77, 0x55, 0x10, 0xdb, 0x8e, 0xd0, 0x40, 0x29, 0x3d,
                0x9a, 0xc6, 0x9f, 0x74, 0x30, 0xdb, 0xba, 0x7d, 0xad, 0xe6, 0x3c, 0xe9, 0x82, 0x29,
                0x9e, 0x04, 0xb7, 0x9d, 0x22, 0x78, 0x73, 0xd1,
            ][..],
        ]
        .concat(),
    )
    .unwrap();
    assert!(store.enrol(public.org, &again.hash(), second).await.is_ok());

    // Only an Owner gets one.
    let (ok, _, _) = scribant(&[
        "owner-code",
        "--config",
        &config,
        "--host",
        "acme.example",
        "--owner",
        &PrincipalId::generate().to_string(),
    ]);
    assert!(!ok);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The first start of an install that `scribant install` wrote (decision 0188). The key is made
/// the first time, only in such an install and only while the database holds no org.
/// `setup --first` then creates the org the installer was told of, and ends on the first
/// Owner's link, which enrols them. Its key gone, an install that holds an org is refused.
#[tokio::test]
async fn the_first_start_of_a_new_install_makes_its_key_and_then_its_org() {
    let container = Postgres::default()
        .with_tag("18-alpine")
        .start()
        .await
        .expect("starting PostgreSQL in Docker");
    let host = container.get_host().await.unwrap();
    let port = container.get_host_port_ipv4(5432).await.unwrap();
    let base = format!("postgres://postgres:postgres@{host}:{port}");
    let mut admin = PgConnection::connect(&format!("{base}/postgres"))
        .await
        .unwrap();
    for sql in [
        "CREATE ROLE scribant LOGIN PASSWORD 'scribant'",
        "CREATE DATABASE scribant OWNER scribant",
    ] {
        sqlx::raw_sql(sql).execute(&mut admin).await.unwrap();
    }
    let output = Command::new(env!("CARGO_BIN_EXE_scribant"))
        .args(["install-audit", "--role", "scribant"])
        .env("SCRIBANT_ADMIN_DATABASE_URL", format!("{base}/scribant"))
        .output()
        .unwrap();
    assert!(output.status.success());
    let url = format!("postgres://scribant:scribant@{host}:{port}/scribant");

    let dir = std::env::temp_dir().join(format!("scribant-cli-first-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    // Something listens where the settings say the server does: `setup --first` waits for it.
    let listening = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let config = write_config(&dir, &url);
    let settings = std::fs::read_to_string(&config).unwrap();
    std::fs::write(
        &config,
        format!(
            "listen = \"{}\"\n{settings}",
            listening.local_addr().unwrap()
        ),
    )
    .unwrap();
    let passphrase = dir.join("passphrase");
    std::fs::write(&passphrase, "the passphrase the installer showed").unwrap();
    std::fs::set_permissions(
        &passphrase,
        std::os::unix::fs::PermissionsExt::from_mode(0o600),
    )
    .unwrap();
    let key = dir.join("master.key");

    // An install the installer did not write gets no key made for it.
    let (ok, out, err) = scribant(&["first-master-key", "--config", &config]);
    assert!(ok && out.is_empty() && !key.exists(), "{out}{err}");
    let (ok, _, err) = scribant(&["setup", "--config", &config, "--first"]);
    assert!(!ok && err.contains("was not written by `install`"), "{err}");

    // One the installer wrote has its key made the first time, and never again.
    std::fs::write(
        dir.join("first-org.toml"),
        "address = \"scribant.example.org:8443\"\nhost = \"scribant.example.org\"\norg = \"Northwind\"\nowner = \"Sam Ortiz\"\n",
    )
    .unwrap();
    let (ok, out, err) = scribant(&["first-master-key", "--config", &config]);
    assert!(ok && key.exists(), "{err}");
    assert!(out.contains("made this new install's master key"), "{out}");
    let made = std::fs::read(&key).unwrap();
    let (ok, out, _) = scribant(&["first-master-key", "--config", &config]);
    assert!(ok && out.is_empty() && std::fs::read(&key).unwrap() == made);

    // The org, and the screen the install ends on.
    let (ok, out, err) = scribant(&["setup", "--config", &config, "--first"]);
    assert!(ok, "{err}");
    for said in [
        "Creating Northwind",
        "Scribant is running at https://scribant.example.org:8443",
        "Join as Northwind's first Owner",
        "It works once, in the next 72 hours.",
    ] {
        assert!(out.contains(said), "{said:?} in:\n{out}");
    }
    let link = out
        .lines()
        .map(str::trim)
        .find(|line| line.starts_with("scribant://enrol?"))
        .unwrap_or_else(|| panic!("no link in:\n{out}"));
    let link = scribant_model::EnrolmentLink::parse(link).unwrap();
    assert_eq!(link.address(), "scribant.example.org:8443");
    let store = Store::connect(&url).await.unwrap();
    let public = store
        .public_org("scribant.example.org")
        .await
        .unwrap()
        .unwrap();
    assert_eq!(public.name, "Northwind");
    assert_eq!(link.fingerprint_hex(), public.signing_key.fingerprint_hex());
    assert!(out.contains(&format!(
        "The org's key: {}",
        public.signing_key.fingerprint_hex().to_uppercase()[..4].to_owned()
    )));
    store
        .enrol(
            public.org,
            &link.code().hash(),
            NewEnrolment {
                name: "Sam's Mac".into(),
                platform: Platform::MacOs,
                key_kind: KeyKind::Hardware,
                public_key: some_key(),
            },
        )
        .await
        .unwrap();

    // Run again, it says the org is there, and makes no second one.
    let (ok, _, err) = scribant(&["setup", "--config", &config, "--first"]);
    assert!(
        !ok && err.contains("Northwind is set up at scribant.example.org already"),
        "{err}"
    );
    assert_eq!(store.org_count().await.unwrap(), 1);

    // Its key gone, the install is refused: a new key would open nothing.
    std::fs::remove_file(&key).unwrap();
    let (ok, _, err) = scribant(&["first-master-key", "--config", &config]);
    assert!(!ok && !key.exists(), "{err}");
    assert!(err.contains("holds 1 org(s) whose keys it sealed"), "{err}");
    let _ = std::fs::remove_dir_all(&dir);
}
