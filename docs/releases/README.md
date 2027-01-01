# Releases

Each file here is one release's notes, named for its version: `0.4.0.md`. The feed that servers read, the website and the release itself all take their words from it (decision 0191).

## The notes

```markdown
---
apps: 0.4.0
---
# Scribant 0.5.0

What the release is, in one line.

- A change, as a person running a server would want it said.
- Another.

## Anything else

Whatever follows the list is for the website's page alone.
```

- **The title** ends with the version.
- **The line after it** is what a server's Owner is shown when the release is waiting.
- **The list** is what changed, at most 50 lines of at most 500 bytes.
- **`apps`** is the oldest version of the Mac and iPhone apps that works with this server. Leave it out, with its `---` lines, when any app the protocol accepts will do.

`node scripts/release/feed.mjs check` reads every file here, as CI does.

## Cutting a release

1. In a pull request, raise `version` under `[workspace.package]` in `Cargo.toml`, run `cargo check` so `Cargo.lock` follows, and add `docs/releases/<version>.md`. Take the website's pictures again with `website/pictures.sh`, so that no page shows an old screen (decision 0193), and bring the pages in `website/content` up to date with what changed.
2. When it is merged and `main` is green, tag that commit and push the tag:

   ```sh
   git tag v0.5.0
   git push origin v0.5.0
   ```

3. Two workflows run from the tag. **Image** also publishes the release's source to the public repository (decision 0197). **Release** publishes the Mac app to Stable and the iPhone and iPad app to TestFlight, then adds that build to the public group and submits it to Apple's Beta App Review, with the notes' line and list as What to Test. Testers get it when Apple approves it. **Image** publishes the server's images as `0.5.0` and `latest`, then adds the release to the feed, signs it and puts it on the site.
4. `https://scribant.app/releases.json` now lists the release. A release from before the images were renamed leaves the list, because no server can upgrade to it. A server tells its Owners within six hours, and `./upgrade` installs it.

A tag such as `v0.5.0-beta.1` is a beta of the apps alone. No server release is made of it.

## The site's account

The feed reaches `scribant.app` over SFTP, by an account that lands in the folder the site serves. Its key, the host's key and `user@host` are the repository's `SITE_SSH_KEY`, `SITE_SSH_KNOWN_HOSTS` and `SITE_SSH_TARGET` secrets. After any of them changes, prove them from a runner:

```sh
gh workflow run "Site check"
```

It puts a small file in the folder, reads it back from the site, and removes it. It also signs in to the account that publishes the Mac app, with the `UPDATES_SSH_*` secrets, and checks that its folder is the one `updates.scribant.app` serves.
