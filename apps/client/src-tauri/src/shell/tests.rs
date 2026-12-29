#![allow(clippy::unwrap_used, clippy::expect_used, reason = "tests")]

use proptest::prelude::*;
use serde_json::{Value, json};

use super::*;

/// One example of `shell/contract`: a command with its arguments.
#[derive(Debug, Deserialize)]
struct Example {
    #[serde(default)]
    why: String,
    /// The window it comes from: the main window's unless it says.
    #[serde(default = "main_window")]
    window: String,
    command: String,
    arguments: Value,
}

fn main_window() -> String {
    MAIN.to_owned()
}

fn contract(name: &str) -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/shell/contract")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

fn examples(name: &str) -> Vec<Example> {
    serde_json::from_str(&contract(name)).unwrap()
}

/// Tauri refuses a plugin command no capability grants, before the gate or iOS hear of it: so
/// a command left out of `capabilities/ios-shell.json` fails only on a phone, and silently, as
/// `register_push` first did (decision 0144).
#[test]
fn ios_shell_capability_grants_every_command_and_nothing_else() {
    let capability: Value =
        serde_json::from_str(include_str!("../../capabilities/ios-shell.json")).unwrap();
    let mut granted: Vec<String> = capability["permissions"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|p| {
            p.as_str()?
                .strip_prefix("scribant-shell:allow-")
                .map(str::to_owned)
        })
        .collect();
    granted.sort();
    let mut commands: Vec<String> = COMMANDS.iter().map(|c| c.replace('_', "-")).collect();
    commands.sort();
    assert_eq!(granted, commands);
}

#[test]
fn the_gate_lets_through_every_accepted_example() {
    let accepted = examples("accepted.json");
    for example in &accepted {
        assert_eq!(
            check_from(&example.window, &example.command, &example.arguments),
            Ok(()),
            "{} {}",
            example.command,
            example.arguments
        );
    }
    // Every command has an example, so Swift's tests have read one of each.
    for command in COMMANDS {
        assert!(
            accepted.iter().any(|e| e.command == command),
            "no accepted example of {command}"
        );
    }
}

#[test]
fn the_gate_refuses_every_refused_example() {
    let refused = examples("refused.json");
    assert!(refused.len() > 20);
    for example in refused {
        assert!(
            check_from(&example.window, &example.command, &example.arguments).is_err(),
            "let through: {}",
            example.why
        );
    }
}

/// A copy for the share sheet is named by its id alone: a UUID as Rust writes it, and never a
/// path (decision 0150).
#[test]
fn a_shared_copy_is_named_by_its_id_alone() {
    let why = |command: &str, arguments: Value| check(command, &arguments).unwrap_err();
    let share = |id: &str, width: f64| json!({"id": id, "at": {"x": 16.0, "y": 300.0, "width": width, "height": 44.0}});
    let id = "0193a7c2-5b1e-7c3a-9f00-1d2e3f405162";
    assert_eq!(check("share_file", &share(id, 120.0)), Ok(()));
    for not_an_id in [
        "../Scribant Picked",
        "0193A7C2-5B1E-7C3A-9F00-1D2E3F405162",
        "0193a7c25b1e7c3a9f001d2e3f405162",
        "",
    ] {
        assert_eq!(
            why("share_file", share(not_an_id, 120.0)),
            Refused::Id,
            "{not_an_id}"
        );
    }
    assert_eq!(why("detail_share_file", share(id, 0.0)), Refused::Rect);
}

#[test]
fn the_examples_are_refused_for_the_reason_they_say() {
    let why = |command: &str, arguments: Value| check(command, &arguments).unwrap_err();
    let tab = |id: &str| json!({"id": id, "title": "Home", "symbol": "house.fill", "count": null});
    assert_eq!(why("release", json!({})), Refused::UnknownCommand);
    assert_eq!(
        why(
            "set_tabs",
            json!({"tabs": [tab("a"), tab("a")], "front": null})
        ),
        Refused::Repeated
    );
    assert_eq!(
        why("set_tabs", json!({"tabs": [tab("a")], "front": "b"})),
        Refused::Front
    );
    assert_eq!(
        why("set_tabs", json!({"tabs": [tab("a b")], "front": null})),
        Refused::Id
    );
    let many: Vec<Value> = (0..=MAX_TABS).map(|i| tab(&format!("t{i}"))).collect();
    assert_eq!(
        why("set_tabs", json!({"tabs": many, "front": null})),
        Refused::TooMany("tabs")
    );
    assert_eq!(
        why(
            "set_tint",
            json!({"accent": "teal", "ground": "#ffffff", "sidebar": "#d7e3e8", "dark": false})
        ),
        Refused::Colour
    );
    assert_eq!(
        why("watch", json!({"events": "__CHANNEL__:x"})),
        Refused::Channel
    );
    assert!(matches!(
        why(
            "set_tabs",
            json!({"tabs": [{"id": "a", "title": "A", "symbol": "trash.fill", "count": null}], "front": null})
        ),
        Refused::Shape(_)
    ));
    let level = |id: &str| json!({"id": id, "title": "x", "subtitle": "", "items": [], "overflow": [], "task": false});
    assert_eq!(
        why(
            "set_stack",
            json!({"tab": "chat", "levels": [], "detail": null, "nothing": "", "chosen": 0, "sidebar": ""})
        ),
        Refused::Levels
    );
    assert_eq!(
        why(
            "set_stack",
            json!({"tab": "chat", "levels": [level("a"), level("a")], "detail": null, "nothing": "", "chosen": 0, "sidebar": ""})
        ),
        Refused::Levels
    );
    // A subtitle is a title's line, and only an action is checked (decision 0149).
    let suggesting = |subtitle: &str, menu: Value| json!({"tab": "docs", "levels": [{"id": "d", "title": "Plan", "subtitle": subtitle, "items": [], "overflow": [menu], "task": true}], "detail": null, "nothing": "", "chosen": 0, "sidebar": ""});
    let action = json!({"id": "suggest", "title": "Suggest Changes", "enabled": true, "checked": true, "items": []});
    assert_eq!(
        check("set_stack", &suggesting("Suggesting", action.clone())),
        Ok(())
    );
    assert_eq!(
        why(
            "set_stack",
            suggesting("Suggesting\nchanges", action.clone())
        ),
        Refused::Title
    );
    let mut submenu = action;
    submenu["items"] =
        json!([{"id": "inbox", "title": "Inbox", "enabled": true, "checked": false, "items": []}]);
    assert_eq!(why("set_stack", suggesting("", submenu)), Refused::Submenu);
    let undo = |words: &str| json!({"canUndo": true, "canRedo": false, "undo": words, "redo": "Redo", "cancel": "Cancel"});
    assert_eq!(check("set_undo", &undo("Undo")), Ok(()));
    assert_eq!(why("set_undo", undo("")), Refused::Title);
    let deep: Vec<Value> = (0..=MAX_LEVELS).map(|i| level(&format!("l{i}"))).collect();
    assert_eq!(
        why(
            "set_stack",
            json!({"tab": "docs", "levels": deep, "detail": null, "nothing": "", "chosen": 0, "sidebar": ""})
        ),
        Refused::TooMany("levels")
    );
    assert_eq!(why("cover", json!({"tab": "a b"})), Refused::Id);
    let stack = |detail: u32| json!({"tab": "mail", "levels": [level("a"), level("b")], "detail": detail, "nothing": "", "chosen": 0, "sidebar": ""});
    assert_eq!(check("set_stack", &stack(2)), Ok(()));
    assert_eq!(why("set_stack", stack(3)), Refused::Detail);
    assert_eq!(
        why("detail_drawn", json!({"tab": "mail", "levels": ["a", "a"]})),
        Refused::Levels
    );
}

/// A context menu's examples are refused for what is wrong with each (decision 0133).
#[test]
fn a_menu_is_refused_for_the_reason_it_says() {
    let action = |id: &str, items: Value| json!({"id": id, "title": "Edit", "symbol": "pencil", "group": "", "danger": false, "enabled": true, "items": items});
    let react = |id: &str, emoji: &str, symbol: Value| json!({"id": id, "title": "React", "emoji": emoji, "symbol": symbol, "chosen": false});
    let menu =
        |at: Value, strip: Value, items: Value| json!({"at": at, "strip": strip, "items": items});
    let at = json!({"x": 0, "y": 10, "width": 300, "height": 60});
    let why = |arguments: Value| check("menu", &arguments).unwrap_err();
    assert_eq!(
        check(
            "menu",
            &menu(
                at.clone(),
                json!([react("r", "👍", Value::Null)]),
                json!([action("a", json!([action("b", json!([]))]))])
            )
        ),
        Ok(())
    );
    assert_eq!(
        why(menu(
            json!({"x": 0, "y": 0, "width": 0, "height": 10}),
            json!([]),
            json!([])
        )),
        Refused::Rect
    );
    assert_eq!(
        why(menu(
            json!({"x": 0, "y": -1e6, "width": 10, "height": 10}),
            json!([]),
            json!([])
        )),
        Refused::Rect
    );
    assert_eq!(
        why(menu(
            at.clone(),
            json!([react("r", "👍", json!("star"))]),
            json!([])
        )),
        Refused::Strip
    );
    assert_eq!(
        why(menu(
            at.clone(),
            json!([react("r", "", Value::Null)]),
            json!([])
        )),
        Refused::Strip
    );
    assert_eq!(
        why(menu(
            at.clone(),
            json!([react("r", &"👍".repeat(17), Value::Null)]),
            json!([])
        )),
        Refused::Strip
    );
    let five: Vec<Value> = (0..5)
        .map(|i| react(&format!("r{i}"), "👍", Value::Null))
        .collect();
    assert_eq!(
        why(menu(at.clone(), json!(five), json!([]))),
        Refused::TooMany("items in the strip")
    );
    assert_eq!(
        why(menu(
            at.clone(),
            json!([]),
            json!([action(
                "a",
                json!([action("b", json!([action("c", json!([]))]))])
            )])
        )),
        Refused::Submenu
    );
    assert_eq!(
        why(menu(
            at.clone(),
            json!([react("a", "👍", Value::Null)]),
            json!([action("a", json!([]))])
        )),
        Refused::Repeated
    );
}

/// An action of a context menu, with a submenu's items if any.
fn menu_action(id: &str, items: Value) -> Value {
    let mut made = json!({"id": id, "title": "Edit", "symbol": "pencil", "group": "", "danger": false, "enabled": true});
    made["items"] = items;
    made
}

fn menu_of(at: Value, strip: Value, items: Value) -> Value {
    let mut made = json!({});
    made["at"] = at;
    made["strip"] = strip;
    made["items"] = items;
    made
}

/// A menu holds forty actions, its submenus' counted, and each page sends its own.
#[test]
fn a_menu_holds_forty_actions_and_comes_from_its_own_page() {
    let action = menu_action;
    let menu = menu_of;
    let at = json!({"x": 0, "y": 10, "width": 300, "height": 60});
    let why = |arguments: Value| check("menu", &arguments).unwrap_err();
    let forty: Vec<Value> = (0..20)
        .map(|i| {
            action(
                &format!("s{i}"),
                json!([action(&format!("a{i}"), json!([]))]),
            )
        })
        .collect();
    assert_eq!(
        check("menu", &menu(at.clone(), json!([]), json!(forty))),
        Ok(())
    );
    let mut more = forty.clone();
    more.push(action("one-more", json!([])));
    assert_eq!(
        why(menu(at.clone(), json!([]), json!(more))),
        Refused::TooMany("actions in the menu")
    );
    assert_eq!(
        check_from(DETAIL, "menu", &menu(at.clone(), json!([]), json!([]))),
        Err(Refused::Window)
    );
    assert_eq!(
        check_from(DETAIL, "detail_menu", &menu(at, json!([]), json!([]))),
        Ok(())
    );
}

/// A command of the menu bar, with a submenu's commands if any (decision 0134).
fn command_item(id: &str, shortcut: Option<&str>, items: Value) -> Value {
    let mut made = json!({"id": id, "title": "Next App", "group": "", "enabled": true, "checked": false, "inList": false});
    made["shortcut"] = json!(shortcut);
    made["items"] = items;
    made
}

fn main_menu_of(place: &str, title: &str, items: Value) -> Value {
    let mut part = json!({"place": place, "title": title});
    part["items"] = items;
    let mut made = json!({});
    made["parts"] = json!([part]);
    made
}

/// The menu bar's examples are refused for what is wrong with each, it holds a hundred
/// commands, and only the main page gives it (decision 0134).
#[test]
fn a_menu_bar_is_refused_for_the_reason_it_says() {
    let item = command_item;
    let bar = main_menu_of;
    let why = |arguments: Value| check("main_menu", &arguments).unwrap_err();
    assert_eq!(
        check(
            "main_menu",
            &bar(
                "own",
                "Apps",
                json!([item("app:chat", Some("Meta+2"), json!([]))])
            )
        ),
        Ok(())
    );
    assert_eq!(
        why(bar(
            "own",
            "Apps",
            json!([
                item("a", Some("Meta+1"), json!([])),
                item("b", Some("Meta+1"), json!([]))
            ])
        )),
        Refused::Shortcut
    );
    assert_eq!(
        why(bar(
            "own",
            "Apps",
            json!([item("a", Some("Meta+Enter"), json!([]))])
        )),
        Refused::Shortcut
    );
    assert_eq!(
        why(bar("own", "", json!([item("a", None, json!([]))]))),
        Refused::Title
    );
    assert_eq!(
        why(bar("file", "File", json!([item("a", None, json!([]))]))),
        Refused::Place
    );
    assert_eq!(
        why(bar(
            "own",
            "Apps",
            json!([item(
                "a",
                None,
                json!([item("b", None, json!([item("c", None, json!([]))]))])
            )])
        )),
        Refused::Submenu
    );
    assert_eq!(
        why(bar(
            "own",
            "Apps",
            json!([item(
                "a",
                Some("Meta+1"),
                json!([item("b", None, json!([]))])
            )])
        )),
        Refused::Submenu
    );
    assert_eq!(
        why(bar("own", "Apps", json!([item("a b", None, json!([]))]))),
        Refused::Id
    );
    let hundred: Vec<Value> = (0..MAX_COMMANDS)
        .map(|i| item(&format!("c{i}"), None, json!([])))
        .collect();
    assert_eq!(
        check("main_menu", &bar("own", "Apps", json!(hundred))),
        Ok(())
    );
    let mut more = hundred.clone();
    more.push(item("one-more", None, json!([])));
    assert_eq!(
        why(bar("own", "Apps", json!(more))),
        Refused::TooMany("commands in the menu bar")
    );
    assert_eq!(
        check_from(DETAIL, "main_menu", &json!({"parts": []})),
        Err(Refused::Window)
    );
}

fn go_to_row(id: &str) -> Value {
    json!({"id": id, "title": "#home", "detail": "", "symbol": "number"})
}

fn go_to_of(rows: &[Value], default_row: &str) -> Value {
    json!({
        "open": true,
        "text": "ho",
        "label": "Go to or search",
        "placeholder": "Go to a conversation, person or search",
        "sections": [{"title": "", "rows": rows}],
        "defaultRow": default_row,
        "finding": false
    })
}

/// Go To's examples are refused for what is wrong with each, it lists a hundred rows, and it
/// is the main page's alone (decision 0135).
#[test]
fn go_to_is_refused_for_the_reason_it_says() {
    let why = |arguments: Value| check("go_to", &arguments).unwrap_err();
    assert_eq!(check("go_to", &go_to_of(&[go_to_row("a")], "a")), Ok(()));
    assert_eq!(why(go_to_of(&[go_to_row("a")], "b")), Refused::GoTo);
    assert_eq!(why(go_to_of(&[], "")), Refused::GoTo);
    assert_eq!(
        why(go_to_of(&[go_to_row("a"), go_to_row("a")], "a")),
        Refused::Repeated
    );
    assert_eq!(why(go_to_of(&[go_to_row("a b")], "a b")), Refused::Id);
    let hundred: Vec<Value> = (0..MAX_GO_TO_ROWS)
        .map(|i| go_to_row(&format!("r{i}")))
        .collect();
    assert_eq!(check("go_to", &go_to_of(&hundred, "r0")), Ok(()));
    let more = [hundred, vec![go_to_row("over")]].concat();
    assert_eq!(
        why(go_to_of(&more, "r0")),
        Refused::TooMany("rows in Go To")
    );
    let mut long = go_to_of(&[go_to_row("a")], "a");
    long["text"] = json!("x".repeat(MAX_GO_TO_TEXT + 1));
    assert_eq!(why(long), Refused::GoTo);
    let closed = json!({"open": false, "text": "", "label": "Go to or search", "placeholder": "", "sections": [], "defaultRow": "", "finding": false});
    assert_eq!(check("go_to", &closed), Ok(()));
    assert_eq!(check_from(DETAIL, "go_to", &closed), Err(Refused::Window));
}

/// Each command is its own window's: the detail column's page cannot set the tabs or take the
/// main page's watch, and the main page cannot speak for the detail column (decision 0128).
#[test]
fn each_command_comes_from_its_own_window() {
    let cover = json!({"tab": "mail"});
    assert_eq!(check_from(MAIN, "cover", &cover), Ok(()));
    assert_eq!(check_from(DETAIL, "cover", &cover), Err(Refused::Window));
    assert_eq!(check_from(DETAIL, "detail_cover", &cover), Ok(()));
    assert_eq!(
        check_from(MAIN, "detail_cover", &cover),
        Err(Refused::Window)
    );
    let watch = json!({"events": "__CHANNEL__:3"});
    assert_eq!(check_from(DETAIL, "watch", &watch), Err(Refused::Window));
    assert_eq!(
        check_from("compose-1", "detail_watch", &watch),
        Err(Refused::Window)
    );
    assert_eq!(
        check_from("settings", "set_tabs", &json!({"tabs": [], "front": null})),
        Err(Refused::Window)
    );
}

#[test]
fn the_settings_sheet_alone_tells_its_screens() {
    let stack = json!({"levels": [{"id": "settings", "title": "Settings"}, {"id": "devices", "title": "Devices"}]});
    assert_eq!(check_from(SETTINGS, "sheet_stack", &stack), Ok(()));
    assert_eq!(check_from(SETTINGS, "sheet_cover", &json!({})), Ok(()));
    assert_eq!(
        check_from(MAIN, "sheet_stack", &stack),
        Err(Refused::Window)
    );
    assert_eq!(
        check_from(DETAIL, "sheet_cover", &json!({})),
        Err(Refused::Window)
    );
    // Nor does the sheet speak for the main window.
    assert_eq!(
        check_from(
            SETTINGS,
            "scan",
            &json!({"title": "Scan", "hint": "Hold it up", "byHand": "By hand"})
        ),
        Err(Refused::Window)
    );
}

#[test]
fn the_commands_are_the_ones_the_build_gives_permissions() {
    assert_eq!(
        COMMANDS,
        [
            SET_TABS,
            SET_STACK,
            COVER,
            SET_TINT,
            WATCH,
            MENU,
            DETAIL_WATCH,
            DETAIL_COVER,
            DETAIL_DRAWN,
            DETAIL_MENU,
            MAIN_MENU,
            GO_TO,
            SCAN,
            SHEET_WATCH,
            SHEET_STACK,
            SHEET_COVER,
            PICK_PHOTOS,
            TAKE_PHOTO,
            REGISTER_PUSH,
            HOLD_SWIPE,
            SET_UNDO,
            DETAIL_SET_UNDO,
            SHARE_FILE,
            DETAIL_SHARE_FILE
        ]
    );
}

#[test]
fn every_symbol_has_a_name_of_its_own_and_goes_round() {
    let mut names = HashSet::new();
    for symbol in ShellSymbol::ALL {
        let name = serde_json::to_value(symbol).unwrap();
        let text = name.as_str().unwrap().to_owned();
        // An SF Symbol's name: lower-case words and numbers joined by full stops.
        assert!(
            text.split('.').all(|part| !part.is_empty()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())),
            "{text}"
        );
        assert_eq!(serde_json::from_value::<ShellSymbol>(name).unwrap(), symbol);
        assert!(names.insert(text));
    }
}

/// What Swift writes, as `events.json` holds it, is what the bridge's types describe.
#[test]
fn every_example_event_is_an_event() {
    let events: Vec<ShellEvent> = serde_json::from_str(&contract("events.json")).unwrap();
    assert!(matches!(&events[0], ShellEvent::Tab { id } if id == "mail"));
    assert!(matches!(&events[1], ShellEvent::Item { id } if id == "ask"));
    let ShellEvent::Geometry { geometry } = &events[2] else {
        panic!("the third example is the closed Duo's surroundings");
    };
    assert_eq!(geometry.bar_edge, ShellBarEdge::Trailing);
    assert!((geometry.safe_right - 84.0).abs() < f64::EPSILON);
    assert_eq!(geometry.regions.len(), 2);
    assert_eq!(geometry.regions[1].kind, ShellRegionKind::Division);
    assert!(!geometry.regions[1].active);
    let last = |back: usize| &events[events.len() - back];
    assert!(matches!(last(10), ShellEvent::Back { tab, depth: 1 } if tab == "chat"));
    assert!(matches!(last(9), ShellEvent::Peek { tab, depth: Some(1) } if tab == "mail"));
    assert!(matches!(last(8), ShellEvent::Peek { tab, depth: None } if tab == "mail"));
    assert!(matches!(last(7), ShellEvent::Menu { id } if id == "m7"));
    assert!(matches!(last(6), ShellEvent::Command { id } if id == "app:chat"));
    assert!(matches!(last(5), ShellEvent::GoToText { text } if text == "pla"));
    assert!(matches!(last(4), ShellEvent::GoToChosen { id } if id == "container:c1"));
    assert!(matches!(last(3), ShellEvent::GoToClosed));
    assert!(matches!(last(2), ShellEvent::Undo));
    assert!(matches!(last(1), ShellEvent::Redo));
    // And they go back to the same JSON, so the types name every field as Swift does.
    let again = serde_json::to_value(&events).unwrap();
    let written: Value = serde_json::from_str(&contract("events.json")).unwrap();
    assert_eq!(floats(again), floats(written));
}

/// What Swift answers a scan with, as `scanned.json` holds it, is what the bridge describes.
#[test]
fn every_example_answer_to_a_scan_is_one() {
    let answers: Vec<ShellScanned> = serde_json::from_str(&contract("scanned.json")).unwrap();
    let ShellScanned::Code { text } = &answers[0] else {
        panic!("the first example is a code read");
    };
    assert!(scribant_client_core::devices::read_link(text).is_ok());
    assert_eq!(
        &answers[1..],
        [
            ShellScanned::ByHand,
            ShellScanned::Closed,
            ShellScanned::Unavailable
        ]
    );
    let again = serde_json::to_value(&answers).unwrap();
    let written: Value = serde_json::from_str(&contract("scanned.json")).unwrap();
    assert_eq!(again, written);
}

/// What Swift answers a push registration with, as `registered.json` holds it, is what the
/// bridge describes, and its token is one the server takes (decision 0144).
#[test]
fn every_example_answer_to_a_push_registration_is_one() {
    let answers: Vec<ShellPushRegistered> =
        serde_json::from_str(&contract("registered.json")).unwrap();
    let ShellPushRegistered::Token { token, environment } = &answers[0] else {
        panic!("the first example is a token");
    };
    assert!(token.len() >= 64 && token.chars().all(|c| matches!(c, '0'..='9' | 'a'..='f')));
    assert_eq!(environment, "production");
    assert_eq!(
        &answers[1..],
        [ShellPushRegistered::Denied, ShellPushRegistered::Failed]
    );
    let again = serde_json::to_value(&answers).unwrap();
    let written: Value = serde_json::from_str(&contract("registered.json")).unwrap();
    assert_eq!(again, written);
}

/// What Swift answers the photo picker and the camera with, as `picked.json` holds it, is what
/// the bridge describes; each id is one `attach_picked` reads as a folder's name.
#[test]
fn every_example_answer_to_a_pick_is_one() {
    let answers: Vec<ShellPicked> = serde_json::from_str(&contract("picked.json")).unwrap();
    let ShellPicked::Files { files } = &answers[0] else {
        panic!("the first example is what was chosen");
    };
    assert!(!files.is_empty());
    for file in files {
        assert!(uuid::Uuid::parse_str(&file.id).is_ok(), "{}", file.id);
    }
    assert_eq!(
        &answers[1..],
        [ShellPicked::Closed, ShellPicked::Unavailable]
    );
    let again = serde_json::to_value(&answers).unwrap();
    let written: Value = serde_json::from_str(&contract("picked.json")).unwrap();
    assert_eq!(again, written);
}

/// Either column's page may attach photos, and the Settings sheet may not (decision 0142).
#[test]
fn either_column_attaches_photos() {
    let pick = json!({"limit": 4});
    assert_eq!(check_from(MAIN, "pick_photos", &pick), Ok(()));
    assert_eq!(check_from(DETAIL, "pick_photos", &pick), Ok(()));
    assert_eq!(
        check_from(SETTINGS, "pick_photos", &pick),
        Err(Refused::Window)
    );
    let why = |name: &str| check("take_photo", &json!({ "name": name }));
    assert_eq!(why("Photo"), Ok(()));
    assert_eq!(why("a/b"), Err(Refused::Title));
    assert_eq!(why(".hidden"), Err(Refused::Title));
    assert_eq!(
        check("pick_photos", &json!({"limit": 21})),
        Err(Refused::TooMany("photos"))
    );
}

/// `value` with every number a float, so that 678 and 678.0 are one number.
fn floats(value: Value) -> Value {
    match value {
        Value::Number(n) => json!(n.as_f64()),
        Value::Array(list) => Value::Array(list.into_iter().map(floats).collect()),
        Value::Object(map) => Value::Object(map.into_iter().map(|(k, v)| (k, floats(v))).collect()),
        other => other,
    }
}

#[test]
fn this_build_knows_its_platform() {
    assert_eq!(
        Platform::current(),
        if cfg!(target_os = "ios") {
            Platform::Ios
        } else {
            Platform::Mac
        }
    );
    assert_eq!(serde_json::to_value(Platform::Ios).unwrap(), json!("ios"));
}

fn any_json() -> impl Strategy<Value = Value> {
    let leaf = prop_oneof![
        Just(Value::Null),
        any::<bool>().prop_map(Value::from),
        any::<i64>().prop_map(Value::from),
        any::<f64>()
            .prop_map(|f| serde_json::Number::from_f64(f).map_or(Value::Null, Value::Number)),
        ".{0,40}".prop_map(Value::from),
        // The words the contract knows, so that shapes near the real ones are tried.
        prop_oneof![
            Just("house.fill"),
            Just("sparkles"),
            Just("item.1"),
            Just("home"),
            Just("standard"),
            Just("#0f766e"),
            Just("__CHANNEL__:1"),
            Just("trailing"),
        ]
        .prop_map(Value::from),
    ];
    leaf.prop_recursive(4, 64, 8, |inner| {
        prop_oneof![
            prop::collection::vec(inner.clone(), 0..8).prop_map(Value::Array),
            prop::collection::btree_map(
                prop_oneof![
                    ".{0,12}",
                    Just("tabs".to_owned()),
                    Just("front".to_owned()),
                    Just("id".to_owned()),
                    Just("title".to_owned()),
                    Just("symbol".to_owned()),
                    Just("count".to_owned()),
                    Just("items".to_owned()),
                    Just("overflow".to_owned()),
                    Just("task".to_owned()),
                    Just("accent".to_owned()),
                    Just("events".to_owned()),
                    Just("levels".to_owned()),
                    Just("tab".to_owned()),
                ],
                inner,
                0..8
            )
            .prop_map(|map| Value::Object(map.into_iter().collect())),
        ]
    })
}

fn a_tab() -> impl Strategy<Value = ShellTab> {
    (
        "[a-z][a-z0-9._-]{0,20}",
        "[^\\p{Cc}\\s][^\\p{Cc}]{0,40}",
        prop::sample::select(ShellSymbol::ALL.to_vec()),
        prop::option::of(0..=MAX_COUNT),
    )
        .prop_map(|(id, title, symbol, count)| ShellTab {
            id,
            title,
            symbol,
            count,
        })
}

/// Whether tabs are within every bound the Swift side counts on.
fn within_bounds(tabs: &ShellTabs) -> bool {
    let all: Vec<&ShellTab> = tabs.tabs.iter().collect();
    let ids: HashSet<&str> = all.iter().map(|t| t.id.as_str()).collect();
    tabs.tabs.len() <= MAX_TABS
        && ids.len() == all.len()
        && all.iter().all(|t| {
            !t.id.is_empty()
                && t.id.len() <= MAX_ID
                && t.id.is_ascii()
                && !t.title.trim().is_empty()
                && t.title.chars().count() <= MAX_TITLE
                && !t.title.chars().any(char::is_control)
                && t.count.is_none_or(|c| c <= MAX_COUNT)
        })
        && tabs.front.as_deref().is_none_or(|f| ids.contains(f))
}

proptest! {
    /// Whatever the page sends, under whatever name, the gate answers and does not panic; and
    /// tabs it lets through are within every bound.
    #[test]
    fn the_gate_answers_anything(
        command in prop_oneof![
            prop::sample::select(COMMANDS.to_vec()).prop_map(str::to_owned),
            ".{0,24}",
        ],
        arguments in any_json(),
    ) {
        if check(&command, &arguments).is_ok() && command == SET_TABS {
            let tabs: ShellTabs = serde_json::from_value(arguments).unwrap();
            prop_assert!(within_bounds(&tabs));
        }
    }

    /// Tabs with a field damaged are refused or still within bounds: never let through outside
    /// them.
    #[test]
    fn damaged_tabs_are_refused_or_still_within_bounds(
        tabs in prop::collection::vec(a_tab(), 0..16),
        front in prop::option::of("[a-z]{1,4}"),
        damage in any_json(),
        at in prop::sample::select(vec!["id", "title", "symbol", "count"]),
        which in any::<prop::sample::Index>(),
    ) {
        let mut value = serde_json::to_value(ShellTabs { tabs, front }).unwrap();
        if let Some(list) = value["tabs"].as_array_mut()
            && !list.is_empty()
        {
            let index = which.index(list.len());
            list[index][at] = damage;
        }
        if check(SET_TABS, &value).is_ok() {
            let read: ShellTabs = serde_json::from_value(value).unwrap();
            prop_assert!(within_bounds(&read));
        }
    }

    /// Tabs as the page really sends them pass.
    #[test]
    fn well_made_tabs_pass(
        tabs in prop::collection::btree_map("[a-z][a-z0-9._-]{0,20}", a_tab(), 0..=MAX_TABS),
        front in any::<prop::sample::Index>(),
    ) {
        let tabs: Vec<ShellTab> = tabs.into_iter().map(|(id, tab)| ShellTab { id, ..tab }).collect();
        let front = (!tabs.is_empty()).then(|| tabs[front.index(tabs.len())].id.clone());
        let value = serde_json::to_value(ShellTabs { tabs, front }).unwrap();
        prop_assert_eq!(check(SET_TABS, &value), Ok(()));
    }

    /// The ground and the sidebar pass only as `#` and six hex digits, as the accent does.
    #[test]
    fn a_ground_and_a_sidebar_are_six_hex_digits(colour in "#?[0-9a-fA-Fg ]{0,8}") {
        let is_colour = colour.len() == 7
            && colour.starts_with('#')
            && colour[1..].bytes().all(|b| b.is_ascii_hexdigit());
        let ground = check(SET_TINT, &json!({ "accent": "#0f766e", "ground": colour, "sidebar": "#d7e3e8", "dark": true })).is_ok();
        let sidebar = check(SET_TINT, &json!({ "accent": "#0f766e", "ground": "#ffffff", "sidebar": colour, "dark": true })).is_ok();
        prop_assert_eq!(ground, is_colour);
        prop_assert_eq!(sidebar, is_colour);
    }

    /// A colour passes only as `#` and six hex digits.
    #[test]
    fn a_tint_is_six_hex_digits(accent in "#?[0-9a-fA-Fg ]{0,8}") {
        let passes = check(SET_TINT, &json!({ "accent": accent, "ground": "#ffffff", "sidebar": "#d7e3e8", "dark": true })).is_ok();
        let is_colour = accent.len() == 7
            && accent.starts_with('#')
            && accent[1..].bytes().all(|b| b.is_ascii_hexdigit());
        prop_assert_eq!(passes, is_colour);
    }
}
