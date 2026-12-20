//! Typed names of `options.check` (assert) and `options.kind` (waitFor).
use serde::{Deserialize, Serialize};

macro_rules! named_enum {
    ($(#[$m:meta])* $t:ident { $($v:ident => $n:literal),+ $(,)? }) => {
        $(#[$m])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        #[serde(rename_all = "camelCase")]
        #[cfg_attr(feature = "ts", derive(ts_rs::TS), ts(export))]
        pub enum $t { $($v),+ }
        impl $t {
            pub const ALL: [Self; [$(Self::$v),+].len()] = [$(Self::$v),+];
            pub fn name(self) -> &'static str { match self { $(Self::$v => $n),+ } }
            pub fn from_name(s: &str) -> Option<Self> { Self::ALL.into_iter().find(|x| x.name() == s) }
        }
    };
}

named_enum!(AssertCheck {
    Exists => "exists", NotExists => "notExists", Visible => "visible", Hidden => "hidden",
    Enabled => "enabled", Disabled => "disabled", TextEquals => "textEquals",
    TextContains => "textContains", ValueEquals => "valueEquals",
    AttributeEquals => "attributeEquals", Checked => "checked", Count => "count",
    UrlEquals => "urlEquals", UrlMatches => "urlMatches", TitleEquals => "titleEquals",
    TitleContains => "titleContains", NoConsoleErrors => "noConsoleErrors",
    ScreenshotMatches => "screenshotMatches",
});

named_enum!(WaitKind {
    Element => "element", Url => "url", NetworkIdle => "networkIdle", Time => "time",
});

impl AssertCheck {
    /// Element checks act on a target; page checks do not.
    pub fn needs_target(self) -> bool {
        !matches!(
            self,
            Self::UrlEquals
                | Self::UrlMatches
                | Self::TitleEquals
                | Self::TitleContains
                | Self::NoConsoleErrors
                | Self::ScreenshotMatches
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_round_trip() {
        assert_eq!(AssertCheck::ALL.len(), 18);
        for c in AssertCheck::ALL {
            assert_eq!(AssertCheck::from_name(c.name()), Some(c));
            assert_eq!(serde_json::to_value(c).unwrap(), c.name());
        }
        assert_eq!(WaitKind::ALL.len(), 4);
        for k in WaitKind::ALL {
            assert_eq!(WaitKind::from_name(k.name()), Some(k));
            assert_eq!(serde_json::to_value(k).unwrap(), k.name());
        }
        assert_eq!(AssertCheck::from_name("nope"), None);
    }

    #[test]
    fn page_checks_need_no_target() {
        assert!(AssertCheck::TextEquals.needs_target());
        assert!(!AssertCheck::UrlEquals.needs_target());
        assert!(!AssertCheck::NoConsoleErrors.needs_target());
    }
}
