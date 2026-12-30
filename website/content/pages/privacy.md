---
title: Privacy
lead: What this website, the help form, the demo and {{name}} itself send to us. It is little, and this page lists all of it.
---

## This website

This website is a set of files. It uses no cookies and no analytics. It loads nothing from other sites: the fonts, the search and the pictures all come from `{{domain}}`.

The button for night mode writes your choice in your browser's own storage, so that the next page looks the same. The choice is not sent to us.

The search runs in your browser. The words that you search for do not leave your computer.

The web server that sends you these pages sees the internet address of your computer, as every web server does. It can keep a log of requests for a short time, to find faults and to stop abuse.

## The help form

When you [ask a question](/help/), you send us these things:

- your name and your email address;
- what the question is about, and the question;
- your server's version, if you give it;
- a file, if you attach one.

The form sends them to our support mailbox as one email. The mailbox is on our own {{name}} server. The people who answer questions read it there. We use your email address only to answer you.

The form keeps nothing. It counts the questions that come from each internet address, for about one hour, so that nobody can flood the mailbox. It holds that count in memory only, and it does not write down who asked or what they asked.

We keep your question and our answer with our support mail. To have them deleted, ask us in a reply, and we delete them.

> [!WARNING]
> Do not put a master key's passphrase or an enrolment code in a question or in a file.

## The demo

When you [start a demo](/try/), you get a {{name}} server of your own, on our machine, for 24 hours. You give us no name and no email address.

What you write in the demo and the files that you add to it are on that server only. We do not read them. After 24 hours, or when you end the demo, we delete the server with everything in it. We keep no copy.

Your browser keeps a key to your demo in its own storage, so that the page can show the demo again. While the demo runs, we hold your internet address in memory, so that one person cannot take every demo. We do not write it down.

> [!NOTE]
> A demo is for trying the apps. Do not put real passwords or private files in it.

## Your server

Your team's messages, mail, documents and issues stay on the server that your team runs. We cannot read them, and the server sends us no telemetry.

A {{name}} server speaks to us in two cases only.

**The list of releases.** A few times each day, the server reads the list of releases from `{{domain}}`. It sends nothing about itself. To stop this, see [Upgrading](/docs/running/upgrading/#turn-the-check-for-releases-off).

**Notifications on the iPhone and iPad.** Apple delivers a notification only for the publisher of an app, so each server sends its notifications through our relay. For each notification, the relay gets three things: the phone's token from Apple, the id of the device, and the id of the notification. It never gets a name, a title or any content. The phone then reads the notification from your server. To turn this off, see [Notifications](/docs/running/notifications/).

## The apps

The apps speak to your server, and not to us, with two exceptions.

- The Mac app asks our update server if a new version is ready. The update server sees the internet address of your Mac and the version of the app.
- The iPhone and iPad app comes through TestFlight, which Apple runs. If the app stops unexpectedly, Apple can send us a report of the fault. The feedback that you choose to send through TestFlight also comes to us.

## Questions

To ask about any of this, use the [help form](/help/).
