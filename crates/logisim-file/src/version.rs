use std::cmp::Ordering;
use std::fmt;

/// Parsed Logisim version identifier matching `com.cburch.logisim.LogisimVersion`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogisimVersion {
    pub major: u32,
    pub minor: u32,
    pub release: u32,
    pub revision: u32,
    pub variant: String,
}

impl LogisimVersion {
    pub const CURRENT_STR: &'static str = "5.2.0-dev";

    pub fn new(major: u32, minor: u32, release: u32, variant: impl Into<String>) -> Self {
        Self {
            major,
            minor,
            release,
            revision: 0,
            variant: variant.into(),
        }
    }

    pub fn parse(raw: &str) -> Self {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Self::new(0, 0, 0, "");
        }
        let (core, variant) = if let Some((l, r)) = trimmed.split_once('-') {
            (l.trim(), r.trim().to_string())
        } else {
            let mut end = 0usize;
            for (i, ch) in trimmed.char_indices() {
                if ch.is_ascii_digit() || ch == '.' {
                    end = i + ch.len_utf8();
                } else {
                    break;
                }
            }
            (&trimmed[..end], trimmed[end..].trim().to_string())
        };
        let parts: Vec<u32> = core
            .split('.')
            .filter(|p| !p.is_empty())
            .filter_map(|p| p.parse::<u32>().ok())
            .collect();
        Self {
            major: parts.first().copied().unwrap_or(0),
            minor: parts.get(1).copied().unwrap_or(0),
            release: parts.get(2).copied().unwrap_or(0),
            revision: parts.get(3).copied().unwrap_or(0),
            variant,
        }
    }

    pub fn is_holy_cross(&self, raw: &str) -> bool {
        raw.trim().ends_with("-HC") || self.variant.eq_ignore_ascii_case("HC")
    }

    pub fn is_final(&self) -> bool {
        self.variant.is_empty()
    }
}

impl Ord for LogisimVersion {
    fn cmp(&self, other: &Self) -> Ordering {
        self.major
            .cmp(&other.major)
            .then_with(|| self.minor.cmp(&other.minor))
            .then_with(|| self.release.cmp(&other.release))
            .then_with(|| self.revision.cmp(&other.revision))
            .then_with(|| {
                // Final release (empty variant) sorts AFTER pre-release variants ("dev", "rc", etc.)
                match (self.variant.is_empty(), other.variant.is_empty()) {
                    (true, true) => Ordering::Equal,
                    (true, false) => Ordering::Greater,
                    (false, true) => Ordering::Less,
                    (false, false) => self.variant.cmp(&other.variant),
                }
            })
    }
}

impl PartialOrd for LogisimVersion {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl fmt::Display for LogisimVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.release)?;
        if self.revision != 0 {
            write!(f, ".{}", self.revision)?;
        }
        if !self.variant.is_empty() {
            write!(f, "-{}", self.variant)?;
        }
        Ok(())
    }
}
