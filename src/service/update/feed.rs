//! The release sources and tag namespaces trusted by the updater.

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Feed {
    Upstream,
    Nex,
}

impl Feed {
    pub(super) const ACTIVE: Self = if cfg!(all(feature = "nex", windows, target_arch = "x86_64")) {
        Self::Nex
    } else {
        Self::Upstream
    };

    pub(super) fn repository(self) -> &'static str {
        match self {
            Self::Upstream => "degenview/degenview",
            Self::Nex => "Nexiiv74/degenview",
        }
    }

    pub(super) fn api(self) -> String {
        format!("https://api.github.com/repos/{}", self.repository())
    }

    pub(super) fn releases_page(self) -> String {
        format!("https://github.com/{}/releases", self.repository())
    }

    pub(super) fn tag_version(self, tag: &str) -> Option<&str> {
        match self {
            Self::Upstream => Some(tag),
            Self::Nex => tag.strip_prefix("nex-v").filter(|version| {
                version.starts_with(|c: char| c.is_ascii_digit())
                    && version
                        .bytes()
                        .all(|b| b.is_ascii_digit() || b".-rc".contains(&b))
            }),
        }
    }
}

pub const NEX_UPDATES: bool = matches!(Feed::ACTIVE, Feed::Nex);
