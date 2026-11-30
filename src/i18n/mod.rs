//! Formats the workbench's messages with the embedded Fluent catalogs.
//!
//! English is the default and the fallback for missing or malformed Spanish
//! messages. Keep file contents, filenames, and typed text outside the catalogs.

use std::{borrow::Cow, sync::LazyLock};

use fluent_bundle::{FluentArgs, FluentResource, FluentValue, concurrent::FluentBundle};

const ENGLISH: &str = include_str!("../../locales/en-US/main.ftl");
const SPANISH: &str = include_str!("../../locales/es-ES/main.ftl");

type Catalog = FluentBundle<FluentResource>;

static ENGLISH_CATALOG: LazyLock<Option<Catalog>> =
    LazyLock::new(|| build_catalog(Language::English, ENGLISH));
static SPANISH_CATALOG: LazyLock<Option<Catalog>> =
    LazyLock::new(|| build_catalog(Language::Spanish, SPANISH));

/// A supported interface language with a stable BCP 47 locale identifier.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Language {
    #[default]
    English,
    Spanish,
}

impl Language {
    pub(crate) const ALL: [Self; 2] = [Self::English, Self::Spanish];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::English => "en-US",
            Self::Spanish => "es-ES",
        }
    }

    pub(crate) fn text(self, id: &'static str) -> Cow<'static, str> {
        Message::new(id).render(self)
    }

    pub(crate) fn name_key(self) -> &'static str {
        match self {
            Self::English => "language-en",
            Self::Spanish => "language-es",
        }
    }

    pub(crate) fn yes_key(self) -> char {
        match self {
            Self::English => 'y',
            Self::Spanish => 's',
        }
    }
}

/// A deferred translation whose arguments survive an interface language change.
#[derive(Debug)]
pub(crate) struct Message {
    id: &'static str,
    args: FluentArgs<'static>,
}

impl Message {
    pub(crate) fn new(id: &'static str) -> Self {
        Self {
            id,
            args: FluentArgs::new(),
        }
    }

    pub(crate) fn with(
        mut self,
        key: &'static str,
        value: impl Into<FluentValue<'static>>,
    ) -> Self {
        self.args.set(key, value);
        self
    }

    pub(crate) fn error(id: &'static str, error: impl std::fmt::Display) -> Self {
        Self::new(id).with("error", error.to_string())
    }

    pub(crate) fn render(&self, language: Language) -> Cow<'static, str> {
        let english = || self.resolve(ENGLISH_CATALOG.as_ref());
        match language {
            Language::English => english(),
            Language::Spanish => self.resolve(SPANISH_CATALOG.as_ref()).or_else(english),
        }
        .unwrap_or(Cow::Borrowed(self.id))
    }

    fn resolve(&self, catalog: Option<&'static Catalog>) -> Option<Cow<'static, str>> {
        let catalog = catalog?;
        let pattern = catalog.get_message(self.id)?.value()?;
        let mut errors = Vec::new();
        let text = catalog.format_pattern(pattern, Some(&self.args), &mut errors);
        errors.is_empty().then_some(text)
    }
}

fn build_catalog(language: Language, source: &str) -> Option<Catalog> {
    let locale = language.id().parse().ok()?;
    let resource = FluentResource::try_new(source.to_owned()).ok()?;
    let mut catalog = Catalog::new_concurrent(vec![locale]);
    // Both locales are left-to-right. Do not emit invisible bidi isolation
    // markers into fixed-width terminal labels.
    catalog.set_use_isolating(false);
    catalog.add_resource(resource).ok()?;
    Some(catalog)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalogs_parse_and_define_the_same_messages() {
        let ids = |source: &'static str| -> Vec<&'static str> {
            let mut ids: Vec<_> = source
                .lines()
                .filter_map(|line| line.split_once(" = ").map(|(id, _)| id))
                .collect();
            ids.sort_unstable();
            ids
        };
        let keys = ids(ENGLISH);
        assert_eq!(keys, ids(SPANISH));
        let english = ENGLISH_CATALOG
            .as_ref()
            .expect("valid English Fluent catalog");
        let spanish = SPANISH_CATALOG
            .as_ref()
            .expect("valid Spanish Fluent catalog");
        for id in keys {
            assert!(english.get_message(id).is_some(), "{id}");
            assert!(spanish.get_message(id).is_some(), "{id}");
        }
        let status = Message::new("status-position")
            .with("row", 3)
            .with("column", 7);
        assert_eq!(status.render(Language::English), "Ln 3, Col 7  |  UTF-8");
        assert_eq!(status.render(Language::Spanish), "Lín. 3, col. 7  |  UTF-8");
    }
}
