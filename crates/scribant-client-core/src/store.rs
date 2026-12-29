//! The local store: one encrypted `SQLite` database per account (spec 5.11, 9.1).
//!
//! The database is SQLCipher, keyed with a random 32-byte key that lives in the platform's
//! keystore ([`crate::secrets`]). It holds:
//! - the account: the org, its pinned key, this device and its user, and where the server is;
//! - the cursor: the last sequence number fully applied (spec 5.6);
//! - the directory, as the server last sent it;
//! - the objects of the scopes the client holds, each with its ancestors;
//! - the annotations on those objects the user may see (decision 0028);
//! - the outbox ([`crate::outbox`]);
//! - uploads under way, and the index of the encrypted file cache ([`crate::files`]).
//!
//! Everything the server sends is applied in one local transaction, and is idempotent by
//! (object id, version), and for annotations by (annotation id, version): a replay never
//! applies anything twice (spec 5.6).

use std::path::{Path, PathBuf};

use rusqlite::{
    Connection, OpenFlags, OptionalExtension as _, Transaction, TransactionBehavior, params,
};
use scribant_model::{
    Annotation, AnnotationId, DeviceId, Object, ObjectId, OrgId, PrincipalId, PublicKey, State,
};
use serde::{Deserialize, Serialize};

use crate::error::{ClientError, Result};
use crate::secrets::Secret;
use crate::view::DirectoryView;

/// The database's file name inside an account's folder.
pub const DATABASE_FILE: &str = "local.db";

/// One version of the schema.
enum Migration {
    /// SQL run in the migration's transaction.
    Sql(&'static str),
    /// A table made again, which SQL alone cannot do: run in the migration's transaction
    /// with foreign keys off, as dropping the old table would otherwise delete what refers
    /// to it, and checked before it commits. The file is made smaller afterwards, the old
    /// table's pages being free.
    Rebuild(fn(&Transaction<'_>) -> Result<()>),
}

use Migration::{Rebuild, Sql};

/// The schema, one entry per version. Never edit an entry once released: add another.
const MIGRATIONS: &[Migration] = &[
    // 1: the first schema (Phase 0 step 7).
    Sql("
    CREATE TABLE account (
        id      INTEGER PRIMARY KEY CHECK (id = 1),
        record  TEXT NOT NULL
    );
    CREATE TABLE sync_state (
        id             INTEGER PRIMARY KEY CHECK (id = 1),
        cursor         INTEGER NOT NULL,
        directory_seq  INTEGER NOT NULL,
        directory      TEXT
    );
    INSERT INTO sync_state (id, cursor, directory_seq, directory) VALUES (1, 0, 0, NULL);
    CREATE TABLE scopes (
        scope  TEXT PRIMARY KEY
    ) WITHOUT ROWID;
    CREATE TABLE objects (
        id       BLOB PRIMARY KEY,
        parent   BLOB,
        type     TEXT NOT NULL,
        version  INTEGER NOT NULL,
        state    TEXT NOT NULL,
        object   TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX objects_parent ON objects (parent);
    CREATE TABLE ancestors (
        object    BLOB NOT NULL REFERENCES objects (id) ON DELETE CASCADE,
        ancestor  BLOB NOT NULL,
        depth     INTEGER NOT NULL,
        PRIMARY KEY (object, ancestor)
    ) WITHOUT ROWID;
    CREATE INDEX ancestors_ancestor ON ancestors (ancestor);
    CREATE TABLE outbox (
        seq         INTEGER PRIMARY KEY AUTOINCREMENT,
        id          BLOB NOT NULL UNIQUE,
        object      BLOB NOT NULL,
        mutation    TEXT NOT NULL,
        after       BLOB,
        outcome     TEXT,
        created_at  INTEGER NOT NULL
    );
    CREATE INDEX outbox_object ON outbox (object);
    "),
    // 2: annotations (Phase 1 step 3, decision 0028). They go with their object.
    Sql("
    CREATE TABLE annotations (
        id          BLOB PRIMARY KEY,
        object      BLOB NOT NULL REFERENCES objects (id) ON DELETE CASCADE,
        kind        TEXT NOT NULL,
        holder      BLOB,
        key         TEXT NOT NULL,
        version     INTEGER NOT NULL,
        annotation  TEXT NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX annotations_object ON annotations (object);
    "),
    // 3: files (Phase 1 step 6, decision 0031): uploads waiting or under way, with their
    // tickets, and the encrypted cache of downloaded files with its key.
    Sql("
    CREATE TABLE uploads (
        id            BLOB PRIMARY KEY,
        upload        BLOB,
        ticket        TEXT,
        expires_at    INTEGER,
        source        TEXT NOT NULL,
        source_size   INTEGER NOT NULL,
        source_mtime  INTEGER NOT NULL,
        name          TEXT NOT NULL,
        media_type    TEXT NOT NULL,
        sha256        BLOB NOT NULL,
        parent        BLOB,
        file          BLOB,
        sent          INTEGER NOT NULL,
        state         TEXT NOT NULL,
        error         TEXT,
        created_at    INTEGER NOT NULL,
        CHECK ((parent IS NULL) <> (file IS NULL)),
        CHECK ((upload IS NULL) = (ticket IS NULL))
    ) WITHOUT ROWID;
    CREATE TABLE cache_key (
        id   INTEGER PRIMARY KEY CHECK (id = 1),
        key  BLOB NOT NULL
    );
    CREATE TABLE cache_entries (
        file        BLOB NOT NULL,
        version     INTEGER NOT NULL,
        thumbnail   INTEGER NOT NULL,
        entry       TEXT NOT NULL UNIQUE,
        name        TEXT NOT NULL,
        media_type  TEXT NOT NULL,
        size        INTEGER NOT NULL,
        sha256      BLOB NOT NULL,
        complete    INTEGER NOT NULL,
        used_at     INTEGER NOT NULL,
        PRIMARY KEY (file, version, thumbnail)
    ) WITHOUT ROWID;
    "),
    // 4: notifications (Phase 1 step 8, decision 0033) are annotations of one kind, found by it.
    Sql("CREATE INDEX annotations_kind ON annotations (kind);"),
    // 5: conversations read back to their start (Phase 1 step 13, decision 0054). A resync
    // forgets what was read back, and with the conversation, this.
    Sql("
    CREATE TABLE history (
        container  BLOB PRIMARY KEY REFERENCES objects (id) ON DELETE CASCADE
    ) WITHOUT ROWID;
    ALTER TABLE sync_state ADD COLUMN resyncs INTEGER NOT NULL DEFAULT 0;
    "),
    // 6: external link previews the server fetched (Phase 1 step 13, decision 0055), by the
    // hash of their address, which names an image to the web view.
    Sql("
    CREATE TABLE link_previews (
        key         TEXT PRIMARY KEY,
        url         TEXT NOT NULL,
        fetched_at  INTEGER NOT NULL,
        preview     TEXT,
        image       BLOB,
        media_type  TEXT
    ) WITHOUT ROWID;
    "),
    // 7: objects found by type, for Chat's list of conversations (Phase 1 step 13).
    Sql("
    CREATE INDEX objects_type ON objects (type);
    "),
    // 8: the user's verbs on an object, as the server last gave them (decision 0059). They go
    // with the object.
    Sql("
    CREATE TABLE verbs (
        object    BLOB PRIMARY KEY REFERENCES objects (id) ON DELETE CASCADE,
        verbs     TEXT NOT NULL,
        asked_at  INTEGER NOT NULL
    ) WITHOUT ROWID;
    "),
    // 9: objects held in an older shape (decision 0064). Objects are held as the server sent
    // them, as JSON, and a client older than decision 0052 held them without
    // `inherits_capped`, which this client cannot read. What came from the server is
    // forgotten, with what goes with it, and the next sign-in takes it again whole. What the
    // device has yet to send is in the outbox, and stays.
    Sql("
    DELETE FROM objects;
    DELETE FROM scopes;
    UPDATE sync_state SET resyncs = resyncs + 1;
    "),
    // 10: files to attach (decision 0076). An upload may make a file with an id the client
    // chose, in the org's Attachments container, which the server names when it is begun:
    // `new_file`, with neither `parent` nor `file`.
    Sql("
    CREATE TABLE uploads_new (
        id            BLOB PRIMARY KEY,
        upload        BLOB,
        ticket        TEXT,
        expires_at    INTEGER,
        source        TEXT NOT NULL,
        source_size   INTEGER NOT NULL,
        source_mtime  INTEGER NOT NULL,
        name          TEXT NOT NULL,
        media_type    TEXT NOT NULL,
        sha256        BLOB NOT NULL,
        parent        BLOB,
        file          BLOB,
        new_file      BLOB UNIQUE,
        sent          INTEGER NOT NULL,
        state         TEXT NOT NULL,
        error         TEXT,
        created_at    INTEGER NOT NULL,
        CHECK ((parent IS NOT NULL) + (file IS NOT NULL) + (new_file IS NOT NULL) = 1),
        CHECK ((upload IS NULL) = (ticket IS NULL))
    ) WITHOUT ROWID;
    INSERT INTO uploads_new (id, upload, ticket, expires_at, source, source_size, source_mtime,
        name, media_type, sha256, parent, file, new_file, sent, state, error, created_at)
    SELECT id, upload, ticket, expires_at, source, source_size, source_mtime, name,
        media_type, sha256, parent, file, NULL, sent, state, error, created_at FROM uploads;
    DROP TABLE uploads;
    ALTER TABLE uploads_new RENAME TO uploads;
    "),
    // 11: a container's objects of one type, in id order (decision 0089). With an index on
    // each column alone, SQLite read a conversation's messages through `objects_type`, every
    // message in the org, and Chat's list and Home took over 100 ms. This one finds them
    // directly, and keeps them in id order, so the newest and a window are read without a
    // sort. It also does all `objects_parent` did.
    Sql("
    CREATE INDEX IF NOT EXISTS objects_parent_type ON objects (parent, type);
    DROP INDEX IF EXISTS objects_parent;
    "),
    // 12: external contacts the server named, so that mail from and to people outside names
    // them offline (decision 0100). A contact's address and name never change.
    Sql("
    CREATE TABLE IF NOT EXISTS contacts (
        id        BLOB PRIMARY KEY,
        address   TEXT NOT NULL,
        name      TEXT
    ) WITHOUT ROWID;
    "),
    // 13: collaborative documents (decision 0107). Every update the device has made or been
    // sent, in order, so a document opens offline; and how many edits the user has made to
    // each, and how many of those the server has stored, so that unsent ones are sent on the
    // next connection. They go only when the document is lost or purged: a resync forgets and
    // takes again the objects, not what is edited live.
    Sql("
    CREATE TABLE IF NOT EXISTS documents (
        id     BLOB PRIMARY KEY,
        edits  INTEGER NOT NULL DEFAULT 0,
        sent   INTEGER NOT NULL DEFAULT 0
    ) WITHOUT ROWID;
    CREATE TABLE IF NOT EXISTS document_updates (
        n         INTEGER PRIMARY KEY AUTOINCREMENT,
        document  BLOB NOT NULL,
        bytes     BLOB NOT NULL
    );
    CREATE INDEX IF NOT EXISTS document_updates_document ON document_updates (document, n);
    "),
    // 14: a new file with an id chosen on the device may go into a container named now, as an
    // image of a document imported does, as well as into the org's Attachments container
    // (decision 0111): `parent` and `new_file` together. A new version names only its file.
    Sql("
    CREATE TABLE uploads_new (
        id            BLOB PRIMARY KEY,
        upload        BLOB,
        ticket        TEXT,
        expires_at    INTEGER,
        source        TEXT NOT NULL,
        source_size   INTEGER NOT NULL,
        source_mtime  INTEGER NOT NULL,
        name          TEXT NOT NULL,
        media_type    TEXT NOT NULL,
        sha256        BLOB NOT NULL,
        parent        BLOB,
        file          BLOB,
        new_file      BLOB UNIQUE,
        sent          INTEGER NOT NULL,
        state         TEXT NOT NULL,
        error         TEXT,
        created_at    INTEGER NOT NULL,
        CHECK (CASE WHEN file IS NOT NULL THEN parent IS NULL AND new_file IS NULL
                    ELSE parent IS NOT NULL OR new_file IS NOT NULL END),
        CHECK ((upload IS NULL) = (ticket IS NULL))
    ) WITHOUT ROWID;
    INSERT INTO uploads_new SELECT id, upload, ticket, expires_at, source, source_size,
        source_mtime, name, media_type, sha256, parent, file, new_file, sent, state, error,
        created_at FROM uploads;
    DROP TABLE uploads;
    ALTER TABLE uploads_new RENAME TO uploads;
    "),
    // 15: when the user last opened each document or file on this device, for Docs' Recent
    // (decision 0112). It goes when the object is forgotten.
    Sql("
    CREATE TABLE IF NOT EXISTS docs_opened (
        object  BLOB PRIMARY KEY,
        at      INTEGER NOT NULL
    ) WITHOUT ROWID;
    "),
    // 16: text and Markdown files edited in Docs (decision 0115). An upload may be an edit,
    // whose content waits in the cache; each file being edited keeps the version its edit
    // builds on, that version's SHA-256, and the name and type it is saved under.
    Sql("
    ALTER TABLE uploads ADD COLUMN edit INTEGER NOT NULL DEFAULT 0;
    CREATE TABLE IF NOT EXISTS text_edits (
        file        BLOB PRIMARY KEY,
        base        INTEGER NOT NULL,
        name        TEXT NOT NULL,
        media_type  TEXT NOT NULL,
        sha256      BLOB NOT NULL
    ) WITHOUT ROWID;
    "),
    // 17: the root's fixed containers, which the server left out of a snapshot. Until it was
    // put right, a snapshot of the org root held the Mail and Attachments containers only for
    // the org's owner, though every member may view them (decisions 0065 and 0076). A device
    // that joined after they were made never held them, and could keep nothing on the Mail
    // container: a draft, a folder, a label. Nothing tells such a device what it lacks, so
    // what came from the server is forgotten, as in 9, and the next sign-in takes it again
    // whole. What the device has yet to send is in the outbox, and stays.
    Sql("
    DELETE FROM objects;
    DELETE FROM scopes;
    UPDATE sync_state SET resyncs = resyncs + 1;
    "),
    // 18: who made each object, and whether it is a notice, as columns of its own, with an
    // index that counts a conversation's unread messages without reading one (spec 9.4).
    // Counting them read and parsed each message after the read mark, and in the large org
    // Chat's list and Home took over 400 ms, every time anything changed. SQLite counts from an
    // index alone only through plain columns, not through expressions on `object`.
    Sql("
    ALTER TABLE objects ADD COLUMN author TEXT;
    ALTER TABLE objects ADD COLUMN notice INTEGER NOT NULL DEFAULT 0;
    UPDATE objects SET author = json_extract(object, '$.created_by'),
        notice = json_extract(object, '$.body.notice') IS NOT NULL;
    CREATE INDEX IF NOT EXISTS objects_unread ON objects (parent, type, state, notice, id, author);
    "),
    // 19: a count of the changes to what Issues' views are made from: spaces, Issues' objects
    // and the outbox (spec 9.4). Triggers keep it, on every write by any connection, so the
    // views are made again only when it moves, not when a message arrives. In the large org
    // making them read 1,353 issues and 1,545 comments, 95 ms on the Mac, for Home on every
    // change anywhere.
    Sql("
    CREATE TABLE IF NOT EXISTS changed (
        area  TEXT PRIMARY KEY,
        n     INTEGER NOT NULL
    ) WITHOUT ROWID;
    INSERT OR IGNORE INTO changed (area, n) VALUES ('issues', 0);
    CREATE TRIGGER IF NOT EXISTS issues_object_made AFTER INSERT ON objects
        WHEN NEW.type = 'coldline.space' OR NEW.type LIKE 'coldline.issues.%'
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'issues'; END;
    CREATE TRIGGER IF NOT EXISTS issues_object_changed AFTER UPDATE ON objects
        WHEN NEW.type = 'coldline.space' OR NEW.type LIKE 'coldline.issues.%'
            OR OLD.type = 'coldline.space' OR OLD.type LIKE 'coldline.issues.%'
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'issues'; END;
    CREATE TRIGGER IF NOT EXISTS issues_object_gone AFTER DELETE ON objects
        WHEN OLD.type = 'coldline.space' OR OLD.type LIKE 'coldline.issues.%'
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'issues'; END;
    CREATE TRIGGER IF NOT EXISTS issues_outbox_made AFTER INSERT ON outbox
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'issues'; END;
    CREATE TRIGGER IF NOT EXISTS issues_outbox_changed AFTER UPDATE ON outbox
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'issues'; END;
    CREATE TRIGGER IF NOT EXISTS issues_outbox_gone AFTER DELETE ON outbox
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'issues'; END;
    "),
    // 20: direct conversations the server answered with another, which the people already had
    // (spec 8.2): the id this client chose, and the conversation it became. What was queued for
    // the first went to the second, and so does what is queued for it or read by it later.
    Sql("
    CREATE TABLE IF NOT EXISTS moved (
        from_id  BLOB PRIMARY KEY,
        to_id    BLOB NOT NULL
    ) WITHOUT ROWID;
    "),
    // 21: when each conversation's place in Chat's list last changed (spec 9.4): the
    // conversation, its messages, or the user's read mark, membership or star on it. Triggers
    // number every such write, by any connection, from a count kept in `changed`, so the list
    // reads again only the conversations changed since it was last made, not the hundreds of a
    // large org on every change.
    Sql("
    INSERT OR IGNORE INTO changed (area, n) VALUES ('chat', 0);
    CREATE TABLE IF NOT EXISTS chat_changed (
        conversation  BLOB PRIMARY KEY,
        n             INTEGER NOT NULL
    ) WITHOUT ROWID;
    CREATE INDEX IF NOT EXISTS chat_changed_since ON chat_changed (n);
    CREATE TRIGGER IF NOT EXISTS chat_message_made AFTER INSERT ON objects
        WHEN NEW.type = 'coldline.chat.message'
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT NEW.parent, (SELECT n FROM changed WHERE area = 'chat') WHERE NEW.parent IS NOT NULL
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_message_changed AFTER UPDATE ON objects
        WHEN NEW.type = 'coldline.chat.message' OR OLD.type = 'coldline.chat.message'
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT NEW.parent, (SELECT n FROM changed WHERE area = 'chat') WHERE NEW.parent IS NOT NULL
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
            INSERT INTO chat_changed (conversation, n)
                SELECT OLD.parent, (SELECT n FROM changed WHERE area = 'chat') WHERE OLD.parent IS NOT NULL
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_message_gone AFTER DELETE ON objects
        WHEN OLD.type = 'coldline.chat.message'
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT OLD.parent, (SELECT n FROM changed WHERE area = 'chat') WHERE OLD.parent IS NOT NULL
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_conversation_made AFTER INSERT ON objects
        WHEN NEW.type IN ('coldline.chat.channel', 'coldline.chat.direct')
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT NEW.id, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_conversation_changed AFTER UPDATE ON objects
        WHEN NEW.type IN ('coldline.chat.channel', 'coldline.chat.direct')
            OR OLD.type IN ('coldline.chat.channel', 'coldline.chat.direct')
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT NEW.id, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_conversation_gone AFTER DELETE ON objects
        WHEN OLD.type IN ('coldline.chat.channel', 'coldline.chat.direct')
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT OLD.id, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_mark_made AFTER INSERT ON annotations
        WHEN NEW.kind IN ('coldline.chat.read', 'coldline.chat.membership', 'coldline.chat.starred')
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT NEW.object, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_mark_changed AFTER UPDATE ON annotations
        WHEN NEW.kind IN ('coldline.chat.read', 'coldline.chat.membership', 'coldline.chat.starred')
            OR OLD.kind IN ('coldline.chat.read', 'coldline.chat.membership', 'coldline.chat.starred')
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT NEW.object, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
            INSERT INTO chat_changed (conversation, n)
                SELECT OLD.object, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    CREATE TRIGGER IF NOT EXISTS chat_mark_gone AFTER DELETE ON annotations
        WHEN OLD.kind IN ('coldline.chat.read', 'coldline.chat.membership', 'coldline.chat.starred')
        BEGIN
            UPDATE changed SET n = n + 1 WHERE area = 'chat';
            INSERT INTO chat_changed (conversation, n)
                SELECT OLD.object, (SELECT n FROM changed WHERE area = 'chat') WHERE true
                ON CONFLICT (conversation) DO UPDATE SET n = excluded.n;
        END;
    "),
    // 22: a count of the changes to what Docs' views are made from (spec 9.4): spaces, Docs'
    // and files' objects, and the user's stars. Kept by triggers, on every write by any
    // connection, so the views read them again only when it moves, not when a message arrives.
    Sql("
    INSERT OR IGNORE INTO changed (area, n) VALUES ('docs', 0);
    CREATE TRIGGER IF NOT EXISTS docs_object_made AFTER INSERT ON objects
        WHEN NEW.type IN ('coldline.space', 'coldline.files.my_files', 'coldline.docs.templates',
            'coldline.files.folder', 'coldline.docs.document', 'coldline.files.file',
            'coldline.attachments')
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'docs'; END;
    CREATE TRIGGER IF NOT EXISTS docs_object_changed AFTER UPDATE ON objects
        WHEN NEW.type IN ('coldline.space', 'coldline.files.my_files', 'coldline.docs.templates',
            'coldline.files.folder', 'coldline.docs.document', 'coldline.files.file',
            'coldline.attachments')
            OR OLD.type IN ('coldline.space', 'coldline.files.my_files', 'coldline.docs.templates',
            'coldline.files.folder', 'coldline.docs.document', 'coldline.files.file',
            'coldline.attachments')
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'docs'; END;
    CREATE TRIGGER IF NOT EXISTS docs_object_gone AFTER DELETE ON objects
        WHEN OLD.type IN ('coldline.space', 'coldline.files.my_files', 'coldline.docs.templates',
            'coldline.files.folder', 'coldline.docs.document', 'coldline.files.file',
            'coldline.attachments')
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'docs'; END;
    CREATE TRIGGER IF NOT EXISTS docs_star_made AFTER INSERT ON annotations
        WHEN NEW.kind = 'coldline.docs.starred'
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'docs'; END;
    CREATE TRIGGER IF NOT EXISTS docs_star_changed AFTER UPDATE ON annotations
        WHEN NEW.kind = 'coldline.docs.starred' OR OLD.kind = 'coldline.docs.starred'
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'docs'; END;
    CREATE TRIGGER IF NOT EXISTS docs_star_gone AFTER DELETE ON annotations
        WHEN OLD.kind = 'coldline.docs.starred'
        BEGIN UPDATE changed SET n = n + 1 WHERE area = 'docs'; END;
    "),
    // 23: annotations by kind with their objects, so a view finds those of one kind inside a
    // container from the index alone: a channel's pins among the org's thousand read 4 ms of
    // rows without it. It covers what the index by kind alone did.
    Sql("
    CREATE INDEX IF NOT EXISTS annotations_kind_object ON annotations (kind, object);
    DROP INDEX IF EXISTS annotations_kind;
    "),
    // 24: what the user opened on this device, newest last, whose scopes it keeps while they
    // are among the most recent (decision 0184).
    Sql("
    CREATE TABLE IF NOT EXISTS opened (
        scope  TEXT PRIMARY KEY,
        at     INTEGER NOT NULL
    ) WITHOUT ROWID;
    INSERT OR IGNORE INTO changed (area, n) VALUES ('issues', 0);
    CREATE TRIGGER IF NOT EXISTS directory_changed AFTER UPDATE OF directory ON sync_state
        BEGIN UPDATE changed SET n = n + 1 WHERE area IN ('issues', 'docs'); END;
    "),
    // 25: objects in a table with rowids (decision 0184's measuring). A table without them
    // keeps its rows inside its index's pages, which hold about 1 KB of a row and spill the
    // rest to an overflow page of its own; most messages and mail items are larger, so on the
    // large org's devices four of every five pages of `objects` were overflow, a fifth full.
    // With rowids a row of up to about 4 KB stays in its page. The indexes end with `id`, as
    // they did implicitly, so that what they ordered by id they still do.
    Rebuild(objects_with_rowids),
    // 26: what is cached of a file goes when the device stops holding the file (spec 5.11):
    // when it is purged from the trash (spec 4.7), or the person can no longer view it (spec
    // 5.6). The cache's row goes with the object, and its sealed bytes are named here until
    // they are removed from the disk.
    Sql("
    CREATE TABLE IF NOT EXISTS cache_gone (entry TEXT PRIMARY KEY) WITHOUT ROWID;
    CREATE TRIGGER IF NOT EXISTS objects_cache_gone AFTER DELETE ON objects
    BEGIN
        INSERT OR IGNORE INTO cache_gone (entry)
            SELECT entry FROM cache_entries WHERE file = OLD.id;
        DELETE FROM cache_entries WHERE file = OLD.id;
    END;
    "),
    // 27: when this device was last signed in to its org, in seconds: an org may have a
    // device that stays away too long delete what it holds (spec 5.11, 10.2).
    Rebuild(seen_at_column),
];

/// Adds `sync_state.seen_at`, unless it is there: a column cannot be added twice.
fn seen_at_column(tx: &Transaction<'_>) -> Result<()> {
    let there: bool = tx
        .query_row(
            "SELECT count(*) > 0 FROM pragma_table_info('sync_state') WHERE name = 'seen_at'",
            [],
            |r| r.get(0),
        )
        .map_err(storage)?;
    if !there {
        tx.execute_batch("ALTER TABLE sync_state ADD COLUMN seen_at INTEGER")
            .map_err(storage)?;
    }
    Ok(())
}

/// A container's newest objects of a type, through `objects_parent_type` (decision 0089).
const NEWEST_CHILDREN: &str = "SELECT object FROM objects \
     WHERE parent = ?1 AND type = ?2 AND state = 'live' AND id >= ?3 \
     ORDER BY id DESC LIMIT ?4";

/// Objects of a type below an ancestor but not directly in it, from an id on. CROSS JOIN fixes
/// the order: from the ancestor's descendants since then, through `ancestors_ancestor`, not
/// from every object of the type.
const DEEPER_SINCE: &str = "SELECT o.object FROM ancestors a CROSS JOIN objects o \
     ON o.id = a.object \
     WHERE a.ancestor = ?1 AND a.object >= ?2 AND o.parent IS NOT ?1 \
     AND o.type = ?3 AND o.state = 'live' \
     AND json_extract(o.object, '$.body.also_in_channel') IS 1";

/// A container's live children, each with who made it and when, read without the rest of it.
const MADE: &str = "SELECT id, author, json_extract(object, '$.created_at') FROM objects \
     WHERE parent = ?1 AND state = 'live'";

/// A page read back from a container past its window (decision 0054).
#[derive(Debug, Clone, Default)]
pub struct HistoryPage {
    /// Its objects: children of the container, and everything below them.
    pub objects: Vec<Object>,
    /// The annotations on them.
    pub annotations: Vec<Annotation>,
    /// Whether nothing older remains.
    pub start: bool,
}

/// What a device holds, for measuring it (spec 9.4, decision 0184).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Holdings {
    /// The database file's size, and how much of it is free pages kept for later writes.
    pub file_bytes: u64,
    /// Of `file_bytes`, the free pages.
    pub free_bytes: u64,
    /// The scopes held: containers, single objects, and whether the `own` scope is one.
    pub containers: u64,
    /// Single objects held as scopes of their own.
    pub single_objects: u64,
    /// Whether the `own` scope is held.
    pub own: bool,
    /// Objects by type, largest first: how many, and their stored size.
    pub objects: Vec<HeldKind>,
    /// Annotations by kind, largest first.
    pub annotations: Vec<HeldKind>,
    /// Each table and index by the pages it takes, largest first, where SQLite was built to
    /// tell; `count` is its pages.
    pub tables: Vec<HeldKind>,
}

/// How many of one type or kind a device holds, and the bytes their stored JSON takes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeldKind {
    /// The type or kind.
    pub name: String,
    /// How many.
    pub count: u64,
    /// The bytes of their stored JSON, without the indexes over them.
    pub bytes: u64,
}

/// What the client knows about its account (spec 5.3): who it is, and which server.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AccountRecord {
    /// The org.
    pub org: OrgId,
    /// The org's name, as the directory last gave it.
    pub org_name: String,
    /// The org address, such as `scribant.example.gov`.
    pub host: String,
    /// The port.
    pub port: u16,
    /// An address to connect to instead of resolving `host`, which still names the server for
    /// TLS and HTTP.
    #[serde(default)]
    pub connect_to: Option<std::net::SocketAddr>,
    /// Certificates to trust besides the system's, DER-encoded.
    pub extra_roots: Vec<Vec<u8>>,
    /// The org's signing key, pinned at enrolment, as an uncompressed SEC1 point.
    pub org_key: Vec<u8>,
    /// This device.
    pub device: DeviceId,
    /// Its user.
    pub user: PrincipalId,
    /// The user's name, as the directory last gave it; empty until the directory arrives.
    #[serde(default)]
    pub user_name: String,
    /// Whether this device has yet to sign in for the first time because its org approves
    /// each new device (spec 10.2). Until it has, it holds nothing of the org.
    #[serde(default)]
    pub pending: bool,
}

impl AccountRecord {
    /// The pinned org key.
    ///
    /// # Errors
    /// If the stored key is not a valid point, which would mean the database is damaged.
    pub fn org_key(&self) -> Result<PublicKey> {
        PublicKey::from_sec1(&self.org_key)
            .map_err(|_| ClientError::Storage("the pinned org key is damaged".into()))
    }
}

/// A part of the org the client keeps up to date (spec 5.6).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "id", rename_all = "camelCase")]
pub enum Scope {
    /// A container and everything below it, live or in the trash.
    Container(ObjectId),
    /// One object.
    Object(ObjectId),
    /// Each object the user holds an annotation on, wherever it is (decision 0184).
    Own,
}

impl Scope {
    fn key(self) -> Result<String> {
        serde_json::to_string(&self).map_err(storage)
    }
}

/// Begins a transaction that writes. It takes the write lock at once, waiting up to the busy
/// timeout while another connection or process writes. A transaction begun as a read fails at
/// once instead when it comes to write after another has written: SQLite cannot make a stale
/// read lock a write lock, and the busy timeout does not apply.
///
/// # Errors
/// If the lock is not had within the busy timeout.
pub(crate) fn write(conn: &mut Connection) -> Result<Transaction<'_>> {
    conn.transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(storage)
}

pub(crate) fn storage(error: impl std::fmt::Display) -> ClientError {
    ClientError::Storage(error.to_string())
}

pub(crate) fn id_bytes(id: ObjectId) -> [u8; 16] {
    *id.as_uuid().as_bytes()
}

pub(crate) fn id_from(bytes: &[u8]) -> Result<ObjectId> {
    uuid::Uuid::from_slice(bytes)
        .map(ObjectId::from_uuid)
        .map_err(storage)
}

pub(crate) fn int(n: u64) -> Result<i64> {
    i64::try_from(n).map_err(|_| ClientError::Storage(format!("{n} is out of range")))
}

pub(crate) fn uint(n: i64) -> Result<u64> {
    u64::try_from(n).map_err(|_| ClientError::Storage(format!("{n} is out of range")))
}

const fn state_name(state: State) -> &'static str {
    match state {
        State::Live => "live",
        State::Trashed => "trashed",
        State::Purged => "purged",
    }
}

/// A change to an annotation, as an event delivers it (decision 0028).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AnnotationUpdate {
    /// It is now this.
    Set(Annotation),
    /// It is gone.
    Cleared(AnnotationId),
}

/// One account's local database.
pub struct LocalStore {
    pub(crate) conn: Connection,
    path: PathBuf,
    /// Mail's views made from one reading of the store, kept until the store changes: a
    /// pass of live queries makes several views from it (decision 0089).
    pub(crate) mailroom: crate::mail::MailroomCache,
    /// Issues' views made from one reading of the store, kept until what they are made from
    /// changes (migration 19).
    pub(crate) tracker: crate::issues::TrackerCache,
    /// Chat's list's conversations as last read, each read again once marked changed
    /// (migration 21).
    pub(crate) chat_list: crate::conversations::ChatListCache,
    /// What Docs' views are made from, kept until migration 22's count moves.
    pub(crate) shelf: crate::browser::ShelfCache,
}

impl std::fmt::Debug for LocalStore {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("LocalStore")
            .field("path", &self.path)
            .finish_non_exhaustive()
    }
}

impl LocalStore {
    /// Opens, or creates, the database in `folder`, encrypted with `key`.
    ///
    /// # Errors
    /// [`ClientError::Storage`] if it cannot be opened, if `key` is not its key, or if its
    /// schema is newer than this client knows.
    pub fn open(folder: &Path, key: &Secret) -> Result<Self> {
        Self::open_at(folder, key, MIGRATIONS.len())
    }

    /// Opens the database with its schema brought up to `version`, which only a test asks
    /// to be less than this client's.
    fn open_at(folder: &Path, key: &Secret, version: usize) -> Result<Self> {
        std::fs::create_dir_all(folder).map_err(storage)?;
        let path = folder.join(DATABASE_FILE);
        let conn = Connection::open_with_flags(
            &path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(storage)?;
        // A raw 256-bit key, so SQLCipher derives nothing from a passphrase.
        let hex = key.to_hex();
        let pragma = zeroize::Zeroizing::new(format!("PRAGMA key = \"x'{}'\";", hex.as_str()));
        conn.execute_batch(&pragma).map_err(storage)?;
        // The first real read fails if the key is wrong.
        conn.query_row("SELECT count(*) FROM sqlite_master", [], |_| Ok(()))
            .map_err(|e| ClientError::Storage(format!("cannot open the local database: {e}")))?;
        // Every page read from disk is decrypted, so the views keep up to 32 MB of them in
        // memory, not SQLite's 2 MB: in the large org's 220 MB store a channel's newest 50
        // messages took 10 ms with the default, 5 with this (spec 9.4). The log is cut back to
        // 64 MB once written through, rather than kept at its largest after a long catch-up.
        conn.execute_batch(
            "PRAGMA cipher_memory_security = ON;
             PRAGMA journal_mode = WAL;
             PRAGMA synchronous = NORMAL;
             PRAGMA foreign_keys = ON;
             PRAGMA cache_size = -32768;
             PRAGMA journal_size_limit = 67108864;",
        )
        .map_err(storage)?;
        // The views run the same few reads over and over: kept prepared (spec 9.4).
        conn.set_prepared_statement_cache_capacity(64);
        let mut store = Self {
            conn,
            path,
            mailroom: crate::mail::MailroomCache::default(),
            tracker: crate::issues::TrackerCache::default(),
            chat_list: crate::conversations::ChatListCache::default(),
            shelf: crate::browser::ShelfCache::default(),
        };
        store.migrate(version)?;
        Ok(store)
    }

    fn migrate(&mut self, until: usize) -> Result<()> {
        let version: i64 = self
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(storage)?;
        let version = usize::try_from(version).map_err(storage)?;
        if version > MIGRATIONS.len() {
            return Err(ClientError::Storage(format!(
                "the local database is at schema {version}, newer than this client ({})",
                MIGRATIONS.len()
            )));
        }
        let mut rebuilt = false;
        for (i, migration) in MIGRATIONS.iter().enumerate().take(until).skip(version) {
            if let Rebuild(rebuild) = migration {
                // Only outside a transaction does this take effect.
                self.conn
                    .execute_batch("PRAGMA foreign_keys = OFF;")
                    .map_err(storage)?;
                let done = self.migrate_one(i, |tx| {
                    rebuild(tx)?;
                    foreign_keys_hold(tx)
                });
                self.conn
                    .execute_batch("PRAGMA foreign_keys = ON;")
                    .map_err(storage)?;
                rebuilt |= done?;
            } else if let Sql(sql) = migration {
                self.migrate_one(i, |tx| tx.execute_batch(sql).map_err(storage))?;
            }
        }
        if rebuilt {
            self.compact();
        }
        Ok(())
    }

    /// Runs migration `i` in a transaction of its own, unless another process on the same
    /// folder ran it while this one waited. Returns whether this one ran it.
    fn migrate_one(
        &mut self,
        i: usize,
        run: impl FnOnce(&Transaction<'_>) -> Result<()>,
    ) -> Result<bool> {
        let tx = write(&mut self.conn)?;
        let now: i64 = tx
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .map_err(storage)?;
        if usize::try_from(now).map_err(storage)? > i {
            return Ok(false);
        }
        run(&tx)?;
        tx.execute_batch(&format!("PRAGMA user_version = {}", i + 1))
            .map_err(storage)?;
        tx.commit().map_err(storage)?;
        Ok(true)
    }

    /// Rewrites the file to the size of what it holds, after much was deleted: SQLite keeps
    /// the pages it freed for later writes. VACUUM copies what is left into the log, and the
    /// checkpoint writes it back and empties the log, so that neither file stays at the old
    /// size. That it cannot be done now, as when another process is reading, is only logged:
    /// the pages are used again as the store grows.
    pub(crate) fn compact(&self) {
        if let Err(error) = self
            .conn
            .execute_batch("VACUUM; PRAGMA wal_checkpoint(TRUNCATE);")
        {
            tracing::warn!(path = %self.path.display(), %error, "the database could not be made smaller");
        }
    }

    /// Deletes the database in `folder`, with its journal files. Missing files are not an
    /// error. Called on revocation and when the account is removed (spec 5.11).
    ///
    /// # Errors
    /// If a file exists but cannot be deleted.
    pub fn delete_files(folder: &Path) -> Result<()> {
        for name in [
            DATABASE_FILE.to_owned(),
            format!("{DATABASE_FILE}-wal"),
            format!("{DATABASE_FILE}-shm"),
            format!("{DATABASE_FILE}-journal"),
        ] {
            match std::fs::remove_file(folder.join(name)) {
                Ok(()) => {}
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(e) => return Err(storage(e)),
            }
        }
        Ok(())
    }

    // -- The account --------------------------------------------------------------------

    /// The account, once enrolled.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn account(&self) -> Result<Option<AccountRecord>> {
        let record: Option<String> = self
            .conn
            .query_row("SELECT record FROM account WHERE id = 1", [], |r| r.get(0))
            .optional()
            .map_err(storage)?;
        record
            .map(|r| serde_json::from_str(&r).map_err(storage))
            .transpose()
    }

    /// Records the account.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn set_account(&self, account: &AccountRecord) -> Result<()> {
        let record = serde_json::to_string(account).map_err(storage)?;
        self.conn
            .execute(
                "INSERT INTO account (id, record) VALUES (1, ?1) \
                 ON CONFLICT (id) DO UPDATE SET record = excluded.record",
                [record],
            )
            .map_err(storage)?;
        Ok(())
    }

    // -- Sync state ---------------------------------------------------------------------

    /// The last sequence number fully applied (spec 5.6); 0 before the first sync.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn cursor(&self) -> Result<u64> {
        let cursor: i64 = self
            .conn
            .query_row("SELECT cursor FROM sync_state WHERE id = 1", [], |r| {
                r.get(0)
            })
            .map_err(storage)?;
        uint(cursor)
    }

    /// Notes that this device is signed in to its org at `now`. While it stays connected it
    /// is noted again at most once an hour, unless `anew`, as a sign-in is.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn seen(&self, now: time::OffsetDateTime, anew: bool) -> Result<()> {
        let now = now.unix_timestamp();
        self.conn
            .execute(
                "UPDATE sync_state SET seen_at = ?1 \
                 WHERE id = 1 AND (?2 OR seen_at IS NULL OR seen_at < ?1 - 3600)",
                params![now, anew],
            )
            .map(|_| ())
            .map_err(storage)
    }

    /// Whether this device has been away from its org for longer than the org lets one stay
    /// (spec 5.11, 10.2): the directory it last had names a time, and it last signed in
    /// longer ago than that. Never for a device that has not signed in since it learnt to
    /// note when.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn away_too_long(&self, now: time::OffsetDateTime) -> Result<bool> {
        let Some(days) = self.directory()?.and_then(|d| d.wipe_days) else {
            return Ok(false);
        };
        let seen: Option<i64> = self
            .conn
            .query_row("SELECT seen_at FROM sync_state WHERE id = 1", [], |r| {
                r.get(0)
            })
            .map_err(storage)?;
        Ok(seen.is_some_and(|seen| now.unix_timestamp() - seen > i64::from(days) * 86_400))
    }

    /// Moves the cursor forward to `seq`. It never moves back.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn advance_cursor(&self, seq: u64) -> Result<()> {
        advance_cursor(&self.conn, seq)
    }

    /// The directory, as the server last sent it.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn directory(&self) -> Result<Option<DirectoryView>> {
        let directory: Option<String> = self
            .conn
            .query_row("SELECT directory FROM sync_state WHERE id = 1", [], |r| {
                r.get(0)
            })
            .map_err(storage)?;
        directory
            .map(|d| serde_json::from_str(&d).map_err(storage))
            .transpose()
    }

    /// Replaces the directory with `directory`, as it was at `seq`, unless the store already
    /// holds a later one. Returns whether it was replaced.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn set_directory(&self, seq: u64, directory: &DirectoryView) -> Result<bool> {
        let json = serde_json::to_string(directory).map_err(storage)?;
        let changed = self
            .conn
            .execute(
                "UPDATE sync_state SET directory = ?1, directory_seq = ?2 \
                 WHERE id = 1 AND directory_seq <= ?2",
                params![json, int(seq)?],
            )
            .map_err(storage)?;
        Ok(changed == 1)
    }

    /// The scopes the client holds: their snapshots have been applied, so a replay from the
    /// cursor keeps them current.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn held_scopes(&self) -> Result<Vec<Scope>> {
        let mut statement = self
            .conn
            .prepare("SELECT scope FROM scopes ORDER BY scope")
            .map_err(storage)?;
        let rows = statement
            .query_map([], |r| r.get::<_, String>(0))
            .map_err(storage)?;
        let mut scopes = Vec::new();
        for row in rows {
            scopes.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        Ok(scopes)
    }

    /// Stops holding `scope`, and deletes what only it held.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn drop_scope(&mut self, scope: Scope) -> Result<()> {
        let tx = write(&mut self.conn)?;
        tx.execute("DELETE FROM scopes WHERE scope = ?1", [scope.key()?])
            .map_err(storage)?;
        let held = Held::read(&tx)?;
        for id in scope_members(&tx, scope)? {
            if !held.contains(&tx, id)? {
                delete_object(&tx, id)?;
            }
        }
        tx.commit().map_err(storage)
    }

    // -- Applying what the server sends --------------------------------------------------

    /// Starts replacing what the client holds for `scope` with a snapshot (spec 5.6):
    /// forgets every object in it. The snapshot's objects follow with [`Self::apply_objects`];
    /// the scope is held from then on.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn begin_resync(
        &mut self,
        scope: Scope,
        objects: &[Object],
        annotations: &[Annotation],
    ) -> Result<()> {
        let tx = write(&mut self.conn)?;
        // What another scope holds stays: the own scope's objects in a container's snapshot,
        // and the containers' in the own scope's.
        tx.execute("DELETE FROM scopes WHERE scope = ?1", [scope.key()?])
            .map_err(storage)?;
        let held = Held::read(&tx)?;
        for id in scope_members(&tx, scope)? {
            if !held.contains(&tx, id)? {
                delete_object(&tx, id)?;
            }
        }
        // What was read back past a window went with the scope; it is read back again when
        // it is needed (decision 0054).
        tx.execute("DELETE FROM history", []).map_err(storage)?;
        tx.execute("UPDATE sync_state SET resyncs = resyncs + 1", [])
            .map_err(storage)?;
        tx.execute(
            "INSERT INTO scopes (scope) VALUES (?1) ON CONFLICT DO NOTHING",
            [scope.key()?],
        )
        .map_err(storage)?;
        for object in objects {
            apply_object(&tx, object)?;
        }
        for annotation in annotations {
            apply_annotation(&tx, annotation)?;
        }
        tx.commit().map_err(storage)
    }

    /// Applies objects, then annotations on them: each replaces what the client holds if it
    /// is newer, and a purged object is deleted with its annotations. Idempotent by (id,
    /// version).
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn apply_objects(&mut self, objects: &[Object], annotations: &[Annotation]) -> Result<()> {
        let tx = write(&mut self.conn)?;
        for object in objects {
            apply_object(&tx, object)?;
        }
        for annotation in annotations {
            apply_annotation(&tx, annotation)?;
        }
        tx.commit().map_err(storage)
    }

    /// Applies a batch of events: their objects, then their changes to annotations in order,
    /// then moves the cursor to `up_to`, in one transaction (spec 5.6). Objects go first so
    /// that an annotation on an object created in the same batch has its object; an
    /// annotation on an object the client does not hold is skipped.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn apply_events(
        &mut self,
        objects: &[Object],
        changes: &[AnnotationUpdate],
        up_to: u64,
    ) -> Result<()> {
        let tx = write(&mut self.conn)?;
        for object in objects {
            apply_object(&tx, object)?;
        }
        let mut cleared_on = Vec::new();
        for change in changes {
            match change {
                AnnotationUpdate::Set(annotation) => apply_annotation(&tx, annotation)?,
                AnnotationUpdate::Cleared(id) => {
                    let object: Option<Vec<u8>> = tx
                        .query_row(
                            "SELECT object FROM annotations WHERE id = ?1",
                            [id.as_uuid().as_bytes()],
                            |r| r.get(0),
                        )
                        .optional()
                        .map_err(storage)?;
                    if let Some(object) = object {
                        cleared_on.push(id_from(&object)?);
                    }
                    tx.execute(
                        "DELETE FROM annotations WHERE id = ?1",
                        [id.as_uuid().as_bytes()],
                    )
                    .map_err(storage)?;
                }
            }
        }
        // An object held for the own scope alone goes with the user's last mark on it.
        let held = Held::read(&tx)?;
        if held.own.is_some() {
            for id in cleared_on {
                if held_version(&tx, id)?.is_some() && !held.contains(&tx, id)? {
                    delete_object(&tx, id)?;
                }
            }
        }
        advance_cursor(&tx, up_to)?;
        tx.commit().map_err(storage)
    }

    /// How many snapshots have replaced what the client held. A page read back is applied
    /// only if none arrived while it was fetched, since the snapshot may have dropped what the
    /// user can no longer view.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn resyncs(&self) -> Result<u64> {
        let n: i64 = self
            .conn
            .query_row("SELECT resyncs FROM sync_state WHERE id = 1", [], |r| {
                r.get(0)
            })
            .map_err(storage)?;
        uint(n)
    }

    /// Applies a page read back from a container past its window (decision 0054): its
    /// objects and their annotations, and, if `start` is set, that the container is now held
    /// back to its first child. Returns false, applying nothing, if the container has gone or
    /// a snapshot arrived since [`Self::resyncs`] gave `resyncs`.
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn apply_history(
        &mut self,
        container: ObjectId,
        resyncs: u64,
        page: &HistoryPage,
    ) -> Result<bool> {
        let tx = write(&mut self.conn)?;
        let now: i64 = tx
            .query_row("SELECT resyncs FROM sync_state WHERE id = 1", [], |r| {
                r.get(0)
            })
            .map_err(storage)?;
        if uint(now)? != resyncs || held_version(&tx, container)?.is_none() {
            return Ok(false);
        }
        let HistoryPage {
            objects,
            annotations,
            start,
        } = page;
        for object in objects {
            apply_object(&tx, object)?;
        }
        for annotation in annotations {
            apply_annotation(&tx, annotation)?;
        }
        if *start {
            tx.execute(
                "INSERT INTO history (container) VALUES (?1) ON CONFLICT DO NOTHING",
                [id_bytes(container)],
            )
            .map_err(storage)?;
        }
        tx.commit().map_err(storage)?;
        Ok(true)
    }

    /// Whether the client holds `container` back to its first child.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn history_complete(&self, container: ObjectId) -> Result<bool> {
        self.conn
            .query_row(
                "SELECT 1 FROM history WHERE container = ?1",
                [id_bytes(container)],
                |_| Ok(()),
            )
            .optional()
            .map(|found| found.is_some())
            .map_err(storage)
    }

    /// Forgets objects the user can no longer view (spec 5.6: "the client immediately deletes
    /// the objects"). The server names each one, below a lost container too, so exactly those
    /// go: what the user may still view below one, as the message they wrote in a channel they
    /// were removed from, stays, as the server holds that they have it (decision 0062).
    ///
    /// # Errors
    /// If the database cannot be written.
    pub fn forget(&mut self, ids: &[ObjectId]) -> Result<()> {
        let tx = write(&mut self.conn)?;
        for &id in ids {
            delete_object(&tx, id)?;
            crate::documents::forget(&tx, id)?;
            tx.execute("DELETE FROM docs_opened WHERE object = ?1", [id_bytes(id)])
                .map_err(storage)?;
        }
        tx.commit().map_err(storage)
    }

    // -- Reading -------------------------------------------------------------------------

    /// The objects somewhere below `ancestor` that hold an annotation of `kind`, read from the
    /// indexes alone: no annotation is parsed.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn annotated_below(&self, kind: &str, ancestor: ObjectId) -> Result<Vec<ObjectId>> {
        let mut statement = self
            .conn
            .prepare_cached(
                "SELECT DISTINCT a.object FROM annotations a WHERE a.kind = ?1 AND EXISTS \
                 (SELECT 1 FROM ancestors x WHERE x.object = a.object AND x.ancestor = ?2)",
            )
            .map_err(storage)?;
        let rows = statement
            .query_map(params![kind, id_bytes(ancestor)], |r| {
                r.get::<_, Vec<u8>>(0)
            })
            .map_err(storage)?;
        let mut objects = Vec::new();
        for row in rows {
            objects.push(id_from(&row.map_err(storage)?)?);
        }
        Ok(objects)
    }

    /// The objects held at or below `roots`, each with its ancestors, the org root first: what
    /// the server asks for before replaying, where access changed since the cursor (decision
    /// 0183).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn held_within(&self, roots: &[ObjectId]) -> Result<Vec<(ObjectId, Vec<ObjectId>)>> {
        let mut below = self
            .conn
            .prepare_cached(
                "SELECT id FROM objects WHERE id = ?1 \
                 UNION SELECT object FROM ancestors WHERE ancestor = ?1",
            )
            .map_err(storage)?;
        let mut path = self
            .conn
            .prepare_cached("SELECT ancestor FROM ancestors WHERE object = ?1 ORDER BY depth")
            .map_err(storage)?;
        let mut held: std::collections::BTreeMap<ObjectId, Vec<ObjectId>> =
            std::collections::BTreeMap::new();
        for root in roots {
            let ids = below
                .query_map([id_bytes(*root)], |r| r.get::<_, Vec<u8>>(0))
                .map_err(storage)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(storage)?;
            for id in ids {
                let id = id_from(&id)?;
                if held.contains_key(&id) {
                    continue;
                }
                let ancestors = path
                    .query_map([id_bytes(id)], |r| r.get::<_, Vec<u8>>(0))
                    .map_err(storage)?
                    .collect::<rusqlite::Result<Vec<_>>>()
                    .map_err(storage)?
                    .iter()
                    .map(|a| id_from(a))
                    .collect::<Result<Vec<_>>>()?;
                held.insert(id, ancestors);
            }
        }
        Ok(held.into_iter().collect())
    }

    /// One object, as the server last sent it.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn object(&self, id: ObjectId) -> Result<Option<Object>> {
        let json: Option<String> = self
            .conn
            .prepare_cached("SELECT object FROM objects WHERE id = ?1")
            .and_then(|mut s| s.query_row([id_bytes(id)], |r| r.get(0)).optional())
            .map_err(storage)?;
        json.map(|j| serde_json::from_str(&j).map_err(storage))
            .transpose()
    }

    /// The objects directly inside `parent`, oldest first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn children(&self, parent: ObjectId) -> Result<Vec<Object>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT object FROM objects WHERE parent = ?1")
            .map_err(storage)?;
        let rows = statement
            .query_map([id_bytes(parent)], |r| r.get::<_, String>(0))
            .map_err(storage)?;
        let mut objects: Vec<Object> = Vec::new();
        for row in rows {
            objects.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        objects.sort_by_key(|a| (a.created_at, a.id));
        Ok(objects)
    }

    /// The newest live objects of the type named `type_name` directly inside `parent`, newest
    /// first: at most `limit` of them, or, with `since`, every one from that id on. Ids are
    /// time-ordered, so only these are read, through the `parent` index (decision 0089).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn newest_children(
        &self,
        parent: ObjectId,
        type_name: &str,
        limit: usize,
        since: Option<ObjectId>,
    ) -> Result<Vec<Object>> {
        let limit = i64::try_from(limit).unwrap_or(i64::MAX);
        let since = since.map_or([0; 16], id_bytes);
        let mut statement = self.conn.prepare_cached(NEWEST_CHILDREN).map_err(storage)?;
        let rows = statement
            .query_map(params![id_bytes(parent), type_name, since, limit], |r| {
                r.get::<_, String>(0)
            })
            .map_err(storage)?;
        let mut objects: Vec<Object> = Vec::new();
        for row in rows {
            objects.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        Ok(objects)
    }

    /// Whether a live object of the type named `type_name` older than `than` is held directly
    /// inside `parent`.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn holds_older_child(
        &self,
        parent: ObjectId,
        type_name: &str,
        than: ObjectId,
    ) -> Result<bool> {
        self.conn
            .prepare_cached(
                "SELECT 1 FROM objects \
                 WHERE parent = ?1 AND type = ?2 AND state = 'live' AND id < ?3 LIMIT 1",
            )
            .map_err(storage)?
            .query_row(params![id_bytes(parent), type_name, id_bytes(than)], |_| {
                Ok(())
            })
            .optional()
            .map(|found| found.is_some())
            .map_err(storage)
    }

    /// A container's live children, each with who made it and when, without reading the rest:
    /// a message's replies, for what its thread shows.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn children_made(
        &self,
        parent: ObjectId,
    ) -> Result<Vec<(ObjectId, String, time::OffsetDateTime)>> {
        use time::format_description::well_known::Rfc3339;
        let mut statement = self.conn.prepare_cached(MADE).map_err(storage)?;
        let rows = statement
            .query_map([id_bytes(parent)], |r| {
                Ok((
                    r.get::<_, Vec<u8>>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                ))
            })
            .map_err(storage)?;
        let mut made = Vec::new();
        for row in rows {
            let (id, author, at) = row.map_err(storage)?;
            let at = time::OffsetDateTime::parse(&at, &Rfc3339).map_err(storage)?;
            made.push((id_from(&id)?, author, at));
        }
        Ok(made)
    }

    /// The live objects of the type named `type_name` below `ancestor` but not directly in
    /// it, from id `since` on, that were posted to it too: in a conversation, the replies
    /// also sent to the channel since then. Only those are read.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn deeper_since(
        &self,
        ancestor: ObjectId,
        type_name: &str,
        since: ObjectId,
    ) -> Result<Vec<Object>> {
        let mut statement = self.conn.prepare_cached(DEEPER_SINCE).map_err(storage)?;
        let rows = statement
            .query_map(
                params![id_bytes(ancestor), id_bytes(since), type_name],
                |r| r.get::<_, String>(0),
            )
            .map_err(storage)?;
        let mut objects: Vec<Object> = Vec::new();
        for row in rows {
            objects.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        Ok(objects)
    }

    /// Every live object of the type named `type_name`, oldest first.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn objects_of_type(&self, type_name: &str) -> Result<Vec<Object>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT object FROM objects WHERE type = ?1 AND state = 'live'")
            .map_err(storage)?;
        let rows = statement
            .query_map([type_name], |r| r.get::<_, String>(0))
            .map_err(storage)?;
        let mut objects: Vec<Object> = Vec::new();
        for row in rows {
            objects.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        objects.sort_by_key(|a| (a.created_at, a.id));
        Ok(objects)
    }

    /// One annotation held, by id.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn annotation(&self, id: AnnotationId) -> Result<Option<Annotation>> {
        let json: Option<String> = self
            .conn
            .prepare_cached("SELECT annotation FROM annotations WHERE id = ?1")
            .and_then(|mut s| {
                s.query_row([id.as_uuid().as_bytes()], |r| r.get(0))
                    .optional()
            })
            .map_err(storage)?;
        json.map(|j| serde_json::from_str(&j).map_err(storage))
            .transpose()
    }

    /// Every annotation held of `kind`, on any object.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn annotations_of_kind(&self, kind: &str) -> Result<Vec<Annotation>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT annotation FROM annotations WHERE kind = ?1")
            .map_err(storage)?;
        let rows = statement
            .query_map([kind], |r| r.get::<_, String>(0))
            .map_err(storage)?;
        let mut annotations = Vec::new();
        for row in rows {
            annotations.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        Ok(annotations)
    }

    /// The annotations held on `object`, by kind, holder and key.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn annotations(&self, object: ObjectId) -> Result<Vec<Annotation>> {
        let mut statement = self
            .conn
            .prepare_cached("SELECT annotation FROM annotations WHERE object = ?1")
            .map_err(storage)?;
        let rows = statement
            .query_map([id_bytes(object)], |r| r.get::<_, String>(0))
            .map_err(storage)?;
        let mut annotations: Vec<Annotation> = Vec::new();
        for row in rows {
            annotations.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
        }
        annotations.sort_by(|a, b| (&a.kind, a.holder, &a.key).cmp(&(&b.kind, b.holder, &b.key)));
        Ok(annotations)
    }

    /// The version of annotation `id` held, if it is held.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn annotation_version(&self, id: AnnotationId) -> Result<Option<u64>> {
        let version: Option<i64> = self
            .conn
            .query_row(
                "SELECT version FROM annotations WHERE id = ?1",
                [id.as_uuid().as_bytes()],
                |r| r.get(0),
            )
            .optional()
            .map_err(storage)?;
        version.map(uint).transpose()
    }

    /// How many objects the store holds.
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn object_count(&self) -> Result<u64> {
        let n: i64 = self
            .conn
            .query_row("SELECT count(*) FROM objects", [], |r| r.get(0))
            .map_err(storage)?;
        uint(n)
    }

    /// What this device holds: the file's size, its scopes, and its objects and annotations
    /// by type, for measuring what keeping scopes saves (decision 0184).
    ///
    /// # Errors
    /// If the database cannot be read.
    pub fn holdings(&self) -> Result<Holdings> {
        let pragma = |name: &str| -> Result<u64> {
            let n: i64 = self
                .conn
                .query_row(&format!("PRAGMA {name}"), [], |r| r.get(0))
                .map_err(storage)?;
            uint(n)
        };
        // SQLCipher answers `PRAGMA page_size` with its own setting's name, so the page's
        // size comes from the file's.
        let file_bytes = std::fs::metadata(&self.path).map_err(storage)?.len();
        let pages = pragma("page_count")?.max(1);
        let by = |sql: &str| -> Result<Vec<HeldKind>> {
            let mut statement = self.conn.prepare(sql).map_err(storage)?;
            let rows = statement
                .query_map([], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, i64>(1)?,
                        r.get::<_, i64>(2)?,
                    ))
                })
                .map_err(storage)?
                .collect::<rusqlite::Result<Vec<_>>>()
                .map_err(storage)?;
            rows.into_iter()
                .map(|(name, count, bytes)| {
                    Ok(HeldKind {
                        name,
                        count: uint(count)?,
                        bytes: uint(bytes)?,
                    })
                })
                .collect()
        };
        let mut holdings = Holdings {
            file_bytes,
            free_bytes: pragma("freelist_count")? * (file_bytes / pages),
            objects: by("SELECT type, count(*), sum(length(object)) FROM objects \
                 GROUP BY type ORDER BY 3 DESC")?,
            annotations: by(
                "SELECT kind, count(*), sum(length(annotation)) FROM annotations \
                 GROUP BY kind ORDER BY 3 DESC",
            )?,
            // `dbstat` is there only when SQLite was built with it.
            tables: by(
                "SELECT name, count(*), sum(pgsize) FROM dbstat GROUP BY name \
                 ORDER BY 3 DESC",
            )
            .unwrap_or_default(),
            ..Holdings::default()
        };
        for scope in self.held_scopes()? {
            match scope {
                Scope::Container(_) => holdings.containers += 1,
                Scope::Object(_) => holdings.single_objects += 1,
                Scope::Own => holdings.own = true,
            }
        }
        Ok(holdings)
    }
}

fn advance_cursor(conn: &Connection, seq: u64) -> Result<()> {
    conn.execute(
        "UPDATE sync_state SET cursor = max(cursor, ?1) WHERE id = 1",
        [int(seq)?],
    )
    .map_err(storage)?;
    Ok(())
}

/// The key a scope is stored by.
pub(crate) fn scope_key(scope: Scope) -> Result<String> {
    scope.key()
}

/// Scopes from the keys they are stored by.
pub(crate) fn scopes_from(keys: Vec<String>) -> Result<Vec<Scope>> {
    keys.into_iter()
        .map(|k| serde_json::from_str(&k).map_err(storage))
        .collect()
}

fn scopes_in(tx: &Transaction<'_>) -> Result<Vec<Scope>> {
    let mut statement = tx.prepare("SELECT scope FROM scopes").map_err(storage)?;
    let rows = statement
        .query_map([], |r| r.get::<_, String>(0))
        .map_err(storage)?;
    let mut scopes = Vec::new();
    for row in rows {
        scopes.push(serde_json::from_str(&row.map_err(storage)?).map_err(storage)?);
    }
    Ok(scopes)
}

/// The scopes held, to tell whether an object is in one of them.
struct Held {
    scopes: Vec<Scope>,
    /// The user, while the own scope is held.
    own: Option<PrincipalId>,
}

impl Held {
    fn read(tx: &Transaction<'_>) -> Result<Self> {
        let scopes = scopes_in(tx)?;
        let own = if scopes.contains(&Scope::Own) {
            Some(account_user(tx)?)
        } else {
            None
        };
        Ok(Self { scopes, own })
    }

    /// Whether a held scope holds the object `id`.
    fn contains(&self, tx: &Transaction<'_>, id: ObjectId) -> Result<bool> {
        let path = ancestors_of(tx, id)?;
        if self.scopes.iter().any(|s| match *s {
            Scope::Container(root) => id == root || path.contains(&root),
            Scope::Object(object) => id == object,
            Scope::Own => false,
        }) {
            return Ok(true);
        }
        match self.own {
            Some(user) => holds_mark(tx, id, user),
            None => Ok(false),
        }
    }
}

/// Whether `user` holds an annotation on `id`, private or shared.
fn holds_mark(tx: &Transaction<'_>, id: ObjectId, user: PrincipalId) -> Result<bool> {
    tx.query_row(
        "SELECT EXISTS (SELECT 1 FROM annotations WHERE object = ?1 AND holder = ?2)",
        params![id_bytes(id), user.as_uuid().as_bytes()],
        |r| r.get(0),
    )
    .map_err(storage)
}

/// The account's user.
/// Migration 25: `objects` made again as a table with rowids, with the same columns and
/// rows, its indexes ending with `id`, and its triggers as they were.
fn objects_with_rowids(tx: &Transaction<'_>) -> Result<()> {
    // Its triggers are kept as written, to be made again on the new table.
    let mut statement = tx
        .prepare(
            "SELECT type, name, sql FROM sqlite_schema \
             WHERE tbl_name = 'objects' AND type IN ('index', 'trigger') AND sql IS NOT NULL",
        )
        .map_err(storage)?;
    let found = statement
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .map_err(storage)?
        .collect::<rusqlite::Result<Vec<_>>>()
        .map_err(storage)?;
    drop(statement);
    let mut indexes: Vec<String> = found
        .iter()
        .filter(|(kind, _, _)| kind == "index")
        .map(|(_, name, _)| name.clone())
        .collect();
    indexes.sort();
    if indexes != ["objects_parent_type", "objects_type", "objects_unread"] {
        return Err(ClientError::Storage(format!(
            "objects has indexes this migration does not know: {indexes:?}"
        )));
    }
    tx.execute_batch(
        "CREATE TABLE objects_new (
            id       BLOB PRIMARY KEY,
            parent   BLOB,
            type     TEXT NOT NULL,
            version  INTEGER NOT NULL,
            state    TEXT NOT NULL,
            object   TEXT NOT NULL,
            author   TEXT,
            notice   INTEGER NOT NULL DEFAULT 0
         );
         INSERT INTO objects_new (id, parent, type, version, state, object, author, notice)
             SELECT id, parent, type, version, state, object, author, notice FROM objects
             ORDER BY id;
         DROP TABLE objects;
         ALTER TABLE objects_new RENAME TO objects;
         CREATE INDEX objects_type ON objects (type, id);
         CREATE INDEX objects_parent_type ON objects (parent, type, id);
         CREATE INDEX objects_unread ON objects (parent, type, state, notice, id, author);",
    )
    .map_err(storage)?;
    for (_, _, sql) in found.iter().filter(|(kind, _, _)| kind == "trigger") {
        tx.execute_batch(sql).map_err(storage)?;
    }
    Ok(())
}

/// Fails if a row refers to one that is not there, as after a table was made again wrongly.
fn foreign_keys_hold(tx: &Transaction<'_>) -> Result<()> {
    let broken: Option<String> = tx
        .query_row("PRAGMA foreign_key_check", [], |r| r.get(0))
        .optional()
        .map_err(storage)?;
    match broken {
        Some(table) => Err(ClientError::Storage(format!(
            "a row of {table} refers to one that is gone"
        ))),
        None => Ok(()),
    }
}

pub(crate) fn account_user(tx: &Transaction<'_>) -> Result<PrincipalId> {
    let record: String = tx
        .query_row("SELECT record FROM account WHERE id = 1", [], |r| r.get(0))
        .map_err(storage)?;
    let record: AccountRecord = serde_json::from_str(&record).map_err(storage)?;
    Ok(record.user)
}

/// The ids of the objects held in `scope`.
fn scope_members(tx: &Transaction<'_>, scope: Scope) -> Result<Vec<ObjectId>> {
    match scope {
        Scope::Object(id) => Ok(vec![id]),
        Scope::Container(root) => {
            let mut ids = descendants(tx, root)?;
            ids.push(root);
            Ok(ids)
        }
        Scope::Own => {
            let user = account_user(tx)?;
            let mut statement = tx
                .prepare("SELECT DISTINCT object FROM annotations WHERE holder = ?1")
                .map_err(storage)?;
            let rows = statement
                .query_map([user.as_uuid().as_bytes()], |r| r.get::<_, Vec<u8>>(0))
                .map_err(storage)?;
            let mut ids = Vec::new();
            for row in rows {
                ids.push(id_from(&row.map_err(storage)?)?);
            }
            Ok(ids)
        }
    }
}

/// Everything held below `id`.
fn descendants(tx: &Transaction<'_>, id: ObjectId) -> Result<Vec<ObjectId>> {
    let mut statement = tx
        .prepare("SELECT object FROM ancestors WHERE ancestor = ?1")
        .map_err(storage)?;
    let rows = statement
        .query_map([id_bytes(id)], |r| r.get::<_, Vec<u8>>(0))
        .map_err(storage)?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(id_from(&row.map_err(storage)?)?);
    }
    Ok(ids)
}

/// The ancestors of `id`, from the root down.
fn ancestors_of(tx: &Transaction<'_>, id: ObjectId) -> Result<Vec<ObjectId>> {
    let mut statement = tx
        .prepare("SELECT ancestor FROM ancestors WHERE object = ?1 ORDER BY depth")
        .map_err(storage)?;
    let rows = statement
        .query_map([id_bytes(id)], |r| r.get::<_, Vec<u8>>(0))
        .map_err(storage)?;
    let mut ids = Vec::new();
    for row in rows {
        ids.push(id_from(&row.map_err(storage)?)?);
    }
    Ok(ids)
}

fn delete_object(tx: &Transaction<'_>, id: ObjectId) -> Result<()> {
    tx.execute("DELETE FROM objects WHERE id = ?1", [id_bytes(id)])
        .map_err(storage)?;
    Ok(())
}

fn held_version(tx: &Transaction<'_>, id: ObjectId) -> Result<Option<u64>> {
    let version: Option<i64> = tx
        .query_row(
            "SELECT version FROM objects WHERE id = ?1",
            [id_bytes(id)],
            |r| r.get(0),
        )
        .optional()
        .map_err(storage)?;
    version.map(uint).transpose()
}

fn write_object(tx: &Transaction<'_>, object: &Object) -> Result<()> {
    let json = serde_json::to_string(object).map_err(storage)?;
    tx.execute(
        "INSERT INTO objects (id, parent, type, version, state, object, author, notice) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8) \
         ON CONFLICT (id) DO UPDATE SET parent = excluded.parent, type = excluded.type, \
         version = excluded.version, state = excluded.state, object = excluded.object, \
         author = excluded.author, notice = excluded.notice",
        params![
            id_bytes(object.id),
            object.parent.map(id_bytes),
            object.type_ref.name.as_str(),
            int(object.version)?,
            state_name(object.state),
            json,
            object.created_by.to_string(),
            object.body.get("notice").is_some_and(|n| !n.is_null()),
        ],
    )
    .map_err(storage)?;
    write_ancestors(tx, object.id, &object.path)
}

fn write_ancestors(tx: &Transaction<'_>, id: ObjectId, path: &[ObjectId]) -> Result<()> {
    tx.execute("DELETE FROM ancestors WHERE object = ?1", [id_bytes(id)])
        .map_err(storage)?;
    for (depth, ancestor) in path.iter().enumerate() {
        tx.execute(
            "INSERT INTO ancestors (object, ancestor, depth) VALUES (?1, ?2, ?3)",
            params![id_bytes(id), id_bytes(*ancestor), int(depth as u64)?],
        )
        .map_err(storage)?;
    }
    Ok(())
}

/// Applies one object if it is newer than what is held. A move rewrites the paths of
/// everything held below it, since the server sends one event for the moved object only.
fn apply_object(tx: &Transaction<'_>, object: &Object) -> Result<()> {
    let held = held_version(tx, object.id)?;
    if held.is_some_and(|v| v >= object.version) {
        return Ok(());
    }
    if object.state == State::Purged {
        for below in descendants(tx, object.id)? {
            delete_object(tx, below)?;
        }
        crate::documents::forget(tx, object.id)?;
        return delete_object(tx, object.id);
    }
    let old_path = if held.is_some() {
        Some(ancestors_of(tx, object.id)?)
    } else {
        None
    };
    write_object(tx, object)?;
    if let Some(old_path) = old_path
        && old_path != object.path
    {
        // Each descendant's path is the moved object's new path, the object itself, then the
        // part of its old path below the object.
        let mut prefix = object.path.clone();
        prefix.push(object.id);
        for below in descendants(tx, object.id)? {
            let path = ancestors_of(tx, below)?;
            let Some(at) = path.iter().position(|a| *a == object.id) else {
                continue;
            };
            let mut new_path = prefix.clone();
            new_path.extend_from_slice(&path[at + 1..]);
            let json: String = tx
                .query_row(
                    "SELECT object FROM objects WHERE id = ?1",
                    [id_bytes(below)],
                    |r| r.get(0),
                )
                .map_err(storage)?;
            let mut held: Object = serde_json::from_str(&json).map_err(storage)?;
            held.path.clone_from(&new_path);
            write_object(tx, &held)?;
        }
    }
    Ok(())
}

/// Applies one annotation if its object is held and it is newer than what is held. It
/// replaces any other annotation held with the same object, kind, holder and key: one that was
/// cleared and set again has a new id.
fn apply_annotation(tx: &Transaction<'_>, annotation: &Annotation) -> Result<()> {
    if held_version(tx, annotation.object)?.is_none() {
        return Ok(());
    }
    let id = *annotation.id.as_uuid().as_bytes();
    let held: Option<i64> = tx
        .query_row("SELECT version FROM annotations WHERE id = ?1", [id], |r| {
            r.get(0)
        })
        .optional()
        .map_err(storage)?;
    if held
        .map(uint)
        .transpose()?
        .is_some_and(|v| v >= annotation.version)
    {
        return Ok(());
    }
    let holder = annotation.holder.map(|h| *h.as_uuid().as_bytes());
    tx.execute(
        "DELETE FROM annotations WHERE object = ?1 AND kind = ?2 AND holder IS ?3 AND key = ?4 \
         AND id <> ?5",
        params![
            id_bytes(annotation.object),
            annotation.kind.as_str(),
            holder,
            annotation.key,
            id
        ],
    )
    .map_err(storage)?;
    tx.execute(
        "INSERT INTO annotations (id, object, kind, holder, key, version, annotation) \
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7) \
         ON CONFLICT (id) DO UPDATE SET version = excluded.version, \
         annotation = excluded.annotation",
        params![
            id,
            id_bytes(annotation.object),
            annotation.kind.as_str(),
            holder,
            annotation.key,
            int(annotation.version)?,
            serde_json::to_string(annotation).map_err(storage)?
        ],
    )
    .map_err(storage)?;
    Ok(())
}

#[cfg(test)]
pub(crate) mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

    use scribant_model::builtin;
    use scribant_model::names::TypeRef;
    use time::OffsetDateTime;

    use super::*;

    pub(crate) fn temp_folder() -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "scribant-store-test-{}-{}",
            std::process::id(),
            uuid::Uuid::now_v7()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    pub(crate) fn object(id: ObjectId, path: &[ObjectId], version: u64) -> Object {
        let who = PrincipalId::from_uuid(uuid::Uuid::nil());
        let now = OffsetDateTime::now_utc();
        Object {
            id,
            org: OrgId::from_uuid(uuid::Uuid::nil()),
            type_ref: TypeRef {
                name: builtin::space(),
                version: 1,
            },
            parent: path.last().copied(),
            path: path.to_vec(),
            version,
            created_at: now,
            created_by: who,
            modified_at: now,
            modified_by: who,
            owner: who,
            inherits: true,
            inherits_capped: false,
            retention_class: None,
            classification: None,
            state: State::Live,
            trash: None,
            lifecycle_state: None,
            legal_hold: false,
            body: serde_json::json!({ "name": format!("v{version}") }),
        }
    }

    fn new_id() -> ObjectId {
        ObjectId::from_uuid(uuid::Uuid::now_v7())
    }

    /// The fields of an object as the store holds it. A field added to [`Object`] fails this
    /// test: objects held before it cannot be read, so add a migration that forgets what is
    /// held, as migration 9 does, and then add the field here (decision 0064).
    const HELD_FIELDS: &[&str] = &[
        "body",
        "classification",
        "created_at",
        "created_by",
        "id",
        "inherits",
        "inherits_capped",
        "legal_hold",
        "lifecycle_state",
        "modified_at",
        "modified_by",
        "org",
        "owner",
        "parent",
        "path",
        "retention_class",
        "state",
        "trash",
        "type",
        "version",
    ];

    /// Two processes on one folder, as the CLI's `mcp` and an `admin` command run together:
    /// events that arrive while the other writes wait for it to finish. Begun as a read, their
    /// transaction failed at once with "database is locked" once the other had written, and
    /// the device stopped syncing.
    #[test]
    fn events_arriving_while_another_process_writes_wait_for_it() {
        let folder = temp_folder();
        let key = Secret::random().unwrap();
        let mut store = LocalStore::open(&folder, &key).unwrap();
        let mut other =
            LocalStore::open(&folder, &Secret::from_slice(key.as_bytes()).unwrap()).unwrap();
        let (writing, written) = std::sync::mpsc::channel();
        let writer = std::thread::spawn(move || {
            let tx = write(&mut other.conn).unwrap();
            tx.execute("UPDATE changed SET n = n + 1 WHERE area = 'issues'", [])
                .unwrap();
            writing.send(()).unwrap();
            std::thread::sleep(std::time::Duration::from_millis(300));
            tx.commit().unwrap();
        });
        written.recv().unwrap();
        let id = new_id();
        store.apply_events(&[object(id, &[], 1)], &[], 1).unwrap();
        writer.join().unwrap();
        assert!(store.object(id).unwrap().is_some());
        assert_eq!(store.cursor().unwrap(), 1);
    }

    #[test]
    fn a_held_object_keeps_its_shape_or_a_migration_forgets_what_is_held() {
        let value = serde_json::to_value(object(new_id(), &[], 1)).unwrap();
        let mut fields: Vec<&str> = value
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        fields.sort_unstable();
        assert_eq!(fields, HELD_FIELDS);
    }

    #[test]
    fn objects_held_in_the_shape_before_capping_are_forgotten_and_the_outbox_kept() {
        let folder = temp_folder();
        let key = Secret::random().unwrap();
        let root = new_id();
        let space = new_id();
        {
            let mut store = LocalStore::open(&folder, &key).unwrap();
            store
                .begin_resync(
                    Scope::Container(root),
                    &[object(root, &[], 1), object(space, &[root], 1)],
                    &[],
                )
                .unwrap();
            store.advance_cursor(18).unwrap();
            // As a client at schema 8 held them: without `inherits_capped`, which it did not
            // know, and with a change it had yet to send.
            let mut old = serde_json::to_value(object(space, &[root], 1)).unwrap();
            old.as_object_mut().unwrap().remove("inherits_capped");
            store
                .conn
                .execute(
                    "UPDATE objects SET object = ?1 WHERE id = ?2",
                    rusqlite::params![old.to_string(), id_bytes(space)],
                )
                .unwrap();
            store
                .conn
                .execute_batch(
                    "INSERT INTO outbox (id, object, mutation, after, outcome, created_at) \
                     VALUES (x'00', x'00', '{}', NULL, NULL, 0);
                     DROP INDEX objects_unread;
                     ALTER TABLE objects DROP COLUMN author;
                     ALTER TABLE objects DROP COLUMN notice;
                     PRAGMA user_version = 8;",
                )
                .unwrap();
            assert!(store.object(space).is_err(), "the old shape is unreadable");
        }
        let store = LocalStore::open(&folder, &key).unwrap();
        assert_eq!(store.object(space).unwrap(), None);
        assert_eq!(store.object(root).unwrap(), None);
        assert!(store.held_scopes().unwrap().is_empty());
        assert_eq!(store.cursor().unwrap(), 18);
        let waiting: i64 = store
            .conn
            .query_row("SELECT count(*) FROM outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(waiting, 1);
        drop(store);
        LocalStore::delete_files(&folder).unwrap();
    }

    #[test]
    fn a_device_that_missed_the_fixed_containers_takes_its_snapshot_again() {
        let folder = temp_folder();
        let key = Secret::random().unwrap();
        let root = new_id();
        let space = new_id();
        {
            let mut store = LocalStore::open(&folder, &key).unwrap();
            store
                .begin_resync(
                    Scope::Container(root),
                    &[object(root, &[], 1), object(space, &[root], 1)],
                    &[],
                )
                .unwrap();
            store.advance_cursor(18).unwrap();
            // As a client at schema 16 held them, with a change it had yet to send.
            store
                .conn
                .execute_batch(
                    "INSERT INTO outbox (id, object, mutation, after, outcome, created_at) \
                     VALUES (x'00', x'00', '{}', NULL, NULL, 0);
                     DROP INDEX objects_unread;
                     ALTER TABLE objects DROP COLUMN author;
                     ALTER TABLE objects DROP COLUMN notice;
                     PRAGMA user_version = 16;",
                )
                .unwrap();
        }
        let store = LocalStore::open(&folder, &key).unwrap();
        assert_eq!(store.object(space).unwrap(), None);
        assert_eq!(store.object(root).unwrap(), None);
        assert!(store.held_scopes().unwrap().is_empty());
        assert_eq!(store.cursor().unwrap(), 18);
        let waiting: i64 = store
            .conn
            .query_row("SELECT count(*) FROM outbox", [], |r| r.get(0))
            .unwrap();
        assert_eq!(waiting, 1);
        drop(store);
        LocalStore::delete_files(&folder).unwrap();
    }

    #[test]
    fn the_database_is_encrypted_and_needs_its_key() {
        let folder = temp_folder();
        let key = Secret::random().unwrap();
        {
            let store = LocalStore::open(&folder, &key).unwrap();
            store.advance_cursor(42).unwrap();
        }
        // Reopens with the same key.
        assert_eq!(
            LocalStore::open(&folder, &key).unwrap().cursor().unwrap(),
            42
        );
        // Refuses another key.
        let other = Secret::random().unwrap();
        assert!(matches!(
            LocalStore::open(&folder, &other),
            Err(ClientError::Storage(_))
        ));
        // Nothing in the file is readable as SQLite.
        let bytes = std::fs::read(folder.join(DATABASE_FILE)).unwrap();
        assert!(!bytes.starts_with(b"SQLite format 3"));
        LocalStore::delete_files(&folder).unwrap();
        assert!(!folder.join(DATABASE_FILE).exists());
    }

    #[test]
    fn the_cursor_only_moves_forward() {
        let store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        store.advance_cursor(10).unwrap();
        store.advance_cursor(5).unwrap();
        assert_eq!(store.cursor().unwrap(), 10);
    }

    #[test]
    fn objects_apply_by_version_and_purges_delete() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let root = new_id();
        let a = new_id();
        store.apply_objects(&[object(a, &[root], 2)], &[]).unwrap();
        // An older version is ignored.
        store.apply_objects(&[object(a, &[root], 1)], &[]).unwrap();
        assert_eq!(store.object(a).unwrap().unwrap().version, 2);
        let mut purged = object(a, &[root], 3);
        purged.state = State::Purged;
        store.apply_objects(&[purged], &[]).unwrap();
        assert!(store.object(a).unwrap().is_none());
    }

    /// Spec 4.7 and 5.11: what is cached of a file goes when the device stops holding the
    /// file, whether it was purged or the person can no longer view it. Its row goes at once,
    /// and its sealed bytes are named until they are removed from the disk.
    #[test]
    fn what_is_cached_of_a_file_goes_with_the_file() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let root = new_id();
        let (purged, lost, kept) = (new_id(), new_id(), new_id());
        for id in [purged, lost, kept] {
            store.apply_objects(&[object(id, &[root], 1)], &[]).unwrap();
        }
        let cached = |store: &LocalStore, file: ObjectId, version: i64, entry: &str| {
            store
                .conn
                .execute(
                    "INSERT INTO cache_entries (file, version, thumbnail, entry, name, \
                     media_type, size, sha256, complete, used_at) \
                     VALUES (?1, ?2, 0, ?3, 'f', 'text/plain', 1, x'00', 1, 0)",
                    params![id_bytes(file).as_slice(), version, entry],
                )
                .unwrap();
        };
        cached(&store, purged, 1, "p1");
        cached(&store, purged, 2, "p2");
        cached(&store, lost, 1, "l1");
        cached(&store, kept, 1, "k1");
        assert!(store.cache_gone().unwrap().is_empty());

        let mut tombstone = object(purged, &[root], 2);
        tombstone.state = State::Purged;
        store.apply_objects(&[tombstone], &[]).unwrap();
        store.forget(&[lost]).unwrap();

        let mut gone = store.cache_gone().unwrap();
        gone.sort();
        assert_eq!(gone, ["l1", "p1", "p2"]);
        let left: Vec<String> = store
            .conn
            .prepare("SELECT entry FROM cache_entries")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        assert_eq!(left, ["k1"]);
        for entry in gone {
            store.cache_gone_removed(&entry).unwrap();
        }
        assert!(store.cache_gone().unwrap().is_empty());
    }

    #[test]
    fn a_move_rewrites_the_paths_below() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let (root, a, b, child, grandchild) = (new_id(), new_id(), new_id(), new_id(), new_id());
        store
            .apply_objects(
                &[
                    object(a, &[root], 1),
                    object(b, &[root], 1),
                    object(child, &[root, a], 1),
                    object(grandchild, &[root, a, child], 1),
                ],
                &[],
            )
            .unwrap();
        // `child` moves from `a` to `b`.
        store
            .apply_objects(&[object(child, &[root, b], 2)], &[])
            .unwrap();
        assert_eq!(
            store.object(grandchild).unwrap().unwrap().path,
            vec![root, b, child]
        );
        // A snapshot of `a` no longer holds the moved subtree.
        store.begin_resync(Scope::Container(a), &[], &[]).unwrap();
        assert!(store.object(child).unwrap().is_some());
        assert!(store.object(grandchild).unwrap().is_some());
        assert!(store.object(a).unwrap().is_none());
    }

    #[test]
    fn a_resync_replaces_its_scope_and_forget_deletes_subtrees() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let (root, a, b, c) = (new_id(), new_id(), new_id(), new_id());
        store
            .begin_resync(
                Scope::Container(root),
                &[
                    object(root, &[], 1),
                    object(a, &[root], 1),
                    object(b, &[root, a], 1),
                ],
                &[],
            )
            .unwrap();
        assert_eq!(store.held_scopes().unwrap(), vec![Scope::Container(root)]);
        // A later snapshot without `a` drops it and what is under it.
        store
            .begin_resync(
                Scope::Container(root),
                &[object(root, &[], 1), object(c, &[root], 1)],
                &[],
            )
            .unwrap();
        assert!(store.object(a).unwrap().is_none());
        assert!(store.object(b).unwrap().is_none());
        assert_eq!(store.object_count().unwrap(), 2);
        // Losing access forgets exactly what the server names (decision 0062).
        store.forget(&[root]).unwrap();
        assert_eq!(store.object_count().unwrap(), 1);
        store.forget(&[c]).unwrap();
        assert_eq!(store.object_count().unwrap(), 0);
    }

    #[test]
    fn dropping_a_scope_keeps_what_another_holds() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let (root, a, b) = (new_id(), new_id(), new_id());
        store
            .begin_resync(
                Scope::Container(root),
                &[object(root, &[], 1), object(a, &[root], 1)],
                &[],
            )
            .unwrap();
        store
            .begin_resync(Scope::Object(b), &[object(b, &[root], 1)], &[])
            .unwrap();
        store.drop_scope(Scope::Object(b)).unwrap();
        // `b` is inside the root's scope too, so it stays.
        assert!(store.object(b).unwrap().is_some());
        store.drop_scope(Scope::Container(root)).unwrap();
        assert_eq!(store.object_count().unwrap(), 0);
    }

    fn note(object: ObjectId, holder: Option<PrincipalId>, key: &str, version: u64) -> Annotation {
        Annotation {
            id: AnnotationId::generate(),
            object,
            kind: "test.reaction".parse().unwrap(),
            holder,
            key: key.into(),
            shared: true,
            value: serde_json::json!({ "v": version }),
            version,
            set_at: OffsetDateTime::now_utc(),
            set_by: holder.unwrap_or_else(|| PrincipalId::from_uuid(uuid::Uuid::now_v7())),
        }
    }

    #[test]
    fn migration_25_keeps_every_object_and_what_refers_to_it_in_a_table_with_rowids() {
        let folder = temp_folder();
        let key = Secret::random().unwrap();
        let (root, child) = (new_id(), new_id());
        let user = PrincipalId::from_uuid(uuid::Uuid::now_v7());
        let mut big = object(new_id(), &[root, child], 1);
        big.body = serde_json::json!({ "name": "x".repeat(1500) });
        let mut objects = vec![object(root, &[], 1), object(child, &[root], 1), big.clone()];
        for _ in 0..300 {
            let mut o = object(new_id(), &[root, child], 1);
            o.body = serde_json::json!({ "name": "y".repeat(1500) });
            objects.push(o);
        }
        let triggers = |store: &LocalStore| -> Vec<(String, String)> {
            let mut statement = store
                .conn
                .prepare(
                    "SELECT name, sql FROM sqlite_schema WHERE type = 'trigger' \
                     AND tbl_name = 'objects' ORDER BY name",
                )
                .unwrap();
            statement
                .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let overflow = |store: &LocalStore| -> i64 {
            store
                .conn
                .query_row(
                    "SELECT count(*) FROM dbstat WHERE name = 'objects' AND pagetype = 'overflow'",
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        let before = {
            let mut store = LocalStore::open_at(&folder, &key, 24).unwrap();
            store
                .begin_resync(
                    Scope::Container(root),
                    &objects,
                    &[note(big.id, Some(user), "mine", 1)],
                )
                .unwrap();
            assert!(overflow(&store) > 100, "rows spilled before");
            triggers(&store)
        };
        assert!(!before.is_empty());

        // To this migration and no further: later ones add triggers of their own.
        let store = LocalStore::open_at(&folder, &key, 25).unwrap();
        let version: i64 = store
            .conn
            .query_row("PRAGMA user_version", [], |r| r.get(0))
            .unwrap();
        assert_eq!(version, 25);
        let sql: String = store
            .conn
            .query_row(
                "SELECT sql FROM sqlite_schema WHERE name = 'objects'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(!sql.contains("WITHOUT ROWID"), "{sql}");
        assert_eq!(overflow(&store), 0, "each row fits its page");
        assert_eq!(store.object_count().unwrap(), 303);
        assert_eq!(store.object(big.id).unwrap().unwrap(), big);
        // Dropping the old table deleted nothing that referred to it.
        assert_eq!(store.annotations(big.id).unwrap().len(), 1);
        let ancestors: i64 = store
            .conn
            .query_row("SELECT count(*) FROM ancestors", [], |r| r.get(0))
            .unwrap();
        assert_eq!(ancestors, 1 + 2 * 301);
        assert_eq!(triggers(&store), before, "the triggers as they were");
        // Its indexes end with `id`, which a container's newest children are read by.
        let plan: String = store
            .conn
            .query_row(
                &format!("EXPLAIN QUERY PLAN {NEWEST_CHILDREN}"),
                params![id_bytes(child), "coldline.space", id_bytes(root), 50],
                |r| r.get(3),
            )
            .unwrap();
        assert!(plan.contains("INDEX"), "{plan}");
        let free: i64 = store
            .conn
            .query_row("PRAGMA freelist_count", [], |r| r.get(0))
            .unwrap();
        assert_eq!(free, 0, "the old table's pages went back to the disk");
    }

    #[test]
    fn annotations_go_with_their_object() {
        let mut store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let (root, a, b, unheld) = (new_id(), new_id(), new_id(), new_id());
        let ada = Some(PrincipalId::from_uuid(uuid::Uuid::now_v7()));
        let first = note(a, ada, "+1", 1);
        let on_b = note(b, ada, "+1", 1);
        store
            .begin_resync(
                Scope::Container(root),
                &[
                    object(root, &[], 1),
                    object(a, &[root], 1),
                    object(b, &[root, a], 1),
                ],
                &[first.clone(), on_b.clone(), note(unheld, ada, "+1", 1)],
            )
            .unwrap();
        assert_eq!(store.annotations(a).unwrap(), vec![first.clone()]);
        // One on an object the client does not hold is skipped.
        assert!(store.annotations(unheld).unwrap().is_empty());

        // Newer versions replace, older ones are ignored.
        let mut second = first.clone();
        second.version = 2;
        store
            .apply_events(&[], &[AnnotationUpdate::Set(second.clone())], 5)
            .unwrap();
        store
            .apply_events(&[], &[AnnotationUpdate::Set(first.clone())], 6)
            .unwrap();
        assert_eq!(store.annotations(a).unwrap(), vec![second.clone()]);
        assert_eq!(store.annotation_version(first.id).unwrap(), Some(2));

        // Cleared and set again, it has a new id and replaces the old one, in order.
        let again = note(a, ada, "+1", 1);
        store
            .apply_events(
                &[],
                &[
                    AnnotationUpdate::Cleared(first.id),
                    AnnotationUpdate::Set(again.clone()),
                ],
                7,
            )
            .unwrap();
        assert_eq!(store.annotations(a).unwrap(), vec![again.clone()]);
        // Even without the clear, one id per object, kind, holder and key.
        let other = note(a, ada, "+1", 1);
        store
            .apply_events(&[], &[AnnotationUpdate::Set(other.clone())], 8)
            .unwrap();
        assert_eq!(store.annotations(a).unwrap(), vec![other]);

        // Forgetting objects deletes the annotations on them; the server names each one lost,
        // below another too (decision 0062).
        store.forget(&[a, b]).unwrap();
        assert!(store.annotations(a).unwrap().is_empty());
        assert!(store.annotations(b).unwrap().is_empty());
        assert!(store.annotation_version(on_b.id).unwrap().is_none());

        // A purge does too, and a snapshot replaces them.
        let c = new_id();
        store
            .apply_objects(&[object(c, &[root], 1)], &[note(c, ada, "+1", 1)])
            .unwrap();
        let mut purged = object(c, &[root], 2);
        purged.state = State::Purged;
        store.apply_objects(&[purged], &[]).unwrap();
        assert!(store.annotations(c).unwrap().is_empty());
        let kept = note(root, None, "", 1);
        store
            .begin_resync(
                Scope::Container(root),
                &[object(root, &[], 1)],
                std::slice::from_ref(&kept),
            )
            .unwrap();
        assert_eq!(store.annotations(root).unwrap(), vec![kept]);
    }

    /// Spec 5.11 and 10.2: a device knows it has been away too long from the time its org
    /// names in the directory and when it last signed in. While connected that is noted at
    /// most once an hour; a sign-in always is.
    #[test]
    fn a_device_knows_when_it_has_been_away_too_long() {
        let store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let day = time::Duration::days(1);
        let start = time::OffsetDateTime::from_unix_timestamp(1_800_000_000).unwrap();
        // With no time named, never; and never before the first sign-in is noted.
        assert!(!store.away_too_long(start + 400 * day).unwrap());
        let mut directory = DirectoryView {
            wipe_days: Some(30),
            ..DirectoryView::default()
        };
        assert!(store.set_directory(1, &directory).unwrap());
        assert!(!store.away_too_long(start + 400 * day).unwrap());

        store.seen(start, true).unwrap();
        assert!(!store.away_too_long(start + 30 * day).unwrap());
        assert!(
            store
                .away_too_long(start + 30 * day + time::Duration::seconds(1))
                .unwrap()
        );
        // Still connected half an hour on: not noted again. An hour and more on: noted.
        store
            .seen(start + time::Duration::minutes(30), false)
            .unwrap();
        assert!(
            store
                .away_too_long(start + 30 * day + time::Duration::minutes(20))
                .unwrap()
        );
        store
            .seen(start + time::Duration::minutes(90), false)
            .unwrap();
        assert!(
            !store
                .away_too_long(start + 30 * day + time::Duration::minutes(20))
                .unwrap()
        );
        // A sign-in is noted whenever it is.
        store
            .seen(start + time::Duration::minutes(100), true)
            .unwrap();
        assert!(
            !store
                .away_too_long(start + 30 * day + time::Duration::minutes(95))
                .unwrap()
        );

        // The org says never.
        directory.wipe_days = None;
        assert!(store.set_directory(2, &directory).unwrap());
        assert!(!store.away_too_long(start + 400 * day).unwrap());
    }

    #[test]
    fn the_directory_keeps_the_latest() {
        let store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let mut directory = DirectoryView {
            org_name: "Acme".into(),
            ..DirectoryView::default()
        };
        assert!(store.set_directory(5, &directory).unwrap());
        directory.org_name = "Old".into();
        assert!(!store.set_directory(4, &directory).unwrap());
        assert_eq!(store.directory().unwrap().unwrap().org_name, "Acme");
    }

    /// `SQLite` plans without statistics, so an index added for another query can change which
    /// one it picks. These read only one container's objects (decision 0089).
    #[test]
    fn a_containers_objects_are_read_through_its_own_index() {
        let store = LocalStore::open(&temp_folder(), &Secret::random().unwrap()).unwrap();
        let plan = |sql: &str| -> String {
            let mut statement = store
                .conn
                .prepare(&format!("EXPLAIN QUERY PLAN {sql}"))
                .unwrap();
            let rows = statement.query_map([], |r| r.get::<_, String>(3)).unwrap();
            rows.map(Result::unwrap).collect::<Vec<_>>().join("; ")
        };
        let window = plan(
            &NEWEST_CHILDREN
                .replace("?3", "x'00'")
                .replace("?4", "100")
                .replace("?1", "x'00'")
                .replace("?2", "'t'"),
        );
        assert!(window.contains("objects_parent_type"), "{window}");
        assert!(
            !window.contains("TEMP B-TREE"),
            "read in id order, without a sort: {window}"
        );
        let newest = plan(
            "SELECT max(id) FROM objects WHERE parent = x'00' AND type = 't' AND state = 'live'",
        );
        // An unread count reads the index alone, never a message (spec 9.4).
        for op in [">", ">="] {
            let unread = plan(
                &crate::conversations::unread_sql(op)
                    .replace("?1", "x'00'")
                    .replace("?2", "'t'")
                    .replace("?3", "x'00'")
                    .replace("?4", "'u'"),
            );
            assert!(unread.contains("COVERING INDEX objects_unread"), "{unread}");
        }
        assert!(newest.contains("objects_parent_type"), "{newest}");
        let replies = plan(
            &DEEPER_SINCE
                .replace("?1", "x'00'")
                .replace("?2", "x'00'")
                .replace("?3", "'t'"),
        );
        assert!(
            replies.starts_with("SEARCH a USING COVERING INDEX ancestors_ancestor"),
            "{replies}"
        );
    }
}
