---
title: Notifications on phones
lead: Your server sends notifications to iPhones and iPads through our push relay. Nothing needs to be set. This page says what the relay sees and how to turn it off.
---

## How a notification reaches a phone

Apple delivers notifications only for the publisher of an app. Because we publish the {{name}} app, each server sends its notifications through a relay that we run.

1. Your server tells the relay that a phone has a notification.
2. The relay asks Apple to wake the app on that phone.
3. The app gets the notification from your server, over its own connection.

## What the relay sees

The relay gets three things: the token that Apple gave the phone, the phone's device id, and the id of the notification.

The relay never gets the content. It does not see who wrote, what they wrote, or the name of a channel.

## Turn it off for your organisation

1. Open **Admin**, then **Policies**.
2. Turn **Push through the relay** off.

Notifications still show in the apps. Only the alerts that reach an iPhone or an iPad through Apple stop.

## Turn it off for the whole server

1. Add these lines at the end of `config/server.toml`.
2. Restart the server: `docker compose restart scribant`.

```toml
[push]
enabled = false
```

## What each person chooses

Each person chooses what to be told about, in **Settings**, then **Notifications**:

- **Everything**, **Mentions and direct messages**, or **Nothing**;
- quiet hours, with a time zone;
- a switch that mutes one device.

A conversation in Chat can have its own choice. See [Chat](/docs/using/chat/#notifications-for-one-conversation).
