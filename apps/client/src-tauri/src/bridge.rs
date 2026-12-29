//! Generates `@scribant/bridge` from the command definitions (decision 0017): the TypeScript
//! types of everything that crosses to the UI, from `ts-rs`, and one typed function per command.
//!
//! The output is checked in. `the_bridge_is_current` fails when it differs from what the
//! commands describe; `scripts/gen-bridge.sh` writes it again.

use std::any::TypeId;
use std::collections::{BTreeMap, HashSet};
use std::fmt::Write as _;

use ts_rs::{Config, TS, TypeVisitor};

/// A Rust type as the bridge describes it.
#[derive(Clone, Copy)]
pub(crate) struct Ty {
    name: fn(&Config) -> String,
    collect: fn(&mut Declarations<'_>),
}

impl Ty {
    /// `T`.
    pub(crate) fn of<T: TS + 'static + ?Sized>() -> Self {
        Self {
            name: T::name,
            collect: collect::<T>,
        }
    }
}

/// One command: its name in Rust, its documentation, its arguments and what it returns.
pub(crate) struct Signature {
    pub(crate) name: &'static str,
    pub(crate) docs: &'static str,
    pub(crate) args: Vec<(&'static str, Ty)>,
    pub(crate) returns: Ty,
}

/// An event the core sends the UI.
pub(crate) struct Event {
    /// The function the UI calls to listen, such as `onChange`.
    pub(crate) function: &'static str,
    /// The event's name.
    pub(crate) name: &'static str,
    pub(crate) docs: &'static str,
    pub(crate) payload: Ty,
}

/// A command of a plugin's, which the page calls by the plugin's name: the iOS shell's
/// (decision 0126).
pub(crate) struct PluginCommand {
    /// The function the UI calls, such as `shellSetTabs`.
    pub(crate) function: &'static str,
    pub(crate) plugin: &'static str,
    /// The command's name, as the plugin's gate knows it.
    pub(crate) name: &'static str,
    pub(crate) docs: &'static str,
    pub(crate) takes: Takes,
    /// What it answers with, if anything.
    pub(crate) returns: Option<Ty>,
}

/// What a plugin's command takes.
pub(crate) enum Takes {
    /// One value, whose fields are the command's arguments.
    Arguments(&'static str, Ty),
    /// A function to call with each event of this type, over a channel the bridge makes.
    Events(Ty),
}

/// The declarations collected so far, by name, and every type already visited.
pub(crate) struct Declarations<'a> {
    cfg: &'a Config,
    decls: BTreeMap<String, String>,
    seen: HashSet<TypeId>,
}

impl TypeVisitor for Declarations<'_> {
    fn visit<T: TS + 'static + ?Sized>(&mut self) {
        collect::<T>(self);
    }
}

/// Adds the declaration of `T`, if it has one, and of every type it uses. A type is visited
/// once, so recursive types such as JSON values end.
fn collect<T: TS + 'static + ?Sized>(d: &mut Declarations<'_>) {
    if !d.seen.insert(TypeId::of::<T>()) {
        return;
    }
    // A type with an output path has a declaration of its own; the rest (strings, numbers,
    // arrays and the like) are written inline.
    if T::output_path().is_some() {
        let mut decl = T::docs().unwrap_or_default();
        decl.push_str("export ");
        decl.push_str(&T::decl(d.cfg));
        d.decls.insert(T::ident(d.cfg), decl);
    }
    T::visit_dependencies(d);
    T::visit_generics(d);
}

/// `snake_case` to `camelCase`, as Tauri names arguments for the UI.
fn camel(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    let mut upper = false;
    for c in name.chars() {
        if c == '_' {
            upper = true;
        } else if upper {
            out.extend(c.to_uppercase());
            upper = false;
        } else {
            out.push(c);
        }
    }
    out
}

/// A `JSDoc` comment from Rust documentation, indented by `indent`.
fn jsdoc(docs: &str, indent: &str) -> String {
    let lines: Vec<&str> = docs.lines().map(str::trim).collect();
    if lines.iter().all(|l| l.is_empty()) {
        return String::new();
    }
    let mut out = format!("{indent}/**\n");
    for line in lines {
        if line.is_empty() {
            out.push_str(indent);
            out.push_str(" *\n");
        } else {
            let _ = writeln!(out, "{indent} * {line}");
        }
    }
    let _ = writeln!(out, "{indent} */");
    out
}

/// The whole of `packages/bridge/src/generated.ts`.
#[must_use]
pub(crate) fn typescript(
    commands: &[Signature],
    plugin: &[PluginCommand],
    events: &[Event],
    extra: &[Ty],
) -> String {
    let cfg = Config::new();
    let mut d = Declarations {
        cfg: &cfg,
        decls: BTreeMap::new(),
        seen: HashSet::new(),
    };
    for ty in commands
        .iter()
        .flat_map(|c| c.args.iter().map(|(_, ty)| ty).chain([&c.returns]))
        .chain(plugin.iter().flat_map(|p| {
            let takes = match &p.takes {
                Takes::Arguments(_, ty) | Takes::Events(ty) => ty,
            };
            [takes].into_iter().chain(&p.returns)
        }))
        .chain(events.iter().map(|e| &e.payload))
        .chain(extra)
    {
        (ty.collect)(&mut d);
    }
    let mut out = String::from(
        "// Generated from apps/client/src-tauri/src/commands.rs by scripts/gen-bridge.sh.\n\
         // Do not edit: change the commands, or the types in Rust, and generate it again.\n\n\
         import { Channel, invoke } from \"@tauri-apps/api/core\";\n\
         import { listen, type UnlistenFn } from \"@tauri-apps/api/event\";\n",
    );
    for decl in d.decls.values() {
        out.push('\n');
        out.push_str(decl);
        out.push('\n');
    }
    for c in commands {
        let params: Vec<String> = c
            .args
            .iter()
            .map(|(name, ty)| format!("{}: {}", camel(name), (ty.name)(&cfg)))
            .collect();
        let names: Vec<String> = c.args.iter().map(|(name, _)| camel(name)).collect();
        let call = if names.is_empty() {
            format!("invoke(\"{}\")", c.name)
        } else {
            format!("invoke(\"{}\", {{ {} }})", c.name, names.join(", "))
        };
        let _ = write!(
            out,
            "\n{}export function {}({}): Promise<{}> {{\n  return {call};\n}}\n",
            jsdoc(c.docs, ""),
            camel(c.name),
            params.join(", "),
            (c.returns.name)(&cfg),
        );
    }
    for p in plugin {
        let call = format!("plugin:{}|{}", p.plugin, p.name);
        let (params, body) = match &p.takes {
            Takes::Arguments(name, ty) => (
                format!("{name}: {}", (ty.name)(&cfg)),
                format!("return invoke(\"{call}\", {name});"),
            ),
            Takes::Events(ty) => {
                let event = (ty.name)(&cfg);
                (
                    format!("handler: (event: {event}) => void"),
                    format!(
                        "const events = new Channel<{event}>();\n  events.onmessage = handler;\n  \
                         return invoke(\"{call}\", {{ events }});"
                    ),
                )
            }
        };
        let returns = p
            .returns
            .as_ref()
            .map_or_else(|| "null".to_owned(), |ty| (ty.name)(&cfg));
        let _ = write!(
            out,
            "\n{}export function {}({params}): Promise<{returns}> {{\n  {body}\n}}\n",
            jsdoc(p.docs, ""),
            p.function,
        );
    }
    for e in events {
        let payload = (e.payload.name)(&cfg);
        let _ = write!(
            out,
            "\n{}export function {}(handler: (event: {payload}) => void): Promise<UnlistenFn> {{\n  \
             return listen<{payload}>(\"{}\", (event) => handler(event.payload));\n}}\n",
            jsdoc(e.docs, ""),
            e.function,
            e.name,
        );
    }
    out
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "tests")]

    use super::*;

    #[test]
    fn names_become_camel_case() {
        assert_eq!(camel("include_trashed"), "includeTrashed");
        assert_eq!(camel("create_space"), "createSpace");
        assert_eq!(camel("accounts"), "accounts");
    }

    #[test]
    fn docs_become_jsdoc() {
        assert_eq!(jsdoc("", ""), "");
        assert_eq!(
            jsdoc(" One.\n\n Two.\n", ""),
            "/**\n * One.\n *\n * Two.\n */\n"
        );
    }

    /// The checked-in bridge is what the commands describe. With `SCRIBANT_UPDATE_BRIDGE=1`,
    /// writes it instead (`scripts/gen-bridge.sh`).
    #[test]
    fn the_bridge_is_current() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../packages/bridge/src/generated.ts");
        let generated = crate::commands::bridge();
        if std::env::var_os("SCRIBANT_UPDATE_BRIDGE").is_some() {
            std::fs::write(&path, &generated).unwrap();
            return;
        }
        let checked_in = std::fs::read_to_string(&path).unwrap_or_default();
        assert!(
            checked_in == generated,
            "packages/bridge/src/generated.ts is out of date: run scripts/gen-bridge.sh"
        );
    }
}
