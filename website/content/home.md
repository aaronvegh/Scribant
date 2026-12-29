# Your team's home for work, self-hosted.

{{name}} is one app for your team, on the Mac, the iPad and the iPhone. It does the work of a chat service, a mail host, a shared drive and a bug tracker, and it keeps all of it on a server that belongs to you.

Free and open source. The server runs on Linux with Docker. The apps are for the Mac, iPhone and iPad today, and Windows and Android are coming.

## What's in it

### Chat

Channels for the team and direct messages for everything else. Replies go in threads, so a long argument about dropping an old iOS version doesn't bury the rest of the day.

### Mail

This is your real email, at your own domain. Share an address like support@ and each customer who writes in gets a numbered ticket, with someone's name on it and a place for private notes that the customer never sees.

### Docs

Write a document together and comment in the margin, or suggest changes if it isn't yours to edit. Word files, PDFs and whatever else you have go in the same folders, and the older versions are kept.

### Issues

A bug list that you can also look at as a board. If a support ticket turns out to be a bug, link the two, and the issue shows which customers are waiting for the fix.

### Search

One search covers messages, mail, documents, files and issues, so you don't have to remember which app something was said in. It only turns up what you're allowed to see.

### Admin

Running the place doesn't take a terminal. Invite people, approve their devices, set the policies, keep an eye on backups and look up who changed what.

## Why run it yourself

### It's your server

Rent a small machine or use one you already have. Tell it when to make backups and it will open each one to check that it's good. When a new version comes out, upgrading is a single command.

### Nobody has a password

People join with an invitation link. After that, each Mac, iPad and iPhone has its own key, stored in hardware so that it can't be copied off. If someone leaves a laptop on a train, you remove the laptop.

### You can read the code

All of it is published under the AGPL. You're free to change it and run your own version. The server sends us no usage data.

## What's coming

### An assistant

Ask it what was decided about the release date, have it catch you up on a long thread, or let it draft the reply. It will see only what you can see. You'll choose the model it uses, including one on your own hardware.

### Your own apps

Every team has some odd process that no product quite covers. An SDK will let you build an app for it on the same server, using the people and permissions you already have. You'll also be able to describe the app and have the assistant build it.

### Windows and Android

The networking, storage and encryption are written once, in Rust, and aren't tied to Apple. That's the part the Windows and Android apps will be built on.

## Easy to get started

### Install the server

Run this on your machine and answer five questions. It takes about fifteen minutes.

### Get the apps

The Mac app is a download. The iPhone and iPad app comes through TestFlight for now.

### Invite your team

Send each person a link, which sets up their first device. They can add the others themselves.
