# Self-hosting Scribant with Docker Compose

This directory is the Compose package (spec 6.9, decision 0040). It runs the Scribant server and PostgreSQL 18 on one machine, for up to a few hundred people. Data lives in named volumes. Settings, secrets and backups live in this directory.

You need Docker with Compose v2, a domain name for the org, such as `scribant.example.org`, and a DNS record pointing it at the machine.

## Install

On the machine, make an empty directory for the server and run the installer in it. While the repository is private, log in to its registry first with a token that can read packages: `docker login ghcr.io`.

```sh
mkdir scribant && cd scribant
docker run --rm -it -v "$PWD:/install" -v /var/run/docker.sock:/var/run/docker.sock \
    ghcr.io/aaronvegh/scribant-server:latest install
```

It asks six questions:

1. **The server's address,** such as `scribant.example.org`. It must have a DNS record that points at the machine.
2. **Its certificate:** from Let's Encrypt with Scribant on port 443 (the simplest), from Let's Encrypt with another web server holding port 80 (see "Behind another web server"), or your own. For your own, put `cert.pem` and `key.pem` in the directory first.
3. **Where files are kept:** in a Docker volume on the machine, or in an S3 bucket of your own, which must exist.
4. **Your org's name, and yours.** You become its first Owner.
5. **Upgrades:** with `./upgrade` on this machine only, or from Admin too (see "Upgrade from Admin").
6. **The master key's passphrase.** The installer makes it and shows it once. **Store it in a password manager, apart from your backups.** No backup can be restored without it, and nobody, including us, can recover it.

Then it writes the settings, starts the server, and creates the org. It ends with the first Owner's code, as a QR code and a link:

- On an iPhone, scan the code with the Scribant app.
- On a Mac, open the link.

The code works once, for the time the installer says. As you join, compare the org's key with the one the installer printed.

The directory now holds `compose.yaml`, `config/`, `secrets/`, `backups/` and `.env`. Keep it: upgrades and backups use it. The installer never replaces an install. Run it only in an empty directory.

**Without Docker's socket.** The socket lets the installer start the server for you. To keep it to yourself, leave `-v /var/run/docker.sock:/var/run/docker.sock` out. The installer then writes the files and stops, and you run:

```sh
docker compose up -d
docker compose run --rm scribant setup --first
```

To check that an image is ours, with `cosign.pub` from this directory of the repository:

```sh
cosign verify --insecure-ignore-tlog=true --key cosign.pub ghcr.io/aaronvegh/scribant-server:latest
```

Signatures are kept out of Sigstore's public log while the repository is private (decision 0040), hence `--insecure-ignore-tlog`.

### Your own certificate

Make an elliptic-curve key that names its curve:

```sh
openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt -out key.pem
```

On macOS, `openssl` is LibreSSL, and its `genpkey` and `req -newkey ec` write the curve's parameters out in full. TLS libraries refuse such keys, and clients refuse certificates made from them. The installer checks the pair, and says so if it will not work.

### Installing by hand

The installer runs three commands that you can run yourself, with `compose.yaml` copied into an empty directory. An install that will restore a backup is made this way (see "Restore").

**1. Write the settings and secrets.** Pick how the server gets its certificate:

```sh
# Let's Encrypt, with Scribant on port 443:
docker compose run --rm setup init --domain scribant.example.org --contact ops@example.org

# Let's Encrypt, with another web server holding port 80:
docker compose run --rm setup init --domain scribant.example.org --contact ops@example.org \
    --tls http-01 --port 8443 --http-bind 127.0.0.1:8081

# Your own certificate: put cert.pem and key.pem in this directory first.
docker compose run --rm setup init --domain scribant.example.org --tls own --cert cert.pem --key key.pem
```

File content stays in a Docker volume unless you say otherwise:

- `--storage seaweedfs` runs SeaweedFS, an S3-compatible store, beside the server.
- `--storage s3 --s3-bucket <bucket> [--s3-endpoint <url>] [--s3-access-key-id <id> --s3-secret-file <file>]` uses a bucket of your own. The bucket must exist.

`init` writes:

- `config/server.toml`, the server's settings;
- `secrets/`, the master key's passphrase and the PostgreSQL password, each readable only by the container that uses it;
- `compose.override.yaml`, this install's ports;
- `backups/`;
- the master key, in the data volume.

It prints the master key's passphrase, to be kept as above. `init` never replaces an install.

**2. Start.**

```sh
docker compose up -d
```

The server makes its database, applies migrations, and gets its certificate. `docker compose logs -f scribant` shows it.

**3. Create the org and its first Owner.**

```sh
docker compose run --rm scribant setup --host scribant.example.org --org-name "Example" --owner-name "Ada"
```

This prints the Owner's enrolment code and the org key's fingerprint. Give the code to the Owner directly, not through Scribant. When they enrol, they check the fingerprint against what was printed.

## Behind another web server

Scribant ends TLS itself: sign-in signatures are bound to each TLS connection (decision 0010), and a proxy that ends TLS would break that binding. On a machine where another web server holds ports 80 and 443, run Scribant on a port of its own (`--port 8443`), and let the other server forward only Let's Encrypt's HTTP-01 challenge. For Caddy:

```caddy
http://scribant.example.org {
    reverse_proxy /.well-known/acme-challenge/* 127.0.0.1:8081
}
```

Clients then use the org address `scribant.example.org:8443`.

## Move to a new address

An org can move to a new address, and its people's devices follow by themselves (decision 0199). The port stays the same. In this example, `old.example.org` becomes `new.example.org`.

1. In DNS, point the new name at the server, beside the old one. If another web server forwards Let's Encrypt's challenge, have it forward the new name's too.
2. Add the new name to the server's certificate, and keep the old one. With Let's Encrypt, that is `domains` under `[tls]` in `config/server.toml`:

   ```toml
   domains = ["new.example.org", "old.example.org"]
   ```

   With your own certificate, replace `config/tls/cert.pem` and its key with ones that name both.
3. `docker compose restart scribant`. Then `curl https://new.example.org/healthz`, with the port if it is not 443, answers `ok`. Do not go on until it does. The old address works throughout.
4. Move the org:

   ```sh
   docker compose run --rm scribant address move --host old.example.org --to new.example.org
   ```

   Connected devices move within seconds, and others when they next connect. An app or a CLI from before this version stays at the old address until it is updated.
5. If the server receives mail, point each mail domain's MX record at the new name, and name it in the SPF record in place of the old one. `scribant admin domain check` accepts both names while both answer. If `config/server.toml` names the old address as `hostname`, under `[smtp]` or `[mail]`, change it there. Change the address in Mailgun's webhooks too, if you use them.
6. See who still uses the old address:

   ```sh
   docker compose run --rm scribant address list --host new.example.org
   ```

   When no device does, remove it. The server refuses while one does, as that device would have to be enrolled again.

   ```sh
   docker compose run --rm scribant address remove --host old.example.org
   ```

   Then take the old name out of `domains`, and restart as in step 3.

## Mail with the outside world

Scribant receives mail from the internet on port 25 and sends mail out, through a relay or directly (spec 6.8). `scribant init-mail` turns it on, in a new install or one that has run for a while. An install from before mail first copies the release's `compose.yaml` over its own, which brings the `clamav` service; `init-mail` refuses until it has.

```sh
# Put the relay's SMTP password in a file here first, then:
docker compose run --rm setup init-mail \
  --relay-host smtp.mailgun.org --relay-username postmaster@mail.example.org \
  --relay-password-file relay-password.txt --spf-include mailgun.org
rm relay-password.txt
docker compose up -d
```

It adds `[smtp]` and `[mail]` to `config/server.toml`, keeps the password in `secrets/`, and writes `compose.mail.yaml`, which publishes the host's port 25, and `.env`, which tells Compose to read it and to start ClamAV (the `mail` profile, about 1.5 GB of memory). The gateway greets other servers with the org's address, which its certificate names; `--hostname` gives another. Without `--relay-host`, mail goes straight to each recipient's servers from this host's port 25, which many providers block: a relay is better for deliverability.

Then:

1. **Open port 25** to the host in its firewall, and check that the provider does not block it: from another network, `nc -v <host> 25` should print `220 <name> ESMTP Scribant`.
2. **Add the mail domain** from an Owner's or Admin's device: `scribant admin domain add mail.example.org`. It prints the MX, SPF, DKIM and DMARC records to publish in the domain's DNS.
3. **At the relay,** add the same domain, publish the records it asks for (its own DKIM key, and its SPF include, which `--spf-include` added to Scribant's record), and turn off click and open tracking: tracking rewrites links in the mail.
4. **Check** with `scribant admin domain check mail.example.org` until every record passes, then give people and role mailboxes addresses: `scribant admin address add support@mail.example.org --mailbox support@`.

### Bounces through Mailgun

Mailgun keeps the bounces of mail it sends, so Scribant learns that a recipient could not be reached only from Mailgun's webhooks (decision 0102). `scribant init-mailgun`, after `init-mail`, gives the server Mailgun's HTTP webhook signing key, found in Mailgun under Sending, Webhooks:

```sh
# Put the signing key in a file here first, then:
docker compose run --rm setup init-mailgun --signing-key-file signing-key.txt
rm signing-key.txt
docker compose up -d
```

It adds `[mail.relay.mailgun]` to `config/server.toml`, keeps the key in `secrets/`, and writes `compose.mailgun.yaml`, which `.env` adds to `COMPOSE_FILE`. Then, in Mailgun's webhooks for the domain, add `https://<the org's address>/mail/relay/mailgun` for **Permanent failure** and **Temporary failure**. Mailgun's "Test webhook" button posts an event for mail Scribant never sent: it is answered `200` and passed over. A recipient Mailgun could not reach is then marked failed, and its sender sees "Not delivered".

## Push to phones

Every server sends pushes to its people's iPhones and iPads through our push relay, at `https://push.scribant.app`, with no setting needed (spec 5.10, decision 0144). A push names a phone's token, the phone's device id and a notification's id, never content. The phone's app fetches the notification from this server itself. The server makes a key of its own for the relay the first time it sends a push, sealed with the master key, and registers it.

- **An org** turns mobile push off, or on again, from an Owner's or Admin's device: `scribant admin policy mobile-push off`. Notifications still arrive in the apps.
- **An instance** that should send none at all says so at the end of `config/server.toml`:

  ```toml
  [push]
  enabled = false
  ```

  `[push] relay` names another relay, and `ca_file` trusts only one certificate authority for it.

## The push relay (our instance only)

Apple sends pushes only for the app's publisher, so every Scribant server sends its pushes through one relay, which we run (spec 5.10, decision 0143). It is given a device's token and two ids, never content. It runs on our instance beside the server, in a container of its own from the same image. The machine's web server holds the TLS for the relay's name, and passes its requests on. Only our instance runs it.

1. In DNS, point `push.scribant.app` at the machine.
2. Have this server send its own pushes to the relay directly, on the install's network, at the end of `config/server.toml`:

   ```toml
   [push]
   relay = "http://push:8080"
   ```

3. Put Apple's push key, the `.p8` file from Apple's developer site, at `secrets/apns_key.p8`, readable by the server's user only: `sudo chown 10001:10001 secrets/apns_key.p8 && sudo chmod 0400 secrets/apns_key.p8`.
4. Copy `push/relay.toml` from this directory to `config/push/relay.toml`, and fill in the key's id and the team's.
5. Copy `compose.push.yaml` here, and add it to `COMPOSE_FILE` in `.env`, after the others, such as `COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.push.yaml`.
6. `docker compose up -d`. `curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:8094/v1/push` then answers `400`: the relay is there, and the request was not signed.
7. Have the web server pass the relay's name on. With Caddy:

   ```
   push.scribant.app {
           reverse_proxy 127.0.0.1:8094
   }
   ```

   After Caddy reads its settings again, `curl -s -o /dev/null -w '%{http_code}\n' -X POST https://push.scribant.app/v1/push` answers `400` from anywhere.

The relay's first name was `push.coldline.anilineapplications.com:8443`, and servers up to 0.6.1 send to it. Our instance's own server still passes that name on, with `[push_front]` in `config/server.toml` and the name in `[tls] domains`, until those servers are upgraded.

## The website's help form (our instance only)

A person asks a question on the public website, and it arrives in our support mailbox as mail, where it is a ticket (decision 0194). The form posts to a small service, which runs beside the server in a container of its own, from the same image. The service keeps nothing. It hands each question to the server's mail gateway, as any mail server does, from the form's own address, with the asker's address as `Reply-To`. The website's web server passes the form's address on to it. Only our instance runs it.

1. In the app, make the support mailbox: in **Admin**, **People**, **Mailboxes**, click **New Mailbox…**. Give it the address `help@` on the org's mail domain, a group to read it, and turn its tickets on.
2. In the install's directory, make the key that the form's mail is signed with, and print its public half:

   ```sh
   openssl genpkey -algorithm RSA -pkeyopt rsa_keygen_bits:2048 -out secrets/help_dkim_key.pem
   openssl pkey -in secrets/help_dkim_key.pem -pubout -outform DER | base64 | tr -d '\n'; echo
   sudo chown 10001:10001 secrets/help_dkim_key.pem && sudo chmod 0400 secrets/help_dkim_key.pem
   ```

3. The form sends from a domain of its own, `site.scribant.app`. It must not be one of the org's mail domains, because the gateway refuses mail from outside that says it is from one. Publish two TXT records. The first holds the public half that step 2 printed. Publish no SPF record for `site.scribant.app`: the gateway sees the service at a private address.

   ```
   form._domainkey.site.scribant.app   v=DKIM1; k=rsa; p=<the public half>
   _dmarc.scribant.app                 v=DMARC1; p=reject
   ```

4. Copy `help/help.toml` from this directory to `config/help/help.toml`. Its `to` is the support mailbox's address, and its `origin` is the website.
5. Copy `compose.help.yaml` here, and add it to `COMPOSE_FILE` in `.env`, after the others.
6. `docker compose up -d`. `curl -s http://127.0.0.1:8091/help/ask` then answers with a token.
7. Have the website's web server pass the form's address on. With Caddy, inside the site's block for `scribant.app`:

   ```
   reverse_proxy /help/ask 127.0.0.1:8091
   ```

   After Caddy reads its settings again, `curl -s https://scribant.app/help/ask` answers with a token from anywhere.
8. Ask a question on the site's Help page. It arrives in the help mailbox as a new ticket, from "Website help form", and a reply to it is addressed to the asker.

The service's log says what it refused and why, and never who asked or what: `docker compose logs help`.

## Upgrade

In the install's directory:

```sh
./upgrade
```

It reads our feed of releases, which is signed with the key that signs the images, and stops if the server runs the newest. Otherwise it says what is new and asks. Then it:

1. takes a backup into `backups/`, and checks that the backup is complete and opens;
2. fetches the release's images, by the digests the feed names;
3. writes them into `.env`, and the release's `compose.yaml` over yours, keeping what it replaces as `.env.before-<version>` and `compose.yaml.before-<version>`;
4. starts the new version, and waits for the server to answer.

The server stops for a moment as the new version starts. It applies new migrations as it starts.

**If the new version does not start,** the upgrade goes back: it puts `.env` and `compose.yaml` as they were, and starts the version before. A release only adds to the database, so the version before can use it. What the new version said is in `upgrade.log`. If neither version starts, the upgrade says how to go on, and names the backup it took. Versions up to 0.6.1 do not go back by themselves: they print the commands that do.

`./upgrade --yes` does not ask. On a machine that cannot reach the feed, download `releases.json` and `releases.json.sig` into the directory from one that can, and run `./upgrade --feed releases.json`.

An install made before the installer has no `upgrade` script. Its first upgrade is run by hand, and writes the script:

```sh
docker run --rm -it -v "$PWD:/install" -v /var/run/docker.sock:/var/run/docker.sock \
    ghcr.io/aaronvegh/scribant-server:latest upgrade
```

**The server says when a release is waiting.** It reads the feed a few times a day, and sends nothing about itself when it does. From an Owner's or Admin's device, `scribant admin version` shows the version that runs and the release that waits. To turn this off, at the end of `config/server.toml`:

```toml
[releases]
enabled = false
```

`[releases] feed` names another feed, and `key_file` another public key to check it with, for a build of your own.

### Upgrade from Admin

An Owner can upgrade the server in the app: in **Admin**, on the **Health** page, when a release waits (decision 0200). It is off unless you turn it on, here:

```sh
docker compose run --rm setup init-upgrades
docker compose up -d
```

This adds `upgrades` to `COMPOSE_PROFILES` in `.env`, and starts the helper, the `upgrades` service. The helper holds Docker's socket, which is control of the machine. That is why it is not part of the server, listens on nothing, and is yours to choose. The server gives it a version number and nothing else. The helper reads the signed feed itself, and installs only a newer release that the feed names. It runs the same upgrade as `./upgrade`, in a container of its own, and Admin shows how it goes.

To turn it off:

```sh
docker compose run --rm setup init-upgrades --off
docker compose --profile upgrades rm --stop --force upgrades
```

### By hand

```sh
docker compose pull
docker compose up -d
```

`SCRIBANT_IMAGE` and `SCRIBANT_CONVERTER_IMAGE` in `.env` name the images an install runs. When a release changes `compose.yaml`, its notes say so: copy the new one over yours before `docker compose up -d`. Migrations only add (decision 0039), so a rolling upgrade is safe.

## Back up

The install takes its own backups, once an Owner or Admin says when and where (decision 0190). Until then it takes none, and says so. From an enrolled `scribant` CLI:

```sh
scribant admin backups set --every 24 --at 3 --time-zone America/Toronto --keep 14
scribant admin backups
```

The first backup is taken at once, and the second command shows it. The settings are:

| Setting | What it is |
| --- | --- |
| `--every` | A backup every 1, 2, 3, 4, 6, 8, 12 or 24 hours. `--off` is no schedule |
| `--at`, `--time-zone` | The hour of the day the schedule counts from, in that time zone |
| `--keep` | Backups older than this many days are removed. The newest good one never is |
| `--folder` | Write them to `backups/` in the install's directory. This is where they go unless you say otherwise |
| `--bucket`, `--region`, `--endpoint`, `--access-key-id`, `--secret-file` | Write them to an S3 bucket. The secret access key is read from the file, kept sealed by the server, and never shown again. The key must be allowed to list, read, write and delete in the bucket |

`scribant admin backups now --wait` takes one now and says how it ended.

The `backups` service does the work: it runs beside the server, takes each backup while the server keeps running, checks it, and removes the old ones. Each backup is `scribant-backup-<time>/`, and holds the database, file content and the master key, all sealed, so it opens only with the passphrase. A backup in `backups/` is on the server's own disk: copy it off the machine, as below, or use a bucket.

An instance that serves orgs that do not run it sets `[backups]` with `console = false` in `config/server.toml`. Its Owners and Admins then neither see nor set its backups.

`scribant admin backups` warns when the service is not running, when no schedule is set, when there is no good backup or the newest is too old, and when the newest failed, with why.

### By hand

```sh
docker compose run --rm scribant backup --to /backups
docker compose run --rm scribant backup-check --from /backups
```

The first writes a backup now. The second checks the newest without restoring it: that it is complete, opens with the passphrase, and holds a database dump that opens whole. A backup made by hand in `backups/` is kept and removed as the others are. To write one to a bucket named in the settings, add a `[backup_s3]` table to `config/server.toml`, with the same settings as `[files_s3]`, and use `--to-s3`.

### Off the machine, by pulling

`backup/` holds scripts from before the install took its own backups. They take a backup every night and let another machine, such as a Mac, pull each one. With a schedule set as above, leave out the timer and keep the rest: `setup-pull-user`, `scribant-pull-backups` and `restore-test`.

| File | Where | What it does |
| --- | --- | --- |
| `scribant-backup` | Server, as root | Backs up, hands complete backups to the pull user, and keeps the newest 7 |
| `scribant-backup.service`, `.timer` | Server, systemd | Run it at 03:15 UTC; a night the server was off is made up at boot |
| `setup-pull-user` | Server, once, as root | Makes the `scribant-pull` user, whose one SSH key can only read the backups (`rrsync -ro`) |
| `scribant-pull-backups` | The other machine | Pulls new backups, keeps the newest 30, and says so on screen if the newest is more than two days old |
| `app.scribant.pull-backups.plist` | A Mac, launchd | Runs the pull at 06:30 each morning, or at waking if it slept through |
| `restore-test` | Server, as root | Restores the newest backup into a throwaway install with its own volumes and no ports, then removes it |

On the server, from this directory:

```sh
sudo install -m 0755 backup/scribant-backup /usr/local/sbin/
sudo install -m 0644 backup/scribant-backup.service backup/scribant-backup.timer /etc/systemd/system/
sudo mkdir -p /etc/systemd/system/scribant-backup.service.d   # where this install is:
printf '[Service]\nEnvironment=SCRIBANT_INSTALL=%s\n' "$PWD" | sudo tee /etc/systemd/system/scribant-backup.service.d/install.conf
sudo ./backup/setup-pull-user "<the other machine's public key>"
sudo systemctl daemon-reload
sudo systemctl enable --now scribant-backup.timer
sudo systemctl start scribant-backup.service   # the first backup, now
sudo ./backup/restore-test .
```

A pulled backup is as safe to keep as the server's: nothing in it opens without the passphrase. Run `restore-test` again after an upgrade, and now and then.

## Restore

On the new machine, with Docker:

1. Make an empty directory, and copy the backup's folder, `scribant-backup-<time>`, into `backups/` inside it.
2. In the directory, run the installer with `--restore`:

   ```sh
   docker run --rm -it -v "$PWD:/install" -v /var/run/docker.sock:/var/run/docker.sock ghcr.io/aaronvegh/scribant-server:latest install --restore
   ```

It asks the server's address, which must be the one it had, its certificate and where files are kept, as an install does. Then it asks the master key's passphrase, and goes on only when the backup opens with it. It writes the install, restores the backup, starts the server, and says when it is running.

A backup does not hold what was set in `config/`: turn mail with the outside world on again, as "Mail with the outside world" says.

Devices enrolled before the backup connect as they were, and nobody joins again. The backups' own settings come with the backup: backups go on as they were set, and a bucket's secret opens with the same passphrase.

A backup kept in a bucket is copied down into `backups/` first, with any S3 tool.

Without Docker's socket the installer writes the install and prints the two commands that do the rest.

### By hand

In an empty directory with `compose.yaml`:

1. Copy the backup's folder into `backups/`, and write the old install's passphrase into a file such as `passphrase.txt`.
2. Write the settings without making a new master key:

   ```sh
   docker compose run --rm setup init --domain scribant.example.org --restore-passphrase-file passphrase.txt
   rm passphrase.txt
   ```

3. Restore, then start:

   ```sh
   docker compose run --rm scribant restore --from /backups
   docker compose up -d
   ```

A restore goes only into an empty install. It checks the backup against the passphrase before it writes anything, and finishes by opening every org's key.

## Replace the org with the fixture org (development only)

`scribant fixtures` builds an org with three months of Chat and Mail among about 15 made-up people (decision 0071). It is for an instance used in development, never one people rely on. **These steps delete the instance's org and everything in it.** The master key, the settings and the certificate are kept.

The fixture runs for about half an hour. Run it inside `tmux` or `screen`, so that it keeps going if the SSH connection drops.

1. Back up the old org, if you want to keep it:

   ```sh
   docker compose run --rm scribant backup --to /backups
   ```

2. Stop the server, and delete its database and its file and search data:

   ```sh
   docker compose stop scribant
   docker compose exec postgres dropdb --username=postgres --force scribant
   docker compose run --rm --user 10001:10001 --entrypoint sh scribant \
       -c 'rm -rf /var/lib/scribant/files /var/lib/scribant/search'
   ```

   With `--storage seaweedfs` or `s3`, the file content is in the bucket instead. Empty the bucket too.

3. Build the fixture org. This makes a new, empty database first:

   ```sh
   docker compose run --rm scribant fixtures --host scribant.example.org \
       --org-name "Example" --owner-name "Ada"
   ```

   When it is done, it prints the org key's fingerprint, then an enrolment code for the Owner and one for Claude. If the server refused any of the fixture's changes, it also prints how many, and why.

4. Start the server:

   ```sh
   docker compose up -d
   ```

Devices enrolled in the old org cannot sign in to the new one: its org key is new. In the app, remove the old org in the org switcher, then add it again with the new code. For a CLI device such as Claude's, move its data directory aside, then enrol again with `scribant enrol`.

## A large fixture org beside an instance (development only)

`scribant fixtures --scale large` builds an org at the size spec 9.4's budgets are measured at: 16 teams of the fixture's kind, with the Owner and Claude in all of them, over a year (decisions 0167 and 0170). That is about 110,000 messages and 80,000 mail items. It is built on a Mac with Docker, then moved by backup and restore into an install of its own beside an instance, so the instance is never touched.

The org needs a DNS name of its own pointing at the instance's machine, such as `large.example.org`, and ports of its own there.

### Build it on a Mac

The build runs for many hours. It keeps its progress in the install's data volume, so a build that stops, by an error or Ctrl-C, goes on from where it stopped when the same command is run again.

1. Make a folder for it, and copy `compose.yaml` into it, with a Compose project name of its own:

   ```sh
   mkdir ~/scribant-large-build && cd ~/scribant-large-build
   cp path/to/deploy/compose.yaml .
   echo COMPOSE_PROJECT_NAME=scribant-large-build > .env
   ```

2. Write its settings, with the org's real address. The server never starts here, so the certificate settings are never used:

   ```sh
   docker compose run --rm setup init --domain large.example.org --tls http-01
   ```

   Store the passphrase it prints: the backup opens only with it.

3. Start PostgreSQL, then build the org. `caffeinate` keeps the Mac awake while it runs:

   ```sh
   docker compose up -d postgres converter
   caffeinate -i docker compose run --rm scribant fixtures --host large.example.org \
       --org-name "Large" --owner-name "Ada" --scale large --state /var/lib/scribant/fixture-build
   ```

   It prints a line for each team it sets up, then its progress through the history by date. If it stops, run the same command again: it says "going on with the build from" a date. When it is done, it prints the org key's fingerprint, an enrolment code for the Owner and one for Claude, and the Owner's user id. The codes last 72 hours.

   To end a build that stopped where it was saved, rather than play the rest of its history, run the same command with `--end-here` added. It says "ending the history at" a date, sets each team's last state as of that day, and prints the codes as above.

4. Back it up, and stop it:

   ```sh
   docker compose run --rm scribant backup --to /backups
   docker compose down
   ```

   The backup is a folder in `backups/`, named for when it was made.

### Move it to the instance's machine

1. On the instance's machine, make a folder beside the other install's, and copy `compose.yaml` into it. Give the install a Compose project name of its own. **Without it, Compose takes this install for the other one, and the steps below delete that one's data.**

   ```sh
   mkdir ~/scribant-large && cd ~/scribant-large
   cp ~/scribant/compose.yaml .
   echo COMPOSE_PROJECT_NAME=scribant-large > .env
   docker compose config | grep '^name:'
   ```

   The last command must print `name: scribant-large`.

2. From the Mac, copy the backup's folder into its `backups/`, such as with `scp -r backups/scribant-backup-… machine:scribant-large/backups/`. Write the build's passphrase into `passphrase.txt` there.

3. Write its settings on a port of its own, for the restore. With another install's server holding port 443 but not port 80, Let's Encrypt's HTTP-01 challenge can be answered on port 80:

   ```sh
   docker compose run --rm setup init --domain large.example.org --contact ops@example.org \
       --tls http-01 --port 9443 --http-bind 0.0.0.0:80 --restore-passphrase-file passphrase.txt
   rm passphrase.txt
   ```

   If another web server holds port 80, bind to a free port such as `127.0.0.1:8082` instead (the other install may hold 8081), and let it forward the challenge, as in "Behind another web server". Let's Encrypt checks only ports 80 and 443, so if nothing on port 80 can forward it, use a certificate of your own with `--tls own`, as in "Install".

4. Restore, then start:

   ```sh
   docker compose up -d postgres converter
   docker compose run --rm scribant restore --from /backups
   docker compose up -d
   ```

   Clients use the org address `large.example.org:9443`, with the codes the build printed. If they have lapsed, issue the Owner a new one with `docker compose run --rm scribant owner-code --host large.example.org --owner <the Owner's user id>`, and Claude's from the Owner's device.

To remove it, in its own folder, `docker compose down --volumes`, then delete the folder. Check first that `docker compose config | grep '^name:'` prints `name: scribant-large`.

To put a new build in its place, start from a clean install. The master key is kept in the data volume, so `down --volumes` deletes it with the org, and the settings `init` wrote no longer match. In the install's own folder, after the same check:

```sh
docker compose down --volumes
rm -r config secrets compose.override.yaml
```

Then go on from step 2. The same goes for the Mac's build folder, to begin a build again rather than go on with one.

## Replace the org with a new, empty one

These steps replace the instance's org, such as the fixture org, with a new org that has nothing in it but its first Owner. **They delete the instance's org and everything in it.** The master key, the settings and the certificate are kept.

1. Back up the old org, if you want to keep it:

   ```sh
   docker compose run --rm scribant backup --to /backups
   ```

2. Stop the server, and delete its database and its file and search data:

   ```sh
   docker compose stop scribant
   docker compose exec postgres dropdb --username=postgres --force scribant
   docker compose run --rm --user 10001:10001 --entrypoint sh scribant \
       -c 'rm -rf /var/lib/scribant/files /var/lib/scribant/search'
   ```

   With `--storage seaweedfs` or `s3`, the file content is in the bucket instead. Empty the bucket too.

3. Start the server. It makes a new, empty database and applies the migrations:

   ```sh
   docker compose up -d
   docker compose logs --tail 20 scribant
   ```

4. Create the org and its first Owner, as when the instance was installed:

   ```sh
   docker compose run --rm scribant setup --host scribant.example.org \
       --org-name "Example" --owner-name "Ada"
   ```

   This prints the Owner's enrolment code and the org key's fingerprint.

The Owner enrols one device with that code. To invite others with `scribant admin`, that device is the `scribant` CLI; the Owner then gives each of their other devices a code of its own with `scribant admin code`.

Devices enrolled in the old org cannot sign in to the new one: its org key is new. In the app, remove the old org in the org switcher, then add it again with a new code. For a CLI device such as Claude's, move its data directory aside, then enrol again with `scribant enrol`.

## Move an install made under an earlier name

The product and its code were renamed twice before 1.0 (decisions 0164, 0196). An install made before the last rename has its service, volumes, database and settings under the earlier name. `move-install` moves it into a new install beside it, renaming as it goes, and never changes or deletes the old one. Below, `~/old` is the old install's directory. Once this release's Image run is green, on the server:

```sh
mkdir ~/scribant && cd ~/scribant
cp <this release>/deploy/compose.yaml <this release>/deploy/move-install .
cp <this release>/deploy/compose.push.yaml .     # only if the old install runs the push relay
cp -r <this release>/deploy/backup .
docker pull ghcr.io/aaronvegh/scribant-server:main      # as yourself: the registry's login is
docker pull ghcr.io/aaronvegh/scribant-converter:main   # in your Docker settings
sudo ./move-install ~/old
```

The images are pulled by the tag that the old install's `.env` gives, or `latest` if it gives none. The script checks everything it needs before it stops anything. Then it backs up with the old server, stops it, and copies the settings, secrets, backups and volumes into the new install. Finally it renames the database and its role in the copy, and starts the new install. It prints the new server's revision. Every device reconnects by itself: the address, the certificate and the org are the same.

**If something is wrong,** go back to the old install. Nothing of it was changed:

```sh
cd ~/scribant && docker compose down
cd ~/old && docker compose up -d
```

**After a week** of good backups from the new install, remove the old one: `cd ~/old && docker compose down --volumes`, then delete the folder.

If backups are also pulled by another machine, set that up again from `backup/` as [Off the machine, by pulling](#off-the-machine-by-pulling) says, then remove the old units, scripts and pull user. The pull keeps and counts backups of both names.

## What runs

| Service | What it is |
| --- | --- |
| `scribant` | The server, on port 8443 in the container. It runs as an unprivileged user. |
| `backups` | Takes the install's backups as they are set, checks each and removes old ones (decision 0190). It alone holds PostgreSQL's administrator's password, reads the server's data without writing to it, and listens on nothing. Missing from an older `compose.yaml`, no backup is taken, and `scribant admin backups` says so. |
| `upgrades` | Only if you turn it on: upgrades the server when an Owner asks in Admin (decision 0200). It holds Docker's socket and listens on nothing. |
| `postgres` | PostgreSQL 18. The server connects as an ordinary role, which cannot bypass row-level security. |
| `converter` | Makes previews of PDFs, Office files and videos (decision 0110). It has no network, a read-only filesystem and almost no privileges, and refuses to start with a network. It holds nothing of the server's, which sends it one file at a time over a socket on a shared volume. Stopped, or missing from an older `compose.yaml`, files other than images simply have no preview. |
| `setup` | Runs only for `init`. |
| `push` | The push relay (decision 0143), with `compose.push.yaml` on our instance only. It holds Apple's push key and keeps only the keys of the servers that registered. It is not reachable from outside except through the server, for its host name. |
| `help` | The website's help form (decision 0194), with `compose.help.yaml` on our instance only. It takes a question from the site's web server at `127.0.0.1:8091`, and hands it to the server's mail gateway as mail. It keeps nothing, and holds the key that signs the form's mail. |
| `seaweedfs` | With `--storage seaweedfs` only. |
