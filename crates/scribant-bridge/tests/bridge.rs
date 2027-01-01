//! The bridge against a real server: the app's requests are answered, what it watches comes
//! again when it changes, a device joins an org and leaves it, mail is read and filed, and a
//! line that is no request is answered with an error.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::large_futures,
    clippy::too_many_lines,
    reason = "integration tests"
)]

#[path = "../../scribant-client-core/tests/common/mod.rs"]
mod common;

use std::sync::Arc;
use std::time::Duration;

use common::client::{Device, enrol, eventually, live};
use common::world;
use scribant_bridge::Bridge;
use scribant_client_core::KeyVault;
use scribant_client_core::secrets::SecretStore;
use serde_json::{Value, json};
use tokio::sync::mpsc::UnboundedReceiver;

/// The lines a bridge has sent, as they come.
struct Lines(UnboundedReceiver<Value>);

impl Lines {
    /// The next line that `found` accepts; those before it are dropped.
    async fn next(&mut self, what: &str, found: impl Fn(&Value) -> bool) -> Value {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                let line = self.0.recv().await.expect("the bridge is gone");
                if found(&line) {
                    return line;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {what} came"))
    }

    async fn answer(&mut self, id: u64) -> Value {
        self.next("answer", |line| line["id"] == id).await
    }
}

fn start(device: &Device) -> (Bridge, Lines) {
    let (send, lines) = tokio::sync::mpsc::unbounded_channel();
    let bridge = Bridge::with_stores(
        device.data_dir.clone(),
        Arc::clone(&device.secrets) as Arc<dyn SecretStore>,
        Arc::clone(&device.vault) as Arc<dyn KeyVault>,
        Arc::new(move |line: &str| {
            let _ = send.send(serde_json::from_str(line).expect("a line of JSON"));
        }),
    )
    .unwrap();
    (bridge, Lines(lines))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_app_asks_watches_and_hears_of_changes() {
    let w = world().await;
    let device = Device::new(&w);
    let (bridge, mut lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let id = account.id().to_owned();

    bridge.send(&json!({ "id": 1, "op": "accounts" }).to_string());
    let accounts = lines.answer(1).await;
    assert_eq!(accounts["ok"][0]["id"], id.as_str(), "{accounts}");
    assert_eq!(accounts["ok"][0]["orgName"], "Acme");

    bridge.send(
        &json!({ "id": 2, "op": "read", "account": id, "query": { "kind": "conversations" } })
            .to_string(),
    );
    let list = lines.answer(2).await;
    let home = list["ok"]["value"]["spaces"][0]["channels"][0]["id"]
        .as_str()
        .unwrap_or_else(|| panic!("no channel to post in: {list}"))
        .to_owned();

    bridge.send(
        &json!({ "id": 3, "op": "watch", "account": id, "query": { "kind": "conversation", "conversation": home, "newest": 10 } })
            .to_string(),
    );
    let watched = lines.answer(3).await;
    let watch = watched["ok"]["id"].as_str().expect("a watch").to_owned();

    bridge.send(&json!({ "id": 4, "op": "post", "account": id, "conversation": home, "text": "Said through the **bridge**." }).to_string());
    let posted = lines.answer(4).await;
    let message = posted["ok"].as_str().expect("the message's id").to_owned();
    // The conversation comes again with the message in it, and again once the server has it.
    let sent = lines
        .next("change with the message, final", |line| {
            line["event"] == "change"
                && line["change"]["kind"] == "live"
                && line["change"]["watch"] == watch.as_str()
                && line["change"]["result"]["value"]["messages"]
                    .as_array()
                    .is_some_and(|all| {
                        all.iter()
                            .any(|m| m["id"] == message.as_str() && m["pending"] == false)
                    })
        })
        .await;
    let body = sent["change"]["result"]["value"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["id"] == message.as_str())
        .unwrap()["body"]
        .to_string();
    assert!(body.contains("bridge") && body.contains("bold"), "{body}");

    // A link to the conversation, in a message, is shown as what it is; a link that is to
    // nothing the user may see says so; and what is no link is refused.
    bridge.send(&json!({ "id": 20, "op": "linkPreview", "account": id, "link": format!("coldline:{home}") }).to_string());
    let preview = lines.answer(20).await;
    assert_eq!(preview["ok"]["kind"], "object", "{preview}");
    assert_eq!(preview["ok"]["object"]["id"], home.as_str());
    bridge.send(
        &json!({ "id": 21, "op": "linkPreview", "account": id, "link": "ftp://example.org/file" })
            .to_string(),
    );
    assert_eq!(lines.answer(21).await["error"]["kind"], "notAllowed");
    bridge.send(
        &json!({ "id": 22, "op": "previewImage", "account": id, "key": "0".repeat(64) })
            .to_string(),
    );
    assert_eq!(lines.answer(22).await["ok"], Value::Null);

    // Unwatched, it says no more of that conversation.
    bridge.send(&json!({ "id": 5, "op": "unwatch", "account": id, "watch": watch }).to_string());
    assert_eq!(lines.answer(5).await["ok"], Value::Null);
    bridge.stop();
}

#[tokio::test(flavor = "multi_thread")]
async fn a_line_that_is_no_request_is_answered_with_an_error() {
    let w = world().await;
    let device = Device::new(&w);
    let (bridge, mut lines) = start(&device);

    bridge.send("{");
    let said = lines
        .next("error", |line| line.get("error").is_some())
        .await;
    assert_eq!(said["id"], Value::Null);

    bridge.send(&json!({ "id": 7, "op": "no-such-thing" }).to_string());
    assert_eq!(lines.answer(7).await["error"]["kind"], "notAllowed");

    // An account this device does not hold, and a query that is no query.
    bridge.send(&json!({ "id": 8, "op": "read", "account": "nobody", "query": { "kind": "conversations" } }).to_string());
    assert_eq!(lines.answer(8).await["error"]["kind"], "noAccount");
    bridge.send(
        &json!({ "id": 9, "op": "read", "account": "nobody", "query": { "kind": "everything" } })
            .to_string(),
    );
    assert_eq!(lines.answer(9).await["error"]["kind"], "notAllowed");
    bridge.stop();
}

/// Joining as the app does it (spec 5.2, 5.3): the invitation's link is read, the org is
/// looked up and its key checked, and the device enrols. What goes wrong says which kind of
/// wrong, and leaves no account behind.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_joins_an_org_and_leaves_it() {
    let w = world().await;
    let device = Device::new(&w);
    let (bridge, mut lines) = start(&device);
    let address = format!("{}:{}", w.endpoint.host, w.endpoint.port);
    let connect_to = w.server.addr().to_string();
    let certificate = std::fs::read_to_string(w.dir.join("cert.pem")).unwrap();

    // The server has its own certificate authority: without it, it is not trusted.
    bridge.send(
        &json!({ "id": 1, "op": "preview", "address": address, "connectTo": connect_to })
            .to_string(),
    );
    let untrusted = lines.answer(1).await;
    assert_eq!(untrusted["error"]["kind"], "untrusted", "{untrusted}");

    bridge.send(&json!({ "id": 2, "op": "preview", "address": address, "certificates": [certificate], "connectTo": connect_to }).to_string());
    let org = lines.answer(2).await;
    assert_eq!(org["ok"]["name"], "Acme", "{org}");
    assert_eq!(org["ok"]["host"], w.endpoint.host.as_str());
    let fingerprint = org["ok"]["fingerprint"].as_str().unwrap().to_owned();

    // The invitation's link names the same org, key and code.
    let link = format!(
        "scribant://enrol?address={address}&fingerprint={fingerprint}&code={}",
        w.ada_code
    );
    bridge.send(&json!({ "id": 3, "op": "readLink", "link": link }).to_string());
    let read = lines.answer(3).await;
    assert_eq!(read["ok"]["address"], address.as_str(), "{read}");
    assert_eq!(read["ok"]["fingerprint"], fingerprint.as_str());
    assert_eq!(read["ok"]["code"], w.ada_code.to_string().as_str());
    bridge.send(
        &json!({ "id": 4, "op": "readLink", "link": "https://example.org/enrol" }).to_string(),
    );
    assert_eq!(lines.answer(4).await["error"]["kind"], "notAllowed");

    let enrol = |id: u64, fingerprint: &str, code: &str| {
        json!({
            "id": id, "op": "enrol", "address": address, "fingerprint": fingerprint, "code": code,
            "deviceName": "A Mac", "certificates": [certificate], "connectTo": connect_to,
        })
        .to_string()
    };
    // A key that is not the server's, and a code the server never made.
    bridge.send(&enrol(5, &"ab".repeat(32), &w.ada_code.to_string()));
    let mismatch = lines.answer(5).await;
    assert_eq!(mismatch["error"]["kind"], "orgKeyMismatch", "{mismatch}");
    bridge.send(&enrol(6, &fingerprint, "7K3QD-M0XWE-4RT9B-HZ2NV"));
    let refused = lines.answer(6).await;
    assert_eq!(refused["error"]["kind"], "refused", "{refused}");
    bridge.send(&enrol(7, &fingerprint, "not a code"));
    assert_eq!(lines.answer(7).await["error"]["kind"], "notAllowed");
    bridge.send(&json!({ "id": 8, "op": "accounts" }).to_string());
    assert_eq!(lines.answer(8).await["ok"], json!([]));

    bridge.send(&enrol(9, &fingerprint, &w.ada_code.to_string()));
    let joined = lines.answer(9).await;
    assert_eq!(joined["ok"]["orgName"], "Acme", "{joined}");
    assert_eq!(joined["ok"]["user"], w.ada.actor().to_string().as_str());
    let account = joined["ok"]["id"].as_str().unwrap().to_owned();
    bridge.send(&json!({ "id": 10, "op": "accounts" }).to_string());
    assert_eq!(lines.answer(10).await["ok"][0]["id"], account.as_str());

    // Leaving takes the account off the device, and the app is told.
    bridge.send(&json!({ "id": 11, "op": "remove", "account": account }).to_string());
    let gone = lines
        .next("the account's removal", |line| {
            line["change"]["kind"] == "accountRemoved" || line["id"] == 11
        })
        .await;
    assert!(gone.get("error").is_none(), "{gone}");
    bridge.send(&json!({ "id": 12, "op": "accounts" }).to_string());
    assert_eq!(lines.answer(12).await["ok"], json!([]));
    bridge.stop();
}

/// Where the org approves each new device (spec 5.3, 10.2), the app is told the device waits,
/// as its account's connection, and takes the request back: the account goes, and the app is
/// told why. A device that is not waiting has nothing to take back.
#[tokio::test(flavor = "multi_thread")]
async fn a_device_that_waits_for_approval_says_so_and_takes_its_request_back() {
    let w = world().await;
    // Ada has a device, so there is someone to approve the next.
    let adas = Device::new(&w);
    let (ada_bridge, mut ada_lines) = start(&adas);
    let ada = enrol(
        &w,
        ada_bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&ada).await;
    w.store
        .set_policy(&w.ada, scribant_store::Policy::DeviceApproval(true))
        .await
        .unwrap();
    let bob_code = scribant_server::secrets::new_code().unwrap();
    w.store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap();

    let device = Device::new(&w);
    let (bridge, mut lines) = start(&device);
    let address = format!("{}:{}", w.endpoint.host, w.endpoint.port);
    let connect_to = w.server.addr().to_string();
    let certificate = std::fs::read_to_string(w.dir.join("cert.pem")).unwrap();
    bridge.send(&json!({ "id": 1, "op": "preview", "address": address, "certificates": [certificate], "connectTo": connect_to }).to_string());
    let org = lines.answer(1).await;
    let fingerprint = org["ok"]["fingerprint"].as_str().unwrap().to_owned();
    bridge.send(
        &json!({
            "id": 2, "op": "enrol", "address": address, "fingerprint": fingerprint,
            "code": bob_code.to_string(), "deviceName": "Bob’s Mac",
            "certificates": [certificate], "connectTo": connect_to,
        })
        .to_string(),
    );
    let joined = lines.answer(2).await;
    assert_eq!(
        joined["ok"]["connection"]["kind"], "waitingForApproval",
        "{joined}"
    );
    let account = joined["ok"]["id"].as_str().unwrap().to_owned();
    // It goes on saying so, however the app asks.
    bridge.send(&json!({ "id": 3, "op": "account", "account": account }).to_string());
    let asked = lines.answer(3).await;
    assert_eq!(
        asked["ok"]["connection"],
        json!({ "kind": "waitingForApproval" }),
        "{asked}"
    );
    bridge.send(&json!({ "id": 4, "op": "accounts" }).to_string());
    let listed = lines.answer(4).await;
    assert_eq!(
        listed["ok"][0]["connection"]["kind"], "waitingForApproval",
        "{listed}"
    );

    // Ada's device does not wait: it has no request to take back, and stays.
    ada_bridge.send(&json!({ "id": 1, "op": "withdrawRequest", "account": ada.id() }).to_string());
    let refused = ada_lines.answer(1).await;
    assert_eq!(refused["error"]["kind"], "notAllowed", "{refused}");
    live(&ada).await;
    bridge.send(&json!({ "id": 5, "op": "withdrawRequest", "account": "nobody" }).to_string());
    assert_eq!(lines.answer(5).await["error"]["kind"], "noAccount");

    // Bob takes his back: the app is told the account went and why, then answered.
    bridge.send(&json!({ "id": 6, "op": "withdrawRequest", "account": account }).to_string());
    let gone = lines
        .next("the account's removal", |line| {
            line["change"]["kind"] == "accountRemoved"
        })
        .await;
    assert_eq!(gone["change"]["account"], account.as_str(), "{gone}");
    assert_eq!(gone["change"]["reason"], "withdrawn", "{gone}");
    let answered = lines.answer(6).await;
    assert_eq!(answered["ok"], Value::Null, "{answered}");
    assert!(answered.get("error").is_none(), "{answered}");
    bridge.send(&json!({ "id": 7, "op": "accounts" }).to_string());
    assert_eq!(lines.answer(7).await["ok"], json!([]));
    bridge.stop();
    ada_bridge.stop();
}

/// Asks the bridge for something and waits for its answer.
struct Asking<'a> {
    bridge: &'a Bridge,
    lines: Lines,
    account: String,
    next: u64,
}

impl Asking<'_> {
    async fn ask(&mut self, op: &str, mut request: Value) -> Value {
        self.next += 1;
        request["id"] = json!(self.next);
        request["op"] = json!(op);
        request["account"] = json!(self.account);
        self.bridge.send(&request.to_string());
        self.lines.answer(self.next).await
    }

    /// What `op` answers with; it must not fail.
    async fn done(&mut self, op: &str, request: Value) -> Value {
        let answer = self.ask(op, request).await;
        assert!(answer.get("error").is_none(), "{op}: {answer}");
        answer["ok"].clone()
    }

    /// Reads `query` until `found` gives something.
    async fn until<T>(
        &mut self,
        what: &str,
        query: Value,
        found: impl Fn(&Value) -> Option<T>,
    ) -> T {
        let mut last = Value::Null;
        for _ in 0..300 {
            let read = self.done("read", json!({ "query": query })).await;
            if let Some(value) = found(&read["value"]) {
                return value;
            }
            last = read;
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        panic!("never came: {what}; last {last}");
    }
}

/// Mail as the app reads it (spec 8.3): its lists and conversations are live queries, and what
/// the person does to their mail goes through Mail's requests.
#[tokio::test(flavor = "multi_thread")]
async fn mail_is_read_starred_answered_and_filed() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let ada_device = Device::new(&w);
    let ada_client = ada_device.start();
    let ada = enrol(&w, &ada_client, w.server.addr(), &w.ada_code, w.ada.actor()).await;
    live(&ada).await;
    ada.open_mailbox().await.unwrap();

    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(&w, bridge.client(), w.server.addr(), &bob_code, bob).await;
    live(&account).await;
    let mut bob = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };

    // Opening Mail makes Bob's own mailbox.
    bob.done("openMailbox", json!({})).await;
    let mailbox = bob
        .until(
            "Bob's own mailbox",
            json!({ "kind": "mailNavigation" }),
            |navigation| {
                navigation["mailboxes"]
                    .as_array()?
                    .iter()
                    .find(|m| m["own"] == true)?["id"]
                    .as_str()
                    .map(str::to_owned)
            },
        )
        .await;

    // Ada attaches a file through a bridge of her own: it has its id at once.
    let plan = w.dir.join("plan.pdf");
    std::fs::write(&plan, b"%PDF-1.7 the plan").unwrap();
    let attached = ada.attach_file(plan.to_str().unwrap(), None).await.unwrap();
    let file = attached.attachment.clone().expect("an attached file's id");

    // Ada writes to him, asking for his approval. It is unread in his Inbox.
    let mail = scribant_client_core::mail::Composed {
        attachments: vec![file.clone()],
        subject: "Pilot kickoff".into(),
        body: Some(
            json!({ "type": "doc", "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Four of us on Tuesday." }] }] }),
        ),
        to: vec![account.view().await.unwrap().user],
        approval: true,
        ..Default::default()
    };
    let item = ada.send_mail(None, &mail).await.unwrap();
    let inbox = json!({ "kind": "mailList", "mailbox": mailbox, "folder": { "kind": "inbox" } });
    let row = bob
        .until("the mail, in Bob's Inbox", inbox.clone(), |list| {
            list["rows"]
                .as_array()?
                .iter()
                .find(|row| row["item"] == item.as_str())
                .cloned()
        })
        .await;
    assert_eq!(row["subject"], "Pilot kickoff");
    assert_eq!(row["unread"], true, "{row}");
    assert_eq!(row["awaitingDecision"], true, "{row}");

    // He reads it, stars it and approves it.
    bob.done("markMailRead", json!({ "items": [item], "read": true }))
        .await;
    bob.done("starMail", json!({ "item": item, "on": true }))
        .await;
    bob.done("decideMail", json!({ "item": item, "approve": true }))
        .await;
    let read = bob
        .until(
            "the mail read, starred and decided",
            inbox.clone(),
            |list| {
                list["rows"]
                    .as_array()?
                    .iter()
                    .find(|row| {
                        row["item"] == item.as_str()
                            && row["unread"] == false
                            && row["starred"] == true
                            && row["awaitingDecision"] == false
                    })
                    .cloned()
            },
        )
        .await;
    assert_eq!(read["conversation"], item.as_str());
    let conversation = bob
        .done(
            "read",
            json!({ "query": { "kind": "mailConversation", "conversation": item } }),
        )
        .await;
    let shown = &conversation["value"]["items"][0];
    assert_eq!(shown["decisions"][0]["decision"], "approved", "{shown}");
    // The file it attaches is opened, and a plain copy written where the person asked.
    assert_eq!(shown["attachments"][0]["id"], file.as_str(), "{shown}");
    assert_eq!(shown["attachments"][0]["name"], "plan.pdf");
    let opened = bob.done("openFile", json!({ "file": file })).await;
    assert_eq!(opened["name"], "plan.pdf", "{opened}");
    assert_eq!(opened["mediaType"], "application/pdf");
    assert_eq!(opened["size"], 17);
    let read = bob
        .done("readFile", json!({ "file": file, "rendition": "content" }))
        .await;
    assert_eq!(read["mediaType"], "application/pdf", "{read}");
    assert_eq!(read["data"], "JVBERi0xLjcgdGhlIHBsYW4=");
    let copy = w.dir.join("bob's copy of the plan.pdf");
    bob.done("exportFile", json!({ "file": file, "dest": copy }))
        .await;
    assert_eq!(std::fs::read(&copy).unwrap(), b"%PDF-1.7 the plan");
    let nowhere = bob
        .ask("exportFile", json!({ "file": file, "dest": "plan.pdf" }))
        .await;
    assert_eq!(nowhere["error"]["kind"], "notAllowed", "{nowhere}");
    // He attaches one of his own, and takes it back.
    let reply = w.dir.join("reply.txt");
    std::fs::write(&reply, b"Yes.").unwrap();
    let upload = bob.done("attachFile", json!({ "path": reply })).await;
    assert_eq!(upload["name"], "reply.txt", "{upload}");
    let mine = upload["attachment"].as_str().expect("its id").to_owned();
    bob.done("cancelAttachment", json!({ "file": mine })).await;

    // Its sender is a member, not an outside contact.
    let author = shown["author"].as_str().unwrap().to_owned();
    assert_eq!(
        bob.done("contacts", json!({ "ids": [author] })).await,
        json!([])
    );
    // Mail from inside has no HTML of its own.
    assert_eq!(
        bob.done("mailHtml", json!({ "item": item })).await,
        Value::Null
    );

    // Archived, it leaves the Inbox for the Archive.
    bob.done(
        "fileMail",
        json!({ "items": [item], "mailbox": mailbox, "folder": "archive" }),
    )
    .await;
    bob.until("an Inbox without it", inbox, |list| {
        list["rows"]
            .as_array()?
            .iter()
            .all(|row| row["item"] != item.as_str())
            .then_some(())
    })
    .await;
    let archive =
        json!({ "kind": "mailList", "mailbox": mailbox, "folder": { "kind": "archive" } });
    bob.until("the mail, in the Archive", archive, |list| {
        list["rows"]
            .as_array()?
            .iter()
            .any(|row| row["item"] == item.as_str())
            .then_some(())
    })
    .await;

    // He answers: first a draft, kept, then sent as it; Ada has it.
    let answer = json!({ "subject": "Re: Pilot kickoff", "to": [w.ada.actor().to_string()], "replyTo": item });
    // Its body is written as Markdown, and read back as Markdown to go on writing it.
    let draft = bob
        .done(
            "saveMailDraft",
            json!({ "mail": answer, "text": "I'll **be** there." }),
        )
        .await
        .as_str()
        .expect("the draft's id")
        .to_owned();
    bob.until(
        "the draft, kept",
        json!({ "kind": "mailDrafts" }),
        |drafts| {
            drafts
                .as_array()?
                .iter()
                .any(|d| d["id"] == draft.as_str())
                .then_some(())
        },
    )
    .await;
    let kept = bob
        .done("read", json!({ "query": { "kind": "mailDrafts" } }))
        .await;
    let body = kept["value"][0]["mail"]["body"].clone();
    assert!(body.to_string().contains("bold"), "{body}");
    let again = bob.done("toMarkdown", json!({ "body": body })).await;
    assert_eq!(again.as_str().map(str::trim), Some("I'll **be** there."));
    let sent = bob
        .done(
            "sendMail",
            json!({ "draft": draft, "mail": answer, "text": "I'll **be** there." }),
        )
        .await;
    assert_eq!(sent, draft.as_str());
    bob.until("no draft left", json!({ "kind": "mailDrafts" }), |drafts| {
        drafts.as_array()?.is_empty().then_some(())
    })
    .await;
    eventually("Bob's answer, with Ada", || async {
        let watched = ada
            .watch(scribant_client_core::live::LiveQuery::MailConversation {
                conversation: item.clone(),
            })
            .await
            .unwrap();
        ada.unwatch(&watched.id).await.unwrap();
        serde_json::to_value(&watched.result).unwrap()["value"]["items"]
            .as_array()
            .is_some_and(|items| items.iter().any(|i| i["id"] == draft.as_str()))
            .then_some(())
    })
    .await;
    // A draft that is not wanted is deleted.
    let unwanted = bob
        .done(
            "saveMailDraft",
            // With no words yet, as a draft just begun has none.
            json!({ "mail": { "subject": "Never mind" }, "text": " \n" }),
        )
        .await;
    bob.done("clearMailDraft", json!({ "draft": unwanted }))
        .await;
    bob.until("no draft left", json!({ "kind": "mailDrafts" }), |drafts| {
        drafts.as_array()?.is_empty().then_some(())
    })
    .await;

    // What is not an item is not filed, and says so.
    let refused = bob
        .ask("starMail", json!({ "item": "not an id", "on": true }))
        .await;
    assert_eq!(refused["error"]["kind"], "notAllowed", "{refused}");
    let unknown = bob.ask("mailEverything", json!({})).await;
    assert_eq!(unknown["error"]["kind"], "notAllowed", "{unknown}");
    drop(bob);
    bridge.stop();
}

/// What a person sets up for their mail (spec 8.3, decision 0067) goes through the bridge
/// too: what they type is kept as rich text, and read back as they typed it.
#[tokio::test(flavor = "multi_thread")]
async fn mail_is_set_up() {
    let w = world().await;
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };
    ada.done("openMailbox", json!({})).await;
    let mailbox = ada
        .until(
            "her own mailbox",
            json!({ "kind": "mailNavigation" }),
            |n| {
                n["mailboxes"]
                    .as_array()?
                    .iter()
                    .find(|m| m["own"] == true)?["id"]
                    .as_str()
                    .map(str::to_owned)
            },
        )
        .await;

    // A signature of two lines is kept with its line break, and read back as typed.
    ada.done(
        "setMailSignature",
        json!({ "mailbox": mailbox, "text": "Ada\nAcme" }),
    )
    .await;
    let signature = ada
        .until("the signature", json!({ "kind": "mailSettings" }), |s| {
            s["signatures"]
                .as_array()?
                .first()
                .map(|s| s["body"].clone())
        })
        .await;
    assert_eq!(signature["content"][0]["content"][1]["type"], "hardBreak");
    let typed = ada.done("toMarkdown", json!({ "body": signature })).await;
    assert_eq!(typed, "Ada\nAcme");

    // A folder, a label, and a rule that files into the one and puts on the other.
    let folder = ada
        .done(
            "saveMailTag",
            json!({ "kind": "folder", "name": "Receipts" }),
        )
        .await;
    let label = ada
        .done("saveMailTag", json!({ "kind": "label", "name": "Team" }))
        .await;
    ada.until(
        "the folder and the label",
        json!({ "kind": "mailNavigation" }),
        |n| {
            (n["folders"][0]["name"] == "Receipts" && n["labels"][0]["name"] == "Team")
                .then_some(())
        },
    )
    .await;
    ada.done(
        "saveMailTag",
        json!({ "kind": "folder", "tag": folder, "name": "Bills" }),
    )
    .await;
    let rule = ada
        .done(
            "saveMailRule",
            json!({ "rule": { "subject": "invoice", "folder": folder, "label": label, "read": true } }),
        )
        .await;
    ada.done(
        "saveMailTemplate",
        json!({ "name": "Thanks", "subject": "Thank you", "text": "Thanks,\nAda" }),
    )
    .await;
    ada.done(
        "setMailAway",
        json!({ "away": { "starts": "2030-01-01T00:00:00Z", "ends": "2030-01-08T00:00:00Z", "subject": "Away", "text": "Back on the 8th." } }),
    )
    .await;
    let set = ada
        .until("what was set up", json!({ "kind": "mailSettings" }), |s| {
            let done = s["rules"][0]["id"] == rule
                && s["templates"][0]["name"] == "Thanks"
                && s["away"]["subject"] == "Away"
                && s["pending"] == false;
            done.then(|| s.clone())
        })
        .await;
    assert_eq!(set["rules"][0]["subject"], "invoice");
    assert_eq!(set["rules"][0]["read"], true);
    assert_eq!(
        set["templates"][0]["body"]["content"][0]["content"][1]["type"],
        "hardBreak"
    );
    ada.until(
        "the folder, renamed",
        json!({ "kind": "mailNavigation" }),
        |n| (n["folders"][0]["name"] == "Bills").then_some(()),
    )
    .await;

    // Her mail is sent on to Bob, who may also read her mailbox.
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user
        .to_string();
    ada.until(
        "Bob, in the directory",
        json!({ "kind": "directory" }),
        |d| {
            d["people"]
                .as_array()?
                .iter()
                .any(|p| p["id"] == bob.as_str())
                .then_some(())
        },
    )
    .await;
    ada.done("setMailForwarding", json!({ "to": [bob] })).await;
    ada.done(
        "setMailDelegate",
        json!({ "mailbox": mailbox, "delegate": bob, "on": true }),
    )
    .await;
    ada.until(
        "forwarding to Bob",
        json!({ "kind": "mailSettings" }),
        |s| (s["forwarding"] == json!([bob]) && s["pending"] == false).then_some(()),
    )
    .await;
    ada.until(
        "Bob, her delegate",
        json!({ "kind": "mailNavigation" }),
        |n| (n["mailboxes"][0]["delegates"] == json!([bob])).then_some(()),
    )
    .await;
    ada.done("setMailForwarding", json!({ "to": [] })).await;
    ada.done(
        "setMailDelegate",
        json!({ "mailbox": mailbox, "delegate": bob, "on": false }),
    )
    .await;
    ada.until("no delegate", json!({ "kind": "mailNavigation" }), |n| {
        (n["mailboxes"][0]["delegates"] == json!([])).then_some(())
    })
    .await;

    // Each is taken away again.
    ada.done("setMailAway", json!({})).await;
    ada.done("deleteMailRule", json!({ "rule": rule })).await;
    let template = set["templates"][0]["id"].clone();
    ada.done("deleteMailTemplate", json!({ "template": template }))
        .await;
    ada.done("setMailSignature", json!({ "mailbox": mailbox }))
        .await;
    ada.done("deleteMailTag", json!({ "kind": "label", "tag": label }))
        .await;
    ada.until("nothing set up", json!({ "kind": "mailSettings" }), |s| {
        let none = s["rules"].as_array().is_some_and(Vec::is_empty)
            && s["templates"].as_array().is_some_and(Vec::is_empty)
            && s["signatures"].as_array().is_some_and(Vec::is_empty)
            && s["forwarding"].as_array().is_some_and(Vec::is_empty)
            && s["away"].is_null();
        none.then_some(())
    })
    .await;

    // No issue is held to link a ticket to, and what is not held mail is not released.
    let found = ada.done("findMailIssues", json!({ "text": "bug" })).await;
    assert_eq!(found, json!([]));
    let refused = ada
        .ask("releaseHeldMail", json!({ "item": "not an id" }))
        .await;
    assert_eq!(refused["error"]["kind"], "notAllowed", "{refused}");
    bridge.stop();
}

/// Issues as the app works on them (spec 8.11): a list is made, an issue is filed in typed
/// words that mention someone, triaged, commented on, and its history read.
#[tokio::test(flavor = "multi_thread")]
async fn issues_are_filed_triaged_and_commented_on() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let bob = bob_id.to_string();
    // Bob joins, on a device of his own, to be told of what mentions him.
    let bob_device = Device::new(&w);
    let bob_client = bob_device.start();
    let bob_account = enrol(&w, &bob_client, w.server.addr(), &bob_code, bob_id).await;
    live(&bob_account).await;
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let me = account.view().await.unwrap().user;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };

    // A list, in the first space she may make one in, with a component and a milestone.
    let space = ada
        .until(
            "a space for a list",
            json!({ "kind": "issuesNavigation" }),
            |n| n["spaces"][0]["id"].as_str().map(str::to_owned),
        )
        .await;
    let list = ada
        .done(
            "createIssueList",
            json!({ "space": space, "name": "Bugs", "key": "BUG", "description": "What is broken.", "components": ["Sync"] }),
        )
        .await;
    let milestone = ada
        .done(
            "createMilestone",
            json!({ "list": list, "name": "Release 1", "due": "2030-01-31" }),
        )
        .await;
    ada.until("the list", json!({ "kind": "issuesNavigation" }), |n| {
        let made = n["lists"][0]["key"] == "BUG"
            && n["lists"][0]["milestones"][0]["name"] == "Release 1"
            && n["lists"][0]["pending"] == false;
        made.then_some(())
    })
    .await;
    ada.until(
        "Bob, in the directory",
        json!({ "kind": "directory" }),
        |d| {
            d["people"]
                .as_array()?
                .iter()
                .any(|p| p["id"] == bob.as_str())
                .then_some(())
        },
    )
    .await;

    // Filed in two typed lines, the second naming Bob: it is numbered, in triage, and its
    // description keeps the line break and the mention.
    let issue = ada
        .done(
            "fileIssue",
            json!({ "list": list, "fields": { "title": "Sync asks for everything", "text": "After waking.\n@Bob saw it too.", "component": "Sync" } }),
        )
        .await;
    let filed = ada
        .until(
            "the issue, numbered",
            json!({ "kind": "issue", "issue": issue }),
            |i| (i["issue"]["key"] == "BUG-1" && i["issue"]["pending"] == false).then(|| i.clone()),
        )
        .await;
    assert_eq!(filed["issue"]["status"], "triage");
    let line = &filed["description"]["content"][0]["content"];
    assert_eq!(line[1]["type"], "hardBreak", "{line}");
    assert_eq!(line[2]["type"], "mention", "{line}");
    assert_eq!(line[2]["attrs"]["id"], bob.as_str());
    let typed = ada
        .done("toMarkdown", json!({ "body": filed["description"] }))
        .await;
    assert_eq!(typed, "After waking.\n@Bob saw it too.");

    // Given a severity, an assignee and a milestone, it joins the open issues by itself; then
    // it is taken up.
    ada.done(
        "updateIssue",
        json!({ "issue": issue, "changes": { "severity": "high", "assignee": me, "milestone": milestone } }),
    )
    .await;
    ada.until(
        "the issue, open",
        json!({ "kind": "issue", "issue": issue }),
        |i| (i["issue"]["status"] == "open" && i["issue"]["pending"] == false).then_some(()),
    )
    .await;
    ada.done(
        "setIssueStatus",
        json!({ "issue": issue, "status": "progress" }),
    )
    .await;
    // Its description is retyped, and cleared with no words.
    ada.done(
        "updateIssue",
        json!({ "issue": issue, "changes": { "text": "" } }),
    )
    .await;
    ada.until(
        "no description",
        json!({ "kind": "issue", "issue": issue }),
        |i| {
            (i["description"].is_null()
                && i["issue"]["status"] == "progress"
                && i["issue"]["pending"] == false)
                .then_some(())
        },
    )
    .await;

    // She may edit it and comment on it, and has nothing unread about it.
    let verbs = ada.done("verbs", json!({ "object": issue })).await;
    let may = |verb: &str| {
        verbs["verbs"]
            .as_array()
            .is_some_and(|all| all.contains(&json!(verb)))
    };
    assert!(may("edit") && may("comment"), "{verbs}");
    let read = ada
        .done("readNotificationsUnder", json!({ "object": issue }))
        .await;
    assert_eq!(read, 0);
    // The device holds it, so there is nothing to fetch to open it.
    assert_eq!(ada.done("reveal", json!({ "object": issue })).await, true);

    // A comment, changed, and then deleted; one with no words and no files is refused.
    let comment = ada
        .done(
            "postIssueComment",
            json!({ "issue": issue, "text": "Looking today." }),
        )
        .await;
    ada.until(
        "the comment",
        json!({ "kind": "issue", "issue": issue }),
        |i| {
            (i["comments"][0]["id"] == comment && i["comments"][0]["pending"] == false)
                .then_some(())
        },
    )
    .await;
    ada.done(
        "editIssueComment",
        json!({ "comment": comment, "text": "Looking **today**." }),
    )
    .await;
    ada.until(
        "the comment, edited",
        json!({ "kind": "issue", "issue": issue }),
        |i| {
            let c = &i["comments"][0];
            (c["id"] == comment && c["edited"] == true && c["pending"] == false).then_some(())
        },
    )
    .await;
    let empty = ada
        .ask("postIssueComment", json!({ "issue": issue, "text": "  " }))
        .await;
    assert_eq!(empty["error"]["kind"], "notAllowed", "{empty}");

    // Someone a comment mentions is told, though the issue is not theirs.
    let asking = ada
        .done(
            "postIssueComment",
            json!({ "issue": issue, "text": "@Bob, could you look at this too?" }),
        )
        .await;
    ada.until(
        "the comment that mentions Bob",
        json!({ "kind": "issue", "issue": issue }),
        |i| {
            let c = i["comments"]
                .as_array()?
                .iter()
                .find(|c| c["id"] == asking)?;
            (c["pending"] == false).then_some(())
        },
    )
    .await;
    let pool = sqlx::PgPool::connect(&w.config.database_url).await.unwrap();
    let mut told = false;
    for _ in 0..100 {
        // Each org's rows are seen only from within it.
        let mut tx = pool.begin().await.unwrap();
        sqlx::query("SELECT set_config('coldline.org_id', $1, true)")
            .bind(w.ada.org().to_string())
            .execute(&mut *tx)
            .await
            .unwrap();
        let found: Option<(String,)> = sqlx::query_as(
            "SELECT value->>'trigger' FROM annotations WHERE kind = 'coldline.notification' AND holder = $1::uuid AND object_id = $2::uuid",
        )
        .bind(&bob)
        .bind(asking.as_str().unwrap())
        .fetch_optional(&mut *tx)
        .await
        .unwrap();
        tx.commit().await.unwrap();
        if let Some((trigger,)) = found {
            assert_eq!(trigger, "mention");
            told = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(told, "Bob was not told of the comment that mentions him");

    // The list shows it under its place's filter; its history says what happened.
    let listed = ada
        .done(
            "read",
            json!({ "query": { "kind": "issueList", "list": list, "filter": { "statuses": ["open", "progress"], "assignee": "me" } } }),
        )
        .await;
    assert_eq!(listed["value"]["issues"][0]["key"], "BUG-1");
    assert_eq!(listed["value"]["issues"][0]["comments"], 2);
    let history = ada.done("issueHistory", json!({ "issue": issue })).await;
    assert!(
        history.as_array().is_some_and(|h| h.len() >= 3),
        "{history}"
    );
    ada.done("deleteIssueComment", json!({ "comment": comment }))
        .await;
    ada.until(
        "the first comment gone",
        json!({ "kind": "issue", "issue": issue }),
        |i| {
            let left = i["comments"].as_array()?;
            (left.len() == 1 && left[0]["id"] == asking).then_some(())
        },
    )
    .await;

    // The milestone is closed, and the list renamed.
    ada.done(
        "updateMilestone",
        json!({ "milestone": milestone, "changes": { "closed": true } }),
    )
    .await;
    ada.done(
        "updateIssueList",
        json!({ "list": list, "changes": { "name": "Defects" } }),
    )
    .await;
    ada.until(
        "the list, renamed",
        json!({ "kind": "issuesNavigation" }),
        |n| {
            let l = &n["lists"][0];
            (l["name"] == "Defects" && l["milestones"][0]["closed"] == true).then_some(())
        },
    )
    .await;
    bridge.stop();
}

/// Docs' browser as the app works in it (spec 8.4): folders, documents and files are made,
/// named, starred, moved, shared and trashed, and a file has versions and a check-out.
#[tokio::test(flavor = "multi_thread")]
async fn folders_documents_and_files_are_kept() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user
        .to_string();
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };
    let listing =
        |id: &Value| json!({ "kind": "docsListing", "place": { "kind": "folder", "id": id } });
    let named = |listing: &Value, name: &str| -> Option<Value> {
        listing["items"]
            .as_array()?
            .iter()
            .find(|i| i["name"] == name && i["pending"] == false)
            .cloned()
    };

    // A folder in the first space, and a document in it, retitled and starred.
    let space = ada
        .until("a space", json!({ "kind": "docsNavigation" }), |n| {
            n["spaces"][0]["id"].as_str().map(str::to_owned)
        })
        .await;
    let folder = ada
        .done("createFolder", json!({ "parent": space, "name": "Plans" }))
        .await;
    let document = ada
        .done(
            "createDocument",
            json!({ "parent": folder, "title": "Untitled" }),
        )
        .await;
    ada.done(
        "renameObject",
        json!({ "object": document, "name": "Release plan", "document": true }),
    )
    .await;
    ada.done("starItem", json!({ "item": document, "starred": true }))
        .await;
    ada.until("the document, retitled", listing(&folder), |l| {
        named(l, "Release plan").filter(|i| i["kind"] == "doc" && i["starred"] == true)
    })
    .await;
    let path = ada.done("read", json!({ "query": listing(&folder) })).await;
    assert_eq!(path["value"]["path"][1]["name"], "Plans", "{path}");
    ada.until(
        "the document, among the starred",
        json!({ "kind": "docsListing", "place": { "kind": "starred" } }),
        |l| named(l, "Release plan"),
    )
    .await;

    // Opened, it is in Recent. It is written out as Markdown, and that is read in again.
    ada.done("docsOpened", json!({ "object": document })).await;
    ada.until(
        "the document, in Recent",
        json!({ "kind": "docsListing", "place": { "kind": "recent" } }),
        |l| named(l, "Release plan"),
    )
    .await;
    let written = w.dir.join("release-plan.md");
    ada.done(
        "exportDocument",
        json!({ "document": document, "format": "markdown", "dest": written }),
    )
    .await;
    assert!(written.exists());
    std::fs::write(&written, "# Notes\n\nTwo things.").unwrap();
    let imported = ada
        .done(
            "importDocument",
            json!({ "parent": folder, "title": "Notes", "format": "markdown", "path": written }),
        )
        .await;
    ada.until("the imported document", listing(&folder), |l| {
        named(l, "Notes").filter(|i| i["id"] == imported)
    })
    .await;

    // A document from a starter every org has.
    let templates = ada.done("templates", json!({ "space": space })).await;
    let starter = templates
        .as_array()
        .and_then(|all| all.iter().find(|t| t["starter"] == "meeting-notes"))
        .expect("the meeting notes starter")["id"]
        .clone();
    ada.done(
        "createFromTemplate",
        json!({ "parent": folder, "title": "Monday", "template": starter, "locale": "en" }),
    )
    .await;
    ada.until("the document from a template", listing(&folder), |l| {
        named(l, "Monday")
    })
    .await;

    // A file is uploaded into the folder, checked out and in, and given a second version.
    let report = w.dir.join("report.txt");
    std::fs::write(&report, "First.").unwrap();
    ada.done(
        "uploadFile",
        json!({ "parent": folder, "path": report, "mediaType": "text/plain" }),
    )
    .await;
    let file = ada
        .until("the file, uploaded", listing(&folder), |l| {
            named(l, "report.txt").map(|i| i["id"].clone())
        })
        .await;
    ada.done("checkOutFile", json!({ "file": file, "out": true }))
        .await;
    ada.until("the file, checked out", listing(&folder), |l| {
        named(l, "report.txt").filter(|i| !i["checkOut"].is_null())
    })
    .await;
    ada.done("checkOutFile", json!({ "file": file, "out": false }))
        .await;
    std::fs::write(&report, "Second, and longer.").unwrap();
    ada.done("uploadVersion", json!({ "file": file, "path": report }))
        .await;
    ada.until("the file's second version", listing(&folder), |l| {
        named(l, "report.txt").filter(|i| i["fileVersion"] == 2 && i["checkOut"].is_null())
    })
    .await;
    let versions = ada.done("fileVersions", json!({ "file": file })).await;
    assert_eq!(versions.as_array().map(Vec::len), Some(2), "{versions}");
    // Its first version is written out where asked.
    let first = w.dir.join("first.txt");
    ada.done(
        "exportFile",
        json!({ "file": file, "version": 1, "dest": first }),
    )
    .await;
    assert_eq!(std::fs::read_to_string(&first).unwrap(), "First.");

    // Bob is given the folder to view, and it is taken back.
    ada.until(
        "Bob, in the directory",
        json!({ "kind": "directory" }),
        |d| {
            d["people"]
                .as_array()?
                .iter()
                .any(|p| p["id"] == bob.as_str())
                .then_some(())
        },
    )
    .await;
    ada.done(
        "grant",
        json!({ "object": folder, "principal": bob, "role": "coldline.viewer" }),
    )
    .await;
    let mut granted = None;
    for _ in 0..100 {
        let access = ada.done("whoHasAccess", json!({ "object": folder })).await;
        granted = access.as_array().and_then(|all| {
            all.iter()
                .find(|a| a["grant"]["principal"] == bob.as_str() && a["grant"]["object"] == folder)
                .map(|a| a["grant"]["id"].clone())
        });
        if granted.is_some() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let granted = granted.expect("Bob's grant on the folder");
    ada.done("revoke", json!({ "object": folder, "grant": granted }))
        .await;

    // The file is moved up into the space, and the first document trashed.
    ada.done("moveObject", json!({ "object": file, "parent": space }))
        .await;
    ada.until("the file, in the space", listing(&json!(space)), |l| {
        named(l, "report.txt")
    })
    .await;
    ada.done("trashObject", json!({ "object": document })).await;
    ada.until("a folder without the document", listing(&folder), |l| {
        named(l, "Release plan").is_none().then_some(())
    })
    .await;
    // A Markdown file is opened as rich text, and what is saved is its next version, written
    // as Markdown again.
    let notes = w.dir.join("release-notes.md");
    std::fs::write(&notes, "# Release 2.19\n\nQuicker.\n").unwrap();
    ada.done("uploadFile", json!({ "parent": folder, "path": notes }))
        .await;
    let markdown = ada
        .until("the Markdown file", listing(&folder), |l| {
            named(l, "release-notes.md").map(|i| i["id"].clone())
        })
        .await;
    let opened = ada.done("openTextFile", json!({ "file": markdown })).await;
    assert_eq!(opened["format"], "markdown", "{opened}");
    assert_eq!(opened["version"], 1, "{opened}");
    assert_eq!(
        opened["content"]["content"][0]["type"], "heading",
        "{opened}"
    );
    let saved = ada
        .done(
            "saveTextFile",
            json!({ "file": markdown, "content": {
                "type": "doc",
                "content": [
                    { "type": "heading", "attrs": { "level": 1 }, "content": [{ "type": "text", "text": "Release 2.19" }] },
                    { "type": "paragraph", "content": [{ "type": "text", "text": "Much quicker." }] },
                ],
            } }),
        )
        .await;
    assert!(saved["newer"].is_null(), "{saved}");
    ada.until("the file's second version", listing(&folder), |l| {
        named(l, "release-notes.md").filter(|i| i["fileVersion"] == 2)
    })
    .await;
    let copy = w.dir.join("release-notes-out.md");
    ada.done("exportFile", json!({ "file": markdown, "dest": copy }))
        .await;
    let written = std::fs::read_to_string(&copy).unwrap();
    assert!(
        written.contains("# Release 2.19") && written.contains("Much quicker."),
        "{written}"
    );
    // A file that is no text is not opened this way.
    let refused = ada.ask("openTextFile", json!({ "file": file })).await;
    assert!(
        refused.get("error").is_some() || refused["ok"]["format"] == "plain",
        "{refused}"
    );

    // A picture for a document is given its id at once, and arrives under it.
    let picture = w.dir.join("chart.png");
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\nnot much of a picture").unwrap();
    let chosen = ada
        .done("uploadNamed", json!({ "parent": folder, "path": picture }))
        .await;
    assert!(chosen.is_string(), "{chosen}");
    ada.until("the picture, under the id chosen", listing(&folder), |l| {
        named(l, "chart.png").filter(|i| i["id"] == chosen)
    })
    .await;
    let mine = ada.done("myFiles", json!({})).await;
    assert!(mine.is_string(), "{mine}");
    bridge.stop();
}

/// Has the server make a version of every document that waits for one, now.
async fn compact_now(w: &common::World) {
    let pool = sqlx::PgPool::connect(&w.config.database_url).await.unwrap();
    let mut tx = pool.begin().await.unwrap();
    sqlx::query("SELECT set_config('coldline.jobs', 'worker', true)")
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("UPDATE jobs SET run_at = now() WHERE kind = 'compact_document' AND NOT parked")
        .execute(&mut *tx)
        .await
        .unwrap();
    // The workers sleep until the job's old time unless told the queue changed.
    sqlx::query("SELECT pg_notify($1, '')")
        .bind(scribant_store::JOBS_CHANNEL)
        .execute(&mut *tx)
        .await
        .unwrap();
    tx.commit().await.unwrap();
}

/// A document as its window uses it (decision 0178): the core holds it and each window's
/// page mirrors it, so opening gives its state, and what one window changes reaches the
/// others as updates. Its comments and versions are asked for beside it.
#[tokio::test(flavor = "multi_thread")]
async fn a_document_is_opened_edited_commented_on_and_restored() {
    use base64::Engine as _;
    use base64::engine::general_purpose::STANDARD;

    let w = world().await;
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };
    let space = ada
        .until("a space", json!({ "kind": "docsNavigation" }), |n| {
            n["spaces"][0]["id"].as_str().map(str::to_owned)
        })
        .await;
    // Docs shows the space, which the device then keeps, with what is made in it (decision
    // 0184).
    ada.done(
        "watch",
        json!({ "query": { "kind": "docsListing", "place": { "kind": "folder", "id": space } } }),
    )
    .await;
    let document = ada
        .done(
            "createDocument",
            json!({ "parent": space, "title": "Notes" }),
        )
        .await;

    // Two windows open it: each has its own number, and the document as one update.
    let first = ada
        .done(
            "openDocument",
            json!({ "document": document, "stream": "one" }),
        )
        .await;
    let second = ada
        .done(
            "openDocument",
            json!({ "document": document, "stream": "two" }),
        )
        .await;
    assert_ne!(first["viewer"], second["viewer"], "{first} {second}");
    let state = STANDARD
        .decode(second["state"].as_str().expect("the document's state"))
        .unwrap();

    // What the first window's page types reaches the second, and not itself.
    let typed = scribant_docs::update_from_rich_text(&json!({
        "type": "doc",
        "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Ship on Monday." }] }],
    }))
    .unwrap();
    ada.next += 1;
    bridge.send(
        &json!({
            "id": ada.next, "op": "editDocument", "account": ada.account, "document": document,
            "viewer": first["viewer"], "update": STANDARD.encode(&typed),
        })
        .to_string(),
    );
    let told = ada
        .lines
        .next("the update, in the other window", |line| {
            line["event"] == "document" && line["update"].is_string()
        })
        .await;
    assert_eq!(told["stream"], "two", "{told}");
    let update = STANDARD.decode(told["update"].as_str().unwrap()).unwrap();
    let mirror =
        scribant_docs::Document::from_updates([state.as_slice(), update.as_slice()]).unwrap();
    assert!(mirror.xml().unwrap().contains("Ship on Monday."));
    let refused = ada
        .ask(
            "editDocument",
            json!({ "document": document, "viewer": first["viewer"], "update": "not base64!" }),
        )
        .await;
    assert_eq!(refused["error"]["kind"], "notAllowed", "{refused}");

    // The others reading it are followed, once the server has it, and the user's own
    // selection is told.
    ada.until(
        "the document, on the server",
        json!({ "kind": "docsListing", "place": { "kind": "folder", "id": space } }),
        |l| {
            l["items"]
                .as_array()?
                .iter()
                .find(|i| i["id"] == document && i["pending"] == false)
                .map(|_| ())
        },
    )
    .await;
    ada.done("watchPresence", json!({ "container": document }))
        .await;
    ada.done("setCursor", json!({ "document": document })).await;
    // Who is there is known once the server has answered the watch: nothing until then.
    let mut presence = Value::Null;
    for _ in 0..300 {
        presence = ada.done("presence", json!({ "container": document })).await;
        if !presence.is_null() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(presence["cursors"].is_array(), "{presence}");

    // A thread on some of its words, a reply changed and then deleted, and the thread resolved.
    let threads = json!({ "document": document });
    let thread = scribant_model::ObjectId::generate().to_string();
    let reply = scribant_model::ObjectId::generate().to_string();
    ada.done(
        "postDocumentComment",
        json!({ "document": document, "comment": thread, "text": "Is Monday firm?", "quote": "Monday" }),
    )
    .await;
    ada.done(
        "postDocumentComment",
        json!({ "document": document, "comment": reply, "text": "Yes.", "thread": thread }),
    )
    .await;
    let mut found = Value::Null;
    for _ in 0..300 {
        found = ada.done("documentThreads", threads.clone()).await;
        if found[0]["comments"]
            .as_array()
            .is_some_and(|c| c.len() == 2)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(found[0]["id"], thread.as_str(), "{found}");
    assert_eq!(found[0]["quote"], "Monday", "{found}");
    assert_eq!(
        found[0]["comments"][0]["text"], "Is Monday firm?",
        "{found}"
    );
    ada.done(
        "editDocumentComment",
        json!({ "document": document, "comment": reply, "text": "Yes, it is." }),
    )
    .await;
    ada.done(
        "resolveDocumentThread",
        json!({ "document": document, "thread": thread, "resolved": true }),
    )
    .await;
    for _ in 0..300 {
        found = ada.done("documentThreads", threads.clone()).await;
        if found[0]["resolved"] == true && found[0]["comments"][1]["text"] == "Yes, it is." {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(found[0]["resolved"], true, "{found}");
    assert_eq!(found[0]["comments"][1]["text"], "Yes, it is.", "{found}");
    ada.done(
        "deleteDocumentComment",
        json!({ "document": document, "comment": reply }),
    )
    .await;
    for _ in 0..300 {
        found = ada.done("documentThreads", threads.clone()).await;
        if found[0]["comments"][1]["text"] != "Yes, it is." {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_ne!(found[0]["comments"][1]["text"], "Yes, it is.", "{found}");

    // The server makes a version; it is named, more is typed, and the version restored:
    // both windows are told.
    compact_now(&w).await;
    let mut version = Value::Null;
    for _ in 0..300 {
        let versions = ada
            .done("documentVersions", json!({ "document": document }))
            .await;
        if versions[0]["snapshot"].is_string() {
            version = versions[0].clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(version["version"].is_u64(), "no version came");
    ada.done(
        "nameDocumentVersion",
        json!({ "document": document, "version": version["version"], "name": "First draft" }),
    )
    .await;
    let mut named = false;
    for _ in 0..300 {
        let versions = ada
            .done("documentVersions", json!({ "document": document }))
            .await;
        named = versions
            .as_array()
            .is_some_and(|all| all.iter().any(|v| v["name"] == "First draft"));
        if named {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(named, "the version was not named");
    let more = scribant_docs::update_from_rich_text(&json!({
        "type": "doc",
        "content": [{ "type": "paragraph", "content": [{ "type": "text", "text": "Or Tuesday." }] }],
    }))
    .unwrap();
    ada.done(
        "editDocument",
        json!({ "document": document, "viewer": first["viewer"], "update": STANDARD.encode(&more) }),
    )
    .await;
    ada.next += 1;
    bridge.send(
        &json!({
            "id": ada.next, "op": "restoreDocumentVersion", "account": ada.account,
            "document": document, "snapshot": version["snapshot"],
        })
        .to_string(),
    );
    ada.lines
        .next("the restored document, in a window", |line| {
            line["event"] == "document" && line["update"].is_string()
        })
        .await;
    let written = w.dir.join("notes.md");
    for _ in 0..300 {
        ada.done(
            "exportDocument",
            json!({ "document": document, "format": "markdown", "dest": written }),
        )
        .await;
        let text = std::fs::read_to_string(&written).unwrap();
        if text.contains("Ship on Monday.") && !text.contains("Or Tuesday.") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    let text = std::fs::read_to_string(&written).unwrap();
    assert!(
        text.contains("Ship on Monday.") && !text.contains("Or Tuesday."),
        "{text}"
    );

    // Closed, a window is told nothing more; a window that is not open cannot edit.
    for viewer in [&first["viewer"], &second["viewer"]] {
        ada.done(
            "closeDocument",
            json!({ "document": document, "viewer": viewer }),
        )
        .await;
    }
    let closed = ada
        .ask(
            "editDocument",
            json!({ "document": document, "viewer": first["viewer"], "update": STANDARD.encode(&more) }),
        )
        .await;
    assert!(closed.get("error").is_some(), "{closed}");
    bridge.stop();
}

/// What Chat asks beyond reading and posting: a message is changed and found by a search, a
/// direct conversation is started, and a message is deleted.
#[tokio::test(flavor = "multi_thread")]
async fn messages_are_changed_found_and_deleted_and_searches_kept() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user
        .to_string();
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };
    let home = ada
        .until("a channel", json!({ "kind": "conversations" }), |list| {
            list["spaces"][0]["channels"][0]["id"]
                .as_str()
                .map(str::to_owned)
        })
        .await;
    let conversation = json!({ "kind": "conversation", "conversation": home, "newest": 10 });
    let message = ada
        .done(
            "post",
            json!({ "conversation": home, "text": "The index is slow." }),
        )
        .await;
    let said = |list: &Value, id: &Value| -> Option<Value> {
        list["messages"]
            .as_array()?
            .iter()
            .find(|m| m["id"] == *id && m["pending"] == false)
            .cloned()
    };
    ada.until("the message, on the server", conversation.clone(), |c| {
        said(c, &message)
    })
    .await;

    // Its words are changed, as typed, and it says it was edited.
    ada.done(
        "editMessage",
        json!({ "message": message, "text": "The index is **quick** now." }),
    )
    .await;
    let edited = ada
        .until("the message, changed", conversation.clone(), |c| {
            said(c, &message).filter(|m| m["edited"] == true)
        })
        .await;
    let body = edited["body"].to_string();
    assert!(body.contains("quick") && body.contains("bold"), "{body}");

    // A search of Chat finds it by a word, with the word marked; in this conversation alone
    // too, and not in another.
    let mut hit = Value::Null;
    for _ in 0..300 {
        let page = ada
            .done(
                "search",
                json!({ "query": { "text": "quick", "types": ["coldline.chat.message"] } }),
            )
            .await;
        if page["hits"][0]["id"] == message {
            hit = page["hits"][0].clone();
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(hit["parent"], home.as_str(), "{hit}");
    let marked = hit["snippet"]
        .as_array()
        .is_some_and(|parts| parts.iter().any(|p| p["highlighted"] == true));
    assert!(marked, "{hit}");
    let within = ada
        .done(
            "search",
            json!({ "query": { "text": "quick", "types": ["coldline.chat.message"], "within": home } }),
        )
        .await;
    assert_eq!(within["hits"][0]["id"], message, "{within}");

    // A direct conversation with Bob is given its id at once, and comes into the list.
    let direct = ada
        .done("openDirect", json!({ "participants": [bob] }))
        .await;
    assert!(direct.is_string(), "{direct}");
    ada.until(
        "the direct conversation",
        json!({ "kind": "conversations" }),
        |list| {
            list["direct"]
                .as_array()?
                .iter()
                .find(|c| c["id"] == direct)
                .map(|_| ())
        },
    )
    .await;
    let nobody = ada.ask("openDirect", json!({ "participants": [] })).await;
    assert_eq!(nobody["error"]["kind"], "notAllowed", "{nobody}");
    let elsewhere = ada
        .done(
            "search",
            json!({ "query": { "text": "quick", "types": ["coldline.chat.message"], "within": direct } }),
        )
        .await;
    assert_eq!(elsewhere["hits"], json!([]), "{elsewhere}");

    // Go To finds a person by the start of their name, from what this device holds.
    let found = ada.done("switcher", json!({ "text": "Ad" })).await;
    let person = found.as_array().is_some_and(|items| {
        items
            .iter()
            .any(|i| i["kind"] == "person" && i["name"] == "Ada")
    });
    assert!(person, "{found}");

    // A search is saved under a name, and kept among the recent ones; then each is let go.
    let query = json!({ "text": "quick", "types": ["coldline.chat.message"], "within": home });
    let saved = ada
        .done(
            "saveSearch",
            json!({ "name": "Quick in home", "query": query }),
        )
        .await;
    let kept = ada
        .until(
            "the saved search",
            json!({ "kind": "savedSearches" }),
            |list| list.as_array()?.iter().find(|s| s["id"] == saved).cloned(),
        )
        .await;
    assert_eq!(kept["name"], "Quick in home", "{kept}");
    assert_eq!(kept["query"]["within"], home.as_str(), "{kept}");
    let unnamed = ada
        .ask("saveSearch", json!({ "name": " ", "query": query }))
        .await;
    assert_eq!(unnamed["error"]["kind"], "notAllowed", "{unnamed}");
    ada.done("rememberSearch", json!({ "query": query })).await;
    ada.until(
        "the recent search",
        json!({ "kind": "recentSearches" }),
        |list| (list[0]["text"] == "quick").then_some(()),
    )
    .await;
    ada.done("deleteSavedSearch", json!({ "saved": saved }))
        .await;
    ada.until(
        "no saved search",
        json!({ "kind": "savedSearches" }),
        |list| list.as_array()?.is_empty().then_some(()),
    )
    .await;
    ada.done("clearRecentSearches", json!({})).await;
    ada.until(
        "no recent search",
        json!({ "kind": "recentSearches" }),
        |list| list.as_array()?.is_empty().then_some(()),
    )
    .await;

    // Deleted, the message is gone from the conversation.
    ada.done("deleteMessage", json!({ "message": message }))
        .await;
    ada.until("a conversation without it", conversation, |c| {
        let gone = c["messages"]
            .as_array()?
            .iter()
            .all(|m| m["id"] != message || m["notice"].is_string() || m["deleted"] == true);
        gone.then_some(())
    })
    .await;
    bridge.stop();
}

/// The rest of what Chat asks: a message is pinned, saved and reminded of and listed so; a
/// draft is kept, scheduled and dropped; a reply goes to its channel too; and a channel is
/// made, changed, archived, left and joined, with someone added to it, and a space made.
#[tokio::test(flavor = "multi_thread")]
async fn messages_are_kept_for_later_and_channels_are_run() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user
        .to_string();
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };
    let (home, space) = ada
        .until("a channel", json!({ "kind": "conversations" }), |list| {
            let space = &list["spaces"][0];
            Some((
                space["channels"][0]["id"].as_str()?.to_owned(),
                space["id"].as_str()?.to_owned(),
            ))
        })
        .await;
    let conversation = json!({ "kind": "conversation", "conversation": home, "newest": 10 });
    let message = ada
        .done(
            "post",
            json!({ "conversation": home, "text": "Release at 9." }),
        )
        .await;

    // Times a day ahead, within the year Chat allows, as the server writes them.
    let tomorrow = (time::OffsetDateTime::now_utc() + time::Duration::days(1))
        .replace_nanosecond(0)
        .unwrap()
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();

    // Pinned, saved and reminded of: so marked, and listed in Saved and the pins.
    ada.done("pin", json!({ "message": message, "on": true }))
        .await;
    ada.done("saveMessage", json!({ "message": message, "on": true }))
        .await;
    ada.done("remind", json!({ "message": message, "at": tomorrow }))
        .await;
    let saved = ada
        .until("the message, saved", json!({ "kind": "saved" }), |s| {
            let reminded = &s["reminders"][0]["message"];
            (s["saved"][0]["message"]["id"] == message
                && reminded["reminder"] == tomorrow.as_str()
                && reminded["pending"] == false)
                .then(|| s.clone())
        })
        .await;
    assert_eq!(saved["saved"][0]["conversation"], home.as_str(), "{saved}");
    ada.until(
        "the message, pinned",
        json!({ "kind": "pins", "conversation": home }),
        |pins| {
            let pinned = &pins[0]["message"];
            (pinned["id"] == message && pinned["pending"] == false).then_some(())
        },
    )
    .await;
    ada.done("remind", json!({ "message": message })).await;
    ada.done("saveMessage", json!({ "message": message, "on": false }))
        .await;
    ada.until("nothing saved", json!({ "kind": "saved" }), |s| {
        (s["saved"] == json!([]) && s["reminders"] == json!([])).then_some(())
    })
    .await;

    // A reply posted to the channel too shows there.
    let reply = ada
        .done(
            "post",
            json!({ "conversation": message, "text": "Noted.", "alsoInChannel": true }),
        )
        .await;
    ada.until("the reply, in the channel", conversation.clone(), |c| {
        c["messages"]
            .as_array()?
            .iter()
            .find(|m| m["id"] == reply && m["alsoInChannel"] == true)
            .map(|_| ())
    })
    .await;

    // A draft is kept as typed, scheduled, and dropped.
    ada.done(
        "saveDraft",
        json!({ "on": home, "text": "Morning **all**" }),
    )
    .await;
    ada.until("the draft", conversation.clone(), |c| {
        c["draft"]["body"]
            .to_string()
            .contains("Morning")
            .then_some(())
    })
    .await;
    let later = ada
        .done(
            "scheduleMessage",
            json!({ "on": home, "text": "Morning all", "sendAt": tomorrow }),
        )
        .await;
    ada.until("the draft, scheduled", conversation.clone(), |c| {
        let draft = &c["draft"];
        (draft["sendId"] == later
            && draft["sendAt"] == tomorrow.as_str()
            && draft["pending"] == false)
            .then_some(())
    })
    .await;
    ada.done("clearDraft", json!({ "on": home })).await;
    ada.until("no draft", conversation.clone(), |c| {
        c["draft"].is_null().then_some(())
    })
    .await;
    // A file alone is a draft, and a message, with no words; nothing at all is neither.
    let path = w.dir.join("notes.txt");
    std::fs::write(&path, b"Notes.").unwrap();
    let upload = ada.done("attachFile", json!({ "path": path })).await;
    let file = upload["attachment"].as_str().expect("its id").to_owned();
    ada.done(
        "saveDraft",
        json!({ "on": home, "text": " ", "attachments": [file] }),
    )
    .await;
    ada.until("the draft of a file", conversation.clone(), |c| {
        (c["draft"]["attachments"][0]["id"] == file.as_str()).then_some(())
    })
    .await;
    let alone = ada
        .done(
            "post",
            json!({ "conversation": home, "text": "", "attachments": [file] }),
        )
        .await;
    ada.until("the file, sent", conversation.clone(), |c| {
        c["messages"]
            .as_array()?
            .iter()
            .find(|m| m["id"] == alone && m["attachments"][0]["id"] == file.as_str())
            .map(|_| ())
    })
    .await;
    let empty = ada
        .ask("post", json!({ "conversation": home, "text": "  " }))
        .await;
    assert_eq!(empty["error"]["kind"], "notAllowed", "{empty}");
    // Typing is told in a conversation whose presence is watched.
    ada.done("watchPresence", json!({ "container": home }))
        .await;
    ada.done("typing", json!({ "conversation": home, "on": true }))
        .await;
    ada.done("typing", json!({ "conversation": home, "on": false }))
        .await;

    // A private channel is made, joined by its maker, who manages it, and Bob is added.
    let channel = ada
        .done(
            "makeChannel",
            json!({ "space": space, "name": "hiring", "kind": "private", "topic": "Roles", "description": " " }),
        )
        .await;
    let entry = |list: &Value| -> Option<Value> {
        list["spaces"]
            .as_array()?
            .iter()
            .flat_map(|s| s["channels"].as_array().into_iter().flatten())
            .find(|c| c["id"] == channel && c["pending"] == false)
            .cloned()
    };
    let made = ada
        .until("the channel", json!({ "kind": "conversations" }), entry)
        .await;
    assert!(made["joined"] == true && made["topic"] == "Roles", "{made}");
    ada.done(
        "channelPerson",
        json!({ "channel": channel, "principal": bob, "on": true }),
    )
    .await;
    let mut grants = Value::Null;
    for _ in 0..100 {
        grants = ada.done("grants", json!({ "object": channel })).await;
        let has = |who: &str| {
            grants
                .as_array()
                .is_some_and(|g| g.iter().any(|g| g["principal"] == who))
        };
        if has(&bob) && has(&w.ada.actor().to_string()) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(grants.to_string().contains(&bob), "{grants}");

    // Changed from its version, archived, left and joined again.
    let version = |object: &Value| object["version"].as_u64();
    let base = ada
        .until(
            "its version",
            json!({ "kind": "object", "id": channel }),
            version,
        )
        .await;
    ada.done(
        "changeChannel",
        json!({ "channel": channel, "base": base, "name": "hiring", "topic": "Roles we hire for", "description": "", "mentionAll": true }),
    )
    .await;
    let changed = ada
        .until("the topic", json!({ "kind": "conversations" }), |list| {
            entry(list).filter(|c| c["topic"] == "Roles we hire for")
        })
        .await;
    assert_eq!(changed["name"], "hiring", "{changed}");
    let base = ada
        .until(
            "its new version",
            json!({ "kind": "object", "id": channel }),
            |o| version(o).filter(|v| *v > base),
        )
        .await;
    ada.done(
        "archiveChannel",
        json!({ "channel": channel, "base": base, "on": true }),
    )
    .await;
    ada.until("archived", json!({ "kind": "conversations" }), |list| {
        entry(list).filter(|c| c["archived"] == true)
    })
    .await;
    let open = ada
        .done(
            "makeChannel",
            json!({ "space": space, "name": "random", "kind": "open" }),
        )
        .await;
    ada.done("join", json!({ "channel": open, "on": false }))
        .await;
    // One left is among those to join, out of its space.
    let joined = |list: &Value, on: bool| -> Option<()> {
        list["spaces"]
            .as_array()?
            .iter()
            .flat_map(|s| s["channels"].as_array().into_iter().flatten())
            .chain(list["others"].as_array().into_iter().flatten())
            .find(|c| c["id"] == open && c["pending"] == false && c["joined"] == on)
            .map(|_| ())
    };
    ada.until("left", json!({ "kind": "conversations" }), |l| {
        joined(l, false)
    })
    .await;
    ada.done("join", json!({ "channel": open, "on": true }))
        .await;
    ada.until("joined", json!({ "kind": "conversations" }), |l| {
        joined(l, true)
    })
    .await;

    // A space is made, open to everyone.
    let made = ada
        .done("makeSpace", json!({ "name": "Beacon", "open": true }))
        .await;
    assert!(made.is_string(), "{made}");
    let wrong = ada.ask("join", json!({ "channel": open })).await;
    assert_eq!(wrong["error"]["kind"], "notAllowed", "{wrong}");
    bridge.stop();
}

/// The Admin app's requests (spec 10.1): an Owner reads each area and acts in it, the answers
/// come in camel case, and a member is refused all of it.
#[tokio::test(flavor = "multi_thread")]
async fn an_owner_runs_the_org_from_the_admin_app_and_a_member_does_not() {
    let w = world().await;
    let bob_code = scribant_server::secrets::new_code().unwrap();
    let bob_id = w
        .store
        .invite(&w.ada, "Bob", &bob_code.hash())
        .await
        .unwrap()
        .user;
    let device = Device::new(&w);
    let (bridge, lines) = start(&device);
    let account = enrol(
        &w,
        bridge.client(),
        w.server.addr(),
        &w.ada_code,
        w.ada.actor(),
    )
    .await;
    live(&account).await;
    let mut ada = Asking {
        bridge: &bridge,
        lines,
        account: account.id().to_owned(),
        next: 0,
    };
    let named = |rows: &Value, name: &str| -> Value {
        rows.as_array()
            .unwrap()
            .iter()
            .find(|r| r["name"] == name)
            .unwrap_or_else(|| panic!("no {name} in {rows}"))
            .clone()
    };

    // People: everyone, with a code that still works for who has not joined; and an
    // invitation carries its link and its QR code.
    let people = ada.done("adminPeople", json!({})).await;
    let bob = named(&people, "Bob");
    assert_eq!(bob["id"], bob_id.to_string());
    assert!(bob["code"]["expiresAt"].is_string(), "{bob}");
    assert_eq!(named(&people, "Ada")["roles"], json!(["owner"]));
    let invited = ada.done("adminInvite", json!({ "name": "Cy" })).await;
    let invitation = &invited["invitation"];
    assert!(
        invitation["link"]
            .as_str()
            .unwrap()
            .starts_with("scribant://enrol?"),
        "{invited}"
    );
    assert!(invitation["modules"].as_array().unwrap().len() > 20);
    let cy = invited["user"].as_str().unwrap().to_owned();
    assert!(
        ada.done("adminWithdrawCode", json!({ "person": cy }))
            .await
            .as_bool()
            .unwrap()
    );
    ada.done(
        "adminSetRole",
        json!({ "person": cy, "role": "auditor", "held": true }),
    )
    .await;
    let people = ada.done("adminPeople", json!({})).await;
    assert_eq!(named(&people, "Cy")["roles"], json!(["auditor"]));

    // Devices: this one, as the org lists it.
    let devices = ada.done("adminDevices", json!({})).await;
    assert_eq!(devices.as_array().unwrap().len(), 1, "{devices}");
    assert_eq!(devices[0]["state"], "active");
    assert!(devices[0]["lastSeenAt"].is_string(), "{devices}");

    // Spaces: one is made, given a Manager, archived and brought back.
    let space = ada
        .done(
            "adminCreateSpace",
            json!({ "name": "Board", "restricted": true }),
        )
        .await;
    ada.done(
        "adminAppointManager",
        json!({ "space": space, "principal": bob_id.to_string() }),
    )
    .await;
    ada.done(
        "adminArchiveSpace",
        json!({ "space": space, "archived": true }),
    )
    .await;
    let spaces = ada.done("adminSpaces", json!({})).await;
    let board = named(&spaces, "Board");
    assert_eq!(board["archived"], true, "{board}");
    assert_eq!(board["managers"], json!([bob_id.to_string()]));
    assert!(board["changedAt"].is_string());
    ada.done(
        "adminArchiveSpace",
        json!({ "space": space, "archived": false }),
    )
    .await;

    // The org takes a new name, which reaches the device with its directory.
    ada.done("adminRenameOrg", json!({ "name": "  Scribant " }))
        .await;
    let named_now = async {
        while account.view().await.unwrap().org_name != "Scribant" {
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    };
    tokio::time::timeout(std::time::Duration::from_secs(20), named_now)
        .await
        .expect("the device hears of the org's new name");
    let wrong = ada.ask("adminRenameOrg", json!({ "name": " " })).await;
    assert!(wrong["error"].is_object(), "{wrong}");
    ada.done("adminRenameOrg", json!({ "name": "Acme" })).await;

    // Policies: set by name, each with who changed it; a value of the wrong kind is refused.
    ada.done(
        "adminSetPolicy",
        json!({ "policy": "trashDays", "value": 90 }),
    )
    .await;
    ada.done(
        "adminSetPolicy",
        json!({ "policy": "wipeDays", "value": null }),
    )
    .await;
    let policies = ada.done("adminPolicies", json!({})).await;
    assert_eq!(policies["trashDays"], 90, "{policies}");
    assert!(policies["wipeDays"].is_null(), "{policies}");
    assert_eq!(policies["deviceApproval"], false);
    assert_eq!(policies["startedHidden"], false);
    ada.done(
        "adminSetPolicy",
        json!({ "policy": "startedHidden", "value": true }),
    )
    .await;
    let hidden = ada.done("adminPolicies", json!({})).await;
    assert_eq!(hidden["startedHidden"], true, "{hidden}");
    let changed: Vec<&str> = policies["changed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["policy"].as_str().unwrap())
        .collect();
    assert_eq!(changed, ["trash_days", "wipe_days"]);
    let refused = ada
        .ask(
            "adminSetPolicy",
            json!({ "policy": "trashDays", "value": "soon" }),
        )
        .await;
    assert_eq!(refused["error"]["kind"], "notAllowed", "{refused}");

    // Emergency access: asked for, listed, ended.
    let asked = ada
        .done(
            "adminRequestEmergency",
            json!({ "object": space, "reason": "A dispute", "hours": 2 }),
        )
        .await;
    assert_eq!(asked["state"], "granted", "{asked}");
    assert_eq!(asked["spaceName"], "Board");
    assert!(asked["expiresAt"].is_string());
    let listed = ada.done("adminEmergency", json!({})).await;
    assert_eq!(listed.as_array().unwrap().len(), 1);
    let ended = ada
        .done("adminEndEmergency", json!({ "request": asked["id"] }))
        .await;
    assert_eq!(ended["state"], "ended");

    // Audit: newest first, searched by action, its details as the log has them; the chain
    // holds.
    let log = ada
        .done(
            "adminAudit",
            json!({ "action": "emergency_access", "limit": 5 }),
        )
        .await;
    assert_eq!(log.as_array().unwrap().len(), 1, "{log}");
    assert!(log[0]["details"]["expires_at"].is_number(), "{log}");
    assert_eq!(log[0]["actor"], w.ada.actor().to_string());
    let chain = ada.done("adminAuditChain", json!({})).await;
    assert!(chain["rows"].as_u64().unwrap() > 5, "{chain}");
    assert!(chain["brokenAt"].is_null(), "{chain}");
    assert_eq!(chain["head"].as_str().unwrap().len(), 64);

    // Health: numbers, the version, and the jobs that stopped.
    let health = ada.done("adminHealth", json!({})).await;
    assert!(health["databaseBytes"].as_u64().unwrap() > 0, "{health}");
    let version = ada.done("adminVersion", json!({})).await;
    assert!(version["version"].is_string(), "{version}");
    assert!(
        ada.done("adminJobs", json!({}))
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );
    assert!(
        ada.done("adminDomains", json!({}))
            .await
            .as_array()
            .unwrap()
            .is_empty()
    );

    // Mail addresses and a shared mailbox (spec 8.3): a domain is added; a group reads the
    // mailbox; it is given an address, renamed, and its tickets are turned on; and Ada's own
    // mailbox is given an address, which is taken away again.
    ada.done("adminAddDomain", json!({ "name": "mail.example.test" }))
        .await;
    let group = ada
        .done("adminCreateGroup", json!({ "name": "Support team" }))
        .await;
    let mailbox = ada
        .done(
            "adminCreateMailbox",
            json!({ "address": "Support@", "name": "Support", "group": group }),
        )
        .await;
    let mailbox = mailbox.as_str().unwrap().to_owned();
    let given = ada
        .done(
            "adminAddAddress",
            json!({ "address": "support@mail.example.test", "mailbox": mailbox }),
        )
        .await;
    assert_eq!(given["roleAddress"], "support", "{given}");
    ada.done(
        "adminUpdateMailbox",
        json!({ "mailbox": mailbox, "name": "Customer support", "support": true, "ticketKey": "sup" }),
    )
    .await;
    let listed = ada
        .until(
            "the mailbox with its tickets",
            json!({ "kind": "directory" }),
            |directory| {
                directory["mailboxes"]
                    .as_array()?
                    .iter()
                    .find(|m| m["id"] == mailbox.as_str() && m["ticketKey"] == "SUP")
                    .cloned()
            },
        )
        .await;
    assert_eq!(listed["name"], "Customer support", "{listed}");
    assert_eq!(listed["group"], group, "{listed}");
    assert_eq!(listed["address"], "support", "{listed}");
    // A second mailbox at its address is refused, with the server's reason.
    let second = ada
        .ask(
            "adminCreateMailbox",
            json!({ "address": "support", "name": "Again", "group": group }),
        )
        .await;
    assert_eq!(second["error"]["kind"], "refused", "{second}");
    let own = ada
        .done(
            "adminAddAddress",
            json!({ "address": "ada@mail.example.test", "user": w.ada.actor().to_string() }),
        )
        .await;
    assert_eq!(own["user"], w.ada.actor().to_string(), "{own}");
    let addresses = ada.done("adminAddresses", json!({})).await;
    assert_eq!(addresses.as_array().unwrap().len(), 2, "{addresses}");
    // The address her mail goes out from is chosen, once its domain is verified.
    let from = json!({ "address": "ada.l@mail.example.test" });
    ada.done(
        "adminAddAddress",
        json!({ "address": "ada.l@mail.example.test", "user": w.ada.actor().to_string() }),
    )
    .await;
    let early = ada.ask("adminSendFrom", from.clone()).await;
    assert_eq!(early["error"]["kind"], "refused", "{early}");
    w.store
        .record_mail_domain_check(&w.ada, "mail.example.test", &json!({}), true)
        .await
        .unwrap();
    let chosen = ada.done("adminSendFrom", from.clone()).await;
    assert_eq!(chosen["sends"], true, "{chosen}");
    let addresses = ada.done("adminAddresses", json!({})).await;
    let sends: Vec<&Value> = addresses
        .as_array()
        .unwrap()
        .iter()
        .filter(|a| a["sends"] == true)
        .map(|a| &a["address"])
        .collect();
    assert_eq!(
        sends,
        ["ada.l@mail.example.test", "support@mail.example.test"]
    );
    ada.done("adminRemoveAddress", from).await;
    ada.done(
        "adminRemoveAddress",
        json!({ "address": "ada@mail.example.test" }),
    )
    .await;
    let addresses = ada.done("adminAddresses", json!({})).await;
    assert_eq!(addresses.as_array().unwrap().len(), 1, "{addresses}");

    // Bob, a member, is refused each of them by the server.
    let bobs = Device::new(&w);
    let (bob_bridge, bob_lines) = start(&bobs);
    let bob_account = enrol(&w, bob_bridge.client(), w.server.addr(), &bob_code, bob_id).await;
    live(&bob_account).await;
    let mut bob = Asking {
        bridge: &bob_bridge,
        lines: bob_lines,
        account: bob_account.id().to_owned(),
        next: 0,
    };
    for op in [
        "adminPeople",
        "adminDevices",
        "adminSpaces",
        "adminPolicies",
        "adminAudit",
        "adminAuditChain",
        "adminEmergency",
        "adminHealth",
    ] {
        let refused = bob.ask(op, json!({})).await;
        assert_eq!(refused["error"]["kind"], "refused", "{op}: {refused}");
    }
    // And what is not a request of the Admin app's is not answered as one.
    let unknown = ada.ask("adminEverything", json!({})).await;
    assert_eq!(unknown["error"]["kind"], "notAllowed", "{unknown}");
}
