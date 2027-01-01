---
title: When something goes wrong
lead: What to look at first, and the problems that people meet most often, each with its cause and what to do.
---

## Look here first

**In Admin.** Open **Admin**, then **Health**. Each card that needs you says **Look at this**: a job that stopped, a backup that failed, a version that waits.

**The server's log.** On the server's machine, in the server's directory:

```sh
docker compose logs --tail 200 scribant
```

**What runs.** The status of each service begins with `Up`:

```sh
docker compose ps
```

**The server's version:**

```sh
docker compose exec scribant scribant-server --version
```

## The installer says that the name has no DNS record

The server's name must have an A or AAAA record that points at the machine.

1. Make the record at the company that holds your DNS.
2. Wait some minutes. A new record takes time to show.
3. Type the name again in the installer.

## The apps cannot connect after the install

1. Make sure that the DNS record points at the machine.
2. Make sure that the machine's firewall, and your hosting company's, let port 443 in.
3. Read the server's log for the certificate. Let's Encrypt gives no certificate until the name reaches the machine.

If you use a port of your own, the address in the app must have the port, such as `scribant.example.org:8443`.

## The server gets no certificate

The installer shows why Let's Encrypt gave no certificate. The server's log shows the reason too.

1. Find out what answers on the port that Let's Encrypt uses. That is port 443, or port 80 if you chose **Let's Encrypt, behind another web server**.
2. Correct the cause: the DNS record, the firewall, or the other web server. See [Behind another web server](/docs/running/behind-a-web-server/).
3. In the server's directory, tell the server to try again:

```sh
docker compose run --rm scribant retry-certificate
```

The command shows if the server got the certificate, and the reason if it did not.

After each failure, the server waits longer before it tries again by itself, up to six hours. A restart does not make this wait shorter.

> [!NOTE]
> Let's Encrypt permits five failures each hour for one name. Correct the cause before you try again.

## An invitation does not work

- **The code is too old.** An invitation works for 72 hours. A code for a second device works for ten minutes.
- **The code was used.** Each code works one time, for one device.
- **A newer code replaced it.** When an Owner or an Admin makes a new code for a person, the earlier code stops.

Ask an Owner or an Admin for a new invitation. They open the person in **Admin**, under **People**, and click **Invite Again…**.

## A device shows "Waiting for Approval"

Your organisation approves each new device. An Owner or an Admin opens **Admin**, then **Devices**, and approves it. See [People and devices](/docs/administering/people-and-devices/#approve-a-device-that-waits).

## A device was signed out, and its data is gone

A device that an Owner, an Admin or its own person revokes deletes what it holds of the organisation. A device that did not connect for longer than the policy allows does the same.

Nothing is lost: everything is on the server. Add the device again as a new device.

## Mail to the outside does not arrive

1. Open **Admin**, then **Mail Domains**. Make sure that the domain shows **Verified**.
2. Open the mail in **Sent**. A mail that was not delivered shows why, with the answer of the other server.
3. Make sure that the person who sent it has an address on the verified domain.
4. Make sure that the policy **Who can send mail outside the org** lets them send.

## Mail from the outside does not arrive

1. From a different network, run `nc -v scribant.example.org 25`. The server answers with a line that begins `220`.
2. If nothing answers, the port is blocked. Open port 25 in the firewall, and ask your hosting company.
3. Make sure that the MX record of the mail domain is right, in **Admin**, under **Mail Domains**.
4. Look in **Quarantine** in Mail. Mail that looks like spam, or that fails its sender's checks, is held there.

## A backup failed

Open **Admin**, then **Health**. The **Backups** card gives the reason.

- **The backup service does not run.** On the server's machine, run `docker compose up -d`.
- **The bucket refuses.** Make sure that the access key can list, read, write and delete in the bucket.
- **The disk is full.** Keep backups for fewer days, or send them to a bucket.

## An upgrade did not start

The upgrade prints the commands that go back to the version before. Run them. Then read the server's log to find the cause.

See [Upgrading](/docs/running/upgrading/#if-the-new-version-does-not-start).

## A job stopped

The **Jobs** card on the **Health** page shows each job that stopped after it failed many times, with the error. Correct the cause, then click **Run Again**.

## The passphrase is lost

Nobody can recover it. See [If you lose the passphrase](/docs/running/backups/#if-you-lose-the-passphrase).

## What the server's services are

| Service | What it does |
| --- | --- |
| `scribant` | The server. It runs as a user without privileges |
| `backups` | Takes the backups, checks each one and removes the old ones |
| `postgres` | The database, PostgreSQL 18 |
| `converter` | Makes previews of PDFs, Office files and videos. It has no network |
| `clamav` | The virus scanner, when mail with the outside world is on |

## If this page did not help

[Ask us](/help/). Tell us what you did and what happened, and give the server's version and the last lines of its log.
