#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DubStudio {
    AniLibria,
    AniDub,
    AniMedia,
    Shachiburi,
}

pub const DEFAULT_DUB_STUDIOS: &[DubStudio] = &[
    DubStudio::AniLibria,
    DubStudio::AniDub,
    DubStudio::AniMedia,
    DubStudio::Shachiburi,
];

impl DubStudio {
    pub fn name(self) -> &'static str {
        self.keywords()[0]
    }

    pub fn keywords(self) -> &'static [&'static str] {
        match self {
            Self::AniLibria => &["AniLibria"],
            Self::AniDub => &["AniDUB"],
            Self::AniMedia => &["AniMedia", "Анимедиа"],
            Self::Shachiburi => &["Shachiburi", "Шачибури"],
        }
    }

    pub fn from_release_tag(tag: &str) -> Option<Self> {
        let tag = tag.to_lowercase();
        DEFAULT_DUB_STUDIOS
            .iter()
            .copied()
            .find(|studio| studio.matches(&tag))
    }

    fn matches(self, lowercase_title: &str) -> bool {
        self.keywords()
            .iter()
            .any(|keyword| contains_keyword(lowercase_title, &keyword.to_lowercase()))
    }
}

/// Search phrases for the Torznab `q` parameter, with one request per studio alias.
pub fn torznab_search_queries(episode_number: u32, studio: Option<&str>) -> Vec<String> {
    let keywords = match studio {
        Some(name) => match DubStudio::from_release_tag(name) {
            Some(studio) => studio.keywords().to_vec(),
            None => vec![name.trim()],
        },
        None => DEFAULT_DUB_STUDIOS
            .iter()
            .flat_map(|studio| studio.keywords().iter().copied())
            .collect(),
    };
    keywords
        .into_iter()
        .map(|keyword| format!("One Piece {episode_number:03} {keyword}"))
        .collect()
}

/// Checks the studio keyword in a Torznab result title.
pub fn torznab_title_matches(title: &str, studio: Option<&str>) -> bool {
    let title = title.to_lowercase();
    match studio {
        Some(name) => match DubStudio::from_release_tag(name) {
            Some(studio) => studio.matches(&title),
            None => {
                let keyword = name.trim().to_lowercase();
                !keyword.is_empty() && contains_keyword(&title, &keyword)
            }
        },
        None => DEFAULT_DUB_STUDIOS
            .iter()
            .any(|studio| studio.matches(&title)),
    }
}

pub(crate) fn studio_matches(release: &str, requested: &str) -> bool {
    let release = release.trim().to_lowercase();
    let requested = requested.trim().to_lowercase();
    release == requested
        || DubStudio::from_release_tag(&requested).is_some_and(|studio| studio.matches(&release))
}

fn contains_keyword(title: &str, keyword: &str) -> bool {
    title.match_indices(keyword).any(|(start, matched)| {
        let end = start + matched.len();
        !title[..start].ends_with(char::is_alphanumeric)
            && !title[end..].starts_with(char::is_alphanumeric)
    })
}
