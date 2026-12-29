---
title: Mail domains
lead: A mail domain is the part of an address after the @ sign. Add your domain and set its DNS records. Then you can give addresses on it.
---

## Before you start

Mail with the outside world must be on. See [Mail and its DNS](/docs/running/mail/).

## Add a domain

1. Open **Admin**, then **Mail Domains**.
2. Click **Add Domain…**.
3. Type the domain, such as `example.org`.
4. Click **Add Domain**.

A domain belongs to one organisation. The server refuses a domain that a different organisation on the same server has.

## The DNS records

The domain's page shows four records: MX, SPF, DKIM and DMARC. Each has its type, its name and its value, with a **Copy** button.

Make each record at the company that holds the DNS of the domain. Then click **Check Again**.

| Mark | What it means |
| --- | --- |
| Right | DNS has the record |
| Worth a look | The record works, but it is not as Admin wrote it |
| Wrong | DNS has no such record, or has a different one. Admin shows what DNS has |
| Not checked yet | Click **Check Again** |

A new record can take an hour to show.

## The state of a domain

| State | What it means |
| --- | --- |
| **Verified** | Every record works. Mail can be sent from the domain |
| **N records wrong** | Correct the records that are marked, then check again |
| **Not verified** | The records were not checked yet |

The server checks the records when you ask. If you change your DNS later, open the domain and click **Check Again**.

The number beside **Mail Domains** in the sidebar counts the domains that have a wrong record.

## Give addresses on the domain

The domain's page lists the addresses on it, and whose mailbox each one reaches.

You give an address in **People**: to a person, or to a shared mailbox such as `support@`. See [People and devices](/docs/administering/people-and-devices/#give-a-person-a-mail-address).

An address can be given only on a verified domain.

## Remove a domain

1. Remove each address on the domain, in **People**.
2. Open the domain, and click **Remove Domain…**, then **Remove**.

The server refuses to remove a domain that still has addresses.
