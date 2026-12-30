---
title: Move to a new address
lead: You can give your server a new address. The devices of your people move to it by themselves, and nobody has to join again.
---

## How it works

For a time, your server answers at two addresses. It tells each device the new one. The device connects there, and makes sure that the server is the one it knows. Then it uses the new address from that time on.

If the new address does not work, the devices continue to use the old one.

In this example, `old.example.org` becomes `new.example.org`. If your server uses a port other than 443, the port stays the same.

## 1. Point the new name at the server

1. In DNS, add a record for the new name. Keep the record for the old name.
2. If another web server passes the checks of Let's Encrypt on, make it do this for the new name also. See [Behind another web server](/docs/running/behind-a-web-server/).

## 2. Add the name to the certificate

With Let's Encrypt, open `config/server.toml` in the install directory. Add the new name to `domains`, in the `[tls]` part:

```toml
domains = ["new.example.org", "old.example.org"]
```

With a certificate of your own, use one that has the two names. See [Certificates](/docs/running/certificates/#3-a-certificate-of-your-own).

Then restart the server, and make sure that it answers at the new name:

```sh
docker compose restart scribant
curl https://new.example.org/healthz
```

The second command prints `ok`. If your server uses a port, put it after the name. If you see an error, wait a minute and try again. Do not continue until it prints `ok`.

## 3. Move

```sh
docker compose run --rm scribant address move --host old.example.org --to new.example.org
```

The devices that are connected move in a few seconds. The others move when they connect again. New invitations have the new address when the device that makes them has moved.

> [!NOTE]
> An app from before this version of {{name}} stays at the old address until it is updated.

## 4. Change your mail records

Do this only if your server sends and receives mail with other organisations.

1. In DNS, change the MX record of each mail domain to the new name.
2. In the SPF record, put the new name in place of the old one.
3. If `config/server.toml` has the old name as a `hostname`, change it, and restart the server.
4. If you use Mailgun's webhooks, change their address.

## 5. Remove the old address

See how many devices use each address:

```sh
docker compose run --rm scribant address list --host new.example.org
```

When no device uses the old address, remove it:

```sh
docker compose run --rm scribant address remove --host old.example.org
```

The server refuses while a device still uses the old address, because that device would have to join again. You can also remove a device that nobody uses, in **Admin**, **Devices**.

Then remove the old name from `domains`, and restart the server.
