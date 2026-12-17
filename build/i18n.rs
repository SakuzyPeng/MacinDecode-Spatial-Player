//! Checks the Fluent catalogs under `i18n/` and generates their Rust surface.
//!
//! `i18n/en` is the reference. Every other language directory must hold the
//! same files, and together the same messages and attributes, each with the
//! same variables. Anything else fails the build rather than falling back to
//! English at run time, so a string lands in every language in one change.
//!
//! Two files come out in `OUT_DIR`:
//!
//! - `i18n_catalogs.rs`: `CATALOGS`, every language's sources (reference
//!   first), and `MESSAGES`, every pattern with its variables, for the tests.
//! - `i18n_messages.rs`: one function per message and per attribute, named
//!   after the id (`engine-switch-to` → `engine_switch_to`, attribute `hint`
//!   of `fade` → `fade_hint`), taking exactly that pattern's variables. A
//!   wrong id or a missing argument is therefore a compile error.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use fluent_syntax::ast;

pub const REFERENCE: &str = "en";

/// Keywords that cannot name a generated function or parameter.
const KEYWORDS: &[&str] = &[
    "abstract", "as", "async", "await", "become", "box", "break", "const", "continue", "crate",
    "do", "dyn", "else", "enum", "extern", "false", "final", "fn", "for", "gen", "if", "impl",
    "in", "let", "loop", "macro", "match", "mod", "move", "mut", "override", "priv", "pub", "ref",
    "return", "self", "static", "struct", "super", "trait", "true", "try", "type", "typeof",
    "unsafe", "unsized", "use", "virtual", "where", "while", "yield",
];

/// One translatable pattern: a message's value or one of its attributes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct PatternKey {
    message: String,
    attribute: Option<String>,
}

#[derive(Debug)]
struct Pattern {
    file: String,
    variables: BTreeSet<String>,
    /// The text with placeables kept as `{ ... }`, for the generated docs.
    preview: String,
}

#[derive(Debug, Default)]
struct Language {
    tag: String,
    files: Vec<(String, PathBuf)>,
    patterns: BTreeMap<PatternKey, Pattern>,
}

pub fn generate(root: &Path, out: &Path) -> Result<(), String> {
    let directory = root.join("i18n");
    println!("cargo:rerun-if-changed={}", directory.display());
    let mut tags: Vec<String> = fs::read_dir(&directory)
        .map_err(|e| format!("{}: {e}", directory.display()))?
        .map(|entry| {
            let entry = entry.map_err(|e| e.to_string())?;
            let tag = entry.file_name().to_string_lossy().into_owned();
            Ok(entry.path().is_dir().then_some(tag))
        })
        .filter_map(Result::transpose)
        .collect::<Result<_, String>>()?;
    tags.sort_by_key(|tag| (tag != REFERENCE, tag.clone()));
    if tags.first().map(String::as_str) != Some(REFERENCE) {
        return Err(format!(
            "{} has no {REFERENCE} directory",
            directory.display()
        ));
    }
    let languages = tags
        .iter()
        .map(|tag| load(&directory.join(tag), tag))
        .collect::<Result<Vec<_>, _>>()?;
    let (reference, translations) = languages.split_first().expect("the reference exists");
    for language in translations {
        compare(reference, language)?;
    }
    fs::write(out.join("i18n_catalogs.rs"), catalogs(&languages))
        .map_err(|e| format!("cannot write the catalogs: {e}"))?;
    fs::write(out.join("i18n_messages.rs"), functions(reference)?)
        .map_err(|e| format!("cannot write the messages: {e}"))?;
    Ok(())
}

fn load(directory: &Path, tag: &str) -> Result<Language, String> {
    let mut files: Vec<(String, PathBuf)> = fs::read_dir(directory)
        .map_err(|e| format!("{}: {e}", directory.display()))?
        .map(|entry| {
            let path = entry.map_err(|e| e.to_string())?.path();
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            Ok(path
                .extension()
                .is_some_and(|extension| extension == "ftl")
                .then_some((name, path)))
        })
        .filter_map(Result::transpose)
        .collect::<Result<_, String>>()?;
    files.sort();
    let mut language = Language {
        tag: tag.to_owned(),
        files,
        ..Language::default()
    };
    let mut messages = BTreeMap::new();
    let mut terms = BTreeMap::new();
    let mut sources = Vec::new();
    for (name, path) in &language.files {
        let source = fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        sources.push((format!("{tag}/{name}"), source));
    }
    let resources = sources
        .iter()
        .map(|(file, source)| parse(file, source).map(|resource| (file, resource)))
        .collect::<Result<Vec<_>, _>>()?;
    for (file, resource) in &resources {
        for entry in &resource.body {
            let (table, id) = match entry {
                ast::Entry::Message(message) => (&mut messages, message.id.name),
                ast::Entry::Term(term) => (&mut terms, term.id.name),
                _ => continue,
            };
            if let Some(previous) = table.insert(id, (*file).clone()) {
                return Err(format!(
                    "i18n/{file}: {id} is already defined in i18n/{previous}"
                ));
            }
        }
    }
    let entries: BTreeMap<&str, &ast::Entry<&str>> = resources
        .iter()
        .flat_map(|(_, resource)| &resource.body)
        .filter_map(|entry| match entry {
            ast::Entry::Message(message) => Some((message.id.name, entry)),
            ast::Entry::Term(term) => Some((term.id.name, entry)),
            _ => None,
        })
        .collect();
    let lookup = Lookup {
        tag,
        entries: &entries,
        terms: &terms,
        messages: &messages,
    };
    for (file, resource) in &resources {
        for entry in &resource.body {
            let ast::Entry::Message(message) = entry else {
                continue;
            };
            let patterns = message.value.iter().map(|value| (None, value)).chain(
                message
                    .attributes
                    .iter()
                    .map(|attribute| (Some(attribute.id.name.to_owned()), &attribute.value)),
            );
            for (attribute, value) in patterns {
                let mut variables = BTreeSet::new();
                lookup.pattern(value, &mut variables, &mut vec![message.id.name])?;
                language.patterns.insert(
                    PatternKey {
                        message: message.id.name.to_owned(),
                        attribute,
                    },
                    Pattern {
                        file: (*file).clone(),
                        variables,
                        preview: preview(value),
                    },
                );
            }
        }
    }
    Ok(language)
}

fn parse<'s>(file: &str, source: &'s str) -> Result<ast::Resource<&'s str>, String> {
    fluent_syntax::parser::parse(source).map_err(|(_, errors)| {
        let mut message = String::new();
        for error in errors {
            let (line, column) = position(source, error.pos.start);
            let _ = writeln!(message, "i18n/{file}:{line}:{column}: {}", error.kind);
        }
        message
    })
}

/// Resolves references inside one language while collecting variables.
struct Lookup<'a> {
    tag: &'a str,
    entries: &'a BTreeMap<&'a str, &'a ast::Entry<&'a str>>,
    terms: &'a BTreeMap<&'a str, String>,
    messages: &'a BTreeMap<&'a str, String>,
}

impl<'a> Lookup<'a> {
    /// A message's variables include those of the messages it references,
    /// since they read the same arguments. A term's do not: inside a term a
    /// variable names one of the term's own call arguments.
    fn pattern(
        &self,
        pattern: &ast::Pattern<&'a str>,
        variables: &mut BTreeSet<String>,
        stack: &mut Vec<&'a str>,
    ) -> Result<(), String> {
        for element in &pattern.elements {
            if let ast::PatternElement::Placeable { expression } = element {
                self.expression(expression, variables, stack)?;
            }
        }
        Ok(())
    }

    fn expression(
        &self,
        expression: &ast::Expression<&'a str>,
        variables: &mut BTreeSet<String>,
        stack: &mut Vec<&'a str>,
    ) -> Result<(), String> {
        match expression {
            ast::Expression::Select { selector, variants } => {
                self.inline(selector, variables, stack)?;
                for variant in variants {
                    self.pattern(&variant.value, variables, stack)?;
                }
                Ok(())
            }
            ast::Expression::Inline(inline) => self.inline(inline, variables, stack),
        }
    }

    fn inline(
        &self,
        inline: &ast::InlineExpression<&'a str>,
        variables: &mut BTreeSet<String>,
        stack: &mut Vec<&'a str>,
    ) -> Result<(), String> {
        let tag = self.tag;
        match inline {
            ast::InlineExpression::VariableReference { id } => {
                variables.insert(id.name.to_owned());
            }
            ast::InlineExpression::FunctionReference { arguments, .. } => {
                for argument in arguments
                    .positional
                    .iter()
                    .chain(arguments.named.iter().map(|named| &named.value))
                {
                    self.inline(argument, variables, stack)?;
                }
            }
            ast::InlineExpression::TermReference { id, arguments, .. } => {
                if !self.terms.contains_key(id.name) {
                    return Err(format!(
                        "{tag}: {} refers to the undefined term -{}",
                        stack[0], id.name
                    ));
                }
                if let Some(arguments) = arguments {
                    for argument in arguments
                        .positional
                        .iter()
                        .chain(arguments.named.iter().map(|named| &named.value))
                    {
                        self.inline(argument, variables, stack)?;
                    }
                }
            }
            ast::InlineExpression::MessageReference { id, attribute } => {
                if !self.messages.contains_key(id.name) {
                    return Err(format!(
                        "{tag}: {} refers to the undefined message {}",
                        stack[0], id.name
                    ));
                }
                if stack.contains(&id.name) {
                    return Err(format!(
                        "{tag}: {} refers to itself through {}",
                        stack[0], id.name
                    ));
                }
                let Some(ast::Entry::Message(message)) = self.entries.get(id.name) else {
                    unreachable!("every message id has an entry");
                };
                let pattern = match attribute {
                    Some(attribute) => message
                        .attributes
                        .iter()
                        .find(|candidate| candidate.id.name == attribute.name)
                        .map(|attribute| &attribute.value)
                        .ok_or_else(|| {
                            format!(
                                "{tag}: {} refers to the undefined attribute {}.{}",
                                stack[0], id.name, attribute.name
                            )
                        })?,
                    None => message.value.as_ref().ok_or_else(|| {
                        format!(
                            "{tag}: {} refers to {}, which has no value",
                            stack[0], id.name
                        )
                    })?,
                };
                stack.push(id.name);
                self.pattern(pattern, variables, stack)?;
                stack.pop();
            }
            ast::InlineExpression::Placeable { expression } => {
                self.expression(expression, variables, stack)?;
            }
            ast::InlineExpression::StringLiteral { .. }
            | ast::InlineExpression::NumberLiteral { .. } => {}
        }
        Ok(())
    }
}

fn compare(reference: &Language, language: &Language) -> Result<(), String> {
    let tag = &language.tag;
    let names = |language: &Language| -> BTreeSet<String> {
        language
            .files
            .iter()
            .map(|(name, _)| name.clone())
            .collect()
    };
    let (expected, found) = (names(reference), names(language));
    if expected != found {
        return Err(format!(
            "i18n/{tag} must hold the same files as i18n/{REFERENCE}: missing {:?}, extra {:?}",
            expected.difference(&found).collect::<Vec<_>>(),
            found.difference(&expected).collect::<Vec<_>>(),
        ));
    }
    let mut problems = Vec::new();
    for (key, pattern) in &reference.patterns {
        match language.patterns.get(key) {
            None => problems.push(format!(
                "i18n/{tag}: {} is missing (i18n/{} has it)",
                describe(key),
                pattern.file
            )),
            Some(translation) => {
                if translation.file.split_once('/').map(|(_, name)| name)
                    != pattern.file.split_once('/').map(|(_, name)| name)
                {
                    problems.push(format!(
                        "i18n/{}: {} belongs in the file matching i18n/{}",
                        translation.file,
                        describe(key),
                        pattern.file
                    ));
                }
                if translation.variables != pattern.variables {
                    problems.push(format!(
                        "i18n/{}: {} uses {:?}, but i18n/{} uses {:?}",
                        translation.file,
                        describe(key),
                        translation.variables,
                        pattern.file,
                        pattern.variables
                    ));
                }
            }
        }
    }
    for (key, translation) in &language.patterns {
        if !reference.patterns.contains_key(key) {
            problems.push(format!(
                "i18n/{}: {} is not in i18n/{REFERENCE}",
                translation.file,
                describe(key)
            ));
        }
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(problems.join("\n"))
    }
}

fn describe(key: &PatternKey) -> String {
    match &key.attribute {
        Some(attribute) => format!("{}.{attribute}", key.message),
        None => key.message.clone(),
    }
}

fn catalogs(languages: &[Language]) -> String {
    let mut out = String::from("// @generated by build.rs from i18n/*/*.ftl\n\n");
    out.push_str("/// Every language's sources, the reference language first.\n");
    out.push_str("pub(super) const CATALOGS: &[(&str, &[(&str, &str)])] = &[\n");
    for language in languages {
        let _ = writeln!(out, "    ({:?}, &[", language.tag);
        for (name, path) in &language.files {
            let _ = writeln!(
                out,
                "        ({name:?}, include_str!({:?})),",
                path.display().to_string()
            );
        }
        out.push_str("    ]),\n");
    }
    out.push_str("];\n\n");
    out.push_str("/// Every pattern as (message, attribute, variables).\n");
    out.push_str("#[cfg(test)]\n");
    out.push_str("pub(super) const MESSAGES: &[(&str, Option<&str>, &[&str])] = &[\n");
    for (key, pattern) in &languages[0].patterns {
        let _ = writeln!(
            out,
            "    ({:?}, {:?}, &{:?}),",
            key.message,
            key.attribute,
            pattern.variables.iter().collect::<Vec<_>>()
        );
    }
    out.push_str("];\n");
    out
}

fn functions(reference: &Language) -> Result<String, String> {
    let mut out = String::from("// @generated by build.rs from i18n/en/*.ftl\n");
    let mut seen = BTreeMap::new();
    for (key, pattern) in &reference.patterns {
        let name = match &key.attribute {
            Some(attribute) => format!("{}_{}", identifier(&key.message)?, identifier(attribute)?),
            None => identifier(&key.message)?,
        };
        if let Some(previous) = seen.insert(name.clone(), describe(key)) {
            return Err(format!(
                "i18n/{}: {} and {previous} would both generate tr::{name}",
                pattern.file,
                describe(key)
            ));
        }
        let parameters = pattern
            .variables
            .iter()
            .map(|variable| {
                Ok(format!(
                    "{}: impl Into<FluentValue<'a>>",
                    identifier(variable)?
                ))
            })
            .collect::<Result<Vec<_>, String>>()?;
        let attribute = format!("{:?}", key.attribute);
        let _ = writeln!(out);
        for line in pattern.preview.lines() {
            let _ = writeln!(out, "#[doc = {:?}]", format!(" {line}"));
        }
        let _ = writeln!(out, "#[doc = {:?}]", format!("\n `i18n/{}`", pattern.file));
        out.push_str("#[must_use]\n");
        if parameters.is_empty() {
            let _ = writeln!(out, "pub fn {name}() -> String {{");
            let _ = writeln!(
                out,
                "    super::format({:?}, {attribute}, None)",
                key.message
            );
        } else {
            let _ = writeln!(
                out,
                "pub fn {name}<'a>({}) -> String {{",
                parameters.join(", ")
            );
            out.push_str("    let mut args = FluentArgs::new();\n");
            for variable in &pattern.variables {
                let _ = writeln!(
                    out,
                    "    args.set({variable:?}, {});",
                    identifier(variable)?
                );
            }
            let _ = writeln!(
                out,
                "    super::format({:?}, {attribute}, Some(&args))",
                key.message
            );
        }
        out.push_str("}\n");
    }
    Ok(out)
}

fn identifier(fluent: &str) -> Result<String, String> {
    let name = fluent.replace('-', "_");
    if KEYWORDS.contains(&name.as_str()) {
        return Err(format!("{fluent} would generate the Rust keyword {name}"));
    }
    Ok(name)
}

/// The pattern's source text, which the generated function carries as its
/// documentation so a call site shows the English it draws.
fn preview(pattern: &ast::Pattern<&str>) -> String {
    let mut text = String::new();
    for element in &pattern.elements {
        match element {
            ast::PatternElement::TextElement { value } => text.push_str(value),
            ast::PatternElement::Placeable { expression } => {
                let _ = write!(text, "{{ {} }}", expression_preview(expression));
            }
        }
    }
    text
}

fn expression_preview(expression: &ast::Expression<&str>) -> String {
    match expression {
        ast::Expression::Inline(inline) => inline_preview(inline),
        ast::Expression::Select { selector, .. } => format!("{} -> …", inline_preview(selector)),
    }
}

fn inline_preview(inline: &ast::InlineExpression<&str>) -> String {
    match inline {
        ast::InlineExpression::VariableReference { id } => format!("${}", id.name),
        ast::InlineExpression::TermReference { id, .. } => format!("-{}", id.name),
        ast::InlineExpression::MessageReference { id, .. } => id.name.to_owned(),
        ast::InlineExpression::FunctionReference { id, .. } => format!("{}(…)", id.name),
        ast::InlineExpression::StringLiteral { value } => format!("{value:?}"),
        ast::InlineExpression::NumberLiteral { value } => (*value).to_owned(),
        ast::InlineExpression::Placeable { expression } => expression_preview(expression),
    }
}

fn position(source: &str, offset: usize) -> (usize, usize) {
    let before = &source[..offset.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let column = before
        .rfind('\n')
        .map_or(before.len(), |newline| before.len() - newline - 1)
        + 1;
    (line, column)
}
