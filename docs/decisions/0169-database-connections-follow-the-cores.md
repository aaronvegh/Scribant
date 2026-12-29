# 0169: The server's database connections follow its cores

- **Date:** 2026-12-08
- **Status:** Decided by Claude, as delegated. Found when the large fixture org's build on our instance stopped (0167).
- **Spec sections:** 6.2
- **Builds on:** [0003](0003-rpc-layer.md), [0026](0026-job-queue.md), [0168](0168-each-change-wakes-only-those-it-concerns.md)

## Question

The server held at most 16 connections to PostgreSQL, a number fixed in `scribant-store`. Everything that reads or writes shares them: each RPC, each subscriber reading the events that concern it, each job. The server runs an RPC worker thread for each core (0003), and an instance's job workers besides.

The large org's build on our instance stopped after many hours with "pool timed out while waiting for an open connection": one call waited 30 seconds for a connection, with 16 teams writing and about 210 devices connected. Builds on the Mac had already logged connections slow to acquire. An org of 200 people, all connected, would wait the same way on a busy morning.

How many connections should the server hold?

## Decision

**A setting, `database_connections`, by default two for each core, at least 16 and at most 80.** `SCRIBANT_DATABASE_CONNECTIONS` overrides it, as for the other settings. It must be at least 4.

The `scribant` commands that run beside a server, such as `backup` and `restore`, keep 16; `scribant fixtures` runs a server of its own, so it follows the setting.

## Why

- **Two for each core** is the usual sizing of a pool when the database runs on the same machine: enough that every core has work while another connection waits on the disk, and not so many that they only wait on each other.
- **At least 16** keeps what a small machine had.
- **At most 80** leaves room under PostgreSQL's default limit of 100 for an administrator, a backup and `scribant` commands, on any machine. An instance that raises PostgreSQL's limit can raise this with it.

## Consequences

- `scribant-server`: the setting; the server connects with it.
- `scribant-store`: `Store::connect_with` takes the number; `Store::connect` keeps 16.
- `scribant-cli`: `scribant fixtures` connects with the setting.
- Spec 6.2 says so.
- The server changes, so our instance needs the new image once this is merged. On a machine of more than 8 cores it holds more connections than before, within PostgreSQL's limit.
