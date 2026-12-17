//! Interface translations: the Fluent catalogs under `i18n/`, compiled in.
//!
//! Call sites use [`tr`], one generated function per message, so an unknown
//! id or a missing argument does not compile, and `build.rs` refuses catalogs
//! that disagree between languages. What is left to run time is choosing a
//! language and formatting.
//!
//! The current language belongs to the UI thread. eframe runs `logic` and
//! `ui` there, and every viewport is immediate, so that is the only thread that
//! draws. Workers and controllers hand the UI data, never text in a language:
//! a string formatted elsewhere would be in English and would not follow a
//! change of language. Keeping the setting per thread also lets each test pick
//! its own language without racing the others.

use std::cell::Cell;
use std::rc::Rc;

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use serde::{Deserialize, Deserializer, Serialize, Serializer};

include!(concat!(env!("OUT_DIR"), "/i18n_catalogs.rs"));

/// One function per message in `i18n/en`, each documented with its English.
#[allow(
    dead_code,
    reason = "some pages, and so their messages, exist only on one platform"
)]
#[allow(
    clippy::doc_markdown,
    reason = "the generated documentation is the English interface text"
)]
pub mod tr {
    use super::{FluentArgs, FluentValue};

    include!(concat!(env!("OUT_DIR"), "/i18n_messages.rs"));
}

/// An interface language with a catalog under `i18n/`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    English,
    SimplifiedChinese,
}

impl Language {
    /// In `CATALOGS` order: the reference first, then by directory name.
    pub const ALL: [Self; 2] = [Self::English, Self::SimplifiedChinese];

    /// The catalog directory, a BCP 47 tag.
    pub const fn tag(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::SimplifiedChinese => "zh-CN",
        }
    }

    /// Each language is listed in its own words, so whoever cannot read the
    /// current one can still find theirs.
    pub const fn native_name(self) -> &'static str {
        match self {
            Self::English => "English",
            Self::SimplifiedChinese => "简体中文",
        }
    }

    const fn index(self) -> usize {
        match self {
            Self::English => 0,
            Self::SimplifiedChinese => 1,
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|language| language.tag() == tag)
    }

    /// The first of the given locales, in order, that the interface speaks.
    ///
    /// Only the primary language subtag is compared: every `zh` locale reads
    /// Simplified Chinese, the one Chinese catalog, rather than English.
    pub fn negotiate<'a>(locales: impl IntoIterator<Item = &'a str>) -> Self {
        locales
            .into_iter()
            .find_map(|locale| {
                let primary = locale
                    .split(['-', '_', '.', '@'])
                    .next()
                    .unwrap_or_default()
                    .to_ascii_lowercase();
                match primary.as_str() {
                    "en" => Some(Self::English),
                    "zh" => Some(Self::SimplifiedChinese),
                    _ => None,
                }
            })
            .unwrap_or(Self::English)
    }

    /// The system's choice. Tests read English whatever the machine's
    /// locale, so a developer's language cannot change what they assert;
    /// [`Self::negotiate`] is what they test instead.
    pub fn system() -> Self {
        if cfg!(test) {
            return Self::English;
        }
        let locales: Vec<String> = sys_locale::get_locales().collect();
        Self::negotiate(locales.iter().map(String::as_str))
    }
}

/// What the user chose. Saved as `"system"` or a catalog tag.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LanguagePreference {
    #[default]
    System,
    Fixed(Language),
}

impl LanguagePreference {
    pub fn resolve(self) -> Language {
        match self {
            Self::System => Language::system(),
            Self::Fixed(language) => language,
        }
    }
}

impl Serialize for LanguagePreference {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::System => "system",
            Self::Fixed(language) => language.tag(),
        })
    }
}

/// Never fails: a language this build has no catalog for, perhaps saved by a
/// newer one, follows the system rather than making the whole preferences
/// document unreadable.
impl<'de> Deserialize<'de> for LanguagePreference {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved {
            Tag(String),
            Other(serde::de::IgnoredAny),
        }
        Ok(match Saved::deserialize(deserializer)? {
            Saved::Tag(tag) => Language::from_tag(&tag).map_or(Self::System, Self::Fixed),
            Saved::Other(_) => Self::System,
        })
    }
}

const _: () = assert!(CATALOGS.len() == Language::ALL.len());

/// Text that is formatted when it is drawn rather than when it is set.
///
/// A status line or a library message is written by an event and then shown
/// for as long as nothing replaces it. Holding the formatting instead of its
/// result lets a change of language reach that line without the event
/// happening again. Text that arrived already formatted, such as an error from
/// a worker, converts from `String` or `&str` and is shown as it is.
#[derive(Clone)]
pub struct Text(Rc<dyn Fn() -> String>);

impl Text {
    /// The text in this thread's current language.
    pub fn get(&self) -> String {
        (self.0)()
    }
}

impl std::fmt::Display for Text {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.get())
    }
}

impl std::fmt::Debug for Text {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        std::fmt::Debug::fmt(&self.get(), formatter)
    }
}

/// `Fn` is a fundamental trait, so this does not overlap the two impls below.
impl<F: Fn() -> String + 'static> From<F> for Text {
    fn from(format: F) -> Self {
        Self(Rc::new(format))
    }
}

impl From<String> for Text {
    fn from(text: String) -> Self {
        Self(Rc::new(move || text.clone()))
    }
}

impl From<&str> for Text {
    fn from(text: &str) -> Self {
        text.to_owned().into()
    }
}

thread_local! {
    static CURRENT: Cell<Language> = const { Cell::new(Language::English) };
    static BUNDLES: Vec<FluentBundle<FluentResource>> = bundles();
}

/// The language this thread formats in. English until [`set_language`].
pub fn language() -> Language {
    CURRENT.get()
}

pub fn set_language(language: Language) {
    CURRENT.set(language);
}

fn bundles() -> Vec<FluentBundle<FluentResource>> {
    CATALOGS
        .iter()
        .map(|(tag, files)| {
            let locale = tag
                .parse()
                .expect("build.rs names catalogs by language tag");
            let mut bundle = FluentBundle::new(vec![locale]);
            // Unicode isolation marks around each argument are for mixing
            // scripts of different direction. Neither language needs them,
            // and egui would draw them as boxes.
            bundle.set_use_isolating(false);
            for (_, source) in *files {
                let resource = FluentResource::try_new((*source).to_owned())
                    .unwrap_or_else(|_| unreachable!("build.rs parsed every catalog"));
                bundle
                    .add_resource(resource)
                    .unwrap_or_else(|_| unreachable!("build.rs rejects duplicate ids"));
            }
            bundle
        })
        .collect()
}

/// Formats in the current language. Should that fail, which the build-time
/// checks leave only to a value the pattern cannot use, the English is shown,
/// and failing that the id: a label is never left empty.
fn format(id: &str, attribute: Option<&str>, args: Option<&FluentArgs>) -> String {
    BUNDLES.with(|bundles| {
        [language(), Language::English]
            .into_iter()
            .find_map(|language| try_format(&bundles[language.index()], id, attribute, args))
            .unwrap_or_else(|| id.to_owned())
    })
}

fn try_format(
    bundle: &FluentBundle<FluentResource>,
    id: &str,
    attribute: Option<&str>,
    args: Option<&FluentArgs>,
) -> Option<String> {
    let message = bundle.get_message(id)?;
    let pattern = match attribute {
        Some(attribute) => message.get_attribute(attribute)?.value(),
        None => message.value()?,
    };
    let mut errors = Vec::new();
    let text = bundle.format_pattern(pattern, args, &mut errors);
    errors.is_empty().then(|| text.into_owned())
}

/// Runs `body` with this thread's language set to `language`, then restores it.
///
/// Besides tests, this is how text that outlives the session is written: a
/// message stored in the library is read back after the language may have
/// changed, so it is stored in English like every other worker's text.
pub fn with_language<R>(language: Language, body: impl FnOnce() -> R) -> R {
    let previous = self::language();
    set_language(language);
    let result = body();
    set_language(previous);
    result
}

#[cfg(test)]
mod tests;
