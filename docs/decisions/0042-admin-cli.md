# 0042: `coldline admin`: the CLI as a device of its own, with its key in private files

- **Date:** 2026-11-15
- **Status:** Decided. Aaron left the technical choices to Claude.
- **Spec sections:** 5.3, 6.4, 10.1

## Question

Phase 1 step 11 asks for `coldline admin`, run from an enrolled Owner's or Admin's device, to invite, issue codes, revoke devices, manage groups and role mailboxes, create spaces and see the job queue. Spec 10.1 says the CLI "needs an enrolled device belonging to an Owner or Admin". Until now, `coldline` held only setup commands that run on the server's machine. The spec does not say:

- how the CLI becomes a device, and where it keeps its key;
- which tasks the server must offer that it does not yet;
- how people, groups and spaces are named on a command line;
- what happens to role mailboxes, whose type arrives with Mail (decision 0030).

## Decision

### The CLI is a device

`coldline enrol <org address> --code <code> --name <name>` enrols the CLI as a device of the person the code was issued to. It runs the client core, as the app does, with its own data directory, local store and key:

- **The org key's fingerprint is checked first.** The CLI shows the org's name and fingerprint and asks for confirmation. A script passes `--fingerprint`, as the admin gave it. Without a terminal and without `--fingerprint`, the CLI refuses rather than guess. A fingerprint that does not match enrols nothing.
- **`--ca <pem>`** trusts the org's own certificate authority, and **`--connect-to <ip:port>`** reaches the server at an address of its own, as for the app (spec 5.2).
- **`coldline accounts`** lists the orgs the CLI is enrolled in. **`coldline leave`** revokes the CLI's device in one of them, then removes that account's data and key from the machine.
- **Its data** is in `--data-dir` or `COLDLINE_CLI_DIR`. By default this is `~/Library/Application Support/Coldline CLI` on macOS, and `$XDG_DATA_HOME/coldline-cli` (`~/.local/share/coldline-cli`) elsewhere. With more than one account, `--account` or `COLDLINE_ACCOUNT` names one by org address or account id.

### Its key is a software key, in files only its owner can read

The CLI's device key and its local store's key are kept as SSH keeps keys: one file per secret, mode `0600`, in a directory of mode `0700`. The CLI refuses a file or directory that others can read. The device enrols as a **software** key, so it is listed as one, and org policy can refuse such devices (spec 5.3).

### Each command

An admin command signs in and waits up to 30 seconds for the connection and the directory. It then runs, and prints plain text, or JSON with `--json`. A command that changes objects through the outbox, such as creating a space, waits until the server has answered every change. If any change was refused, it says why, discards the refused changes, and fails. A device that is revoked, or a server that does not hold the pinned org key, fails at once with that reason.

People, groups and spaces are named by id, or by a name only one of them has, ignoring case. A name that two share is refused, listing their ids.

| Command | What it does | Who may (the server decides) |
| --- | --- | --- |
| `people` | Everyone, active or disabled, with their org roles | Owner, Admin |
| `invite <name>` | Adds a person, prints their code | Owner, Admin |
| `code <person>` | A new code, withdrawing the unused one | Owner, Admin |
| `disable` / `enable <person>` | Disabling revokes every device; enabling means enrolling again | Owner, Admin; an Owner for an Owner |
| `role add` / `role remove <person> <role>` | owner, admin or auditor | Owner |
| `devices [<person>]` | Everyone's devices, or one person's | Owner, Admin |
| `revoke <device>` | Revokes a device | Owner, Admin, or the device's own person |
| `groups`, `group create`, `group members`, `group add`, `group remove` | Groups and their direct members, people or groups | Owner, Admin |
| `spaces`, `space create <name> [--restricted] [--description] [--manager <who>]…` | Spaces; a new one, with Managers | As the app: whoever may create spaces |
| `jobs`, `job retry <id>` | The org's stopped jobs, and running one again | Owner, Admin |

### What the server adds

The `Admin` interface gains `orgRoles`, `setActive`, `assignOrgRole`, `removeOrgRole`, `createGroup`, `groupMembers`, `addToGroup`, `removeFromGroup`, `parkedJobs` and `retryJob`. Each call goes to the store's existing function, which checks the org action (`ManagePeople`, `AssignOrgRoles`, `ManageGroups` or `ManageJobs`). The store gains one read: who holds which org role, for Owners and Admins. The protocol's fuzz target already drives every method of the session, so these are fuzzed with the rest.

### The instance's own jobs

Decision 0026 said `coldline admin` shows the instance's own stopped jobs as well as the org's. A device belongs to an org, and the instance's jobs are no org's, so they are not shown through it. `coldline instance-jobs --config <server config>` lists them on the server's machine, beside the other commands that read the server's configuration.

### Role mailboxes wait for Mail

Role mailboxes are objects of the type `coldline.mail.mailbox`, which is declared with Mail in step 16 (decision 0030). There is nothing to manage before that type exists, and a command that manages something that does not exist would be a stub. Their commands therefore move to step 16, which declares the type and its role mailboxes.

### The image

The `coldline` binary in the server image is the same one, so it holds the device commands too. The CLI's local store is SQLCipher, which uses OpenSSL's libcrypto on Linux (decision 0017). The image's build therefore installs OpenSSL for the target architecture, and its runtime holds `libssl3`.

## Why

- **The CLI as a real device** means an admin's script goes through the same sign-in, the same checks and the same audit as the app. The spec allows no other path: there is no admin API key and no back door.
- **Private files, not a keychain.** On macOS the app's keys are in the data protection keychain, which needs the signed app's entitlement. A command-line binary has none. On a Linux server there is often no keyring that survives a restart, or none at all. Files private to their owner are what SSH, and most tools for scripting, rely on. Marking the device as a software key keeps that visible to the org, and policy can refuse it.
- **Names as well as ids** keep commands readable. Refusing a shared name never acts on the wrong person.
- **Waiting for the outbox** turns the client's asynchronous changes into a command that succeeds or fails, as a script needs.

## Consequences

- Spec 5.3 now says where the CLI keeps its software key; 10.1 lists the commands; 6.4 says where the instance's jobs are listed. Plan step 11 is done, and its role mailbox commands move to step 16.
- Step 14, Claude's client, builds on this device: `coldline enrol` with a code for Claude's own user.
- Anyone who can read the CLI's data directory as its owner can act as that device. That is the same as for an SSH key. A revoked device's files are useless.
- `crates/coldline-cli/tests/admin.rs` runs every command through the real binary against a real server and PostgreSQL. It checks:
  - a wrong fingerprint enrols nothing;
  - a non-Admin is refused, and an Admin cannot appoint Owners;
  - nested groups, and a group refused inside itself;
  - a restricted space reaches only its Manager;
  - devices are software keys, and a revoked device cannot sign in;
  - disabling revokes every device;
  - leaving revokes the device and removes its account;
  - stopped jobs are rerun;
  - the instance's own jobs are listed only on the server's machine.
