//! Tools, Developer: which tool the window shows. What each does is in `dev_jwt`, `dev_uuid`, `dev_hash`, `dev_time`
//! and `dev_cron`; the window is `dev_tools_host`.

/// A page of the Developer tools window.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Tab {
    #[default]
    Jwt,
    Uuid,
    Hashes,
    Time,
    Cron,
}

impl Tab {
    pub const ALL: [Tab; 5] = [Tab::Jwt, Tab::Uuid, Tab::Hashes, Tab::Time, Tab::Cron];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Jwt => "JWT decoder",
            Tab::Uuid => "UUIDs",
            Tab::Hashes => "Hashes",
            Tab::Time => "Unix time and dates",
            Tab::Cron => "Cron in words",
        }
    }

    /// The name a screenshot step gives it.
    pub fn from_key(key: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| format!("{t:?}").eq_ignore_ascii_case(key))
    }
}
