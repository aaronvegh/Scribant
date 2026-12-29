---
title: What you need
lead: A machine with Docker, a domain name, and a place to keep one passphrase. This page lists each item.
---

## For the server

- **A Linux machine with Docker and Docker Compose version 2.** The server's images are made for 64-bit Intel and AMD processors (amd64) and for ARM processors (arm64).
- **At least 2 GB of memory and 20 GB of disk.** Mail from outside your team needs about 1.5 GB more memory, for the virus scanner.
- **A domain name for the server,** such as `scribant.example.org`. Its DNS record must point at the machine.
- **Port 443 open to the internet.** The apps connect on this port, and Let's Encrypt gives the server its certificate there.
- **A password manager.** The installer makes a passphrase for the server's master key. You must keep this passphrase.

> [!NOTE]
> If another web server on the machine holds port 443, {{name}} can use a different port. See [Behind another web server](/docs/running/behind-a-web-server/).

One machine of this size is enough for a team of up to a few hundred people.

## For mail with the outside world

Chat, Docs and Issues need nothing more. Mail between the people of your team also needs nothing more.

To send mail to other people and get mail from them, you also need:

- **A domain for mail addresses,** such as `example.org`, and access to its DNS records.
- **Port 25 open to the internet.** Some hosting companies block this port. Ask yours before you start.
- **A mail relay,** such as Mailgun. The server can send mail directly, but many mail providers refuse mail from a new machine.

You can add mail later. See [Mail and its DNS](/docs/running/mail/).

## For each person

- A Mac with macOS 26 or later, an iPhone with iOS 26 or later, or an iPad with iPadOS 26 or later.
- The {{name}} app. See [Getting the apps](/docs/getting-started/getting-the-apps/).

## What you do not need

- An account with us. Your server works by itself.
- A mail server of your own. {{name}} is the mail server.
- A database. The installer starts PostgreSQL beside the server.
