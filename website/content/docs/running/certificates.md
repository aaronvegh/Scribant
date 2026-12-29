---
title: Certificates
lead: The apps connect to your server over TLS, so the server needs a certificate for its address. The installer offers three ways to get one.
---

## Why the server holds its own certificate

{{name}} ends TLS itself. When a device signs in, its signature is bound to the TLS connection. A proxy that ends TLS in front of the server breaks this, and the devices cannot sign in.

For this reason, a web server in front of {{name}} can pass connections on, but it cannot hold the certificate.

## 1. Let's Encrypt, on port 443

This is the choice for most installs. The server asks Let's Encrypt for a certificate and renews it by itself.

You need port 443 open to the internet, and a DNS record for the server's address. Port 80 is not used.

## 2. Let's Encrypt, behind another web server

Use this choice when a web server on the machine holds ports 80 and 443. {{name}} listens on a different port, such as 8443. The other web server passes the checks of Let's Encrypt on to it.

See [Behind another web server](/docs/running/behind-a-web-server/).

## 3. A certificate of your own

Use this choice when your organisation has its own certificate authority, or buys its certificates.

1. Put the certificate and its key in the install directory before you run the installer. Name them `cert.pem` and `key.pem`.
2. In the installer, choose **3**.

The installer checks that the certificate and the key work together.

The installer copies the two files into `config/tls/` in the install directory.

You renew this certificate yourself:

1. Put the new certificate at `config/tls/cert.pem`, and its key at `config/tls/key.pem`.
2. Give the key to the server's user.
3. Restart the server.

```sh
sudo chown 10001:10001 config/tls/key.pem
sudo chmod 0600 config/tls/key.pem
docker compose restart scribant
```

### Make a key that works

Make an elliptic-curve key that names its curve:

```sh
openssl ecparam -name prime256v1 -genkey -noout | openssl pkcs8 -topk8 -nocrypt -out key.pem
```

> [!NOTE]
> On macOS, `openssl` is LibreSSL. Its `genpkey` command writes the curve's parameters in full, and TLS libraries refuse such keys. The command above works on macOS and on Linux.

### A certificate authority of your own

If a public authority did not sign the certificate, each device must trust your authority. When a person joins, they turn on **My organisation runs its own certificate authority** and give its certificate.

## Change the way later

The certificate settings are in the `[tls]` part of `config/server.toml`. After a change, restart the server with `docker compose restart scribant`.
