# The demo servers (our machine only)

Someone who wants to try the apps starts a demo on the website's Try page, and gets a server of their own for 24 hours, with a made-up company in it ([decision 0198](../../docs/decisions/0198-demo-servers.md)). This directory is an install of its own. It shares the server's image with our real install, and nothing else.

`desk` answers the Try page, builds the companies and passes each demo's port on. `place-1` to `place-10` each run one demo's server while someone has it, on a network with no way out. When a demo ends, the desk deletes its database and files, and builds another company in its place.

It needs Docker 28 or later: from there on, the places cannot reach the machine itself.

## Set it up

1. In DNS, point `demo.scribant.app` at the machine. In its firewall, open ports 9001 to 9010.
2. Copy this directory to the machine, such as to `~/scribant-demo`, and work there. `demo.toml` has the settings.
3. Make the secrets. The second is the review key: whoever has it can take a demo when the others are in use.

   ```sh
   mkdir -p secrets
   openssl rand -hex 24 > secrets/postgres_password
   openssl rand -hex 24 > secrets/review_key
   sudo chown 10001:10001 secrets/* && sudo chmod 0400 secrets/*
   ```

4. Have the machine's web server pass on the Try page's requests, inside the site's block. With Caddy:

   ```caddy
   reverse_proxy /try/demo 127.0.0.1:8092
   ```

   And have it answer for the demos' name: Let's Encrypt's challenge goes to the desk, and anything else to the Try page. TLS for the demos ends in each place, so the web server gets no certificate for this name.

   ```caddy
   http://demo.scribant.app {
       handle /.well-known/acme-challenge/* {
           reverse_proxy 127.0.0.1:8093
       }
       handle {
           redir https://scribant.app/try/
       }
   }
   ```

5. Start it: `docker compose up -d`. A company takes about a minute to build, one after another. `docker compose logs desk` says `a place is ready` for each.
6. `curl -s https://scribant.app/try/demo` then answers `{"free":true}`, once more places are ready than are kept.

The link for Apple's reviewers is `https://scribant.app/try/#review=` with the review key after it. What follows the `#` is never sent when the page is asked for, so no log holds it.

## Upgrade it

```sh
docker compose pull && docker compose up -d
```

Demos that people are in go on: the desk knows them again, and their servers start again on the new version.

## End everything

`docker compose down` stops it, and the demos with it; `docker compose up -d` goes on where it was. To begin again with nothing, stop it, then `docker compose down --volumes && sudo rm -r places`.
