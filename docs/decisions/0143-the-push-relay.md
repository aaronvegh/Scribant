# 0143: The push relay

- **Date:** 2026-11-30
- **Status:** Decided by Claude, as delegated. Aaron chose the relay's home and name earlier ([0120](0120-phase-3-scope.md)).
- **Spec sections:** 5.10, 6.1, 10.2
- **Plan:** phase-3-plan.md, step 7
- **Builds on:** [0006](0006-ios-app-shell.md), [0033](0033-notifications.md), [0120](0120-phase-3-scope.md)

## Question

Apple sends pushes only for the app's publisher, so every server sends its pushes through a relay we run (spec 5.10). The plan left these to settle:

1. What a server sends the relay, and how the server proves who it is.
2. How the relay talks to Apple.
3. What the relay keeps, and what it limits.
4. Where it runs on our instance, behind which TLS.

## Decision

### What a server sends

A push names four things and nothing more:

- the device's token, as hex;
- the push environment the app was built for: `production` for the App Store and TestFlight, `development` for a build from Xcode;
- the account's id;
- the notification's id.

The relay refuses a body with any other field. Apple is sent only the two ids, with the fixed fields that make iOS run the app's service extension:

```json
{ "aps": { "alert": { "loc-key": "PUSH_NEW_ACTIVITY" }, "mutable-content": 1, "sound": "default" },
  "a": "<account id>", "n": "<notification id>" }
```

The alert names a key in the app's own strings, so the relay sends no words. If the extension cannot fetch the notification in time, the app shows its own words for that key, in the person's language. Step 8 builds the extension and the words.

### How a server proves itself

- **Each server has a key of its own,** Ed25519, which `ring` already gives the tree. The public key names the server to the relay.
- **It registers the key once,** with a request signed by that key, and signs every push with it.
- **The signature covers the path, the time and the body's SHA-256,** under a context string of its own. It travels in three headers: `Coldline-Instance`, `Coldline-Date` and `Coldline-Signature`.
- **A request more than five minutes from the relay's clock is refused.** A push's signature is taken only once in that time, so a push cannot be sent again by whoever saw it.
- **Anyone may register,** because the Compose package uses our relay by default, and an org that runs its own server should not have to ask us first. A server learns a device's token only from a device enrolled with it, so registering gives nothing to wake. The limits below bound what one server, or one address, can do.

### Talking to Apple

- HTTP/2 over the `rustls` already in the tree, through `hyper`'s HTTP/2 support, which brings in `h2`. `h2` was already in the tree through OpenTelemetry's export.
- The relay signs Apple's provider token with Apple's push key, ES256, using the `p256` already in the tree. It makes a new token every 30 minutes, as Apple asks: no more often than every 20 minutes, and within the hour. When Apple says a token has expired, the relay makes a new one and tries once more.
- A wake-up expires after a day. A notification lasts 30 days on the server, but waking a phone a day late is no use.

### What the relay keeps

- **The keys of the servers registered,** each as an empty file named by the key, in its data folder. They are read at start.
- **No tokens, ids or content.** When Apple says a token is gone, the relay answers the server `410 Gone`, and the server forgets the token (step 8). Apple's answers `Unregistered`, `BadDeviceToken` and `DeviceTokenNotForTopic` all count as gone.
- **For five minutes, the signatures of pushes taken,** in memory, to refuse them a second time.

### What the relay limits

Each limit is a burst, then a steady rate. Each can be changed in the relay's settings:

| What | Burst | Then |
| --- | --- | --- |
| Pushes from one server | 600 | 300 a minute |
| Pushes to one device | 20 | 10 a minute |
| New keys from one address | 5 | 5 an hour |

Past a limit, the relay answers `429` with `Retry-After`. When Apple asks for fewer, the relay passes that on in the same way.

### Where it runs

- The relay is its own process, `coldline-push`, in the server's image, run as its own container (0120). It speaks plain HTTP on the instance's private network. Apple's key is given to it alone, as a Docker secret.
- **The instance's server is its front.** It already holds port 443 and gets its certificates with ACME. It gets one more, for `push.coldline.anilineapplications.com`, and passes requests for that name to the relay. The relay gets nothing else of the server's.
- The relay can move with the hosted service in Phase 5 without a change to what servers send.

### The server's side

These come with step 8, which first sends a push through the relay.

- The server makes its relay key the first time it needs one, and keeps it sealed with the master key, as it keeps the orgs' keys.
- The relay's address is a setting. In the Compose package it is ours, `https://push.coldline.anilineapplications.com`, by default.
- An Owner or Admin can turn mobile push off for the org (spec 10.2). Then the server sends the relay nothing for that org.

## Why

- A key per server, rather than a shared secret or an account with us, lets anyone's server use the relay with nothing to ask for. It also lets us refuse one server without affecting the others.
- Signing the body's digest, the path and the time, and taking a push once, means a request seen in transit can be neither changed, moved nor repeated.
- Keeping no tokens keeps the relay small, and a server already holds its devices' tokens.
- Putting the relay behind the server's own TLS adds one name to a certificate, rather than a second ACME client and a second port.

## Consequences

- On our instance the relay runs from `compose.push.yaml`, with the server as its front through `[push_front]` in its settings. `deploy/README.md` says how to set it up.
- The `coldline-push` crate holds the request, its signing, the client the server uses, and, with its `relay` feature, the relay and its connection to Apple. Spec 6.1 already names it.
- Its tests run against a stand-in for Apple's service, over HTTP/2 and TLS. They show that:
  - Apple is sent the account's id and the notification's and nothing more;
  - a server that has not registered is refused;
  - a token Apple reports gone is reported to the server;
  - a replayed or changed push is refused;
  - the limits hold.
- What the relay reads from a server is fuzzed weekly, as the `request` target.
- Aaron makes the Apple push key and gives it to the instance as a Docker secret. Claude handles none of the keys (0120).
- Spec 5.10 says this.
