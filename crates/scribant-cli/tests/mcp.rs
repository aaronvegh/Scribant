//! Phase 1 step 14: Claude's client (decisions 0025, 0063). `scribant mcp`, the CLI's MCP server
//! on its enrolled device, against a real server and a real PostgreSQL in Docker.
//!
//! Ada and Claude each run the real binary as an MCP server, driven by an MCP client over
//! stdio, as Claude Code drives it. Ada mentions Claude in #home; Claude finds the mention,
//! reads the channel, replies in the thread with a mention back, reacts and marks it read; Ada
//! sees the reply, the reaction and her notification. Claude is refused what a member may not
//! do, Ada writes to Claude directly, and Claude reads it there, and reads a channel it has not
//! joined, which its device did not keep.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::too_many_lines,
    reason = "integration tests"
)]

mod common;

use std::path::Path;
use std::time::Duration;

use rmcp::model::CallToolRequestParams;
use rmcp::service::RunningService;
use rmcp::transport::{ConfigureCommandExt as _, TokioChildProcess};
use rmcp::{RoleClient, ServiceExt as _};
use serde_json::{Value, json};

use common::{admin, world};

type Mcp = RunningService<RoleClient, ()>;

/// Starts `scribant mcp` on the CLI device in `dir`, and connects to it.
async fn mcp(dir: &Path) -> Mcp {
    let command = tokio::process::Command::new(env!("CARGO_BIN_EXE_scribant")).configure(|c| {
        c.arg("mcp")
            .env("SCRIBANT_CLI_DIR", dir)
            .env_remove("SCRIBANT_ACCOUNT");
    });
    ().serve(TokioChildProcess::new(command).unwrap())
        .await
        .unwrap()
}

/// Calls a tool: whether it failed, and what it said.
async fn call(mcp: &Mcp, tool: &str, arguments: Value) -> (bool, String) {
    let Value::Object(arguments) = arguments else {
        panic!("arguments are an object");
    };
    let result = mcp
        .call_tool(CallToolRequestParams::new(tool.to_owned()).with_arguments(arguments))
        .await
        .unwrap();
    let text = result
        .content
        .iter()
        .filter_map(|c| c.as_text().map(|t| t.text.clone()))
        .collect::<Vec<_>>()
        .join("\n");
    (result.is_error == Some(true), text)
}

#[track_caller]
fn said(outcome: (bool, String)) -> String {
    assert!(!outcome.0, "the tool failed: {}", outcome.1);
    outcome.1
}

#[track_caller]
fn refused(outcome: (bool, String)) -> String {
    assert!(outcome.0, "the tool should have failed: {}", outcome.1);
    outcome.1
}

/// Calls a tool until what it says passes `check`: what another device did reaches this one
/// a moment later.
async fn eventually(
    mcp: &Mcp,
    tool: &str,
    arguments: Value,
    check: impl Fn(&str) -> bool,
) -> String {
    let deadline = tokio::time::Instant::now() + Duration::from_secs(30);
    loop {
        let text = said(call(mcp, tool, arguments.clone()).await);
        if check(&text) {
            return text;
        }
        assert!(
            tokio::time::Instant::now() < deadline,
            "{tool} never showed what was expected; last:\n{text}"
        );
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// The id after `marker` in a tool's text.
fn id_after(text: &str, marker: &str) -> String {
    let at = text
        .find(marker)
        .unwrap_or_else(|| panic!("no {marker:?} in {text}"))
        + marker.len();
    text[at..]
        .chars()
        .take_while(|c| c.is_ascii_hexdigit() || *c == '-')
        .collect()
}

/// The line of a conversation list naming `title`.
fn line<'t>(list: &'t str, title: &str) -> &'t str {
    list.lines()
        .find(|l| l.starts_with(&format!("- {title} ")))
        .unwrap_or_else(|| panic!("no {title} in\n{list}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_reads_a_channel_and_replies_in_a_thread() {
    let w = world().await;
    let ada_dir = w.enrol("ada", &w.owner_code);
    let invited = admin(&ada_dir, &["invite", "Claude", "--json"]).json();
    let claude_dir = w.enrol("claude", invited["code"].as_str().unwrap());

    let ada = mcp(&ada_dir).await;
    let claude = mcp(&claude_dir).await;

    // The server describes itself and its tools.
    let info = claude.peer_info().unwrap();
    assert_eq!(info.server_info.as_ref().unwrap().name, "scribant");
    let tools: Vec<String> = claude
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for tool in [
        "list_conversations",
        "read_conversation",
        "read_thread",
        "post_message",
        "reply",
        "direct_message",
        "react",
        "mark_read",
        "notifications",
        "people",
        "search",
    ] {
        assert!(tools.iter().any(|t| t == tool), "no {tool} in {tools:?}");
    }

    // Ada asks Claude something in #home, the org's channel for everyone (decision 0061).
    let posted = said(
        call(
            &ada,
            "post_message",
            json!({ "conversation": "#home", "text": "Morning @Claude, is the **build** green?\n\n- macOS\n- Linux" }),
        )
        .await,
    );
    let question = id_after(&posted, "message ");

    // Claude sees who it is, #home with something unread for it, and the mention.
    let list = eventually(&claude, "list_conversations", json!({}), |l| {
        l.lines()
            .any(|l| l.starts_with("- #home ") && l.contains("for you"))
    })
    .await;
    assert!(list.starts_with("You are Claude in Acme."), "{list}");
    assert!(line(&list, "#home").contains("unread"), "{list}");
    let alerts = eventually(&claude, "notifications", json!({}), |n| {
        n.contains("mention")
    })
    .await;
    assert!(alerts.contains("mention from Ada"), "{alerts}");
    assert!(
        alerts.contains(&format!("message {question} in #home")),
        "{alerts}"
    );
    assert!(alerts.contains("is the **build** green?"), "{alerts}");

    // It reads the channel: Ada's message in Markdown, with its id and the mention by name.
    let channel = said(
        call(
            &claude,
            "read_conversation",
            json!({ "conversation": "#home" }),
        )
        .await,
    );
    assert!(channel.starts_with("# #home"), "{channel}");
    assert!(channel.contains("(Ada made this channel)"), "{channel}");
    assert!(channel.contains("(Claude joined)"), "{channel}");
    assert!(channel.contains("### Ada · "), "{channel}");
    assert!(channel.contains(&format!("id {question}")), "{channel}");
    assert!(
        channel.contains("Morning @Claude, is the **build** green?\n\n- macOS\n- Linux"),
        "{channel}"
    );

    // It replies in the thread, mentioning Ada, reacts, and marks the channel read.
    let replied = said(
        call(
            &claude,
            "reply",
            json!({ "message": question, "text": "@Ada yes: both are green, see `ci.yml`." }),
        )
        .await,
    );
    let answer = id_after(&replied, "message ");
    said(
        call(
            &claude,
            "react",
            json!({ "message": question, "emoji": "👍" }),
        )
        .await,
    );
    said(call(&claude, "mark_read", json!({ "conversation": "#home" })).await);
    let list = said(call(&claude, "list_conversations", json!({})).await);
    assert!(!line(&list, "#home").contains("unread"), "{list}");

    // Its own device shows the thread at once.
    let thread = said(call(&claude, "read_thread", json!({ "message": question })).await);
    assert!(thread.contains(&format!("id {answer}")), "{thread}");

    // Ada sees the reply in the thread, the reaction, and a notification of the mention.
    let thread = eventually(&ada, "read_thread", json!({ "message": question }), |t| {
        t.contains(&answer) && t.contains("👍")
    })
    .await;
    assert!(thread.contains("### Claude · "), "{thread}");
    assert!(
        thread.contains("@Ada yes: both are green, see `ci.yml`."),
        "{thread}"
    );
    assert!(thread.contains("Reactions: 👍 Claude"), "{thread}");
    let channel = said(
        call(
            &ada,
            "read_conversation",
            json!({ "conversation": "#home" }),
        )
        .await,
    );
    assert!(channel.contains("Thread: 1 reply from Claude"), "{channel}");
    let alerts = eventually(&ada, "notifications", json!({}), |n| {
        n.contains("from Claude")
    })
    .await;
    assert!(alerts.contains("@Ada yes"), "{alerts}");
    assert!(
        alerts.contains(&format!("in the thread of message {question} in #home")),
        "{alerts}"
    );

    // Claude may do only what a member may: Ada's message is not its to change, and there is
    // no channel it cannot see.
    let why = refused(
        call(
            &claude,
            "edit_message",
            json!({ "message": question, "text": "changed" }),
        )
        .await,
    );
    assert!(why.contains("refused"), "{why}");
    let why = refused(
        call(
            &claude,
            "post_message",
            json!({ "conversation": "#nowhere", "text": "hello" }),
        )
        .await,
    );
    assert!(why.contains("no conversation"), "{why}");
    let why = refused(
        call(
            &claude,
            "post_message",
            json!({ "conversation": "#home", "text": "  " }),
        )
        .await,
    );
    assert!(why.contains("empty"), "{why}");

    // Ada writes to Claude directly; Claude finds the conversation and reads it.
    let direct = said(
        call(
            &ada,
            "direct_message",
            json!({ "people": ["Claude"], "text": "A word in private." }),
        )
        .await,
    );
    let conversation = id_after(&direct, "direct conversation ");
    let list = eventually(&claude, "list_conversations", json!({}), |l| {
        l.contains("direct with Ada")
    })
    .await;
    assert!(
        line(&list, "direct with Ada").contains(&conversation),
        "{list}"
    );
    let read = eventually(
        &claude,
        "read_conversation",
        json!({ "conversation": conversation }),
        |c| c.contains("A word in private."),
    )
    .await;
    assert!(read.starts_with("# direct with Ada"), "{read}");

    // A channel Claude has not joined is named among those it could join, though its device
    // does not keep it; reading it brings it to the device first (decision 0184).
    w.channel("releases").await;
    eventually(&ada, "list_conversations", json!({}), |l| {
        l.contains("#releases")
    })
    .await;
    said(
        call(
            &ada,
            "post_message",
            json!({ "conversation": "#releases", "text": "Ship on Friday." }),
        )
        .await,
    );
    let list = eventually(&claude, "list_conversations", json!({}), |l| {
        l.contains("#releases")
    })
    .await;
    assert!(
        list.split("## Channels you could join")
            .nth(1)
            .is_some_and(|others| others.contains("#releases")),
        "{list}"
    );
    let read = said(
        call(
            &claude,
            "read_conversation",
            json!({ "conversation": "#releases" }),
        )
        .await,
    );
    assert!(read.contains("Ship on Friday."), "{read}");

    // Search finds the reply, in its thread.
    let place = format!("message {answer} in the thread of message {question} in #home");
    eventually(
        &ada,
        "search",
        json!({ "text": "green", "conversation": "#home" }),
        |found| found.contains(&place),
    )
    .await;

    // Closing the client ends the server.
    claude.cancel().await.unwrap();
    ada.cancel().await.unwrap();
}

/// Phase 1 step 16 (decision 0070): Claude answers mail through the MCP server. Ada asks Claude
/// to approve something by a time; Claude finds it in its notifications and its Inbox, reads
/// it, approves it, replies and marks it read, and files it; Ada sees the decision, the reply
/// and that Claude opened it. What Mail does not allow comes back as the tool's error.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_answers_mail() {
    let w = world().await;
    let ada_dir = w.enrol("ada", &w.owner_code);
    let invited = admin(&ada_dir, &["invite", "Claude", "--json"]).json();
    let claude_dir = w.enrol("claude", invited["code"].as_str().unwrap());

    let ada = mcp(&ada_dir).await;
    let claude = mcp(&claude_dir).await;

    let tools: Vec<String> = claude
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for tool in [
        "mailboxes",
        "list_mail",
        "read_mail",
        "search_mail",
        "send_mail",
        "reply_mail",
        "forward_mail",
        "mark_mail_read",
        "file_mail",
        "star_mail",
        "label_mail",
        "decide_mail",
        "claim_mail",
        "set_ticket",
        "link_issue",
        "write_note",
        "discard_draft",
    ] {
        assert!(tools.iter().any(|t| t == tool), "no {tool} in {tools:?}");
    }

    // Opening Mail makes Claude its mailbox.
    let boxes = said(call(&claude, "mailboxes", json!({})).await);
    assert!(boxes.contains("your mailbox (Claude)"), "{boxes}");

    // Ada asks Claude to approve the budget, and to answer within two days.
    let by = (time::OffsetDateTime::now_utc() + time::Duration::days(2))
        .format(&time::format_description::well_known::Rfc3339)
        .unwrap();
    let sent = said(
        call(
            &ada,
            "send_mail",
            json!({
                "to": ["Claude"],
                "subject": "Budget sign-off",
                "text": "Can you approve the **Q1 budget**?",
                "respond_by": by,
                "ask_approval": true,
            }),
        )
        .await,
    );
    let asked = id_after(&sent, "item ");
    let why = refused(
        call(
            &ada,
            "send_mail",
            json!({ "to": ["Nobody Here"], "subject": "Hello", "text": "Hi" }),
        )
        .await,
    );
    assert!(why.contains("no active person"), "{why}");

    // Claude is told, and finds it waiting on its decision in its Inbox.
    let alerts = eventually(&claude, "notifications", json!({}), |n| {
        n.contains("Budget sign-off")
    })
    .await;
    assert!(alerts.contains(&format!("mail item {asked}")), "{alerts}");
    assert!(alerts.contains("`read_mail`"), "{alerts}");
    let inbox = eventually(&claude, "list_mail", json!({ "needs_reply": true }), |l| {
        l.contains("Budget sign-off")
    })
    .await;
    assert!(inbox.contains(" · Ada · \"Budget sign-off\""), "{inbox}");
    assert!(inbox.contains("unread"), "{inbox}");
    assert!(inbox.contains("awaiting your decision"), "{inbox}");
    assert!(inbox.contains("waiting on you"), "{inbox}");
    let conversation = id_after(&inbox, "conversation ");
    assert_eq!(conversation, asked, "the first item is the conversation");

    // Claude reads it as Markdown.
    let read = said(call(&claude, "read_mail", json!({ "conversation": asked })).await);
    assert!(read.starts_with("# Budget sign-off"), "{read}");
    assert!(read.contains("### Ada"), "{read}");
    assert!(read.contains("To: Claude"), "{read}");
    assert!(
        read.contains("Can you approve the **Q1 budget**?"),
        "{read}"
    );
    assert!(read.contains("Asks for approval: no answers yet"), "{read}");
    assert!(read.contains("1 unread"), "{read}");

    // It approves, once: the answer is final.
    said(
        call(
            &claude,
            "decide_mail",
            json!({ "item": asked, "decision": "approve" }),
        )
        .await,
    );
    refused(
        call(
            &claude,
            "decide_mail",
            json!({ "item": asked, "decision": "decline" }),
        )
        .await,
    );

    // It replies, marks the conversation read, and archives it.
    let replied = said(
        call(
            &claude,
            "reply_mail",
            json!({ "item": asked, "text": "Approved. Thanks @Ada." }),
        )
        .await,
    );
    assert!(replied.contains("\"Re: Budget sign-off\""), "{replied}");
    let reply = id_after(&replied, "item ");
    said(call(&claude, "mark_mail_read", json!({ "conversation": asked })).await);
    let read = said(call(&claude, "read_mail", json!({ "conversation": reply })).await);
    assert!(!read.contains("unread"), "{read}");
    assert!(read.contains(&format!("id {reply}")), "{read}");
    assert!(read.contains("Subject: Re: Budget sign-off"), "{read}");
    said(
        call(
            &claude,
            "file_mail",
            json!({ "conversation": asked, "folder": "archive" }),
        )
        .await,
    );
    let inbox = said(call(&claude, "list_mail", json!({})).await);
    assert!(!inbox.contains("Budget sign-off"), "{inbox}");
    let archive = said(call(&claude, "list_mail", json!({ "list": "archive" })).await);
    assert!(archive.contains("Budget sign-off"), "{archive}");

    // Ada sees the decision, that Claude opened it, and the reply, which answers her.
    let thread = eventually(&ada, "read_mail", json!({ "conversation": asked }), |t| {
        t.contains("Re: Budget sign-off") && t.contains("Opened by: Claude")
    })
    .await;
    assert!(
        thread.contains("Asks for approval: Claude approve"),
        "{thread}"
    );
    assert!(thread.contains("Approved. Thanks @Ada."), "{thread}");
    let sent = said(call(&ada, "list_mail", json!({ "list": "sent" })).await);
    assert!(sent.contains("to Claude"), "{sent}");
    let found = eventually(&ada, "search_mail", json!({ "text": "budget" }), |s| {
        s.contains(&asked)
    })
    .await;
    assert!(found.contains(&format!("conversation {asked}")), "{found}");
}

/// Phase 2 step 9 (decision 0104): Claude files an issue, is assigned it, and moves it along.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn claude_files_and_works_an_issue() {
    let w = world().await;
    let ada_dir = w.enrol("ada", &w.owner_code);
    let invited = admin(&ada_dir, &["invite", "Claude", "--json"]).json();
    let claude_dir = w.enrol("claude", invited["code"].as_str().unwrap());

    let ada = mcp(&ada_dir).await;
    let claude = mcp(&claude_dir).await;

    let tools: Vec<String> = claude
        .list_all_tools()
        .await
        .unwrap()
        .into_iter()
        .map(|t| t.name.to_string())
        .collect();
    for tool in [
        "issue_lists",
        "create_issue_list",
        "list_issues",
        "read_issue",
        "file_issue",
        "update_issue",
        "comment_issue",
        "search_issues",
    ] {
        assert!(tools.iter().any(|t| t == tool), "no {tool} in {tools:?}");
    }

    // Ada makes a list in an open space she manages, which every member contributes to.
    admin(
        &ada_dir,
        &["space", "create", "Engineering", "--manager", "Ada"],
    );
    eventually(&ada, "issue_lists", json!({}), |l| {
        l.contains("Engineering")
    })
    .await;
    let made = said(
        call(
            &ada,
            "create_issue_list",
            json!({ "space": "Engineering", "name": "Bugs", "key": "bug", "components": ["Sync engine", "Mail gateway"] }),
        )
        .await,
    );
    assert!(made.starts_with("Made BUG — Bugs in Engineering"), "{made}");

    // Claude sees it, and files an issue there, which waits in triage.
    let lists = eventually(&claude, "issue_lists", json!({}), |l| l.contains("BUG")).await;
    assert!(
        lists.contains("Components: Sync engine, Mail gateway"),
        "{lists}"
    );
    let filed = said(
        call(
            &claude,
            "file_issue",
            json!({ "list": "BUG", "title": "Sync stalls after the Mac wakes", "description": "Close the lid for **an hour**, then open it.", "component": "sync engine" }),
        )
        .await,
    );
    assert!(filed.starts_with("Filed BUG-1."), "{filed}");
    assert!(filed.contains("[needs triage] Sync stalls"), "{filed}");
    let wrong = refused(
        call(
            &claude,
            "file_issue",
            json!({ "list": "BUG", "title": "Elsewhere", "component": "Billing" }),
        )
        .await,
    );
    assert!(wrong.contains("no component \"Billing\""), "{wrong}");

    // Ada triages it: a severity and Claude as its assignee open it, and Claude is told.
    eventually(&ada, "list_issues", json!({ "status": ["triage"] }), |l| {
        l.contains("BUG-1")
    })
    .await;
    let triaged = said(
        call(
            &ada,
            "update_issue",
            json!({ "issue": "bug-1", "severity": "high", "assignee": "Claude" }),
        )
        .await,
    );
    assert!(triaged.contains("[open, high]"), "{triaged}");
    let alerts = eventually(&claude, "notifications", json!({}), |n| {
        n.contains("Assigned to you")
    })
    .await;
    assert!(
        alerts.contains("BUG-1: Sync stalls after the Mac wakes"),
        "{alerts}"
    );

    // Claude finds it among its own, moves it on, and comments; it may not edit the title of
    // an issue that is not its to change, but this one is.
    let mine = eventually(&claude, "list_issues", json!({ "assignee": "me" }), |l| {
        l.contains("BUG-1 [open")
    })
    .await;
    assert!(mine.contains("— Claude"), "{mine}");
    said(
        call(
            &claude,
            "update_issue",
            json!({ "issue": "BUG-1", "status": "progress" }),
        )
        .await,
    );
    said(
        call(
            &claude,
            "comment_issue",
            json!({ "issue": "BUG-1", "text": "Found it, @Ada: the socket is not reopened." }),
        )
        .await,
    );
    let read = said(call(&claude, "read_issue", json!({ "issue": "BUG-1" })).await);
    assert!(
        read.starts_with("# BUG-1: Sync stalls after the Mac wakes"),
        "{read}"
    );
    assert!(read.contains("Status: in progress"), "{read}");
    assert!(read.contains("Component: Sync engine"), "{read}");
    assert!(read.contains("**an hour**"), "{read}");
    assert!(read.contains("the socket is not reopened"), "{read}");
    assert!(read.contains("## History"), "{read}");
    assert!(read.contains("transition by Claude"), "{read}");

    // Its words, and its comments', are found.
    let found = eventually(&claude, "search_issues", json!({ "text": "socket" }), |f| {
        f.contains("BUG-1")
    })
    .await;
    assert!(
        found.contains("a comment on BUG-1 \"Sync stalls"),
        "{found}"
    );
    let found = said(
        call(
            &claude,
            "search_issues",
            json!({ "text": "stalls", "list": "BUG" }),
        )
        .await,
    );
    assert!(found.contains("- BUG-1 \"Sync stalls"), "{found}");

    // Ada is told of the mention in the comment, as an issue's; not of the status change,
    // since she neither filed the issue nor is assigned it.
    let told = eventually(&ada, "notifications", json!({}), |n| {
        n.contains("mention from Claude")
    })
    .await;
    assert!(
        told.contains("issue BUG-1 \"Sync stalls after the Mac wakes\"; `read_issue` reads it"),
        "{told}"
    );
    assert!(!told.contains("In progress"), "{told}");
}
