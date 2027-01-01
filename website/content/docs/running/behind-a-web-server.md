---
title: Behind another web server
lead: A machine that already runs a web server on ports 80 and 443 can also run {{name}}. The server uses a port of its own, and the web server passes one kind of request on to it.
---

## What changes

- {{name}} listens on a port of its own, such as 8443.
- The apps use the address with the port: `scribant.example.org:8443`.
- The other web server passes the checks of Let's Encrypt on to {{name}}, so that the server can get its certificate.

The other web server does not handle the apps' connections. {{name}} ends TLS itself. See [Certificates](/docs/running/certificates/#why-the-server-holds-its-own-certificate).

## 1. Choose it in the installer

1. At the question **Its certificate**, choose **2**.
2. Give the port that {{name}} listens on. The installer suggests 8443.
3. Give the address where the other web server sends the checks of Let's Encrypt. The installer suggests `127.0.0.1:8081`.

## 2. Pass the checks on

Let's Encrypt asks for an address under `/.well-known/acme-challenge/` on port 80 of your domain. Make the other web server pass those requests on.

**Caddy:**

```caddy
http://scribant.example.org {
    reverse_proxy /.well-known/acme-challenge/* 127.0.0.1:8081
}
```

**nginx:**

```nginx
server {
    listen 80;
    server_name scribant.example.org;
    location /.well-known/acme-challenge/ {
        proxy_pass http://127.0.0.1:8081;
    }
}
```

## 3. Open the port

Open the port that {{name}} listens on, in the machine's firewall. The apps connect to it from the internet.

## 4. Give people the address with its port

An invitation holds the address, so people who join with a link or a QR code type nothing. A person who types the address must type the port too.

## If Let's Encrypt gives no certificate

1. Make sure that the DNS record for the name points at this machine.
2. Make sure that the other web server answers on port 80 for the name.
3. Tell the server to try again. The command shows the reason if it fails.

```sh
docker compose run --rm scribant retry-certificate
```

## If the other web server goes away

{{name}} can then answer the checks of Let's Encrypt itself, on port 80. The apps' address does not change.

1. Stop the other web server. Make sure that port 80 is free.
2. In `compose.override.yaml`, change `127.0.0.1:8081:8080` to `80:8080`.
3. Start the server again, and tell it to try.

```sh
docker compose up -d
docker compose run --rm scribant retry-certificate
```

Keep port 80 open: the server renews its certificate through it.
