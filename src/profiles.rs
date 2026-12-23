//! Profiles: which menus, ribbon tabs and groups, File, New as groups and start page sections show, in sets chosen
//! for retro coders, modern coders and writers (or all of them, or the person's own mix).
//!
//! Hiding only decides what is drawn. Every command is still there for the command box and the keys. The table below
//! says, once, who each thing is for; a test checks that every menu, sub-menu, ribbon tab and group, New as group and
//! start page section is in it, so a new one can't be forgotten.
//!
//! No egui here: the window's side is `app/profile_host.rs`.

use std::collections::BTreeSet;

/// One of the sets, or the person's own.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Profile {
    /// Everything, as before profiles: the default.
    #[default]
    All,
    Retro,
    Modern,
    Writer,
    /// Chosen one by one (Settings, Appearance, Profile, Customise).
    Custom,
}

impl Profile {
    pub const EVERY: [Self; 5] = [Self::All, Self::Retro, Self::Modern, Self::Writer, Self::Custom];
    /// The ones a project can name.
    pub const FOR_PROJECTS: [Self; 4] = [Self::All, Self::Retro, Self::Modern, Self::Writer];

    pub fn id(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::Retro => "retro",
            Self::Modern => "modern",
            Self::Writer => "writer",
            Self::Custom => "custom",
        }
    }

    pub fn from_id(id: &str) -> Option<Self> {
        Self::EVERY.into_iter().find(|p| p.id() == id.trim())
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Retro => "Retro",
            Self::Modern => "Modern",
            Self::Writer => "Writer",
            Self::Custom => "Custom",
        }
    }

    /// A sentence about it, for the welcome and Settings.
    pub fn about(self) -> &'static str {
        match self {
            Self::All => "Everything Limoniter has, in every menu. The way it has always been.",
            Self::Retro => "Older computers: the Retro menu, the machines' New as lists, assemblers, disks and Paint's retro modes. Without the web, data and AI tools.",
            Self::Modern => "Today's code: Code, Git, the web and data tools, notebooks, databases and the AI agents. Without the machines of the past.",
            Self::Writer => "Prose, screenplays, songs and manuscripts: Words, Readability, the Name maker and distraction-free writing. Without the code and retro tools.",
            Self::Custom => "Your own choice of menus, ribbon groups, New as lists and start page sections.",
        }
    }

    /// What it shows, in a few words, under its sentence.
    pub fn shows(self) -> &'static str {
        match self {
            Self::All => "File, Edit, Search, View, Format, Code, Retro, Tools, Window, Help",
            Self::Retro => "File, Edit, Search, View, Format, Code, Retro, Tools, Window, Help; New as the machines",
            Self::Modern => "File, Edit, Search, View, Format, Code, Tools, Window, Help; New as languages, web and data",
            Self::Writer => "File, Edit, Search, View, Format, Tools, Window, Help; New as Markdown, screenplays, songs and manuscripts",
            Self::Custom => "What you tick",
        }
    }

    /// The bit this profile has in the table, or none for All and Custom.
    fn bit(self) -> u8 {
        match self {
            Self::Retro => R,
            Self::Modern => M,
            Self::Writer => W,
            Self::All | Self::Custom => 0,
        }
    }
}

/// The kinds of thing a profile shows or hides.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
    /// A top-level menu.
    Menu,
    /// A sub-menu of Code, Retro or Tools, as "Menu/Sub-menu", or one inside that, as "Menu/Sub-menu/Inner".
    SubMenu,
    /// A tab of the ribbon.
    RibbonTab,
    /// A group of a ribbon tab, as "Tab/Group".
    RibbonGroup,
    /// A group (sub-menu) of File, New as.
    NewAs,
    /// A section of the start page.
    Start,
}

impl Part {
    pub const EVERY: [Self; 6] = [Self::Menu, Self::SubMenu, Self::RibbonTab, Self::RibbonGroup, Self::NewAs, Self::Start];

    fn id(self) -> &'static str {
        match self {
            Self::Menu => "menu",
            Self::SubMenu => "sub",
            Self::RibbonTab => "tab",
            Self::RibbonGroup => "group",
            Self::NewAs => "newas",
            Self::Start => "start",
        }
    }

    /// The heading over its ticks in Customise.
    pub fn heading(self) -> &'static str {
        match self {
            Self::Menu => "Menus",
            Self::SubMenu => "Sub-menus of Code, Retro and Tools",
            Self::RibbonTab => "Ribbon tabs",
            Self::RibbonGroup => "Ribbon groups",
            Self::NewAs => "File, New as",
            Self::Start => "Start page",
        }
    }
}

const R: u8 = 1;
const M: u8 = 2;
const W: u8 = 4;
/// Everyone.
const E: u8 = R | M | W;
/// Everyone, and never offered to hide: File, Edit, Search, View, Window, Help and Settings stay.
const L: u8 = E | 8;

/// One thing that can be hidden, and who it is for.
pub struct Item {
    pub part: Part,
    pub name: &'static str,
    pub who: u8,
}

const fn item(part: Part, name: &'static str, who: u8) -> Item {
    Item { part, name, who }
}

use Part::{Menu, NewAs, RibbonGroup as Group, RibbonTab as Tab, Start, SubMenu as Sub};

/// The names of the start page's sections, as the page asks for them.
pub const START_NEW_AS: &str = "New as";
pub const START_FOLDERS: &str = "Folders and Git";
pub const START_IMAGES: &str = "Disk and tape images";
pub const START_LEARN: &str = "Learn";
pub const START_HOW_TO_CODE: &str = "How To Code";
pub const START_RECENT: &str = "Recent";
pub const START_TIP: &str = "Tip of the day";

/// Who each menu, ribbon tab and group, New as group and start page section is for.
pub const ITEMS: &[Item] = &[
    // Top-level menus (menus.rs MENUS).
    item(Menu, "File", L),
    item(Menu, "Edit", L),
    item(Menu, "Search", L),
    item(Menu, "View", L),
    item(Menu, "Format", E),
    item(Menu, "Code", R | M),
    item(Menu, "Retro", R),
    item(Menu, "Tools", L),
    item(Menu, "Window", L),
    item(Menu, "Help", L),
    // Code's sub-menus.
    item(Sub, "Code/Tasks", R | M),
    item(Sub, "Code/Run", R | M),
    item(Sub, "Code/Git", R | M),
    item(Sub, "Code/Project", R | M),
    item(Sub, "Code/Assistant", M),
    item(Sub, "Code/Languages", M),
    item(Sub, "Code/Languages/Python and R", M),
    item(Sub, "Code/Languages/Notebook", M),
    item(Sub, "Code/Languages/PHP", M),
    item(Sub, "Code/Languages/Database", M),
    // The developer's small tools: converting a number and the regular expression tester are the retro coder's
    // too, the web's tools are not.
    item(Sub, "Code/Developer tools", R | M),
    item(Sub, "Code/Developer tools/Web", M),
    // Retro's sub-menus: all for the retro.
    item(Sub, "Retro/Run on", R),
    item(Sub, "Retro/Send to device", R),
    item(Sub, "Retro/Set up", R),
    item(Sub, "Retro/Machines", R),
    item(Sub, "Retro/Set up/Boot block brainfile", R),
    item(Sub, "Retro/General", R),
    item(Sub, "Retro/Hardware", R),
    item(Sub, "Retro/Greaseweazle", R),
    item(Sub, "Retro/Amiga", R),
    item(Sub, "Retro/Apple", R),
    item(Sub, "Retro/Atari 2600", R),
    item(Sub, "Retro/BBC Micro and Electron", R),
    item(Sub, "Retro/PICO-8 and TIC-80", R),
    item(Sub, "Retro/Atari ST", R),
    item(Sub, "Retro/Commodore 64", R),
    item(Sub, "Retro/Dragon and Vectrex", R),
    item(Sub, "Retro/ZX Spectrum and Next", R),
    item(Sub, "Retro/Early computing", R),
    item(Sub, "Retro/How To Code", R),
    // Tools' sub-menus, and the ones inside them that are only for some.
    item(Sub, "Tools/AI agents", E),
    // People working on one repository from different places: retro, modern and writing projects alike.
    item(Sub, "Tools/Team", E),
    item(Sub, "Tools/Compare", E),
    item(Sub, "Tools/Pictures and colour", E),
    item(Sub, "Tools/Music and sound", E),
    item(Sub, "Tools/Music and sound/Sound editor", R | M),
    item(Sub, "Tools/Music and sound/LimAmp", E),
    item(Sub, "Tools/Music and sound/Spotify", E),
    item(Sub, "Tools/Writing", E),
    item(Sub, "Tools/Writing/Words", W),
    item(Sub, "Tools/Writing/Spelling", E),
    item(Sub, "Tools/Writing/Song lyrics", W),
    item(Sub, "Tools/Writing/Screenplay", W),
    item(Sub, "Tools/Automate", E),
    item(Sub, "Tools/Automate/Macros", E),
    item(Sub, "Tools/Automate/Scripts", E),
    item(Sub, "Tools/Automate/Add-ons", E),
    item(Sub, "Tools/References", M),
    item(Sub, "Tools/Settings", L),
    // Ribbon tabs.
    item(Tab, "Home", L),
    item(Tab, "Edit", L),
    item(Tab, "Search", L),
    item(Tab, "View", L),
    item(Tab, "Format", E),
    item(Tab, "Code", R | M),
    item(Tab, "Retro", R),
    item(Tab, "Tools", L),
    item(Tab, "Assembly", R),
    item(Tab, "BASIC", R),
    item(Tab, "Picture", R),
    item(Tab, "Hex", E),
    item(Tab, "Table", M),
    item(Tab, "Markdown", M | W),
    item(Tab, "Document", W),
    // Ribbon groups, "Tab/Group".
    item(Group, "Home/Clipboard", L),
    item(Group, "Home/File", L),
    item(Group, "Home/Undo", L),
    item(Group, "Home/Find", L),
    item(Group, "Home/Show", L),
    item(Group, "Home/Run", R | M),
    item(Group, "Edit/Undo", L),
    item(Group, "Edit/Clipboard", L),
    item(Group, "Edit/Select", L),
    item(Group, "Edit/Lines", L),
    item(Group, "Edit/Change", L),
    item(Group, "Edit/Columns", E),
    item(Group, "Edit/Everything", L),
    item(Group, "Search/Find", L),
    item(Group, "Search/Folder", R | M),
    item(Group, "Search/Go to", L),
    item(Group, "Search/Places", L),
    item(Group, "Search/Bookmarks", L),
    item(Group, "Search/Colour tags", R | M),
    item(Group, "Search/Everything", L),
    item(Group, "View/Text", L),
    item(Group, "View/Show", L),
    item(Group, "View/Wrap and fold", L),
    item(Group, "View/Views", L),
    item(Group, "View/Panels", L),
    item(Group, "View/Window", L),
    item(Group, "View/Theme", L),
    item(Group, "View/Everything", L),
    item(Group, "Format/Encoding", E),
    item(Group, "Format/Indent", R | M),
    item(Group, "Format/Paragraph", E),
    item(Group, "Format/Code", R | M),
    item(Group, "Format/Convert", E),
    item(Group, "Format/Markdown", M | W),
    item(Group, "Format/Everything", E),
    item(Group, "Code/Run", R | M),
    item(Group, "Code/Code", R | M),
    item(Group, "Code/Comments", R | M),
    item(Group, "Code/Git", R | M),
    item(Group, "Code/Folder", R | M),
    item(Group, "Code/Assistant", M),
    item(Group, "Code/Terminal", R | M),
    item(Group, "Retro/Run", R),
    item(Group, "Retro/Assembler", R),
    item(Group, "Retro/Graphics", R),
    item(Group, "Retro/Sound", R),
    item(Group, "Retro/Machines", R),
    item(Group, "Retro/Disks and ROMs", R),
    item(Group, "Retro/BASIC", R),
    item(Group, "Tools/Compare", E),
    item(Group, "Tools/Measure", E),
    item(Group, "Tools/Macros", E),
    item(Group, "Tools/Scripts", E),
    item(Group, "Tools/Settings", L),
    item(Group, "Tools/Help", L),
    item(Group, "Tools/Everything", L),
    item(Group, "Assembly/Assemble", R),
    item(Group, "Assembly/Run", R),
    item(Group, "Assembly/Code", R),
    item(Group, "BASIC/Listing", R),
    item(Group, "BASIC/Run", R),
    item(Group, "Picture/Picture", R),
    item(Group, "Picture/View", R),
    item(Group, "Hex/View", E),
    item(Group, "Hex/Bytes", E),
    item(Group, "Hex/Panels", E),
    item(Group, "Table/Table", M),
    item(Group, "Markdown/Preview", M | W),
    item(Group, "Markdown/Markdown", M | W),
    item(Group, "Markdown/Spelling", M | W),
    item(Group, "Document/Save the document as", W),
    // File, New as (new_kinds::GROUPS).
    item(NewAs, "Modern languages", M),
    item(NewAs, "Web", M),
    item(NewAs, "Data", M),
    item(NewAs, "Text", E),
    item(NewAs, "Creative writing", W),
    item(NewAs, "Music", R | M),
    item(NewAs, "Games", R | M),
    item(NewAs, "ZX Spectrum, ZX80, ZX81 and Jupiter Ace", R),
    item(NewAs, "Sinclair QL", R),
    item(NewAs, "Amstrad CPC", R),
    item(NewAs, "Commodore", R),
    item(NewAs, "Amiga", R),
    item(NewAs, "Atari", R),
    item(NewAs, "Acorn", R),
    item(NewAs, "Apple II", R),
    item(NewAs, "Nintendo", R),
    item(NewAs, "Sega and ColecoVision", R),
    item(NewAs, "Dragon and Vectrex", R),
    item(NewAs, "VZ200, Aquarius and Enterprise", R),
    item(NewAs, "PC", R),
    item(NewAs, "Early computing", R),
    item(NewAs, "Any machine", R | M),
    item(NewAs, "C", R | M),
    item(NewAs, "Your own", E),
    // The start page.
    item(Start, START_NEW_AS, E),
    item(Start, START_FOLDERS, R | M),
    item(Start, START_IMAGES, R),
    item(Start, START_LEARN, E),
    item(Start, START_HOW_TO_CODE, R),
    item(Start, START_RECENT, E),
    item(Start, START_TIP, E),
];

/// Sub-menus that moved when the menus were tidied in 0.22, by their names before and now, so a Custom choice kept
/// by an older Limoniter goes on hiding what it hid. (Tools, Developer is no longer a sub-menu of its own: its tools
/// are in Code, Developer tools, which a Custom choice that hid it doesn't hide.)
const MOVED_SUB_MENUS: &[(&str, &str)] = &[
    ("Code/Python and R", "Code/Languages/Python and R"),
    ("Code/Notebook", "Code/Languages/Notebook"),
    ("Code/PHP", "Code/Languages/PHP"),
    ("Code/Database", "Code/Languages/Database"),
    ("Tools/LimAmp", "Tools/Music and sound/LimAmp"),
    ("Tools/Spotify", "Tools/Music and sound/Spotify"),
    ("Tools/Music", "Tools/Music and sound/Sound editor"),
    ("Tools/Web", "Code/Developer tools/Web"),
    ("Tools/Spelling", "Tools/Writing/Spelling"),
    ("Tools/Words", "Tools/Writing/Words"),
    ("Tools/Song lyrics", "Tools/Writing/Song lyrics"),
    ("Tools/Screenplay", "Tools/Writing/Screenplay"),
    ("Tools/Macros", "Tools/Automate/Macros"),
    ("Tools/Scripts", "Tools/Automate/Scripts"),
    ("Tools/Add-ons", "Tools/Automate/Add-ons"),
];

/// A kept key as it is now: a sub-menu's from before 0.22 moved to its new name.
fn key_now(kept: &str) -> String {
    kept.strip_prefix("sub:").and_then(|name| MOVED_SUB_MENUS.iter().find(|(old, _)| *old == name)).map_or_else(|| kept.to_string(), |(_, new)| format!("sub:{new}"))
}

/// Where a thing is in the table.
pub fn classified(part: Part, name: &str) -> Option<&'static Item> {
    ITEMS.iter().find(|i| i.part == part && i.name == name)
}

/// What a profile shows of one thing: all of them, or those whose table entry names it. Things not in the table
/// show, so nothing disappears by being forgotten.
pub fn profile_shows(profile: Profile, part: Part, name: &str) -> bool {
    match profile {
        Profile::All | Profile::Custom => true,
        built_in => classified(part, name).is_none_or(|i| i.who & built_in.bit() != 0),
    }
}

/// The starters the start page offers by name under New as, for a profile (the ones that are New as kinds).
pub fn starters(profile: Profile) -> [&'static str; 4] {
    match profile {
        Profile::Modern => ["Python", "Rust", "JavaScript", "HTML page"],
        Profile::Writer => ["Markdown", "Plain text", "Screenplay (Fountain)", "Song lyrics (Suno and others)"],
        Profile::All | Profile::Retro | Profile::Custom => ["Spectrum BASIC", "C64 demo (6502)", "Amiga demo (68000, How To Code v8)", "Vectrex cartridge (6809)"],
    }
}

fn key(part: Part, name: &str) -> String {
    format!("{}:{}", part.id(), name)
}

/// The profile chosen, and for Custom what's hidden.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    pub profile: Profile,
    /// For Custom: the keys of what's hidden.
    pub hidden: BTreeSet<String>,
}

impl State {
    pub fn of(profile: Profile) -> Self {
        let mut state = Self::default();
        state.choose(profile);
        state
    }

    /// Whether this thing shows.
    pub fn shows(&self, part: Part, name: &str) -> bool {
        match self.profile {
            Profile::Custom => classified(part, name).is_some_and(|i| i.who & 8 != 0) || !self.hidden.contains(&key(part, name)),
            built_in => profile_shows(built_in, part, name),
        }
    }

    /// Picks a profile. Custom keeps what it hid before; any other makes what it hides the starting point for Custom.
    pub fn choose(&mut self, profile: Profile) {
        self.profile = profile;
        if profile != Profile::Custom {
            self.hidden = ITEMS.iter().filter(|i| i.who & 8 == 0 && !profile_shows(profile, i.part, i.name)).map(|i| key(i.part, i.name)).collect();
        }
    }

    /// Ticks or unticks one thing, which makes the profile Custom (starting from what the last one showed).
    pub fn set_shown(&mut self, part: Part, name: &str, shown: bool) {
        self.profile = Profile::Custom;
        if shown {
            self.hidden.remove(&key(part, name));
        } else {
            self.hidden.insert(key(part, name));
        }
    }

    /// How the side file keeps it.
    pub fn to_text(&self) -> String {
        let mut out = format!("profile={}\n", self.profile.id());
        if self.profile == Profile::Custom {
            for each in &self.hidden {
                out += &format!("hidden={each}\n");
            }
        }
        out
    }

    pub fn from_text(text: &str) -> Self {
        let mut state = Self::default();
        let mut hidden = BTreeSet::new();
        for line in text.lines() {
            if let Some(id) = line.strip_prefix("profile=") {
                state.profile = Profile::from_id(id).unwrap_or_default();
            } else if let Some(each) = line.strip_prefix("hidden=") {
                hidden.insert(key_now(each.trim_end_matches('\r')));
            }
        }
        if state.profile == Profile::Custom {
            state.hidden = hidden;
        } else {
            state.choose(state.profile);
        }
        state
    }
}

/// Drops a separator at the top or the end of a list, or two in a row, as hiding leaves them.
pub fn tidy<T>(mut items: Vec<T>, is_line: impl Fn(&T) -> bool) -> Vec<T> {
    let mut out: Vec<T> = Vec::with_capacity(items.len());
    for each in items.drain(..) {
        if is_line(&each) && out.last().is_none_or(&is_line) {
            continue;
        }
        out.push(each);
    }
    while out.last().is_some_and(&is_line) {
        out.pop();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_in_the_table_twice() {
        for (at, one) in ITEMS.iter().enumerate() {
            assert!(!ITEMS[..at].iter().any(|other| other.part == one.part && other.name == one.name), "{}", one.name);
        }
    }

    #[test]
    fn all_is_everything_and_the_others_differ() {
        for each in ITEMS {
            assert!(profile_shows(Profile::All, each.part, each.name));
            assert!(State::default().shows(each.part, each.name));
        }
        assert!(!profile_shows(Profile::Modern, Part::Menu, "Retro"));
        assert!(profile_shows(Profile::Retro, Part::Menu, "Retro"));
        assert!(!profile_shows(Profile::Writer, Part::Menu, "Code"));
        assert!(profile_shows(Profile::Writer, Part::SubMenu, "Tools/Writing/Words"));
        assert!(!profile_shows(Profile::Modern, Part::SubMenu, "Tools/Writing/Words"));
        assert!(profile_shows(Profile::Modern, Part::NewAs, "Web"));
        assert!(!profile_shows(Profile::Retro, Part::NewAs, "Web"));
        assert!(!profile_shows(Profile::Writer, Part::NewAs, "Amiga"));
        // What's not in the table shows.
        assert!(profile_shows(Profile::Writer, Part::NewAs, "A kind nobody has heard of"));
    }

    #[test]
    fn the_locked_stay_in_every_profile() {
        for profile in Profile::EVERY {
            let mut state = State::of(profile);
            for name in ["File", "Edit", "Search", "View", "Window", "Help", "Tools"] {
                state.set_shown(Part::Menu, name, false);
                assert!(state.shows(Part::Menu, name), "{name} in {profile:?}");
                assert!(profile_shows(profile, Part::Menu, name));
            }
            assert!(state.shows(Part::RibbonGroup, "Tools/Settings"));
        }
    }

    #[test]
    fn custom_starts_from_the_last_profile_and_round_trips() {
        let mut state = State::of(Profile::Modern);
        assert!(!state.shows(Part::Menu, "Retro"));
        state.set_shown(Part::Menu, "Retro", true);
        state.set_shown(Part::Menu, "Format", false);
        assert_eq!(state.profile, Profile::Custom);
        assert!(state.shows(Part::Menu, "Retro"));
        assert!(!state.shows(Part::Menu, "Format"));
        // Kept from Modern: the Words sub-menu is still hidden.
        assert!(!state.shows(Part::SubMenu, "Tools/Writing/Words"));
        let back = State::from_text(&state.to_text());
        assert_eq!(back, state);
        // Another profile picked afterwards forgets the ticks, but Custom picked again keeps them.
        let mut again = back.clone();
        again.choose(Profile::Writer);
        assert!(!again.shows(Part::Menu, "Code"));
        again.choose(Profile::Custom);
        assert_eq!(again.profile, Profile::Custom);
    }

    #[test]
    fn a_custom_choice_from_before_the_menus_were_tidied_hides_the_same_sub_menus() {
        let kept = "profile=custom\nhidden=sub:Tools/Words\nhidden=sub:Code/PHP\nhidden=sub:Tools/Music\nhidden=menu:Retro\nhidden=sub:Tools/Developer\n";
        let state = State::from_text(kept);
        assert!(!state.shows(Part::SubMenu, "Tools/Writing/Words"));
        assert!(!state.shows(Part::SubMenu, "Code/Languages/PHP"));
        assert!(!state.shows(Part::SubMenu, "Tools/Music and sound/Sound editor"));
        assert!(!state.shows(Part::Menu, "Retro"));
        // The rest of Writing and Music and sound still show, as they did.
        assert!(state.shows(Part::SubMenu, "Tools/Writing") && state.shows(Part::SubMenu, "Tools/Writing/Spelling"));
        assert!(state.shows(Part::SubMenu, "Tools/Music and sound/LimAmp"));
        // Kept under the new names from now on.
        assert!(state.to_text().contains("hidden=sub:Tools/Writing/Words\n") && !state.to_text().contains("sub:Tools/Words\n"));
        // Every new name is one the table knows.
        for (_, new) in MOVED_SUB_MENUS {
            assert!(classified(Part::SubMenu, new).is_some(), "{new}");
        }
    }

    #[test]
    fn a_side_file_that_says_nothing_is_all() {
        assert_eq!(State::from_text(""), State::default());
        assert_eq!(State::from_text("profile=nonsense\n"), State::default());
        assert_eq!(State::from_text("profile=writer\n"), State::of(Profile::Writer));
    }

    #[test]
    fn separators_are_tidied() {
        let kept = tidy(vec![0, 1, 0, 0, 2, 0], |n| *n == 0);
        assert_eq!(kept, vec![1, 0, 2]);
    }
}
