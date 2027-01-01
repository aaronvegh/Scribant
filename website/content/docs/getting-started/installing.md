---
title: Installing {{name}}
lead: This page installs a {{name}} server and makes you the first Owner of your organisation. The work takes about fifteen minutes.
---

## Before you start

Make sure that you have each item in [What you need](/docs/getting-started/what-you-need/). The DNS record for the server's name must point at the machine before you start.

## 1. Run the installer

1. Connect to the machine.
2. Make an empty directory, and go into it.
3. Run the installer.

```sh
mkdir scribant && cd scribant
docker run --rm -it -v "$PWD:/install" \
    -v /var/run/docker.sock:/var/run/docker.sock \
    {{image}}:latest install
```

The installer keeps the server's settings and secrets in this directory. Do not delete the directory: upgrades and backups use it.

## 2. Answer its six questions

1. **The server's address.** Type the domain name only, such as `scribant.example.org`. The installer makes sure that the name points at this machine.
2. **Its certificate.** Choose **1**, Let's Encrypt on port 443, unless you have a reason to choose differently. Then type an email address for the warnings of Let's Encrypt. For the other choices, see [Certificates](/docs/running/certificates/).
3. **Where files are kept.** Choose **1** to keep files on this machine. Choose **2** to keep them in an S3 bucket of your own. The bucket must exist.
4. **Your organisation's name, and your name.** You become the first Owner.
5. **Upgrades.** Choose **1** to install new versions on this machine only. Choose **2** if an Owner can also do it from Admin, in the app. See [Upgrading](/docs/running/upgrading/#upgrade-from-admin).
6. **The master key's passphrase.** The installer makes the passphrase and shows it one time.

> [!WARNING]
> **Store the passphrase in a password manager before you continue.** No backup can be restored without it, and nobody, including us, can recover it. Keep it apart from your backups.

The installer asks for the last word of the passphrase. This shows that you have it.

## 3. Join as the first Owner

The installer writes the settings, starts the server, and creates your organisation. Then it shows the first Owner's code, as a QR code and a link. It also shows the organisation's key.

1. [Get the app](/docs/getting-started/getting-the-apps/) on your iPhone or your Mac.
2. On an iPhone, tap **Scan an Invitation** and scan the QR code. On a Mac, copy the whole link, and paste it in the app as the **Address**. If the Mac is in an organisation already, choose **Go**, then **Add Organisation…** first.
3. Give the device a name, and join.

If the installer shows that the server does not answer yet, the server has no certificate. See [The server gets no certificate](/docs/running/troubleshooting/#the-server-gets-no-certificate). The code works after the server has one.

The code works one time, for the time that the installer shows. As you join, the app compares the organisation's key with the key in the code.

## 4. Set up your organisation

Open **Admin**. Its first page, **Getting Started**, lists what to do next:

- choose where backups go;
- add your phone;
- invite your team;
- send and receive mail outside the organisation;
- look over the policies.

See [The admin console](/docs/administering/console/).

## Without Docker's socket

The installer uses Docker's socket to start the server for you. To keep the socket from the installer, remove this part of the command:

```sh
-v /var/run/docker.sock:/var/run/docker.sock
```

The installer then writes the files and stops. Start the server and create the organisation with these two commands:

```sh
docker compose up -d
docker compose run --rm scribant setup --first
```

## Make sure that the image is ours

Each image is signed. To check the signature, get `cosign.pub` from the `deploy` directory of the [source code]({{source}}). Then run:

```sh
cosign verify --insecure-ignore-tlog=true --key cosign.pub {{image}}:latest
```

## What the directory holds

| Name | What it is |
| --- | --- |
| `compose.yaml` | The services that run: the server, its database, the backup service and the preview converter |
| `config/` | The server's settings |
| `secrets/` | The passphrase and the database's password. Only the server reads them |
| `backups/` | The backups, if you keep them on this machine |
| `.env` | The images that this install runs |
| `upgrade` | The command that installs a new version |

The installer never replaces an install. Run it only in an empty directory.
