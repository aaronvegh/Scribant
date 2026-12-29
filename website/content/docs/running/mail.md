---
title: Mail and its DNS
lead: {{name}} can send mail to people outside your team and get mail from them. This page turns that on and sets the DNS records that other mail servers look for.
---

## Before you start

Mail between the people of your team works without this page. Do this page only for mail with the outside world.

You need the items under "For mail with the outside world" in [What you need](/docs/getting-started/what-you-need/#for-mail-with-the-outside-world).

## 1. Turn mail on, on the server

1. Connect to the server's machine, and go into the server's directory.
2. Put the SMTP password of your relay in a file there, named `relay-password.txt`.
3. Run `init-mail` with the details of your relay. This example is for Mailgun.
4. Delete the password file, and start the server again.

```sh
docker compose run --rm setup init-mail \
    --relay-host smtp.mailgun.org \
    --relay-username postmaster@mail.example.org \
    --relay-password-file relay-password.txt \
    --spf-include mailgun.org \
  && rm relay-password.txt \
  && docker compose up -d
```

If your own certificate gives the machine several names, or only a wildcard, the command stops and asks for one. Add `--hostname` and the server's address, and run it again.

The server now listens for mail on port 25, and starts a virus scanner. The scanner uses about 1.5 GB of memory.

Without `--relay-host`, the server sends mail directly from the machine's port 25. Many mail providers refuse such mail. A relay is better.

## 2. Open port 25

1. Open port 25 to the machine in its firewall.
2. From a different network, connect to the port.

```sh
nc -v scribant.example.org 25
```

The server answers with a line that begins `220`. If nothing answers, your hosting company blocks the port. Ask them to open it.

## 3. Add your mail domain

1. Open **Admin**, then **Mail Domains**.
2. Click **Add Domain…**.
3. Type the domain, such as `example.org`, and click **Add Domain**.

Admin shows four DNS records for the domain.

| Record | What it does |
| --- | --- |
| MX | Tells other servers where to send mail for the domain |
| SPF | Names the servers that can send mail from the domain |
| DKIM | Holds the key that proves your mail is yours |
| DMARC | Tells other servers what to do with mail that fails the two checks |

## 4. Set the DNS records

1. Sign in to the company that holds the DNS of your domain.
2. For each record in Admin, click **Copy** and make the record there.
3. In your relay's own settings, add the same domain. Make the records that the relay asks for.
4. Turn off click tracking and open tracking at the relay. Tracking changes the links in your mail.

## 5. Check the records

1. In Admin, on the domain's page, click **Check Again**.
2. Read each record's mark.

DNS changes can take an hour to show. A record that is wrong shows what DNS has now. When every record is right, the domain shows **Verified**.

Until then, Admin says "Mail cannot be sent from this domain yet."

## 6. Give people addresses

Each person who sends mail outside needs an address on a verified domain. See [Give a person a mail address](/docs/administering/people-and-devices/#give-a-person-a-mail-address).

For an address that a team answers together, such as `support@`, make a [shared mailbox](/docs/administering/people-and-devices/#shared-mailboxes).

## Who can send mail outside

The policy **Who can send mail outside the org** decides this. See [Policies](/docs/administering/policies/).

## Bounces through Mailgun

Mailgun keeps the bounces of the mail that it sends. To tell {{name}} about them, give the server the signing key of Mailgun's webhooks.

1. In Mailgun, find the HTTP webhook signing key, under Sending, then Webhooks.
2. Put the key in a file in the server's directory, named `signing-key.txt`.
3. Run these commands.

```sh
docker compose run --rm setup init-mailgun --signing-key-file signing-key.txt
rm signing-key.txt
docker compose up -d
```

4. In Mailgun's webhooks for the domain, add this address for **Permanent failure** and **Temporary failure**:

```
https://scribant.example.org/mail/relay/mailgun
```

When Mailgun cannot reach a recipient, the sender then sees "Not delivered" on the mail.
