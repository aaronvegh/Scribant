//! Docs and Files (decisions 0107 to 0115): folders in the team's space, documents written and
//! worked on together over weeks, and files uploaded, updated and checked out.
//!
//! **A folder** is made early on by a member of its group, `by`, who shares it with the group
//! as its editors. Everyone else in the space may comment on what is in it, and suggest.
//!
//! **A document** is made by A, a member of its group `by`, in a folder or the space itself;
//! in the `Templates` folder it is one of the space's templates. It starts from `text`, in
//! Markdown, or from a `template`: a starter such as `starter:meeting-notes`, or the title of a
//! template the script makes. B, C and D are cast from `cast`, everyone when empty: only those
//! who may edit it add to it, decide suggestions and name versions, so a document's cast is its
//! folder's group when those steps are theirs. Its `then` steps, hours apart:
//! - `B+ text` adds a paragraph at the end;
//! - `B# words: text` comments on the first `words`, and `B#: text` replies to the last
//!   comment; `@A` in a comment mentions A;
//! - `B~ words: text` suggests adding `text` after `words`, and `B~- words` suggests deleting
//!   them; `A accept` or `A reject` decides the last suggestion;
//! - `A resolve` resolves the last comment's thread;
//! - `A version Name` names the version as it then stands.
//!
//! **A file** is uploaded by a member of `by` to its folder. Its kind is its name's extension:
//! a PNG picture, a PDF, a Word document, or Markdown or text, written from `text`. Each of
//! `versions` is a later version, a few days apart: for a picture, another picture; for the
//! rest, the new text. Markdown and text files are edited in Docs and saved (decision 0115).
//! A file `checked_out` is checked out by its uploader after its last version.

use anyhow::{Context as _, bail};
use serde::Deserialize;
use time::{Duration, OffsetDateTime, UtcOffset};

use super::{Act, ActRef, Laying, Random, Who, working_time};

/// The name of a space's templates folder in the script.
const TEMPLATES: &str = "Templates";

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct FolderDecl {
    pub(in super::super) name: String,
    /// A group whose member makes it.
    pub(in super::super) by: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct DocumentScene {
    /// A group whose member writes it, or a person's name. Templates are made by those who
    /// manage the space (decision 0111).
    pub(in super::super) by: String,
    /// The groups who work on it with them; everyone when empty.
    #[serde(default)]
    pub(in super::super) cast: Vec<String>,
    /// A folder the script makes, or `Templates`; the space itself when not given.
    #[serde(default)]
    pub(in super::super) folder: Option<String>,
    pub(in super::super) title: String,
    #[serde(default)]
    pub(in super::super) template: Option<String>,
    /// What it starts with, in Markdown.
    #[serde(default)]
    pub(in super::super) text: Option<String>,
    #[serde(default)]
    pub(in super::super) then: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(in super::super) struct FileDecl {
    pub(in super::super) folder: String,
    pub(in super::super) name: String,
    /// A group whose member uploads it.
    pub(in super::super) by: String,
    #[serde(default)]
    pub(in super::super) text: String,
    #[serde(default)]
    pub(in super::super) versions: Vec<String>,
    #[serde(default)]
    pub(in super::super) checked_out: bool,
}

/// Where a document is made.
#[derive(Debug, Clone, Copy)]
pub(in super::super) enum Place {
    /// The team's space.
    Space,
    /// A folder the timeline made.
    Folder(ActRef),
    /// The space's templates folder.
    Templates,
}

/// What a document starts from.
#[derive(Debug, Clone)]
pub(in super::super) enum Start {
    /// Markdown.
    Text(String),
    /// A built-in starter, such as `starter:spec`.
    Starter(String),
    /// A template the timeline made.
    Template(ActRef),
    /// Nothing.
    Empty,
}

#[derive(Debug, Clone)]
pub(in super::super) struct NewDocument {
    pub(in super::super) by: Who,
    pub(in super::super) place: Place,
    pub(in super::super) title: String,
    pub(in super::super) start: Start,
}

/// A change to a document.
#[derive(Debug, Clone)]
pub(in super::super) enum DocEdit {
    /// A paragraph added at the end.
    Append(String),
    /// A comment on the first `words`.
    Comment { words: String, text: String },
    /// A reply in a comment's thread.
    Reply { thread: ActRef, text: String },
    /// A suggestion to add `text` after `words`.
    Insert { words: String, text: String },
    /// A suggestion to delete `words`.
    Delete { words: String },
    /// A suggestion accepted or rejected.
    Decide { suggestion: ActRef, accept: bool },
    /// A comment's thread resolved.
    Resolve { thread: ActRef },
    /// The newest version named.
    Version { name: String },
}

impl DocEdit {
    pub(in super::super) fn refs(&mut self) -> Option<&mut ActRef> {
        match self {
            Self::Reply { thread, .. } | Self::Resolve { thread } => Some(thread),
            Self::Decide { suggestion, .. } => Some(suggestion),
            Self::Append(_)
            | Self::Comment { .. }
            | Self::Insert { .. }
            | Self::Delete { .. }
            | Self::Version { .. } => None,
        }
    }
}

/// What a file holds, made when it is uploaded.
#[derive(Debug, Clone)]
pub(in super::super) enum Content {
    /// A PNG picture, drawn from this seed.
    Picture(u64),
    /// A PDF of this text.
    Pdf(String),
    /// A Word document of this Markdown.
    Docx(String),
    /// Markdown or text.
    Text(String),
}

impl Content {
    fn of(name: &str, text: &str, seed: u64) -> anyhow::Result<Self> {
        let extension = name.rsplit_once('.').map(|(_, e)| e.to_lowercase());
        Ok(match extension.as_deref() {
            Some("png") => Self::Picture(seed),
            Some("pdf") => Self::Pdf(text.to_owned()),
            Some("docx") => Self::Docx(text.to_owned()),
            Some("md" | "txt") => Self::Text(text.to_owned()),
            _ => bail!("a file is .png, .pdf, .docx, .md or .txt: {name:?}"),
        })
    }
}

/// What a document step does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum DocStep<'a> {
    Append(&'a str),
    Comment(&'a str, &'a str),
    Reply(&'a str),
    Insert(&'a str, &'a str),
    Delete(&'a str),
    Decide(bool),
    Resolve,
    Version(&'a str),
}

/// `words: text`, split.
fn words_and<'a>(text: &'a str, step: &str) -> anyhow::Result<(&'a str, &'a str)> {
    let (words, said) = text
        .split_once(':')
        .with_context(|| format!("a step names its words, then `:`: {step:?}"))?;
    Ok((words.trim(), said.trim()))
}

fn doc_step(step: &str) -> anyhow::Result<(char, DocStep<'_>)> {
    let mut chars = step.chars();
    let slot = chars
        .next()
        .filter(|c| ['A', 'B', 'C', 'D'].contains(c))
        .with_context(|| format!("a document step starts with A, B, C or D: {step:?}"))?;
    let rest = chars.as_str();
    if let Some(text) = rest.strip_prefix('+') {
        return Ok((slot, DocStep::Append(text.trim())));
    }
    if let Some(text) = rest.strip_prefix("#:") {
        return Ok((slot, DocStep::Reply(text.trim())));
    }
    if let Some(text) = rest.strip_prefix('#') {
        let (words, said) = words_and(text, step)?;
        return Ok((slot, DocStep::Comment(words, said)));
    }
    if let Some(words) = rest.strip_prefix("~-") {
        return Ok((slot, DocStep::Delete(words.trim())));
    }
    if let Some(text) = rest.strip_prefix('~') {
        let (words, said) = words_and(text, step)?;
        return Ok((slot, DocStep::Insert(words, said)));
    }
    let rest = rest.trim();
    if let Some(name) = rest.strip_prefix("version ") {
        return Ok((slot, DocStep::Version(name.trim())));
    }
    match rest {
        "accept" => Ok((slot, DocStep::Decide(true))),
        "reject" => Ok((slot, DocStep::Decide(false))),
        "resolve" => Ok((slot, DocStep::Resolve)),
        _ => bail!(
            "a document step is `B+`, `B#`, `B#:`, `B~`, `B~-`, accept, reject, resolve or version: {step:?}"
        ),
    }
}

/// Checks the script's folders, documents and files.
pub(super) fn check(script: &super::Script) -> anyhow::Result<()> {
    let known = |g: &str| script.groups.iter().any(|k| k == g) || g == "everyone";
    let folder = |name: &str| script.folders.iter().any(|f| f.name == name);
    for f in &script.folders {
        if !known(&f.by) {
            bail!("a folder is made by an unknown group {:?}", f.by);
        }
        if f.name == TEMPLATES {
            bail!("the Templates folder is the space's own");
        }
    }
    for (i, d) in script.documents.iter().enumerate() {
        let person = script.people.iter().any(|p| p.name == d.by);
        if !(known(&d.by) || person) || d.cast.iter().any(|g| !known(g)) {
            bail!("a document names an unknown group: {:?}", d.title);
        }
        if let Some(f) = &d.folder
            && f != TEMPLATES
            && !folder(f)
        {
            bail!("a document is in an unknown folder {f:?}");
        }
        if let Some(t) = &d.template
            && !t.starts_with("starter:")
            && !script.documents[..i]
                .iter()
                .any(|e| &e.title == t && e.folder.as_deref() == Some(TEMPLATES))
        {
            bail!("a document's template {t:?} is not a starter or a template made before it");
        }
        for step in &d.then {
            doc_step(step)?;
        }
    }
    for f in &script.files {
        if !known(&f.by) || !folder(&f.folder) {
            bail!("a file names an unknown group or folder: {:?}", f.name);
        }
        Content::of(&f.name, &f.text, 0)?;
    }
    Ok(())
}

/// How long after the step before it a document's step comes: documents are worked on over
/// days.
fn step_gap(random: &mut Random) -> Duration {
    if random.chance(50) {
        Duration::hours(random.between(16, 96))
    } else {
        Duration::minutes(random.between(20, 300))
    }
}

/// The days of `pool` on which something can begin and still have every one of its steps,
/// `gaps` apart, before the history ends at `end`. When no day leaves that much room, the
/// earliest, where [`squeeze`] then brings the steps closer together.
fn with_room(
    pool: &[time::Date],
    gaps: &[Duration],
    end: OffsetDateTime,
    offset: UtcOffset,
) -> Vec<time::Date> {
    let whole: Duration = gaps.iter().copied().sum();
    let fits = |date: &time::Date| {
        date.next_day()
            .is_some_and(|next| next.midnight().assume_offset(offset) + whole < end)
    };
    let days: Vec<time::Date> = pool.iter().copied().filter(fits).collect();
    if days.is_empty() {
        pool.iter().min().copied().into_iter().collect()
    } else {
        days
    }
}

/// Brings steps `gaps` apart closer together, each by the same share, when they would not all
/// come before `end`, starting from `at`. What begins late in the history is then done
/// faster, rather than cut off part-way.
fn squeeze(gaps: &mut [Duration], at: OffsetDateTime, end: OffsetDateTime) {
    let whole: Duration = gaps.iter().copied().sum();
    let room = end - at - Duration::minutes(1);
    if whole <= room || !room.is_positive() {
        return;
    }
    let share = room.as_seconds_f64() / whole.as_seconds_f64();
    for gap in gaps {
        *gap = Duration::seconds_f64(gap.as_seconds_f64() * share * 0.99);
    }
}

impl Laying<'_> {
    /// The person named `by`, or one member of the group it names.
    fn member_of(&self, by: &str, random: &mut Random) -> Option<Who> {
        if let Some(person) = self.team.iter().position(|m| m.slot == by) {
            return Some(person);
        }
        random.pick(&self.in_groups(&[by.to_owned()])).copied()
    }

    /// The folders on the first working days, then the templates, then documents and files
    /// through the rest of the history.
    pub(super) fn library(
        &mut self,
        working: &[time::Date],
        offset: UtcOffset,
        periods: usize,
        random: &mut Random,
    ) {
        let script = self.script;
        let (Some(&first), Some(later)) = (working.first(), working.get(3..)) else {
            return;
        };
        // The working days after the first few, cut into `periods` runs of days: each plays
        // the documents and files once, named for its quarter when there is more than one.
        let periods = periods.clamp(1, later.len().max(1));
        let size = later.len().div_ceil(periods).max(1);
        let runs: Vec<(&[time::Date], Option<String>)> = later
            .chunks(size)
            .map(|run| (run, (periods > 1).then(|| quarter(run))))
            .collect();
        let mut folders: Vec<(String, ActRef)> = Vec::new();
        for f in &script.folders {
            let Some(by) = self.member_of(&f.by, random) else {
                continue;
            };
            let at = working_time(random, first, offset);
            if let Some(made) = self.push(
                at,
                Act::Folder {
                    by,
                    name: f.name.clone(),
                    group: f.by.clone(),
                },
            ) {
                folders.push((f.name.clone(), made));
            }
        }
        let folder_of = |name: &str| folders.iter().find(|(n, _)| n == name).map(|(_, r)| *r);
        let mut templates: Vec<(String, ActRef, OffsetDateTime)> = Vec::new();
        for (period, (run, named)) in runs.iter().enumerate() {
            for d in &script.documents {
                let templating = d.folder.as_deref() == Some(TEMPLATES);
                // The space's templates are made once, in its first days.
                if templating && period > 0 {
                    continue;
                }
                // Templates in the first week; then documents through the rest, those from a
                // template after it.
                let pool = if templating {
                    working.get(1..5).unwrap_or_default()
                } else {
                    run
                };
                // How far apart its steps are is drawn first, so that it begins on a day that
                // leaves room for all of them.
                let gaps: Vec<Duration> = d.then.iter().map(|_| step_gap(random)).collect();
                let Some(&date) = random.pick(&with_room(pool, &gaps, self.end, offset)) else {
                    continue;
                };
                let mut at = working_time(random, date, offset);
                let start = match &d.template {
                    Some(t) if t.starts_with("starter:") => Start::Starter(t.clone()),
                    Some(t) => {
                        let Some((_, made, ready)) = templates.iter().find(|(n, _, _)| n == t)
                        else {
                            continue;
                        };
                        at = at.max(*ready + Duration::days(1));
                        Start::Template(*made)
                    }
                    None => d.text.clone().map_or(Start::Empty, Start::Text),
                };
                let place = match d.folder.as_deref() {
                    None => Place::Space,
                    Some(TEMPLATES) => Place::Templates,
                    Some(name) => match folder_of(name) {
                        Some(r) => Place::Folder(r),
                        None => continue,
                    },
                };
                let title = match named {
                    Some(quarter) if !templating => format!("{}, {quarter}", d.title),
                    _ => d.title.clone(),
                };
                if let Some(made) = self.document(d, title, place, start, at, gaps, random)
                    && templating
                {
                    templates.push((d.title.clone(), made, at));
                }
            }
            for f in &script.files {
                // Its later versions a few days apart, and then its check-out.
                let mut gaps: Vec<Duration> = (f.versions.iter())
                    .map(|_| Duration::hours(random.between(20, 120)))
                    .collect();
                gaps.push(Duration::minutes(random.between(30, 240)));
                let days = with_room(run, &gaps, self.end, offset);
                let (Some(folder), Some(&date)) = (folder_of(&f.folder), random.pick(&days)) else {
                    continue;
                };
                let at = working_time(random, date, offset);
                let name = match named {
                    Some(quarter) => in_quarter(&f.name, quarter),
                    None => f.name.clone(),
                };
                self.file(f, name, folder, at, gaps, random);
            }
        }
    }

    /// A document and its steps. Returns the act that makes it.
    #[allow(
        clippy::too_many_arguments,
        reason = "a document's scene, its name and its place"
    )]
    fn document(
        &mut self,
        scene: &DocumentScene,
        title: String,
        place: Place,
        start: Start,
        at: OffsetDateTime,
        mut gaps: Vec<Duration>,
        random: &mut Random,
    ) -> Option<ActRef> {
        squeeze(&mut gaps, at, self.end);
        let author = self.member_of(&scene.by, random)?;
        let mut pool: Vec<Who> = if scene.cast.is_empty() {
            (0..self.team.len()).collect()
        } else {
            self.in_groups(&scene.cast)
        };
        pool.retain(|w| *w != author);
        random.shuffle(&mut pool);
        let mut cast = std::collections::BTreeMap::from([('A', author)]);
        cast.extend(['B', 'C', 'D'].into_iter().zip(pool));
        let document = self.push(
            at,
            Act::Document(Box::new(NewDocument {
                by: author,
                place,
                title,
                start: match start {
                    Start::Text(text) => Start::Text(self.fill(&text, &cast, random)),
                    other => other,
                },
            })),
        )?;
        let mut at = at;
        let mut thread: Option<ActRef> = None;
        let mut suggestion: Option<ActRef> = None;
        for (step, gap) in scene.then.iter().zip(gaps) {
            let Ok((slot, step)) = doc_step(step) else {
                continue;
            };
            let Some(&by) = cast.get(&slot) else {
                continue;
            };
            at += gap;
            let mut fill = |text: &str| self.fill(text, &cast, random);
            let edit = match step {
                DocStep::Append(text) => DocEdit::Append(fill(text)),
                DocStep::Comment(words, text) => DocEdit::Comment {
                    words: fill(words),
                    text: fill(text),
                },
                DocStep::Reply(text) => {
                    let Some(thread) = thread else {
                        continue;
                    };
                    DocEdit::Reply {
                        thread,
                        text: fill(text),
                    }
                }
                DocStep::Insert(words, text) => DocEdit::Insert {
                    words: fill(words),
                    text: fill(text),
                },
                DocStep::Delete(words) => DocEdit::Delete { words: fill(words) },
                DocStep::Decide(accept) => {
                    let Some(suggestion) = suggestion else {
                        continue;
                    };
                    DocEdit::Decide { suggestion, accept }
                }
                DocStep::Resolve => {
                    let Some(thread) = thread else {
                        continue;
                    };
                    DocEdit::Resolve { thread }
                }
                DocStep::Version(name) => DocEdit::Version {
                    name: name.to_owned(),
                },
            };
            let Some(made) = self.push(at, Act::DocEdit { by, document, edit }) else {
                break;
            };
            match step {
                DocStep::Comment(..) => thread = Some(made),
                DocStep::Insert(..) | DocStep::Delete(_) => suggestion = Some(made),
                _ => {}
            }
        }
        Some(document)
    }

    /// A file, its later versions a few days apart, and its check-out.
    fn file(
        &mut self,
        decl: &FileDecl,
        name: String,
        folder: ActRef,
        at: OffsetDateTime,
        mut gaps: Vec<Duration>,
        random: &mut Random,
    ) {
        squeeze(&mut gaps, at, self.end);
        let mut gaps = gaps.into_iter();
        let Some(by) = self.member_of(&decl.by, random) else {
            return;
        };
        let cast = std::collections::BTreeMap::from([('A', by)]);
        let seed = random.next();
        let text = self.fill(&decl.text, &cast, random);
        let Ok(content) = Content::of(&decl.name, &text, seed) else {
            return;
        };
        let Some(file) = self.push(
            at,
            Act::Upload {
                by,
                folder,
                name,
                content,
            },
        ) else {
            return;
        };
        let mut at = at;
        for version in &decl.versions {
            at += gaps.next().unwrap_or_default();
            let seed = random.next();
            let text = self.fill(version, &cast, random);
            let Ok(content) = Content::of(&decl.name, &text, seed) else {
                return;
            };
            if self
                .push(at, Act::NewVersion { by, file, content })
                .is_none()
            {
                return;
            }
        }
        if decl.checked_out {
            self.push(
                at + gaps.next().unwrap_or_default(),
                Act::CheckOut { by, file },
            );
        }
    }
}

/// The quarter `run` begins in, such as "Q3 2026".
fn quarter(run: &[time::Date]) -> String {
    run.first().map_or_else(String::new, |d| {
        format!("Q{} {}", (u8::from(d.month()) - 1) / 3 + 1, d.year())
    })
}

/// A file's `name` with its quarter before its extension: "Pitch deck, Q3 2026.pdf".
fn in_quarter(name: &str, quarter: &str) -> String {
    match name.rsplit_once('.') {
        Some((stem, extension)) => format!("{stem}, {quarter}.{extension}"),
        None => format!("{name}, {quarter}"),
    }
}
