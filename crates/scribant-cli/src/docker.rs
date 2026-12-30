//! Docker, for the commands that set an install up and upgrade it (decisions 0188, 0189):
//! `scribant install` and `scribant upgrade`, run from the server's image with Docker's socket.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context as _, ensure};

/// Docker, driven through its socket with the `docker` command the image carries.
pub(crate) struct Docker {
    /// The install directory as the machine names it.
    pub(crate) host_dir: PathBuf,
    /// Docker's socket as the machine names it.
    host_socket: PathBuf,
    /// This image: a container of it checks a port, and another runs Compose.
    pub(crate) image: Option<String>,
}

impl Docker {
    /// Docker, if its socket was given and it answers.
    pub(crate) fn find(
        dir: &Path,
        socket: &Path,
        host_dir: Option<&Path>,
        image: Option<&str>,
    ) -> Option<Self> {
        if !socket.exists() {
            return None;
        }
        let answers = Command::new("docker")
            .args(["version", "--format", "{{.Server.Version}}"])
            .stderr(Stdio::null())
            .output()
            .is_ok_and(|o| o.status.success());
        if !answers {
            return None;
        }
        // This container, as Docker knows it: where the install directory and the socket are
        // on the machine, and which image this is.
        let own = std::env::var("HOSTNAME")
            .ok()
            .and_then(|name| {
                Command::new("docker")
                    .args(["inspect", &name])
                    .stderr(Stdio::null())
                    .output()
                    .ok()
            })
            .filter(|o| o.status.success())
            .and_then(|o| serde_json::from_slice::<serde_json::Value>(&o.stdout).ok());
        let container = own.as_ref().and_then(|v| v.get(0));
        let mounted = |at: &Path| {
            container
                .and_then(|c| c.get("Mounts"))
                .and_then(serde_json::Value::as_array)
                .and_then(|mounts| {
                    mounts.iter().find(|m| {
                        m.get("Destination").and_then(serde_json::Value::as_str) == at.to_str()
                    })
                })
                .and_then(|m| m.get("Source"))
                .and_then(serde_json::Value::as_str)
                .map(PathBuf::from)
        };
        let found = container
            .and_then(|c| c.pointer("/Config/Image"))
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned);
        Some(Self {
            host_dir: host_dir
                .map(Path::to_owned)
                .or_else(|| mounted(dir))
                .unwrap_or_else(|| dir.to_owned()),
            host_socket: mounted(socket).unwrap_or_else(|| socket.to_owned()),
            image: image.map(str::to_owned).or(found),
        })
    }

    /// Runs `docker compose` in the install, and waits for it. `shown`, its output is the
    /// person's to read; otherwise what it printed comes back.
    ///
    /// Compose hands Docker the paths of the install's files as it sees them, and Docker
    /// reads them on the machine. So Compose runs where the directory has the machine's own
    /// name for it: here, if that is so here; otherwise in a container of this image that
    /// has the directory mounted there.
    ///
    /// # Errors
    /// If Compose fails, with what it said.
    pub(crate) fn compose(&self, dir: &Path, args: &[&str], shown: bool) -> anyhow::Result<String> {
        let mut command = Command::new("docker");
        if self.host_dir == dir {
            command.arg("compose").args(args).current_dir(dir);
        } else {
            let image = self.image.as_deref().context(
                "Docker did not say which image this is, so `docker compose` cannot be run for you from here. Run it yourself, in the install's directory.",
            )?;
            command.args(["run", "--rm"]);
            if shown && std::io::IsTerminal::is_terminal(&std::io::stdout()) {
                command.arg("--tty");
            }
            let here = self.host_dir.display();
            command
                .args(["--volume", &format!("{here}:{here}")])
                .args(["--workdir", &here.to_string()])
                .arg("--volume")
                .arg(format!(
                    "{}:/var/run/docker.sock",
                    self.host_socket.display()
                ))
                .args(["--entrypoint", "docker", image, "compose"])
                .args(args);
        }
        if shown {
            let status = command.status().context("running docker compose")?;
            ensure!(status.success(), "docker compose {} failed", args.join(" "));
            return Ok(String::new());
        }
        let output = command.output().context("running docker compose")?;
        ensure!(
            output.status.success(),
            "docker compose {} failed:\n{}{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// Starts `scribant upgrade` with `args` in a container of its own, named `name`, as the
    /// `upgrade` command does, and does not wait for it: it outlives this container, which the
    /// upgrade replaces (decision 0200).
    ///
    /// # Errors
    /// If Docker does not start it.
    pub(crate) fn start_upgrade(
        &self,
        dir: &Path,
        name: &str,
        args: &[&str],
    ) -> anyhow::Result<()> {
        let image = self
            .image
            .as_deref()
            .context("Docker did not say which image this is")?;
        ensure!(
            self.host_dir != dir,
            "Docker did not say where the install is on the machine"
        );
        let install = format!("{}:/install", self.host_dir.display());
        let socket = format!("{}:/var/run/docker.sock", self.host_socket.display());
        let mut all = vec![
            "run", "--detach", "--rm", "--name", name, "--volume", &install, "--volume", &socket,
            image, "upgrade",
        ];
        all.extend(args);
        Self::docker(&all)?;
        Ok(())
    }

    /// Whether the container `name` runs.
    ///
    /// # Errors
    /// If Docker does not answer: then nobody knows.
    pub(crate) fn runs(name: &str) -> anyhow::Result<bool> {
        let running = Self::docker(&["ps", "--format", "{{.Names}}"])?;
        Ok(running.lines().any(|line| line.trim() == name))
    }

    /// Runs `docker` with `args`, and returns what it printed.
    ///
    /// # Errors
    /// If it fails, with what it said.
    pub(crate) fn docker(args: &[&str]) -> anyhow::Result<String> {
        let output = Command::new("docker")
            .args(args)
            .output()
            .context("running docker")?;
        ensure!(
            output.status.success(),
            "docker {} failed:\n{}{}",
            args.join(" "),
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }
}
