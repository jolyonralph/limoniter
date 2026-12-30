//! The menu bar, laid out by what things are for, and a box that finds any command by its name (F1).
//!
//! Everything reachable from the menus is set out in the tables below, once. The menus draw from them, the command
//! box searches them, and a test checks that nothing is left out.

use super::*;
use crate::conversions::Conversion;
use crate::preview;
use crate::line_tools::Tidy;
use super::start_page::Guide;
use super::paint_host::{PaintAct, PlaneAct};
use super::sound_edit_host::SoundCmd;
use super::paint_zx_host::CellAct;
use super::paint_next_host::NextAct;
use crate::next_screen::NextMode;
use super::paint_masksel_host::{MaskAct, SelectAct};
use crate::paint::page::MaskStart;
use crate::paint::brush::PaintMode;
use crate::paint::editor::BrushOp;
use super::php_host::PhpAction;
use super::python_host::PyAction;
use super::notebook_host::Act as NotebookAct;
use super::theme_music_host::Act as ThemeMusicAct;
use super::limamp_host::Act as LimAmpAct;
use super::spotify_host::Act as SpotifyAct;
use super::database_host::Act as DatabaseAct;
use crate::text_objects::{Action as TextAction, Object as TextObject};
use crate::app::words_host::{Action as WordsAction, Switch as WordsSwitch};
use super::team_host::{TeamAct, TeamSwitch};
use super::ghost_host::GhostSwitch;

/// A switch that's simply on or off, toggled from a menu or the command box.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flag {
    LineNumbers,
    Ruler,
    ColumnMarkers,
    SpacesForTab,
    DocumentMap,
    Breadcrumbs,
    StickyScroll,
    InlayHints,
    SemanticColours,
    IndentGuides,
    HideComments,
    PanelsHide,
    /// AI completion's switches (see `ghost_host`).
    Ghost(GhostSwitch),
    /// Project and Functions in one strip at the left.
    StackPanels,
    /// Web pages open in Limoniter's own Chrome or Edge window.
    OwnBrowser,
    /// LimAmp docked in a panel (and showing).
    LimAmpPanel,
    /// The Spotify panel docked (and showing).
    SpotifyPanel,
    /// The Machines panel showing (see `machines_panel_host`).
    MachinesPanel,
    BookmarkGutter,
    FoldLines,
    LineChange,
    Whitespace,
    LineEndings,
    SourceView,
    ActiveLine,
    ActiveColumn,
    Rainbow,
    HighlightSelected,
    HighlightWord,
    FileTabs,
    /// The file tabs on one row that scrolls, rather than wrapping.
    TabsScroll,
    /// The open files as a list down the side, in place of the row of tabs.
    SideTabs,
    /// That list on the right rather than the left.
    SideTabsRight,
    /// The row of buttons under the menus.
    Toolbar,
    StatusBar,
    OutputWindow,
    WordWrap,
    ReadOnly,
    ColumnMode,
    AlwaysOnTop,
    FullScreen,
    Spelling,
    GitBlame,
    CycleCounts,
    AssistantPanel,
    Ribbon,
    /// php -l on each PHP file saved.
    PhpLintOnSave,
    /// The switches of the Audioscapes, the document themes' music.
    Audioscape(AudioscapeFlag),
    Panel(PanelFlag),
    /// The marks of the Words tools: syllable counts, repeated words, filler words and adverbs.
    Words(crate::app::words_host::Switch),
    /// The team's switches: automatic flags, sharing the file in front, the others' agents' tasks.
    Team(TeamSwitch),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum AudioscapeFlag {
    /// Audioscapes play at all.
    On,
    /// Paused while another program is in front.
    Behind,
    /// What another program is playing, in the status bar.
    NowPlaying,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PanelFlag {
    FileExplorer,
    Project,
    OpenFiles,
    FileLists,
    Functions,
    Bookmarks,
    Tags,
    /// Lists of things to put in with a double-click.
    TagLists,
    Macros,
    Scripts,
    History,
    Todos,
    Manuscript,
    FilesChanging,
    Agents,
    /// The team: people, flags, messages, what's been sent.
    Team,
    /// The team's shared memory.
    Memory,
    FileProperties,
    Json,
    Xml,
    Characters,
    EncodingPreview,
    Clipboard,
    Strings,
    Inspector,
    Structure,
    CallGraph,
    Instructions,
    Variables,
    Database,
    /// The Python and R console, kept by `python_host`.
    Console,
    Tests,
    Containers,
    /// The software catalogue: ZXDB and the other databases of old software.
    Catalogue,
}

/// Lists that change, drawn as they are now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Live {
    ClaudeCode,
    WindowThemes,
    DocumentThemes,
    ThisDocumentTheme,
    Devices,
    Machines,
    RecentFiles,
    /// The last ten tabs closed that had a file.
    RecentlyClosed,
    NewAs,
    Tasks,
    RecentProjects,
    ProjectAutosave,
    Macros,
    Scripts,
    AddOns,
    TabSize,
    Snippets,
    Tags,
    /// The colour tags to choose from, by name.
    TagList,
    Bookmarks,
    SurroundSnippets,
    Layouts,
    DeleteLayouts,
    /// LimAmp's skins: its own three, the classic ones kept, and what to do with a skin.
    LimAmpSkins,
}

#[derive(Clone, Copy)]
pub(super) enum Entry {
    Item(&'static str, Command),
    Keyed(&'static str, Command, &'static str),
    Check(&'static str, Flag),
    Sub(&'static str, &'static [Entry]),
    Live(&'static str, Live),
    Line,
}

use Entry::{Check, Item, Keyed, Line, Sub};

const fn key(keyed: bool, text: &'static str) -> &'static str {
    if keyed { text } else { "" }
}

const fn objects(action: TextAction, keyed: bool) -> [Entry; 6] {
    [
        Keyed("Quotes", Command::TextObject(action, TextObject::Quotes), key(keyed, "Ctrl+Shift+Alt+Q")),
        Keyed("Brackets", Command::TextObject(action, TextObject::Brackets), key(keyed, "Ctrl+Shift+Alt+B")),
        Keyed("Tag", Command::TextObject(action, TextObject::Tag), key(keyed, "Ctrl+Shift+Alt+T")),
        Keyed("Word", Command::TextObject(action, TextObject::Word), key(keyed, "Ctrl+Shift+Alt+W")),
        Item("Line", Command::TextObject(action, TextObject::Line)),
        Keyed("Paragraph", Command::TextObject(action, TextObject::Paragraph), key(keyed, "Ctrl+Shift+Alt+G")),
    ]
}

const SELECT_INSIDE: [Entry; 6] = objects(TextAction::SelectInside, true);
const SELECT_AROUND: [Entry; 6] = objects(TextAction::SelectAround, false);
const REPLACE_INSIDE: [Entry; 6] = objects(TextAction::ReplaceInside, false);
const DELETE_INSIDE: [Entry; 6] = objects(TextAction::DeleteInside, false);
const DELETE_AROUND: [Entry; 6] = objects(TextAction::DeleteAround, false);

// Sub-menus kept by name, so the ribbon's drop-down lists are the very same lists as the menus'.
pub(super) const CLIPBOARDS: &[Entry] = &[
            Keyed("The computer's clipboard", Command::UseClipboard(0), "Ctrl+0"),
            Line,
            Keyed("Clipboard 1", Command::UseClipboard(1), "Ctrl+1"),
            Keyed("Clipboard 2", Command::UseClipboard(2), "Ctrl+2"),
            Keyed("Clipboard 3", Command::UseClipboard(3), "Ctrl+3"),
            Keyed("Clipboard 4", Command::UseClipboard(4), "Ctrl+4"),
            Keyed("Clipboard 5", Command::UseClipboard(5), "Ctrl+5"),
            Keyed("Clipboard 6", Command::UseClipboard(6), "Ctrl+6"),
            Keyed("Clipboard 7", Command::UseClipboard(7), "Ctrl+7"),
            Keyed("Clipboard 8", Command::UseClipboard(8), "Ctrl+8"),
            Keyed("Clipboard 9", Command::UseClipboard(9), "Ctrl+9"),
        ];

pub(super) const SELECT: &[Entry] = &[
            Sub("Inside", &SELECT_INSIDE),
            Sub("Around", &SELECT_AROUND),
            Line,
            Item("To the matching bracket", Command::SelectToBrace),
            Keyed("Expand selection", Command::ExpandSelection, "Shift+Alt+Right"),
            Keyed("Shrink selection", Command::ShrinkSelection, "Shift+Alt+Left"),
            Keyed("Every copy of the selection", Command::MakeSelections, "Ctrl+Shift+L"),
            Keyed("Next copy of the selection", Command::AddNextCopy, "Ctrl+D"),
            Keyed("Skip this copy, take the next", Command::SkipNextCopy, "Ctrl+K Ctrl+D"),
            Keyed("Cursor on the line above", Command::CursorAbove, "Ctrl+Alt+Up"),
            Keyed("Cursor on the line below", Command::CursorBelow, "Ctrl+Alt+Down"),
        ];

pub(super) const LINES: &[Entry] = &[
            Item("Move up", Command::MoveLineUp),
            Item("Move down", Command::MoveLineDown),
            Keyed("Duplicate", Command::Duplicate, "Shift+Alt+Down"),
            Keyed("Duplicate upwards", Command::DuplicateUp, "Shift+Alt+Up"),
            Item("Join", Command::Join),
            Line,
            Item("Sort A to Z", Command::SortAscending),
            Item("Sort Z to A", Command::SortDescending),
            Item("Sort lines\u{2026}", Command::SortLines),
            Line,
            Item("Remove duplicate lines", Command::TidyLines(Tidy::Duplicates)),
            Item("Remove duplicate lines next to each other", Command::TidyLines(Tidy::NextToEachOther)),
            Item("Delete blank lines", Command::TidyLines(Tidy::BlankLines)),
            Item("Reverse lines", Command::TidyLines(Tidy::Reverse)),
            Item("Shuffle lines", Command::TidyLines(Tidy::Shuffle)),
            Line,
            Item("Indent", Command::Indent),
            Item("Outdent", Command::Outdent),
            Item("Trim leading spaces", Command::TrimLeading),
            Item("Trim trailing spaces", Command::TrimTrailing),
        ];

pub(super) const COLUMNS: &[Entry] = &[
            Check("Column mode  (Alt+C)", Flag::ColumnMode),
            Line,
            Item("Insert or fill\u{2026}", Command::ColumnFill),
            Item("Cut columns\u{2026}", Command::ColumnCut),
            Item("Delete columns\u{2026}", Command::ColumnDelete),
            Line,
            Item("Justify left", Command::JustifyLeft),
            Item("Justify centre", Command::JustifyCenter),
            Item("Justify right", Command::JustifyRight),
            Line,
            Item("Insert numbers\u{2026}", Command::ColumnNumber),
            Item("Add up the numbers", Command::ColumnSum),
        ];

pub(super) const CHANGE_CASE: &[Entry] = &[
            Keyed("UPPER CASE", Command::Upper, "Alt+U"),
            Keyed("lower case", Command::Lower, "Alt+L"),
            Item("Sentence case", Command::SentenceCase),
            Item("Title Case", Command::TitleCase),
            Line,
            Item("ROT13", Command::Rot13),
            Item("ROT26", Command::Rot26),
        ];

pub(super) const INSERT: &[Entry] = &[
            Item("Date", Command::InsertDate),
            Item("Time", Command::InsertTime),
            Item("Date and time", Command::InsertDateTime),
            Item("Date, year first", Command::InsertIsoDate),
            Line,
            Item("File name", Command::InsertFileName),
            Item("File path", Command::InsertFilePath),
            Item("GUID", Command::GenerateGuid),
            Item("Page break", Command::InsertPageBreak),
            Line,
            Item("Colour\u{2026}", Command::InsertColor),
            Item("A byte\u{2026}", Command::InsertByte),
            Item("Another file\u{2026}", Command::InsertFile),
            Line,
            Keyed("A snippet\u{2026}", Command::Snippets, "Ctrl+J"),
            Entry::Live("Snippets", Live::Snippets),
        ];

pub(super) const SURROUND: &[Entry] = &[
            Item("( and )", Command::Surround('(', ')')),
            Item("[ and ]", Command::Surround('[', ']')),
            Item("{ and }", Command::Surround('{', '}')),
            Item("< and >", Command::Surround('<', '>')),
            Line,
            Item("\" and \"", Command::Surround('"', '"')),
            Item("' and '", Command::Surround('\'', '\'')),
            Item("` and `", Command::Surround('`', '`')),
            Item("\u{201C} and \u{201D}", Command::Surround('\u{201C}', '\u{201D}')),
            Line,
            Item("A tag\u{2026}", Command::SurroundTag),
            Item("An Emmet abbreviation\u{2026}", Command::WrapAbbreviation),
            Entry::Live("A snippet", Live::SurroundSnippets),
        ];

pub(super) const COLOUR_TAG: &[Entry] = &[
            Entry::Live("", Live::TagList),
            Line,
            Item("New tag\u{2026}", Command::NewTag),
            Item("Edit tags\u{2026}", Command::EditTags),
            Line,
            Keyed("Remove the tag", Command::Untag, "Ctrl+Shift+0"),
        ];

/// Search, Colour tags: a tag put on, made or taken off, and the tagged sections gone to.
pub(super) const COLOUR_TAGS: &[Entry] = &[
            Entry::Live("", Live::TagList),
            Line,
            Item("New tag\u{2026}", Command::NewTag),
            Item("Edit tags\u{2026}", Command::EditTags),
            Keyed("Remove the tag", Command::Untag, "Ctrl+Shift+0"),
            Line,
            Keyed("Next", Command::NextTag, "F4"),
            Keyed("Previous", Command::PreviousTag, "Shift+F4"),
            Entry::Live("Go to", Live::Tags),
        ];

pub(super) const BOOKMARKS: &[Entry] = &[
            Keyed("Set or clear", Command::ToggleBookmark, "Ctrl+Alt+K"),
            Keyed("Next", Command::NextBookmark, "Ctrl+Alt+L"),
            Keyed("Previous", Command::PreviousBookmark, "Ctrl+Alt+J"),
            Entry::Live("Go to", Live::Bookmarks),
            Line,
            Item("Copy the bookmarked lines", Command::CopyBookmarked),
            Item("Cut the bookmarked lines", Command::CutBookmarked),
            Item("Delete the bookmarked lines", Command::DeleteBookmarked),
            Item("Delete the lines that aren't bookmarked", Command::DeleteUnbookmarked),
            Line,
            Item("Swap bookmarked and not", Command::InvertBookmarks),
            Item("Clear every bookmark", Command::ClearBookmarks),
            Check("Bookmarks panel", Flag::Panel(PanelFlag::Bookmarks)),
        ];

pub(super) const THEME: &[Entry] = &[
            Entry::Live("Window themes", Live::WindowThemes),
            Entry::Live("Document themes", Live::DocumentThemes),
            Entry::Live("This document's theme", Live::ThisDocumentTheme),
            Line,
            Item("Themes and rules\u{2026}", Command::Themes),
            Item("New theme from a picture\u{2026}", Command::ThemeFromPicture),
            Item("Next backdrop picture", Command::NextBackdrop),
            Line,
            Sub("Theme Audioscape", AUDIOSCAPE),
        ];

/// A document theme's Audioscape: the music that plays while it's in front.
pub(super) const AUDIOSCAPE: &[Entry] = &[
            Check("Play Audioscapes", Flag::Audioscape(AudioscapeFlag::On)),
            Item("Pause or resume", Command::ThemeMusic(ThemeMusicAct::Pause)),
            Item("Next track", Command::ThemeMusic(ThemeMusicAct::Next)),
            Line,
            Check("Pause when Limoniter isn't in front", Flag::Audioscape(AudioscapeFlag::Behind)),
            Line,
            Item("This theme's Audioscape\u{2026}", Command::ThemeMusic(ThemeMusicAct::OpenSection)),
            Item("Audioscape settings\u{2026}", Command::ThemeMusic(ThemeMusicAct::Settings)),
        ];

/// Spotify's panel: where it is, and its settings.
const SPOTIFY: &[Entry] = &[
    Item("Show or hide Spotify", Command::Spotify(SpotifyAct::Toggle)),
    Line,
    Item("Dock at the left", Command::Spotify(SpotifyAct::DockLeft)),
    Item("Dock at the right", Command::Spotify(SpotifyAct::DockRight)),
    Item("Dock at the bottom", Command::Spotify(SpotifyAct::DockBottom)),
    Item("Float in its own window", Command::Spotify(SpotifyAct::Float)),
    Line,
    Item("Spotify settings\u{2026}", Command::Spotify(SpotifyAct::Settings)),
];

/// LimAmp, the music player: the windows, the transport, the playlist and the skin.
pub(super) const LIMAMP: &[Entry] = &[
    Item("Show or hide LimAmp", Command::LimAmp(LimAmpAct::Toggle)),
    Line,
    Item("Play", Command::LimAmp(LimAmpAct::Play)),
    Item("Pause or resume", Command::LimAmp(LimAmpAct::Pause)),
    Item("Stop", Command::LimAmp(LimAmpAct::Stop)),
    Item("Next track", Command::LimAmp(LimAmpAct::Next)),
    Item("Previous track", Command::LimAmp(LimAmpAct::Previous)),
    Line,
    Item("Add files\u{2026}", Command::LimAmp(LimAmpAct::AddFiles)),
    Item("Add a folder\u{2026}", Command::LimAmp(LimAmpAct::AddFolder)),
    Line,
    Item("Equaliser", Command::LimAmp(LimAmpAct::Equaliser)),
    Item("Playlist editor", Command::LimAmp(LimAmpAct::Playlist)),
    Item("Show the Auto DJ tab", Command::LimAmp(LimAmpAct::AutoDjTab)),
    Item("Double size", Command::LimAmp(LimAmpAct::DoubleSize)),
    Line,
    Item("Dock at the left", Command::LimAmp(LimAmpAct::DockLeft)),
    Item("Dock at the right", Command::LimAmp(LimAmpAct::DockRight)),
    Item("Dock at the bottom", Command::LimAmp(LimAmpAct::DockBottom)),
    Item("Float in its own windows", Command::LimAmp(LimAmpAct::Float)),
    Line,
    Entry::Live("Skin", Live::LimAmpSkins),
];

pub(super) const SHOW: &[Entry] = &[
            Check("Line numbers", Flag::LineNumbers),
            Check("Ruler", Flag::Ruler),
            Check("Column markers", Flag::ColumnMarkers),
            Check("Document map", Flag::DocumentMap),
            Check("Breadcrumbs", Flag::Breadcrumbs),
            Check("Indentation guides", Flag::IndentGuides),
            Check("Hide comments", Flag::HideComments),
            Check("Panels hide themselves", Flag::PanelsHide),
            Check("Sticky scroll", Flag::StickyScroll),
            Check("Inlay hints", Flag::InlayHints),
            Check("Semantic colours", Flag::SemanticColours),
            Check("Bookmark margin", Flag::BookmarkGutter),
            Check("Fold markers", Flag::FoldLines),
            Check("Changed lines", Flag::LineChange),
            Line,
            Check("Spaces and tabs", Flag::Whitespace),
            Check("Line endings", Flag::LineEndings),
            Check("Control characters as names", Flag::SourceView),
            Line,
            Check("The line with the cursor", Flag::ActiveLine),
            Check("The column with the cursor", Flag::ActiveColumn),
            Check("Rainbow brackets", Flag::Rainbow),
            Check("Every copy of the selection", Flag::HighlightSelected),
            Check("Every copy of the word at the cursor", Flag::HighlightWord),
            Check("Spelling mistakes", Flag::Spelling),
        ];

pub(super) const FOLDING: &[Entry] = &[Item("Fold everything", Command::CollapseAll), Item("Unfold everything", Command::ExpandAll), Line, Item("Hide the selected lines", Command::HideLines), Item("Show the selected lines", Command::ShowLines)];

pub(super) const PREVIEW: &[Entry] = &[Keyed("On or off", Command::TogglePreview, "Ctrl+Shift+V"), Line, Item("Off", Command::SetPreview(settings::PreviewView::Text)), Item("Beside the text", Command::SetPreview(settings::PreviewView::Split)), Item("Instead of the text", Command::SetPreview(settings::PreviewView::Full)), Item("Visual editing", Command::SetPreview(settings::PreviewView::Visual))];

pub(super) const HEX: &[Entry] = &[
            Item("As text", Command::ViewRegular),
            Keyed("As hex", Command::ViewHex, "Ctrl+Shift+Alt+H"),
            Item("As hex, in EBCDIC", Command::ViewEbcdic),
            Line,
            Item("Insert or delete bytes\u{2026}", Command::HexInsertDelete),
            Item("Copy the selected rows", Command::HexCopySelected),
            Item("Open the selection as a raw sound\u{2026}", Command::Sound(SoundCmd::OpenRawHex)),
            Item("Edit as text\u{2026}", Command::EditAsText),
            Item("Select text block", Command::SelectTextBlock),
            Line,
            Check("String explorer", Flag::Panel(PanelFlag::Strings)),
            Check("Value inspector", Flag::Panel(PanelFlag::Inspector)),
            Check("Structure", Flag::Panel(PanelFlag::Structure)),
        ];

pub(super) const SPLIT: &[Entry] = &[Item("One above the other", Command::SplitHorizontal), Item("Side by side", Command::SplitVertical), Item("Another tab on this file", Command::DuplicateWindow), Keyed("Another file beside this one", Command::OpenBeside, "Ctrl+\\")];

pub(super) const PANELS: &[Entry] = &[
            Check("Files on this computer", Flag::Panel(PanelFlag::FileExplorer)),
            Check("Project", Flag::Panel(PanelFlag::Project)),
            Check("Open files", Flag::Panel(PanelFlag::OpenFiles)),
            Check("File lists", Flag::Panel(PanelFlag::FileLists)),
            Check("Database", Flag::Panel(PanelFlag::Database)),
            Check("Tests", Flag::Panel(PanelFlag::Tests)),
            Check("Containers", Flag::Panel(PanelFlag::Containers)),
            Check("Software catalogue", Flag::Panel(PanelFlag::Catalogue)),
            Check("Output", Flag::OutputWindow),
            Keyed("Terminal", Command::ToggleTerminal, "Ctrl+`"),
            Line,
            Check("Functions", Flag::Panel(PanelFlag::Functions)),
            Check("Stack Project and Functions", Flag::StackPanels),
            Check("Call graph", Flag::Panel(PanelFlag::CallGraph)),
            Check("Instruction reference", Flag::Panel(PanelFlag::Instructions)),
            Check("Bookmarks", Flag::Panel(PanelFlag::Bookmarks)),
            Check("TODO notes", Flag::Panel(PanelFlag::Todos)),
            Check("Manuscript", Flag::Panel(PanelFlag::Manuscript)),
            Check("Files changing", Flag::Panel(PanelFlag::FilesChanging)),
            Check("AI agents", Flag::Panel(PanelFlag::Agents)),
            Check("Team", Flag::Panel(PanelFlag::Team)),
            Check("Shared memory", Flag::Panel(PanelFlag::Memory)),
            Check("LimAmp", Flag::LimAmpPanel),
            Check("Spotify", Flag::SpotifyPanel),
            Check("Machines", Flag::MachinesPanel),
            Check("Tags", Flag::Panel(PanelFlag::Tags)),
            Check("Tag lists", Flag::Panel(PanelFlag::TagLists)),
            Check("Edit history", Flag::Panel(PanelFlag::History)),
            Check("Macros", Flag::Panel(PanelFlag::Macros)),
            Check("Scripts", Flag::Panel(PanelFlag::Scripts)),
            Line,
            Check("File properties", Flag::Panel(PanelFlag::FileProperties)),
            Check("JSON", Flag::Panel(PanelFlag::Json)),
            Check("XML", Flag::Panel(PanelFlag::Xml)),
            Check("Characters", Flag::Panel(PanelFlag::Characters)),
            Check("Encoding preview", Flag::Panel(PanelFlag::EncodingPreview)),
            Check("String explorer", Flag::Panel(PanelFlag::Strings)),
            Check("Value inspector", Flag::Panel(PanelFlag::Inspector)),
            Check("Structure", Flag::Panel(PanelFlag::Structure)),
            Check("Variables", Flag::Panel(PanelFlag::Variables)),
            Check("Python and R console", Flag::Panel(PanelFlag::Console)),
            Check("Clipboard history", Flag::Panel(PanelFlag::Clipboard)),
            Line,
            Item("Close every panel", Command::HidePanels),
        ];

pub(super) const ENCODING: &[Entry] = &[
            Item("Convert to\u{2026}", Command::ConvertTo),
            Item("Reopen with\u{2026}", Command::ReopenAs),
            Item("Save a copy in\u{2026}", Command::SaveCopyAs),
            Item("Kind of computer for new files\u{2026}", Command::ChoosePreset),
        ];

/// The tokenised BASIC programs a listing can be saved as: in File, Export, and the ribbon's drop-down.
pub(super) const TOKENISED_BASIC: &[Entry] = &[
            Item("Save as a Spectrum tape (.tap)\u{2026}", Command::SaveSpectrumTape),
            Item("Save as a Spectrum Next program (.bas)\u{2026}", Command::SaveNextProgram),
            Item("Save as a Commodore program (.prg)\u{2026}", Command::SaveCommodoreProgram),
            Item("Save as a BBC BASIC program\u{2026}", Command::SaveBbcProgram),
            Item("Save as a BBC BASIC V program, for the Archimedes\u{2026}", Command::SaveBasicVProgram),
            Item("Save as an Archimedes disc with the program on it\u{2026}", Command::SaveArchimedesDisc),
            Item("Save as a BBC BASIC (Z80) program, for the Z88 or NC100\u{2026}", Command::SaveBbcZ80Program),
            Item("Save as an AMOS program (.AMOS)\u{2026}", Command::SaveAmosProgram),
            Item("Save as a STOS program (.BAS)\u{2026}", Command::SaveStosProgram),
        ];

pub(super) const SAVE_DOCUMENT_AS: &[Entry] = &[
            Item("Plain text\u{2026}", Command::SaveDocumentAs(crate::legacy_docs::Target::Text)),
            Item("Markdown\u{2026}", Command::SaveDocumentAs(crate::legacy_docs::Target::Markdown)),
            Item("RTF\u{2026}", Command::SaveDocumentAs(crate::legacy_docs::Target::Rtf)),
            Item("CSV, for a spreadsheet\u{2026}", Command::SaveDocumentAs(crate::legacy_docs::Target::Csv)),
        ];

pub(super) const TABS_AND_SPACES: &[Entry] = &[
            Check("Tab key types spaces", Flag::SpacesForTab),
            Entry::Live("Tab size", Live::TabSize),
            Line,
            Item("Tabs to spaces", Command::TabsToSpaces),
            Item("Tabs to spaces, in the indent only", Command::LeadingTabsToSpaces),
            Item("Spaces to tabs, in the indent", Command::SpacesToTabs),
            Line,
            Item("Trim spaces at the ends of lines", Command::TrimTrailing),
            Item("Trim spaces at the starts of lines", Command::TrimLeading),
            Line,
            Check("Show spaces and tabs", Flag::Whitespace),
        ];

pub(super) const PARAGRAPH: &[Entry] = &[
            Item("Reformat", Command::ParagraphReformat),
            Item("Width and margins\u{2026}", Command::ParagraphSetup),
            Line,
            Item("Align left", Command::AlignText(Align::Left)),
            Item("Centre", Command::AlignText(Align::Center)),
            Item("Align right", Command::AlignText(Align::Right)),
            Item("Justify", Command::AlignText(Align::Justify)),
            Line,
            Item("Break long lines at a column\u{2026}", Command::WrapToLineEnds),
            Item("Join each paragraph into one line", Command::LineEndsToWrap),
        ];

pub(super) const LAY_OUT_CODE: &[Entry] = &[
            Item("HTML", Command::Format(formatters::Kind::Html)),
            Item("XML", Command::Format(formatters::Kind::Xml)),
            Item("JSON", Command::FormatJson),
            Item("JavaScript", Command::Format(formatters::Kind::Js)),
            Item("CSS", Command::Format(formatters::Kind::Css)),
            Item("SQL", Command::Format(formatters::Kind::Sql)),
            Item("C-like code, brace on the same line", Command::Format(formatters::Kind::CodeAttach)),
            Item("C-like code, brace on its own line", Command::Format(formatters::Kind::CodeBreak)),
            Item("EDI, one segment to a line", Command::Format(formatters::Kind::EdiLines)),
        ];

pub(super) const COMPRESS: &[Entry] = &[
            Item("HTML", Command::Format(formatters::Kind::HtmlCompact)),
            Item("XML", Command::Format(formatters::Kind::XmlCompact)),
            Item("JSON", Command::CompactJson),
            Item("JavaScript", Command::Format(formatters::Kind::JsCompact)),
            Item("CSS", Command::Format(formatters::Kind::CssCompact)),
            Item("EDI, onto one line", Command::Format(formatters::Kind::EdiOneLine)),
        ];

pub(super) const CONVERT: &[Entry] = &[
            Item("Base64 encode", Command::Convert(Conversion::Base64Encode)),
            Item("Base64 decode", Command::Convert(Conversion::Base64Decode)),
            Line,
            Item("JSON to XML", Command::Convert(Conversion::JsonToXml)),
            Item("XML to JSON", Command::Convert(Conversion::XmlToJson)),
            Item("XML to YAML", Command::Convert(Conversion::XmlToYaml)),
            Item("YAML to XML", Command::Convert(Conversion::YamlToXml)),
            Item("XML to TOML", Command::Convert(Conversion::XmlToToml)),
            Item("TOML to XML", Command::Convert(Conversion::TomlToXml)),
            Item("JSON to YAML", Command::Convert(Conversion::JsonToYaml)),
            Item("YAML to JSON", Command::Convert(Conversion::YamlToJson)),
            Item("JSON to TOML", Command::Convert(Conversion::JsonToToml)),
            Item("TOML to JSON", Command::Convert(Conversion::TomlToJson)),
            Item("YAML to TOML", Command::Convert(Conversion::YamlToToml)),
            Item("TOML to YAML", Command::Convert(Conversion::TomlToYaml)),
            Item("JSON, keys sorted", Command::Convert(Conversion::JsonSortKeys)),
            Line,
            Item("URL encode", Command::Convert(Conversion::UrlEncode)),
            Item("URL decode", Command::Convert(Conversion::UrlDecode)),
            Item("URL encode, space as +", Command::Convert(Conversion::FormEncode)),
            Item("URL decode, + as space", Command::Convert(Conversion::FormDecode)),
            Line,
            Item("HTML entities encode", Command::Convert(Conversion::HtmlEncode)),
            Item("HTML entities encode, all non-ASCII", Command::Convert(Conversion::HtmlEncodeAll)),
            Item("HTML entities decode", Command::Convert(Conversion::HtmlDecode)),
            Line,
            Item("Tidy SVG\u{2026}", Command::Assets(crate::app::assets_host::Action::TidySvg)),
        ];

pub(super) const TABLE: &[Entry] = &[Item("Comma-separated to fixed columns\u{2026}", Command::CsvToFixed), Item("Fixed columns to comma-separated\u{2026}", Command::FixedToCsv)];

pub(super) const GENERAL: &[Entry] = &[
            Item("Disassemble\u{2026}", Command::Disassemble),
            Item("Investigation notes\u{2026}", Command::InvestigationNotes),
            Item("Rebuild rounds\u{2026}", Command::RebuildWindow),
            Item("Save the decrunched program\u{2026}", Command::SaveDecrunched),
            Item("Character and sprite editor", Command::PixelEditor),
            Item("Tile map and level editor", Command::TileMapEditor),
            Item("Mode 7 teletext editor", Command::Mode7Editor),
            Item("Picture converter: Spectrum, Next, CPC, MSX, BBC", Command::RetroPictures),
            Item("Read a tape recording\u{2026}", Command::ReadTape),
            Item("Sound effects: AY, SID, 2600, beeper", Command::SoundEffects),
            Item("Ripper: music and graphics in any file", Command::Ripper),
            Item("Table generator (sine, ramps\u{2026})", Command::TableGenerator),
            Item("Gradient maker: CSS, palettes, raster lines\u{2026}", Command::GradientMaker),
            Item("Raster and copper designer: Amiga, C64, ST", Command::RasterDesigner),
            Item("Checksums and ROM headers", Command::Checksums),
            Item("ROM patches: IPS, BPS, UPS", Command::RomPatches),
            Item("Entropy and byte counts", Command::Entropy),
        ];

pub(super) const HARDWARE: &[Entry] = &[
            Item("Serial terminal and XMODEM/YMODEM\u{2026}", Command::SerialTerminal),
            Item("EPROM programmer: TL866 and T48 (minipro)\u{2026}", Command::EpromProgrammer),
        ];

/// Real floppy disks through a Greaseweazle (see `greaseweazle_host`); the File menu has Read and Write too.
pub(super) const GREASEWEAZLE: &[Entry] = &[
            Item("Read a disk\u{2026}", Command::GwRead),
            Item("Write a disk\u{2026}", Command::GwWrite),
            Line,
            Item("Drive info", Command::GwInfo),
            Item("Clean the heads\u{2026}", Command::GwClean),
            Item("Measure the drive's speed", Command::GwRpm),
            Item("Erase a disk\u{2026}", Command::GwErase),
            Line,
            Item("Set up Greaseweazle\u{2026}", Command::GwSetup),
        ];

pub(super) const AMIGA: &[Entry] = &[
            Item("Hardware registers and copper lists", Command::AmigaHardware),
            Item("Bitplane, sprite and bob converter", Command::AmigaBitplanes),
            Item("Blitter minterms", Command::BlitterMinterms),
            Item("NDK (code hints)\u{2026}", Command::AmigaNdk),
            Item("AutoDoc reader", Command::AutoDocs),
            Item("Crunchers and music\u{2026}", Command::AmigaTools),
            Item("Workbench icon\u{2026}", Command::AmigaIcon),
            Item("Boot disk with no file system (trackmo)", Command::AmigaBootDisk),
            Line,
            Item("New Amiga C project\u{2026}", Command::AmigaNewProject),
            Item("Import an Amiga C project\u{2026}", Command::AmigaImportProject),
            Item("Bring the makefiles up to date", Command::AmigaMakefiles),
            Line,
            Item("Check the catalog's translations", Command::CatalogCheck),
            Item("Make the catalogs and the strings' header", Command::CatalogMake),
            Item("Make the catalogs with FlexCat", Command::CatalogFlexCat),
            Item("New translation, or fill one in\u{2026}", Command::CatalogTranslation),
            Line,
            Item("How To Code: writing Amiga demos", Command::HowToCode),
            Item("Copy How To Code's examples to a folder\u{2026}", Command::HowToCodeExamples),
            Item("The AAA Programming Manual", Command::AaaManual),
            Item("Copy the AAA manual's examples to a folder\u{2026}", Command::AaaManualExamples),
        ];

pub(super) const ATARI_2600: &[Entry] = &[
            Item("Sprites and playfield", Command::Atari2600Graphics),
            Line,
            Item("How To Code: the Atari 2600", Command::HowToCode2600),
            Item("Copy How To Code's 2600 examples to a folder\u{2026}", Command::HowToCode2600Examples),
        ];

pub(super) const ACORN: &[Entry] = &[
            Item("Mode 7 teletext editor", Command::Mode7Editor),
            Line,
            Item("How To Code: the BBC Micro and the Electron", Command::HowToCodeBbc),
            Item("Copy How To Code's BBC Micro examples to a folder\u{2026}", Command::HowToCodeBbcExamples),
        ];

/// Apple's machines: the Macintosh, switched on with no disk in front.
pub(super) const APPLE: &[Entry] = &[Item("Macintosh", Command::Macintosh)];

pub(super) const FANTASY: &[Entry] = &[Item("Cart's sprites, map and sounds", Command::CartView)];

pub(super) const ATARI_ST: &[Entry] = &[
            Item("Hardware registers and TOS calls", Command::AtariHardware),
            Item("Picture, sprite and font converter", Command::StPictures),
            Item("STE blitter", Command::AtariBlitter),
            Item("MFP timers", Command::AtariTimers),
            Item("Music, packers and YM2149\u{2026}", Command::StTools),
            Line,
            Item("Profile in Hatari", Command::HatariProfile),
            Item("Make a bootable ST floppy\u{2026}", Command::StFloppy),
        ];

pub(super) const C64: &[Entry] = &[
            Item("VIC-II, SID, CIA and KERNAL guide", Command::C64Hardware),
            Item("Picture, sprite and charset converter", Command::C64Pictures),
            Item("Raster line calculator", Command::C64RasterLines),
            Item("Raster interrupts (stable, chained)", Command::C64RasterIrqs),
            Item("SID music and packers\u{2026}", Command::C64Tools),
            Check("Cycle counts beside 6502, Z80, 6809 and 68000 code", Flag::CycleCounts),
        ];

pub(super) const DRAGON: &[Entry] = &[Item("Dragon DOS disk\u{2026}", Command::DragonDisk)];

/// The first computers, built in for teaching: each one's starters, run with F9 on the machine itself.
pub(super) const EARLY: &[Entry] = &[Item("Manchester Baby (SSEM, 1948): Kilburn's first program", Command::NewUsual("Manchester Baby (SSEM, 1948): Kilburn's first program")), Item("Manchester Baby (SSEM, 1948): a first program", Command::NewUsual("Manchester Baby (SSEM, 1948): a first program")), Item("EDSAC (1949): Wilkes's table of squares", Command::NewUsual("EDSAC (1949): Wilkes's table of squares")), Item("EDSAC (1949): a first program (Initial Orders 2)", Command::NewUsual("EDSAC (1949): a first program (Initial Orders 2)")), Item("PDP-8 (1965): hello on the Teletype (PAL)", Command::NewUsual("PDP-8 (1965): hello on the Teletype (PAL)")), Item("PDP-8 (1965): echo the keyboard (PAL)", Command::NewUsual("PDP-8 (1965): echo the keyboard (PAL)"))];

pub(super) const SPECTRUM: &[Entry] = &[
            // Typing and seeing Spectrum BASIC: they're the Spectrum's, not about turning a listing into a file.
            Keyed("Spectrum GRAPH mode", Command::GraphMode, "Ctrl+Shift+9"),
            Item("Spectrum UDG pictures from\u{2026}", Command::UdgPictures),
            Line,
            Item("Screen designer", Command::ScreenDesigner),
            Item("Next Layer 2 painter", Command::NextPainter),
            Line,
            Item("How To Code: the ZX Spectrum", Command::HowToCodeSpectrum),
            Item("Copy How To Code's Spectrum examples to a folder\u{2026}", Command::HowToCodeSpectrumExamples),
        ];

pub(super) const TASKS: &[Entry] = &[
            Entry::Live("Run", Live::Tasks),
            Line,
            Keyed("Build", Command::BuildTask, "Ctrl+Shift+B"),
            Keyed("Test", Command::TestTask, "Ctrl+; A"),
            Item("Test the assembly routines (Z80, 6502)", Command::AssemblyTests),
            Item("Outdated packages\u{2026}", Command::OutdatedPackages),
            Keyed("Send the HTTP request at the cursor", Command::SendRequest, "Ctrl+Alt+R"),
            Item("Clear the HTTP cookies", Command::HttpClearCookies),
            Item("Edit the project's tasks\u{2026}", Command::EditTasks),
            Item("Microcontroller flashing\u{2026}", Command::FlashSettings),
        ];

pub(super) const GIT: &[Entry] = &[
            Keyed("Source control", Command::SourceControl, "Ctrl+Shift+G"),
            Item("Compare with the last commit", Command::GitCompareHead),
            Item("History of this file\u{2026}", Command::GitHistory),
            Check("Show who changed each line", Flag::GitBlame),
            Item("Put the change at the cursor in the next commit", Command::GitStageChange),
            Item("Put the selected lines in the next commit", Command::GitStageSelection),
            Item("Move the change at the cursor to another list\u{2026}", Command::GitMoveToList),
            Item("Undo the change at the cursor", Command::GitUndoChange),
            Item("Undo the changes on the selected lines", Command::GitUndoSelection),
            Line,
            Item("Resolve in merge\u{2026}", Command::ResolveInMerge),
            Item("Merge three files\u{2026}", Command::Merge),
            Item("Use Limoniter for Git diff and merge", Command::GitUseTools),
            Item("Stop using Limoniter for Git", Command::GitStopTools),
            Line,
            Item("Git wizard\u{2026}", Command::GitWizard),
            Item("Copy a project from online (clone)\u{2026}", Command::GitClone),
        ];

pub(super) const ASSISTANT: &[Entry] = &[
            Check("Assistant panel", Flag::AssistantPanel),
            Line,
            Keyed("Fix\u{2026}", Command::Assist(assistant::Task::Fix), "Ctrl+Shift+A"),
            Item("Clean up\u{2026}", Command::Assist(assistant::Task::CleanUp)),
            Item("Write code\u{2026}", Command::Assist(assistant::Task::Write)),
            Item("Explain\u{2026}", Command::Assist(assistant::Task::Explain)),
            Item("Ask about it\u{2026}", Command::Assist(assistant::Task::Ask)),
            Line,
            Check("Finish my code as I type (AI completion)", Flag::Ghost(GhostSwitch::On)),
            Check("In this language", Flag::Ghost(GhostSwitch::Language)),
            Check("In this project", Flag::Ghost(GhostSwitch::Project)),
        ];

pub(super) const RUN: &[Entry] = &[
            Keyed("Run a command\u{2026}", Command::RunTool, "Ctrl+F5"),
            Item("Stop it", Command::StopTool),
            Keyed("Debug (Python, PHP, C, C++, Rust)", Command::StartDebugging, "F5"),
            Item("Debug PHP from a page in the browser", Command::DebugPhpListen),
            Item("Debug with a VS Code setup\u{2026}", Command::DebugVscodeSetup),
            Keyed("Step back", Command::DebugStepBack, "Shift+F10"),
            Line,
            Item("Serve this folder in a browser (live server)", Command::ServeFolder),
            Check("Open web pages in Limoniter's own browser window", Flag::OwnBrowser),
            Item("Limoniter command in WSL\u{2026}", Command::WslCommands),
            Line,
            Check("Output panel", Flag::OutputWindow),
        ];

/// Jupyter notebooks: running cells and changing them. In a notebook's own tab Shift+Enter, Ctrl+Enter and the
/// command-mode letters do the same.
pub(super) const NOTEBOOK: &[Entry] = &[
    Keyed("Run cell and go to the next", Command::Notebook(NotebookAct::RunCell), "Shift+Enter"),
    Keyed("Run cell and stay", Command::Notebook(NotebookAct::RunCellStay), "Ctrl+Enter"),
    Keyed("Run cell and add one below", Command::Notebook(NotebookAct::RunCellInsert), "Alt+Enter"),
    Line,
    Item("Run all cells", Command::Notebook(NotebookAct::RunAll)),
    Item("Run all cells above", Command::Notebook(NotebookAct::RunAbove)),
    Item("Run this cell and all below", Command::Notebook(NotebookAct::RunBelow)),
    Line,
    Item("Interrupt the kernel", Command::Notebook(NotebookAct::Interrupt)),
    Item("Restart the kernel", Command::Notebook(NotebookAct::Restart)),
    Item("Restart the kernel and run all cells", Command::Notebook(NotebookAct::RestartRunAll)),
    Line,
    Item("Clear this cell's output", Command::Notebook(NotebookAct::ClearCellOutput)),
    Item("Clear all outputs", Command::Notebook(NotebookAct::ClearOutputs)),
    Item("Hide or show this cell's output", Command::Notebook(NotebookAct::ToggleOutput)),
    Line,
    Item("Add a cell above", Command::Notebook(NotebookAct::InsertAbove)),
    Item("Add a cell below", Command::Notebook(NotebookAct::InsertBelow)),
    Item("Delete this cell", Command::Notebook(NotebookAct::Delete)),
    Item("Move this cell up", Command::Notebook(NotebookAct::MoveUp)),
    Item("Move this cell down", Command::Notebook(NotebookAct::MoveDown)),
    Keyed("Split this cell at the cursor", Command::Notebook(NotebookAct::Split), "Ctrl+Shift+-"),
    Item("Join this cell with the next", Command::Notebook(NotebookAct::Join)),
    Line,
    Item("Make this cell code", Command::Notebook(NotebookAct::ToCode)),
    Item("Make this cell Markdown", Command::Notebook(NotebookAct::ToMarkdown)),
    Item("Make this cell raw text", Command::Notebook(NotebookAct::ToRaw)),
    Line,
    Item("Compare with the last commit, cell by cell", Command::Notebook(NotebookAct::CompareLast)),
    Item("Compare with the last commit, with outputs", Command::Notebook(NotebookAct::CompareLastWithOutputs)),
];

/// Databases: SQL run from the editor on the connection chosen for the file, and the connections themselves.
pub(super) const DATABASE: &[Entry] = &[
    Keyed("Run the statement at the cursor", Command::Database(DatabaseAct::Run), "Ctrl+Enter"),
    Item("Stop the query", Command::Database(DatabaseAct::Stop)),
    Line,
    Item("Add a connection\u{2026}", Command::Database(DatabaseAct::Add)),
    Check("Database panel", Flag::Panel(PanelFlag::Database)),
];
/// Python and R: the console beside the editor, a script's `# %%` cells, environments, and knitting.
pub(super) const PYTHON_R: &[Entry] = &[
            Keyed("Send the line or selection to the console", Command::PyR(PyAction::SendToConsole), "Ctrl+Enter"),
            Keyed("Run the cell", Command::PyR(PyAction::RunCell), "Ctrl+Shift+Enter"),
            Item("Run the cells above, and this one", Command::PyR(PyAction::RunCellsAbove)),
            Item("Run all cells", Command::PyR(PyAction::RunAllCells)),
            Line,
            Check("Console", Flag::Panel(PanelFlag::Console)),
            Item("Interrupt the console", Command::PyR(PyAction::InterruptConsole)),
            Item("Restart the console", Command::PyR(PyAction::RestartConsole)),
            Item("Clear the console", Command::PyR(PyAction::ClearConsole)),
            Line,
            Item("Make a Python environment (.venv)", Command::PyR(PyAction::MakeEnvironment)),
            Item("Install the project's packages", Command::PyR(PyAction::InstallPackages)),
            Item("Look for Python environments again", Command::PyR(PyAction::FindEnvironments)),
            Line,
            Item("Knit / Render to HTML", Command::PyR(PyAction::KnitRender)),
        ];

/// The chores of keeping old PHP working, and checking and running it.
pub(super) const PHP: &[Entry] = &[
            Item("Short tags made long\u{2026}", Command::Php(PhpAction::LongTags)),
            Item("Fix \u{201C}headers already sent\u{201D}\u{2026}", Command::Php(PhpAction::HeadersSent)),
            Item("array() to []\u{2026}", Command::Php(PhpAction::ShortArrays)),
            Item("PHP 7 and 8 upgrade check\u{2026}", Command::Php(PhpAction::Upgrade)),
            Item("Old Latin-1 and Windows-1252 files made UTF-8\u{2026}", Command::Php(PhpAction::Utf8)),
            Line,
            Item("Check this file (php -l)", Command::Php(PhpAction::LintNow)),
            Check("Check each PHP file as it's saved", Flag::PhpLintOnSave),
            Line,
            Item("Run as a script", Command::Php(PhpAction::RunScript)),
            Item("Serve the folder and open it in the browser", Command::Php(PhpAction::Serve)),
            Item("Stop serving", Command::Php(PhpAction::StopServing)),
        ];

pub(super) const MACROS: &[Entry] = &[
            Keyed("Record or stop", Command::RecordMacro, "Ctrl+Shift+R"),
            Keyed("Play", Command::PlayMacro, "Ctrl+Shift+Alt+P"),
            Item("Play several times\u{2026}", Command::PlayMacroTimes),
            Entry::Live("Play a saved macro", Live::Macros),
            Line,
            Item("Load\u{2026}", Command::LoadMacro),
            Check("Macros panel", Flag::Panel(PanelFlag::Macros)),
        ];

pub(super) const SCRIPTS: &[Entry] = &[Entry::Live("Run", Live::Scripts), Line, Item("New script\u{2026}", Command::NewScript), Item("Load\u{2026}", Command::LoadScript), Check("Scripts panel", Flag::Panel(PanelFlag::Scripts))];

pub(super) const ADD_ONS: &[Entry] = &[Entry::Live("Commands", Live::AddOns), Line, Item("Manage add-ons\u{2026}", Command::ManageAddOns), Item("New add-on\u{2026}", Command::NewAddOn)];

pub(super) const PROJECT: &[Entry] = &[
            Item("Open a folder as a project\u{2026}", Command::OpenFolder),
            Item("Open a remote folder as a project\u{2026}", Command::OpenRemoteFolder),
            Item("Open a ZIP as a project\u{2026}", Command::OpenZipProject),
            Item("Open a project from a web address (a ZIP or Git)\u{2026}", Command::OpenWebProject),
            Item("New project\u{2026}", Command::ProjectNew),
            Item("New manuscript (novel)\u{2026}", Command::NewManuscript),
            Item("Rebuild a program\u{2026}", Command::RebuildNewProject),
            Item("New Amiga C project\u{2026}", Command::AmigaNewProject),
            Item("Import an Amiga C project\u{2026}", Command::AmigaImportProject),
            Item("Open project\u{2026}", Command::ProjectOpen),
            Entry::Live("Open recent", Live::RecentProjects),
            Entry::Live("Save files by themselves", Live::ProjectAutosave),
            Item("Close project", Command::ProjectClose),
            Item("Switch to project\u{2026}", Command::ProjectSwitch),
            Item("Switch to no project", Command::ProjectNone),
            Keyed("Next project", Command::ProjectNext, "Ctrl+Alt+O"),
            Item("All projects' tabs", Command::ProjectAll),
            Item("Project settings\u{2026}", Command::ProjectSettings),
            Line,
            Item("Add this file", Command::ProjectAddActive),
            Item("New from a template\u{2026}", Command::NewFromTemplate(0)),
            Item("Save this file as a template\u{2026}", Command::SaveAsTemplate),
            Item("Add files\u{2026}", Command::ProjectAddFiles),
            Item("Add a folder\u{2026}", Command::ProjectAddFolder),
            Item("Add a .gitignore\u{2026}", Command::Assets(crate::app::assets_host::Action::AddGitignore)),
            Item("Add a licence\u{2026}", Command::Assets(crate::app::assets_host::Action::AddLicence)),
            Line,
            Item("Fetch the server's changes", Command::RemoteProjectFetch),
            Item("Sync with the server\u{2026}", Command::RemoteProjectSync),
            Item("Open a terminal here", Command::RemoteProjectTerminal),
            Line,
            Item("Back up", Command::ProjectBackup),
            Item("Restore from a backup\u{2026}", Command::ProjectRestore),
            Check("Project panel", Flag::Panel(PanelFlag::Project)),
            Check("Files changing", Flag::Panel(PanelFlag::FilesChanging)),
        ];

/// Retro, Run on: the machines to run the file in front on, and what can be done with one while it runs.
pub(super) const RUN_ON: &[Entry] = &[
            Entry::Live("Machines", Live::Machines),
            Line,
            Item("Its memory", Command::MachineMemory),
            Item("Trainer\u{2026}", Command::Trainer),
            Item("Its screen as text", Command::MachineScreen),
            Item("Take its BASIC program", Command::MachineBasicOut),
            Item("Put this listing into it", Command::MachineBasicIn),
            Line,
            Item("Stop running", Command::StopRunning),
            Line,
            Item("Assemble and save", Command::AssembleAndSave),
            Item("Assemble and save as binary\u{2026}", Command::AssembleBinary),
            Item("Profile in Hatari", Command::HatariProfile),
            Item("Make a bootable ST floppy\u{2026}", Command::StFloppy),
        ];

/// Retro, Set up: the assemblers, compilers, emulators and devices, and the Amiga's and the Next's own setting up.
pub(super) const SET_UP: &[Entry] = &[
            Item("Assemblers\u{2026}", Command::ChooseAssembler),
            Item("Compilers\u{2026}", Command::Compilers),
            Item("Devices and emulators\u{2026}", Command::ManageDevices),
            Line,
            Item("Amiga NDK (code hints)\u{2026}", Command::AmigaNdk),
            Item("Amiga crunchers and music\u{2026}", Command::AmigaTools),
            Item("Set up the Amiga\u{2026}", Command::AmigaSetup),
            Item("Get BIOS files\u{2026}", Command::GetBios),
            Item("Scan for boot-block viruses\u{2026}", Command::ScanBootBlocks),
            Sub("Boot block brainfile", BRAINFILE),
            Line,
            Item("Install NextSync on the Next's SD card\u{2026}", Command::NextInstall),
            Item("Check for a newer OpticOS ROM", Command::CheckOpticos),
        ];

/// Retro, Machines: saved machines with their own disks, which F9 can run a program on (see `machine_host`).
pub(super) const MACHINES: &[Entry] = &[Item("New machine\u{2026}", Command::NewMachine), Item("Tests for the built-in PCs\u{2026}", Command::PcTests), Item("Open, copy, rename or delete\u{2026}", Command::Machines), Check("Machines panel", Flag::MachinesPanel)];

/// Retro, Set up, Boot block brainfile: as its row in Settings.
pub(super) const BRAINFILE: &[Entry] = &[Item("Get it\u{2026}", Command::GetBrainfile), Item("Choose file\u{2026}", Command::ChooseBrainfile), Item("Use none", Command::NoBrainfile)];

pub(super) const SEND_TO: &[Entry] = &[Entry::Live("Devices", Live::Devices), Line, Keyed("Send again", Command::SendAgain, "Ctrl+Alt+S"), Keyed("Send and run on the Next", Command::SendAndRun, "Ctrl+Shift+Alt+S"), Item("Manage devices\u{2026}", Command::ManageDevices)];

/// The How To Code guides and the AAA manual, in Retro and in Help.
pub(super) const HOW_TO_CODE: &[Entry] = &[Item("Writing Amiga demos", Command::HowToCode), Item("The AAA Programming Manual", Command::AaaManual), Item("The ZX Spectrum", Command::HowToCodeSpectrum), Item("The Atari 2600", Command::HowToCode2600), Item("The BBC Micro and the Electron", Command::HowToCodeBbc)];

/// File, This file: the file in front itself, rather than its text.
pub(super) const THIS_FILE: &[Entry] = &[
            Item("Rename\u{2026}", Command::RenameFile),
            Item(crate::trash::MOVE_TO_BIN, Command::MoveToBin),
            Item(crate::platform::SHOW_IN_FILE_MANAGER, Command::ShowInExplorer),
            Item("Copy the file's path", Command::CopyPath),
            Line,
            Item("Open in its usual program", Command::OpenWithDefault),
            Item("Open with Limonite Paint", Command::Paint(PaintAct::OpenThis)),
            Item("Open in the sound editor", Command::Sound(SoundCmd::OpenThis)),
            Item("Open as ZX Spectrum UDGs or a font (raw bytes)", Command::OpenAsUdgs),
            Item("Reopen with another encoding\u{2026}", Command::ReopenAs),
            Line,
            Check("Read-only", Flag::ReadOnly),
            Item("Recover unsaved edits\u{2026}", Command::RecoverEdits),
            Item("Split into parts\u{2026}", Command::SplitFile),
            Line,
            Item("Encrypt with a password\u{2026}", Command::EncryptFile),
            Item("Remove the password\u{2026}", Command::DecryptFile),
        ];

pub(super) const LAYOUTS: &[Entry] = &[Entry::Live("Use", Live::Layouts), Line, Item("Save this layout\u{2026}", Command::SaveLayout), Sub("Delete", &[Entry::Live("Delete a layout", Live::DeleteLayouts)])];

/// File, Export: the open file made into something else: a picture, a PDF, a script for Final Draft, a document in
/// another format, a compiled manuscript, a tape's sound, or a tokenised program and back.
pub(super) const EXPORT: &[Entry] = &[
            Item("Code as a picture\u{2026}", Command::CodePicture),
            Item("Picture as PNG\u{2026}", Command::SavePictureAsPng),
            Item("Preview as PDF\u{2026}", Command::SavePreviewAsPdf),
            Item("Script as PDF\u{2026}", Command::SaveScriptPdf),
            Item("Script as Final Draft\u{2026}", Command::SaveScriptFdx),
            Item("Open as a document (visual editing)", Command::OpenAsDocument),
            Item("Read as a document\u{2026}", Command::ReadAsDocument),
            Sub("Document as", SAVE_DOCUMENT_AS),
            Line,
            Item("Compile manuscript\u{2026}", Command::CompileManuscript),
            Item("Make its tape sound (WAV)", Command::TapeSound),
            Sub("Tokenised BASIC", TOKENISED_BASIC),
            Item("Open the BASIC listing as text", Command::OpenBasicListing),
        ];

/// File, Open recent: the recent projects and files, with their tabs, then the tabs closed lately.
pub(super) const OPEN_RECENT: &[Entry] = &[
            Entry::Live("Open recent", Live::RecentFiles),
            Line,
            Entry::Live("Recently closed", Live::RecentlyClosed),
            Keyed("Reopen closed tab", Command::ReopenClosed, "Ctrl+Shift+T"),
        ];

/// File, Open remote: files, folders and terminals on other computers.
pub(super) const OPEN_REMOTE: &[Entry] = &[
            Item("A file from the web (http/https)\u{2026}", Command::OpenUrl),
            Item("A file on a server (SFTP or FTP)\u{2026}", Command::OpenRemote),
            Item("A folder on a server as a project\u{2026}", Command::OpenRemoteFolder),
            Item("A project from a web address (ZIP or Git)\u{2026}", Command::OpenWebProject),
            Item("A terminal on a server (SSH)\u{2026}", Command::OpenSshTerminal),
        ];

/// File, Open retro: what the older machines kept their files on, their music, and the software catalogue (ZXDB, the
/// checksum lists, Atari Legend, the demoscene archive and the person's own collection).
pub(super) const OPEN_RETRO: &[Entry] = &[
            Item("From a sound file or a microphone (a tape)\u{2026}", Command::OpenFromAudio),
            Item("From a floppy disk (Greaseweazle)\u{2026}", Command::GwRead),
            Item("A module from Modland\u{2026}", Command::OpenModuleOnline),
            Item("From the software catalogue\u{2026}", Command::CatalogueSearch),
            Item("From ZXDB\u{2026}", Command::CatalogueSearchZxdb),
        ];

/// File, Open a link: a link of a kind that Limoniter knows what to do with.
pub(super) const OPEN_LINK: &[Entry] = &[
            Item("A mindat.org link\u{2026}", Command::OpenMindatLink),
            Item("Join a team with an invite\u{2026}", Command::Team(TeamAct::Join)),
        ];

/// File, Save elsewhere: the file in front put somewhere other than this computer's disks.
pub(super) const SAVE_ELSEWHERE: &[Entry] = &[
            Item("To a server (SFTP or FTP)\u{2026}", Command::SaveRemote),
            Item("To a floppy disk (Greaseweazle)\u{2026}", Command::GwWrite),
        ];

/// View, Show as: the file in front shown as something other than plain text.
pub(super) const SHOW_AS: &[Entry] = &[
            Keyed("Table view (CSV, TSV)", Command::ToggleTable, "F6"),
            Item("Data viewer", Command::OpenInDataViewer),
            Item("Notebook as text", Command::Notebook(NotebookAct::AsText)),
            Line,
            Sub("Preview", PREVIEW),
            Sub("Hex", HEX),
        ];

/// View, Tabs: how the open files are shown.
pub(super) const TABS: &[Entry] = &[
            Check("File tabs", Flag::FileTabs),
            Check("Tabs on one row that scrolls", Flag::TabsScroll),
            Check("Tabs down the side", Flag::SideTabs),
            Check("Side tabs on the right", Flag::SideTabsRight),
        ];

/// View, Bars: the toolbar, the ribbon and the status bar.
pub(super) const BARS: &[Entry] = &[
            Check("Toolbar", Flag::Toolbar),
            Item("Toolbar buttons\u{2026}", Command::ToolbarButtons),
            Line,
            Check("Ribbon", Flag::Ribbon),
            Keyed("Fold the ribbon to its tabs", Command::FoldRibbon, "Ctrl+F1"),
            Line,
            Check("Status bar", Flag::StatusBar),
            Check("What's playing in the status bar", Flag::Audioscape(AudioscapeFlag::NowPlaying)),
        ];

/// View, Writing: the views for writing, and typewriter scrolling and what distraction-free writing dims (see
/// `zen_host`).
pub(super) const WRITING: &[Entry] = &[
    Keyed("Distraction-free writing", Command::Words(WordsAction::DistractionFree), "Ctrl+K Z"),
    Keyed("Corkboard", Command::Corkboard, "Ctrl+K B"),
    Keyed("Outline of scenes", Command::ScenesOutline, "Ctrl+K L"),
    Line,
    Check("Typewriter scrolling when editing", Flag::Words(WordsSwitch::Typewriter)),
    Check("Typewriter line a third of the way down", Flag::Words(WordsSwitch::TypewriterThird)),
    Check("Typewriter scrolling in distraction-free writing", Flag::Words(WordsSwitch::ZenTypewriter)),
    Line,
    Check("Focus on the paragraph being written", Flag::Words(WordsSwitch::FocusParagraph)),
    Check("Focus on the sentence being written", Flag::Words(WordsSwitch::FocusSentence)),
];

/// While a Paint tab is in front the whole bar is Paint's: File, Edit, Picture, Layer, View, Prefs, Window and Help,
/// each holding only what a picture can use. (Brush, Mode, Colour and Effect join when their steps are built.)
pub(super) const PAINT_FILE: &[Entry] = &[
    Keyed("New picture\u{2026}", Command::Paint(PaintAct::New), "Ctrl+N"),
    Item("New tile map\u{2026}", Command::Paint(PaintAct::NewTileMap)),
    Item("New character set\u{2026}", Command::Paint(PaintAct::NewCharset)),
    Item("New LimAmp skin\u{2026}", Command::Paint(PaintAct::NewSkin)),
    Item("New LimAmp skin from the one in use\u{2026}", Command::Paint(PaintAct::NewSkinFromUse)),
    Item("Convert to\u{2026}", Command::Paint(PaintAct::ConvertTo)),
    Keyed("Open\u{2026}", Command::Open, "Ctrl+O"),
    Entry::Live("Open recent", Live::RecentFiles),
    Item("Open a Next screen\u{2026}", Command::Paint(PaintAct::Next(NextAct::Open))),
    Line,
    Keyed("Save", Command::Save, "Ctrl+S"),
    Keyed("Save as\u{2026}", Command::SaveAs, "Ctrl+Shift+S"),
    Item("Put back into the tags", Command::Paint(PaintAct::PutBackTags)),
    Item("Save into a disk image\u{2026}", Command::Paint(PaintAct::SaveIntoDisk)),
    Sub("Export", PAINT_EXPORT),
    Line,
    Keyed("Close", Command::CloseTab, "Ctrl+W"),
    Item("Close all", Command::CloseAll),
    Line,
    Keyed("Quit", Command::Quit, "Ctrl+Q"),
];

pub(super) const PAINT_EXPORT: &[Entry] = &[Item("Tile map source and binary files\u{2026}", Command::Paint(PaintAct::ExportTiles)), Item("Icon set\u{2026}", Command::Paint(PaintAct::ExportIcons)), Item("Raw image data\u{2026}", Command::Paint(PaintAct::ExportRaw)), Item("Machine file\u{2026}", Command::Paint(PaintAct::ExportMachine)), Item("Amiga sprites\u{2026}", Command::Paint(PaintAct::ExportSprites)), Item("SHAM picture\u{2026}", Command::Paint(PaintAct::ExportSham)), Item("SVG picture\u{2026}", Command::Paint(PaintAct::ExportSvg)), Item("PDF\u{2026}", Command::Paint(PaintAct::ExportPdf)), Sub("Spectrum Next", PAINT_NEXT_EXPORT)];

/// File, Export, Spectrum Next: what the Layer 2 painter saved.
pub(super) const PAINT_NEXT_EXPORT: &[Entry] = &[
    Item("Next picture (.nxi)\u{2026}", Command::Paint(PaintAct::Next(NextAct::SaveNxi))),
    Item("The pixels and the palette apart (.sl2 or .slr, and .nxp)\u{2026}", Command::Paint(PaintAct::Next(NextAct::SavePixels))),
    Item("BMP\u{2026}", Command::Paint(PaintAct::Next(NextAct::SaveBmp))),
    Item("PNG\u{2026}", Command::Paint(PaintAct::Next(NextAct::SavePng))),
    Item("A Next program that shows it (.nex)\u{2026}", Command::Paint(PaintAct::Next(NextAct::SaveNex))),
    Item("All of them, with the sjasmplus source\u{2026}", Command::Paint(PaintAct::Next(NextAct::SaveAll))),
];

pub(super) const PAINT_EDIT: &[Entry] = &[
    Keyed("Undo", Command::Undo, "Ctrl+Z"),
    Keyed("Redo", Command::Redo, "Ctrl+Y"),
    Line,
    Keyed("Cut", Command::Paint(PaintAct::Cut), "Ctrl+X"),
    Keyed("Copy", Command::Paint(PaintAct::Copy), "Ctrl+C"),
    Keyed("Paste as a brush", Command::Paint(PaintAct::Paste), "Ctrl+V"),
    Item("Paste as a new layer", Command::Paint(PaintAct::PasteAsLayer)),
    Keyed("Clear the selection", Command::Paint(PaintAct::ClearSelection), "Delete"),
    Line,
    Keyed("Select all", Command::Paint(PaintAct::SelectAll), "Ctrl+A"),
    Keyed("Deselect", Command::Paint(PaintAct::Deselect), "Ctrl+D"),
    Keyed("Invert the selection", Command::Paint(PaintAct::InvertSelection), "Ctrl+Shift+I"),
    Item("Select colours not in the palette", Command::Paint(PaintAct::Select(SelectAct::NotInPalette))),
    Item("Select see-through pixels", Command::Paint(PaintAct::Select(SelectAct::SeeThrough))),
    Item("Select the layer's pixels", Command::Paint(PaintAct::Select(SelectAct::LayerPixels))),
    Item("Copy to a new layer", Command::Paint(PaintAct::Select(SelectAct::ToLayer(false)))),
    Item("Cut to a new layer", Command::Paint(PaintAct::Select(SelectAct::ToLayer(true)))),
    Keyed("Free transform", Command::Paint(PaintAct::FreeTransform), "Ctrl+T"),
];

/// Paint's Brush menu: what is done to the brush in hand.
pub(super) const PAINT_BRUSH: &[Entry] = &[
    Item("Load brush\u{2026}", Command::Paint(PaintAct::LoadBrush)),
    Item("Save brush\u{2026}", Command::Paint(PaintAct::SaveBrush)),
    Item("Save brush as PNG\u{2026}", Command::Paint(PaintAct::SaveBrushPng)),
    Line,
    Keyed("Restore", Command::Paint(PaintAct::Brush(BrushOp::Restore)), "B"),
    Sub("Spare brush", PAINT_SPARE),
    Sub("Size", PAINT_SIZE),
    Sub("Flip", PAINT_FLIP),
    Sub("Edge", PAINT_EDGE),
    Sub("Rotate", PAINT_ROTATE),
    Sub("Bend", PAINT_BEND),
    Sub("Handle", PAINT_HANDLE),
    Sub("Change colour", PAINT_BRUSH_COLOUR),
    Item("Remap to the palette", Command::Paint(PaintAct::Brush(BrushOp::Remap))),
    Line,
    Item("Spacing\u{2026}", Command::Paint(PaintAct::SpacingBox)),
    Item("Airbrush size and flow\u{2026}", Command::Paint(PaintAct::AirbrushBox)),
];

pub(super) const PAINT_SPARE: &[Entry] = &[Keyed("Brush to spare", Command::Paint(PaintAct::Brush(BrushOp::ToSpare)), "Alt+N"), Keyed("Swap brush and spare", Command::Paint(PaintAct::Brush(BrushOp::SwapSpare)), "Alt+B")];

pub(super) const PAINT_SIZE: &[Entry] = &[
    Keyed("Stretch", Command::Paint(PaintAct::Brush(BrushOp::Transform)), "Z"),
    Keyed("Halve", Command::Paint(PaintAct::Brush(BrushOp::Halve)), "h"),
    Keyed("Double", Command::Paint(PaintAct::Brush(BrushOp::Double)), "H"),
    Keyed("Double horizontally", Command::Paint(PaintAct::Brush(BrushOp::DoubleWide)), "X"),
    Keyed("Double vertically", Command::Paint(PaintAct::Brush(BrushOp::DoubleHigh)), "Y"),
];

pub(super) const PAINT_FLIP: &[Entry] = &[Keyed("Horizontally", Command::Paint(PaintAct::Brush(BrushOp::FlipX)), "x"), Keyed("Vertically", Command::Paint(PaintAct::Brush(BrushOp::FlipY)), "y")];

pub(super) const PAINT_EDGE: &[Entry] = &[Keyed("Outline", Command::Paint(PaintAct::Brush(BrushOp::Outline)), "o"), Keyed("Trim", Command::Paint(PaintAct::Brush(BrushOp::Trim)), "O")];

pub(super) const PAINT_ROTATE: &[Entry] = &[
    Keyed("90 degrees", Command::Paint(PaintAct::Brush(BrushOp::Rotate90)), "z"),
    Keyed("Any angle, shear and skew", Command::Paint(PaintAct::Brush(BrushOp::Transform)), "Ctrl+T"),
];

pub(super) const PAINT_BEND: &[Entry] = &[Item("Bend up and down", Command::Paint(PaintAct::Brush(BrushOp::BendColumns))), Item("Bend sideways", Command::Paint(PaintAct::Brush(BrushOp::BendRows))), Line, Item("Bend by\u{2026}", Command::Paint(PaintAct::BendBox))];

pub(super) const PAINT_HANDLE: &[Entry] = &[
    Keyed("Centre", Command::Paint(PaintAct::Brush(BrushOp::HandleCentre)), "Alt+S"),
    Keyed("Top left corner", Command::Paint(PaintAct::Brush(BrushOp::HandleCorner(0))), "Alt+X"),
    Item("Top right corner", Command::Paint(PaintAct::Brush(BrushOp::HandleCorner(1)))),
    Item("Bottom left corner", Command::Paint(PaintAct::Brush(BrushOp::HandleCorner(2)))),
    Keyed("Bottom right corner", Command::Paint(PaintAct::Brush(BrushOp::HandleCorner(3))), "Alt+Y"),
    Keyed("Place", Command::Paint(PaintAct::Brush(BrushOp::HandlePlace)), "Alt+Z"),
];

pub(super) const PAINT_BRUSH_COLOUR: &[Entry] = &[
    Item("Background to foreground", Command::Paint(PaintAct::Brush(BrushOp::BackgroundToForeground))),
    Item("Swap background and foreground", Command::Paint(PaintAct::Brush(BrushOp::SwapColours))),
    Item("Make the background see-through", Command::Paint(PaintAct::Brush(BrushOp::MakeBackgroundSeeThrough))),
];

/// Paint's Mode menu: how a brush paints. (The other modes join when they are built.)
pub(super) const PAINT_MODE: &[Entry] = &[
    Keyed("Matte", Command::Paint(PaintAct::SetMode(PaintMode::Matte)), "F1"),
    Keyed("Color", Command::Paint(PaintAct::SetMode(PaintMode::Color)), "F2"),
    Keyed("Replace", Command::Paint(PaintAct::SetMode(PaintMode::Replace)), "F3"),
    Line,
    Item("Paint cell colours", Command::Paint(PaintAct::CellTool)),
    Item("Select cells", Command::Paint(PaintAct::Cells(CellAct::SelectCells))),
    Item("Drawing colours the cells", Command::Paint(PaintAct::Cells(CellAct::ColourCells))),
    Item("FLASH for the cells painted", Command::Paint(PaintAct::Cells(CellAct::Flash))),
    Line,
    Item("Edit HAM values", Command::Paint(PaintAct::HamValues(true))),
    Item("Edit colours", Command::Paint(PaintAct::HamValues(false))),
];

pub(super) const PAINT_PICTURE: &[Entry] = &[
    Item("Clear the layer", Command::Paint(PaintAct::Clear)),
    Item("Crop to selection", Command::Paint(PaintAct::CropSelection)),
    Item("Crop to the picture", Command::Paint(PaintAct::CropPicture)),
    Item("Resize\u{2026}", Command::Paint(PaintAct::Resize)),
    Item("Canvas size\u{2026}", Command::Paint(PaintAct::CanvasSize)),
    Keyed("Effects\u{2026}", Command::Paint(PaintAct::Effects), "Ctrl+E"),
    Item("Remove stray pixels\u{2026}", Command::Paint(PaintAct::StrayPixels)),
    Item("Reduce colours\u{2026}", Command::Paint(PaintAct::Reduce)),
    Item("Increase colours\u{2026}", Command::Paint(PaintAct::Increase)),
    Item("Shared palette\u{2026}", Command::Paint(PaintAct::SharedPalette)),
    Item("Re-encode HAM\u{2026}", Command::Paint(PaintAct::HamReencode)),
    Line,
    Sub("The cells selected, or the whole screen", PAINT_CELLS),
    Sub("Scroll the screen round", PAINT_SCROLL),
    Item("Recolour: the left colour made the right one", Command::Paint(PaintAct::Next(NextAct::Recolour))),
    Sub("Next screen mode", PAINT_NEXT_MODE),
    Item("Normalise the cells' colour order", Command::Paint(PaintAct::NormaliseCells)),
    Line,
    Keyed("Choose font\u{2026}", Command::Paint(PaintAct::ChooseFont), "T"),
    Keyed("Grid", Command::Paint(PaintAct::Grid), "g"),
    Item("Show the grid", Command::Paint(PaintAct::ShowGrid)),
    Item("Grid settings\u{2026}", Command::Paint(PaintAct::GridSettings)),
    Keyed("Symmetry", Command::Paint(PaintAct::Symmetry), "/"),
    Item("Symmetry settings\u{2026}", Command::Paint(PaintAct::SymmetrySettings)),
];

/// Picture, The cells selected, or the whole screen: the Spectrum screen designer's cell commands.
pub(super) const PAINT_CELLS: &[Entry] = &[
    Item("Copy cells", Command::Paint(PaintAct::Cells(CellAct::Copy))),
    Item("Cut cells", Command::Paint(PaintAct::Cells(CellAct::Cut))),
    Item("Paste cells (then click where the top left cell goes)", Command::Paint(PaintAct::Cells(CellAct::Paste))),
    Line,
    Item("Flip cells \u{2194}", Command::Paint(PaintAct::Cells(CellAct::FlipAcross))),
    Item("Flip cells \u{2195}", Command::Paint(PaintAct::Cells(CellAct::FlipDown))),
    Item("Invert the cells' pixels", Command::Paint(PaintAct::InvertCells)),
    Item("Swap INK and PAPER, keeping the look", Command::Paint(PaintAct::SwapCells)),
    Item("Clear cells to PAPER", Command::Paint(PaintAct::Cells(CellAct::Clear))),
];

/// Picture, Scroll the screen round: a pixel (the bitmap alone) or a cell (with its colours) at a time.
pub(super) const PAINT_SCROLL: &[Entry] = &[
    Keyed("Left a pixel", Command::Paint(PaintAct::Cells(CellAct::Scroll(-1, 0, false))), "Ctrl+Alt+Left"),
    Keyed("Right a pixel", Command::Paint(PaintAct::Cells(CellAct::Scroll(1, 0, false))), "Ctrl+Alt+Right"),
    Keyed("Up a pixel", Command::Paint(PaintAct::Cells(CellAct::Scroll(0, -1, false))), "Ctrl+Alt+Up"),
    Keyed("Down a pixel", Command::Paint(PaintAct::Cells(CellAct::Scroll(0, 1, false))), "Ctrl+Alt+Down"),
    Line,
    Keyed("Left a cell", Command::Paint(PaintAct::Cells(CellAct::Scroll(-1, 0, true))), "Ctrl+Alt+Shift+Left"),
    Keyed("Right a cell", Command::Paint(PaintAct::Cells(CellAct::Scroll(1, 0, true))), "Ctrl+Alt+Shift+Right"),
    Keyed("Up a cell", Command::Paint(PaintAct::Cells(CellAct::Scroll(0, -1, true))), "Ctrl+Alt+Shift+Up"),
    Keyed("Down a cell", Command::Paint(PaintAct::Cells(CellAct::Scroll(0, 1, true))), "Ctrl+Alt+Shift+Down"),
];

/// Picture, Next screen mode: the picture made into another of the Next's modes, keeping what fits, as a new picture.
pub(super) const PAINT_NEXT_MODE: &[Entry] = &[
    Item("Layer 2, 256\u{D7}192 in 256 colours", Command::Paint(PaintAct::Next(NextAct::Mode(NextMode::Layer2)))),
    Item("Layer 2, 320\u{D7}256 in 256 colours", Command::Paint(PaintAct::Next(NextAct::Mode(NextMode::Layer2Wide)))),
    Item("Layer 2, 640\u{D7}256 in 16 colours", Command::Paint(PaintAct::Next(NextAct::Mode(NextMode::Layer2Hi)))),
    Item("LoRes, 128\u{D7}96 in 256 colours", Command::Paint(PaintAct::Next(NextAct::Mode(NextMode::LoRes)))),
];

/// Paint's Palette menu: the library, several colours at once, and the dither.
pub(super) const PAINT_PALETTE: &[Entry] = &[
    Item("Palettes\u{2026}", Command::Paint(PaintAct::Palettes)),
    Item("Adjust these colours\u{2026}", Command::Paint(PaintAct::AdjustColours)),
    Item("Load palette file\u{2026}", Command::Paint(PaintAct::LoadPalette)),
    Item("Save palette\u{2026}", Command::Paint(PaintAct::SavePalette)),
    Line,
    Item("The Next's palette at reset", Command::Paint(PaintAct::Next(NextAct::ResetPalette))),
    Item("Open a Next palette (.nxp)\u{2026}", Command::Paint(PaintAct::Next(NextAct::OpenPalette))),
    Item("Save the Next palette (.nxp)\u{2026}", Command::Paint(PaintAct::Next(NextAct::SavePalette))),
    Line,
    Keyed("Dither", Command::Paint(PaintAct::DitherOn), "i"),
    Keyed("Invert the dither", Command::Paint(PaintAct::DitherInvert), "I"),
    Item("Dither pattern\u{2026}", Command::Paint(PaintAct::DitherBox)),
    Keyed("Fill Type\u{2026}", Command::Paint(PaintAct::FillType), "F"),
];

pub(super) const PAINT_LAYER: &[Entry] = &[
    Keyed("Layers panel", Command::Paint(PaintAct::ToggleLayers), "Ctrl+L"),
    Line,
    Item("New layer", Command::Paint(PaintAct::NewLayer)),
    Item("Place a picture\u{2026}", Command::Paint(PaintAct::PlacePicture)),
    Item("Place a picture, filling the selection\u{2026}", Command::Paint(PaintAct::PlacePictureFill)),
    Item("Duplicate layer", Command::Paint(PaintAct::DuplicateLayer)),
    Item("Delete layer", Command::Paint(PaintAct::DeleteLayer)),
    Item("Merge down", Command::Paint(PaintAct::MergeDown)),
    Item("Merge visible", Command::Paint(PaintAct::MergeVisible)),
    Item("Flatten image", Command::Paint(PaintAct::Flatten)),
    Sub("Mask", PAINT_MASK),
    Line,
    Item("Hide other layers", Command::Paint(PaintAct::HideOthers)),
    Item("Show all layers", Command::Paint(PaintAct::ShowAll)),
    Line,
    Item("Edit as bitplanes", Command::Paint(PaintAct::Plane(PlaneAct::Edit))),
    Item("Back to colours", Command::Paint(PaintAct::Plane(PlaneAct::Back))),
    Item("Show this plane alone", Command::Paint(PaintAct::Plane(PlaneAct::ShowAlone))),
    Item("Show colours", Command::Paint(PaintAct::Plane(PlaneAct::ShowColours))),
    Item("Clear this bitplane", Command::Paint(PaintAct::Plane(PlaneAct::Clear))),
    Item("Invert this bitplane", Command::Paint(PaintAct::Plane(PlaneAct::Invert))),
    Item("Copy this bitplane to\u{2026}", Command::Paint(PaintAct::Plane(PlaneAct::CopyTo))),
    Item("Swap bitplanes\u{2026}", Command::Paint(PaintAct::Plane(PlaneAct::Swap))),
];

/// Layer, Mask: the current layer's mask (also the Layers panel's Mask menu).
pub(super) const PAINT_MASK: &[Entry] = &[
    Item("Add mask: show all", Command::Paint(PaintAct::Mask(MaskAct::Add(MaskStart::ShowAll)))),
    Item("Add mask: hide all", Command::Paint(PaintAct::Mask(MaskAct::Add(MaskStart::HideAll)))),
    Item("Add mask from selection", Command::Paint(PaintAct::Mask(MaskAct::AddFromSelection))),
    Line,
    Item("Edit the mask", Command::Paint(PaintAct::Mask(MaskAct::Edit(true)))),
    Item("Edit the layer", Command::Paint(PaintAct::Mask(MaskAct::Edit(false)))),
    Item("Show the mask", Command::Paint(PaintAct::Mask(MaskAct::Show))),
    Item("Paint the mask in the colours' brightness", Command::Paint(PaintAct::Mask(MaskAct::Brightness))),
    Line,
    Item("Turn the mask off", Command::Paint(PaintAct::Mask(MaskAct::On(false)))),
    Item("Turn the mask on", Command::Paint(PaintAct::Mask(MaskAct::On(true)))),
    Item("Apply mask", Command::Paint(PaintAct::Mask(MaskAct::Apply))),
    Item("Delete mask", Command::Paint(PaintAct::Mask(MaskAct::Delete))),
];

pub(super) const PAINT_VIEW: &[Entry] = &[
    Keyed("Show page", Command::Paint(PaintAct::ShowPage), "S"),
    Keyed("Toolbox and title bar", Command::Paint(PaintAct::ToggleToolbox), "F10"),
    Item("History panel", Command::Paint(PaintAct::ToggleHistory)),
    Line,
    Item("Reference picture\u{2026}", Command::Paint(PaintAct::ReferencePicture)),
    Keyed("Show the reference picture", Command::Paint(PaintAct::ReferenceToggle), "Ctrl+Shift+R"),
    Line,
    Item("Cell grid", Command::Paint(PaintAct::CellGrid)),
    Item("Show cell colours", Command::Paint(PaintAct::CellColours)),
    Item("Show attributes only", Command::Paint(PaintAct::AttrsOnly)),
];

pub(super) const PAINT_HELP: &[Entry] = &[
    Keyed("Find a command\u{2026}", Command::CommandPalette, "Ctrl+Shift+P"),
    Item("How things work", Command::Help),
    Item("What's new in this version", Command::WhatsNew),
    Item("Check for a newer Limoniter", Command::CheckUpdates),
    Line,
    Item("About Limoniter", Command::About),
];

pub(super) const FILE: &[Entry] = &[
    Keyed("New", Command::New, "Ctrl+N"),
    Entry::Live("New as", Live::NewAs),
    Item("New disk or tape image\u{2026}", Command::NewImage),
    Line,
    Keyed("Open\u{2026}", Command::Open, "Ctrl+O"),
    Item("Open folder\u{2026}", Command::OpenFolder),
    Item("Open a ZIP as a project\u{2026}", Command::OpenZipProject),
    Sub("Open recent", OPEN_RECENT),
    Sub("Open remote", OPEN_REMOTE),
    Sub("Open retro", OPEN_RETRO),
    Sub("Open a link", OPEN_LINK),
    Line,
    Keyed("Save", Command::Save, "Ctrl+S"),
    Keyed("Save as\u{2026}", Command::SaveAs, "Ctrl+Shift+S"),
    Keyed("Save all", Command::SaveAll, "Ctrl+K S"),
    Item("Save the selection as\u{2026}", Command::SaveSelection),
    Item("Save a copy in another encoding\u{2026}", Command::SaveCopyAs),
    Sub("Save elsewhere", SAVE_ELSEWHERE),
    Sub("Export", EXPORT),
    Line,
    Sub("This file", THIS_FILE),
    Line,
    Keyed("Close", Command::CloseTab, "Ctrl+W"),
    Item("Close all", Command::CloseAll),
    Item("Close the others", Command::CloseOthers),
    Line,
    Keyed("Print\u{2026}", Command::Print, "Ctrl+Alt+P"),
    Line,
    Item("New window", Command::NewInstance),
    Keyed("Quit", Command::Quit, "Ctrl+Q"),
];

pub(super) const EDIT: &[Entry] = &[
    Keyed("Undo", Command::Undo, "Ctrl+Z"),
    Keyed("Redo", Command::Redo, "Ctrl+Y"),
    Keyed("Edit history", Command::ShowHistory, "Ctrl+Shift+Alt+E"),
    Keyed("History of this part", Command::PartHistory, "Ctrl+Alt+H"),
    Line,
    Keyed("Cut", Command::Cut, "Ctrl+X"),
    Keyed("Copy", Command::Copy, "Ctrl+C"),
    Keyed("Paste", Command::Paste, "Ctrl+V"),
    Keyed("Swap with clipboard", Command::SwapClipboard, "Ctrl+Shift+Alt+V"),
    Sub("Clipboards", CLIPBOARDS),
    Line,
    Keyed("Select all", Command::SelectAll, "Ctrl+A"),
    Sub("Select", SELECT),
    Item("Select text block", Command::SelectTextBlock),
    Item("Edit as text\u{2026}", Command::EditAsText),
    Sub("Replace inside", &REPLACE_INSIDE),
    Sub("Delete", &[Sub("Inside", &DELETE_INSIDE), Sub("Around", &DELETE_AROUND)]),
    Line,
    Sub("Lines", LINES),
    Sub("Columns", COLUMNS),
    Sub("Change case", CHANGE_CASE),
    Sub("Insert", INSERT),
    Sub("Surround with", SURROUND),
    Line,
    Entry::Live("Claude Code", Live::ClaudeCode),
];

pub(super) const SEARCH: &[Entry] = &[
    Keyed("Find\u{2026}", Command::Find, "Ctrl+F"),
    Keyed("Replace\u{2026}", Command::Replace, "Ctrl+H"),
    Keyed("Find next", Command::FindNext, "F3"),
    Keyed("Find previous", Command::FindPrevious, "Shift+F3"),
    Keyed("Search panel (in the folder's files)", Command::SearchPanel, "Ctrl+Shift+F"),
    Keyed("Replace in the folder's files\u{2026}", Command::ReplaceInFiles, "Ctrl+Shift+H"),
    Item("Find in files\u{2026}", Command::FindInFiles),
    Line,
    Item("Only show lines with the selection", Command::FilterSelection),
    Line,
    Keyed("Go to line\u{2026}", Command::GoTo, "Ctrl+G"),
    Keyed("Go to file\u{2026}", Command::GoToFile, "Ctrl+P"),
    Keyed("Go to symbol in this file\u{2026}", Command::GoToSymbol(false), "Ctrl+Shift+O"),
    Keyed("Go to symbol in the folder\u{2026}", Command::GoToSymbol(true), "Ctrl+T"),
    Item("Go to the matching bracket", Command::GoToBrace),
    Keyed("Back", Command::NavBack, "Alt+Left"),
    Keyed("Forward", Command::NavForward, "Alt+Right"),
    Item("Previous change", Command::LastChange),
    Item("Next change", Command::NextChange),
    Line,
    Keyed("Go to definition", Command::GoToDefinition, "F12"),
    Keyed("Peek definition", Command::PeekDefinition, "Alt+F12"),
    Keyed("Find all uses", Command::FindUses, "Shift+F12"),
    Keyed("Rename\u{2026}", Command::RenameLabel, "F2"),
    Keyed("Quick fix\u{2026}", Command::QuickFix, "Ctrl+."),
    Line,
    Sub("Bookmarks", BOOKMARKS),
    Sub("Colour tags", COLOUR_TAGS),
];

pub(super) const VIEW: &[Entry] = &[
    Item("Larger text", Command::ZoomIn),
    Item("Smaller text", Command::ZoomOut),
    Item("Font\u{2026}", Command::ChooseFont),
    Item("Window font and size\u{2026}", Command::WindowFont),
    Sub("Theme", THEME),
    Line,
    // Also in Show as, with the other ways to see a file.
    Sub("Preview", PREVIEW),
    Check("Word wrap", Flag::WordWrap),
    Sub("Show", SHOW),
    Sub("Folding", FOLDING),
    Sub("Show as", SHOW_AS),
    Sub("Split", SPLIT),
    Keyed("Narrow to the selection", Command::Narrow, "Ctrl+Shift+N"),
    Item("Show the whole file", Command::Widen),
    Line,
    Sub("Panels", PANELS),
    Sub("Tabs", TABS),
    Sub("Bars", BARS),
    Sub("Writing", WRITING),
    Line,
    Check("Always on top", Flag::AlwaysOnTop),
    Check("Full screen", Flag::FullScreen),
];

pub(super) const FORMAT: &[Entry] = &[
    Sub("Encoding", ENCODING),
    Line,
    Item("Reindent", Command::Reindent),
    Sub("Tabs and spaces", TABS_AND_SPACES),
    Line,
    Sub("Paragraph", PARAGRAPH),
    Keyed("Format document", Command::FormatDocument, "Shift+Alt+F"),
    Item("Formatters\u{2026}", Command::Formatters),
    Sub("Lay out code", LAY_OUT_CODE),
    Sub("Compress", COMPRESS),
    Sub("Convert", CONVERT),
    Sub("Table", TABLE),
    Line,
    Item("Comment out", Command::Comment),
    Item("Uncomment", Command::Uncomment),
    Item("Doc comment for this function", Command::DocComment),
    Line,
    Sub("Markdown", MARKDOWN),
];

/// Format, Markdown: a Markdown file's table of contents, and its tables lined up.
pub(super) const MARKDOWN: &[Entry] = &[Item("Table of contents", Command::MarkdownToc), Item("Line up the table", Command::MarkdownTable)];

/// Code: the tools for modern coding, as the ribbon's Code tab has them.
pub(super) const CODE: &[Entry] = &[
    Sub("Tasks", TASKS),
    Sub("Run", RUN),
    Sub("Git", GIT),
    Sub("Project", PROJECT),
    Sub("Assistant", ASSISTANT),
    Line,
    Sub("Languages", LANGUAGES),
    Sub("Developer tools", DEVELOPER_TOOLS),
];

/// Code, Languages: what each language needs beyond editing.
pub(super) const LANGUAGES: &[Entry] = &[Sub("Python and R", PYTHON_R), Sub("Notebook", NOTEBOOK), Sub("PHP", PHP), Sub("Database", DATABASE)];

/// Code, Developer tools: the small tools a developer reaches for, and the web's.
pub(super) const DEVELOPER_TOOLS: &[Entry] = &[
    Item("JWT decoder\u{2026}", Command::DevTools(crate::dev_tools::Tab::Jwt)),
    Item("UUIDs\u{2026}", Command::DevTools(crate::dev_tools::Tab::Uuid)),
    Item("Hashes: MD5, SHA-1, SHA-256, SHA-512, CRC-32\u{2026}", Command::DevTools(crate::dev_tools::Tab::Hashes)),
    Item("Unix time and dates\u{2026}", Command::DevTools(crate::dev_tools::Tab::Time)),
    Item("Cron in words\u{2026}", Command::DevTools(crate::dev_tools::Tab::Cron)),
    Line,
    Item("Regular expression tester", Command::RegexTester),
    Item("Check JSON, YAML or TOML against a schema", Command::SchemaCheck),
    Item("Query the rows\u{2026}", Command::QueryRows),
    Line,
    Item("Convert a number", Command::ConvertNumber),
    Item("Fingerprint (SHA-256)", Command::ComputeHash),
    Line,
    Sub("Web", WEB),
];

/// Retro: running on the older machines, setting them up, and the tools for each, one sub-menu a machine, as the
/// ribbon's Retro tab has them.
pub(super) const RETRO: &[Entry] = &[
    Keyed("Run on machine", Command::RunOnMachine, "F9"),
    Sub("Run on", RUN_ON),
    Sub("Send to device", SEND_TO),
    Sub("Set up", SET_UP),
    Sub("Machines", MACHINES),
    Item("Load from paper (a magazine's PDF or pictures)\u{2026}", Command::LoadFromPaper),
    Line,
    Sub("General", GENERAL),
    Sub("Hardware", HARDWARE),
    Sub("Greaseweazle", GREASEWEAZLE),
    Line,
    Sub("Amiga", AMIGA),
    Sub("Apple", APPLE),
    Sub("Atari 2600", ATARI_2600),
    Sub("BBC Micro and Electron", ACORN),
    Sub("PICO-8 and TIC-80", FANTASY),
    Sub("Atari ST", ATARI_ST),
    Sub("Commodore 64", C64),
    Sub("Dragon and Vectrex", DRAGON),
    Sub("ZX Spectrum and Next", SPECTRUM),
    Sub("Early computing", EARLY),
    Line,
    Sub("How To Code", HOW_TO_CODE),
];

/// Rhymes, a thesaurus, metre and verse forms, and marks for prose (see `words_host`).
pub(super) const WORDS: &[Entry] = &[
    Keyed("Rhymes for the word at the cursor", Command::Words(WordsAction::Rhymes), "Ctrl+F7"),
    Keyed("Thesaurus for the word at the cursor", Command::Words(WordsAction::Thesaurus), "Shift+F7"),
    Line,
    Item("Stress and metre of the selected lines", Command::Words(WordsAction::Metre)),
    Item("Check as a haiku", Command::Words(WordsAction::Haiku)),
    Item("Check as a limerick", Command::Words(WordsAction::Limerick)),
    Line,
    Check("Syllable counts beside the lines of this file", Flag::Words(WordsSwitch::SyllablesHere)),
    Check("Syllable counts in every text and Markdown file", Flag::Words(WordsSwitch::SyllablesText)),
    Check("Mark words that come round again too soon", Flag::Words(WordsSwitch::Repeats)),
    Check("Mark filler words", Flag::Words(WordsSwitch::Filler)),
    Check("Mark adverbs", Flag::Words(WordsSwitch::Adverbs)),
    Check("Mark very hard sentences", Flag::Words(WordsSwitch::HardSentences)),
    Line,
    Item("Readability\u{2026}", Command::Words(WordsAction::Readability)),
    Item("Name maker\u{2026}", Command::Words(WordsAction::NameMaker)),
];

/// What a song's file gives Suno and other song makers (see `lyrics_host`).
pub(super) const LYRICS: &[Entry] = &[
    Item("Copy the lyrics for Suno (with their tags)", Command::Lyrics(crate::app::lyrics_host::Action::CopyLyrics)),
    Item("Copy the style for Suno", Command::Lyrics(crate::app::lyrics_host::Action::CopyStyle)),
    Item("Copy the words alone (no tags)", Command::Lyrics(crate::app::lyrics_host::Action::CopyPlain)),
];

/// A screenplay's scenes and characters (see `fountain_host`).
pub(super) const FOUNTAIN_TOOLS: &[Entry] = &[
    Item("Scenes", Command::Fountain(crate::app::fountain_host::Action::Scenes)),
    Item("Characters", Command::Fountain(crate::app::fountain_host::Action::Characters)),
    Item("Copy the characters, with their lines and words", Command::Fountain(crate::app::fountain_host::Action::CopyCharacters)),
    Item("Lock the script (scene and page numbers)", Command::Fountain(crate::app::fountain_host::Action::Lock)),
    Item("Unlock the script", Command::Fountain(crate::app::fountain_host::Action::Unlock)),
    Item("Issue a revision\u{2026}", Command::Fountain(crate::app::fountain_host::Action::Revise)),
];

/// Code, Developer tools, Web: the web designer's small tools (see `web_tools_host`).
pub(super) const WEB: &[Entry] = &[
    Item("Shadow builder: box and text shadows\u{2026}", Command::WebTool(crate::app::web_tools_host::WebTool::Shadow)),
    Item("Easing curve builder: cubic-bezier, steps, linear\u{2026}", Command::WebTool(crate::app::web_tools_host::WebTool::Easing)),
    Item("CSS units: px, rem, em, pt, vw\u{2026}", Command::WebTool(crate::app::web_tools_host::WebTool::Units)),
    Item("Palette from a colour\u{2026}", Command::WebTool(crate::app::web_tools_host::WebTool::Palette)),
];

/// Look-up tables (see `assets_host`).
pub(super) const REFERENCES: &[Entry] = &[
    Item("HTTP status codes\u{2026}", Command::Assets(crate::app::assets_host::Action::HttpStatus)),
    Item("MIME types\u{2026}", Command::Assets(crate::app::assets_host::Action::MimeTypes)),
];

/// Tools, Team: people working on this repository from different places, each in their own copy (see `team_host`).
/// Joining one with an invite is in File, Open a link.
pub(super) const TEAM: &[Entry] = &[
    Item("New team\u{2026}", Command::Team(TeamAct::New)),
    Item("Invite someone\u{2026}", Command::Team(TeamAct::Invite)),
    Item("Leave team\u{2026}", Command::Team(TeamAct::Leave)),
    Item("Use a relay\u{2026}", Command::Team(TeamAct::UseRelay)),
    Item("Stop using the relay", Command::Team(TeamAct::StopRelay)),
    Line,
    Check("Team panel", Flag::Panel(PanelFlag::Team)),
    Check("Shared memory panel", Flag::Panel(PanelFlag::Memory)),
    Line,
    Item("Flag this file as working on\u{2026}", Command::Team(TeamAct::FlagThis)),
    Item("Unflag this file", Command::Team(TeamAct::UnflagThis)),
    Item("Send this file to\u{2026}", Command::Team(TeamAct::SendFile)),
    Item("Send the selection to\u{2026}", Command::Team(TeamAct::SendSelection)),
    Item("Send my uncommitted changes\u{2026}", Command::Team(TeamAct::SendChanges)),
    Line,
    Item("Remember something for the team\u{2026}", Command::Team(TeamAct::NewMemory)),
    Item("Let Claude Code and Codex read the shared memory", Command::Team(TeamAct::ImportMemory)),
    Line,
    Check("Flag the files I change, and warn of overlaps", Flag::Team(TeamSwitch::AutoFlags)),
    Check("Share the file I'm in", Flag::Team(TeamSwitch::ShareFile)),
    Check("Let the others' agents give mine tasks", Flag::Team(TeamSwitch::AcceptAgentTasks)),
    Line,
    Item("Host the relay here\u{2026}", Command::HostRelay),
];

/// Tools: everything else, each kind in a group of its own.
pub(super) const TOOLS: &[Entry] = &[
    Sub("AI agents", AI_AGENTS),
    Sub("Team", TEAM),
    Sub("Compare", COMPARE),
    Sub("Pictures and colour", PICTURES_AND_COLOUR),
    Sub("Music and sound", MUSIC_AND_SOUND),
    Sub("Writing", WRITING_TOOLS),
    Sub("Automate", AUTOMATE),
    Sub("References", REFERENCES),
    Item("Send to Slack\u{2026}", Command::SendToSlack),
    Line,
    Sub("Settings", SETTINGS),
];

/// Tools, AI agents: Claude Code and Codex working on the project, and what they've cost.
pub(super) const AI_AGENTS: &[Entry] = &[Item("New AI agent session\u{2026}", Command::AgentNew), Item("Usage of AI tools\u{2026}", Command::Usage)];

/// Tools, Compare: two files, two folders, or a file and a patch.
pub(super) const COMPARE: &[Entry] = &[
    Item("Compare with\u{2026}", Command::Compare),
    Item("Compare files\u{2026}", Command::CompareFiles),
    Item("Compare folders\u{2026}", Command::CompareFolders),
    Item("Saved comparisons\u{2026}", Command::CompareSessions),
    Item("Apply a patch\u{2026}", Command::ApplyPatch),
];

/// Tools, Pictures and colour: Limonite Paint, colours, and pictures made into other sizes or QR codes.
pub(super) const PICTURES_AND_COLOUR: &[Entry] = &[
    Item("Limonite Paint\u{2026}", Command::Paint(PaintAct::New)),
    Keyed("Colour picker\u{2026}", Command::ColourPicker, "Ctrl+Shift+Alt+C"),
    Item("Colour as\u{2026}", Command::ColourAs),
    Item("Shared palette\u{2026}", Command::Paint(PaintAct::SharedPalette)),
    Line,
    Item("Resize and convert pictures\u{2026}", Command::Assets(crate::app::assets_host::Action::ResizePictures)),
    Item("Crop, resize and trim a GIF\u{2026}", Command::Assets(crate::app::assets_host::Action::CropGif)),
    Item("Convert videos, MP4 and WebM\u{2026}", Command::Assets(crate::app::assets_host::Action::ConvertVideos)),
    Item("Make a GIF from a video\u{2026}", Command::Assets(crate::app::assets_host::Action::GifFromVideo)),
    Item("QR code maker\u{2026}", Command::Assets(crate::app::assets_host::Action::QrCode)),
];

/// Tools, Music and sound: for the sound of a module or an 8-bit sample, and the players.
pub(super) const MUSIC_AND_SOUND: &[Entry] = &[
    Item("Synthesizer", Command::Synthesizer),
    Item("New MIDI song", Command::NewMidiSong),
    Item("Edit in the piano roll", Command::EditInRoll),
    Item("Restore 8-bit samples\u{2026}", Command::RestoreSamples),
    sound(SoundCmd::Library),
    Sub("Sound editor", SOUND_TOOLS),
    Line,
    Sub("LimAmp", LIMAMP),
    Sub("Spotify", SPOTIFY),
];

/// Tools, Writing: words, spelling, songs and screenplays, and how much has been written.
pub(super) const WRITING_TOOLS: &[Entry] = &[
    Sub("Words", WORDS),
    Sub("Spelling", &[Keyed("Next mistake", Command::NextMistake, "F7"), Check("Underline mistakes", Flag::Spelling)]),
    Sub("Song lyrics", LYRICS),
    Sub("Screenplay", FOUNTAIN_TOOLS),
    Line,
    Item("Count words", Command::WordCount),
    Item("Time spent\u{2026}", Command::TimeSpent),
];

/// Tools, Automate: macros, scripts, add-ons and VS Code's extensions.
pub(super) const AUTOMATE: &[Entry] = &[Sub("Macros", MACROS), Sub("Scripts", SCRIPTS), Sub("Add-ons", ADD_ONS), Item("VS Code extensions\u{2026}", Command::Extensions)];

/// Tools, Settings: the settings, the keys, and the settings kept in a file.
pub(super) const SETTINGS: &[Entry] = &[
    Keyed("Settings\u{2026}", Command::Settings, "Ctrl+,"),
    Item("Keyboard shortcuts\u{2026}", Command::KeyboardShortcuts),
    Line,
    Item("Save settings to a file\u{2026}", Command::SaveSettingsFile),
    Item("Restore settings from a file\u{2026}", Command::RestoreSettingsFile),
];

/// Tools, Music and sound, Sound editor: what the editor does, each of them also a command to find by name. The ones for the
/// sound in front are enabled while a sound is being edited.
const fn sound(cmd: super::sound_edit_host::SoundCmd) -> Entry {
    Item(cmd.label(), Command::Sound(cmd))
}

/// The same with its key (as the editor has it while in front), for the bar a sound tab has.
const fn sound_key(cmd: super::sound_edit_host::SoundCmd) -> Entry {
    if cmd.key().is_empty() { Item(cmd.label(), Command::Sound(cmd)) } else { Keyed(cmd.label(), Command::Sound(cmd), cmd.key()) }
}

/// While a sound tab is in front the bar is the editor's: File, Edit, Effects, Convert, Pitch, Play, View, Window, Help.
pub(super) const SOUND_FILE: &[Entry] = &[
    sound_key(SoundCmd::New),
    sound_key(SoundCmd::NewFromRecording),
    Item("Open\u{2026}", Command::Open),
    sound_key(SoundCmd::OpenRaw),
    Line,
    sound_key(SoundCmd::Save),
    sound_key(SoundCmd::SaveAs),
    sound_key(SoundCmd::SaveSelection),
    sound_key(SoundCmd::Tags),
    Line,
    sound_key(SoundCmd::NewFromSelection),
    sound_key(SoundCmd::SendToTracker),
    sound_key(SoundCmd::PutBack),
    Line,
    sound_key(SoundCmd::Library),
    sound_key(SoundCmd::LibraryOpen),
    sound_key(SoundCmd::LibraryPutBack),
    Line,
    sound_key(SoundCmd::ConvertFiles),
    Line,
    Keyed("Close", Command::CloseTab, "Ctrl+W"),
];
pub(super) const SOUND_EDIT: &[Entry] = &[
    sound_key(SoundCmd::Undo),
    sound_key(SoundCmd::Redo),
    Line,
    sound_key(SoundCmd::Cut),
    sound_key(SoundCmd::Copy),
    sound_key(SoundCmd::Paste),
    sound_key(SoundCmd::MixPaste),
    sound_key(SoundCmd::Delete),
    sound_key(SoundCmd::Crop),
    sound_key(SoundCmd::InsertSilence),
    Line,
    sound_key(SoundCmd::LibrarySave),
    Line,
    sound_key(SoundCmd::SelectAll),
    sound_key(SoundCmd::SelectNone),
    Line,
    sound_key(SoundCmd::Record),
];
pub(super) const SOUND_EFFECTS: &[Entry] = &[
    sound_key(SoundCmd::Gain),
    sound_key(SoundCmd::Normalise),
    sound_key(SoundCmd::FadeIn),
    sound_key(SoundCmd::FadeOut),
    sound_key(SoundCmd::FadeInOut),
    sound_key(SoundCmd::Reverse),
    sound_key(SoundCmd::Invert),
    sound_key(SoundCmd::RemoveDc),
    sound_key(SoundCmd::Smooth),
    sound_key(SoundCmd::Restore8),
];
pub(super) const SOUND_CONVERT: &[Entry] = &[
    sound_key(SoundCmd::Resample),
    sound_key(SoundCmd::Depth),
    Line,
    sound_key(SoundCmd::ToMono),
    sound_key(SoundCmd::LeftOnly),
    sound_key(SoundCmd::RightOnly),
    sound_key(SoundCmd::MonoToStereo),
    sound_key(SoundCmd::SwapChannels),
];
pub(super) const SOUND_PITCH: &[Entry] = &[sound_key(SoundCmd::Pitch), sound_key(SoundCmd::Autotune), sound_key(SoundCmd::Length)];
pub(super) const SOUND_PLAY: &[Entry] = &[
    sound_key(SoundCmd::PlayToggle),
    sound_key(SoundCmd::Play),
    sound_key(SoundCmd::PlaySelection),
    sound_key(SoundCmd::PlayLoop),
    sound_key(SoundCmd::Stop),
];
pub(super) const SOUND_VIEW: &[Entry] = &[
    sound_key(SoundCmd::ZoomIn),
    sound_key(SoundCmd::ZoomOut),
    sound_key(SoundCmd::ZoomFit),
    sound_key(SoundCmd::ZoomSelection),
    Line,
    sound_key(SoundCmd::Snap),
    Line,
    sound_key(SoundCmd::ToolSelect),
    sound_key(SoundCmd::ToolPencil),
    sound_key(SoundCmd::ToolLine),
];

pub(super) const SOUND_TOOLS: &[Entry] = &[
    sound(SoundCmd::New),
    sound(SoundCmd::NewFromRecording),
    sound(SoundCmd::OpenThis),
    sound(SoundCmd::ConvertFiles),
    Line,
    sound(SoundCmd::Save),
    sound(SoundCmd::SaveAs),
    sound(SoundCmd::SaveSelection),
    Line,
    sound(SoundCmd::Undo),
    sound(SoundCmd::Redo),
    sound(SoundCmd::Cut),
    sound(SoundCmd::Copy),
    sound(SoundCmd::Paste),
    sound(SoundCmd::MixPaste),
    sound(SoundCmd::Delete),
    sound(SoundCmd::Crop),
    sound(SoundCmd::SelectAll),
    sound(SoundCmd::InsertSilence),
    sound(SoundCmd::Record),
    Line,
    sound(SoundCmd::Gain),
    sound(SoundCmd::Normalise),
    sound(SoundCmd::FadeIn),
    sound(SoundCmd::FadeOut),
    sound(SoundCmd::FadeInOut),
    sound(SoundCmd::Reverse),
    sound(SoundCmd::Invert),
    sound(SoundCmd::RemoveDc),
    sound(SoundCmd::Smooth),
    sound(SoundCmd::Restore8),
    Line,
    sound(SoundCmd::Resample),
    sound(SoundCmd::Depth),
    sound(SoundCmd::ToMono),
    sound(SoundCmd::LeftOnly),
    sound(SoundCmd::RightOnly),
    sound(SoundCmd::MonoToStereo),
    sound(SoundCmd::SwapChannels),
    Line,
    sound(SoundCmd::Pitch),
    sound(SoundCmd::Autotune),
    sound(SoundCmd::Length),
    Line,
    sound(SoundCmd::PlayToggle),
    sound(SoundCmd::Play),
    sound(SoundCmd::PlaySelection),
    sound(SoundCmd::PlayLoop),
    sound(SoundCmd::Stop),
    sound(SoundCmd::ZoomIn),
    sound(SoundCmd::ZoomOut),
    sound(SoundCmd::ZoomFit),
    sound(SoundCmd::ZoomSelection),
    sound(SoundCmd::Snap),
    sound(SoundCmd::ToolSelect),
    sound(SoundCmd::ToolPencil),
    sound(SoundCmd::ToolLine),
    Line,
    sound(SoundCmd::NewFromSelection),
    sound(SoundCmd::SendToTracker),
    sound(SoundCmd::TrackerEdit),
    sound(SoundCmd::TrackerNewEmpty),
    sound(SoundCmd::TrackerNewFile),
    sound(SoundCmd::TrackerNewRecord),
    sound(SoundCmd::PutBack),
    sound(SoundCmd::Tags),
    Line,
    sound(SoundCmd::LibrarySave),
    sound(SoundCmd::LibraryOpen),
    sound(SoundCmd::LibraryPutBack),
    sound(SoundCmd::TrackerFromLibrary),
    sound(SoundCmd::TrackerToLibrary),
    sound(SoundCmd::TrackerAllToLibrary),
];

pub(super) const WINDOW: &[Entry] = &[
    Keyed("Last file used", Command::UsedFileBack, "Ctrl+Tab"),
    Keyed("Least recently used file", Command::UsedFileForward, "Ctrl+Shift+Tab"),
    Item("Previous tab", Command::PreviousTab),
    Item("Next tab", Command::NextTab),
    Check("List of open files", Flag::Panel(PanelFlag::OpenFiles)),
    Check("Machines", Flag::MachinesPanel),
    Item("Recently opened files", Command::ShowFileLists),
    Line,
    Sub("Layouts", LAYOUTS),
    Item("Gather windows", Command::GatherWindows),
    Item("New window", Command::NewInstance),
];

pub(super) const HELP_MENU: &[Entry] = &[Keyed("Find a command\u{2026}", Command::CommandPalette, "Ctrl+Shift+P"), Item("How things work", Command::Help), Sub("Guide", GUIDE), Item("What's new in this version", Command::WhatsNew), Item("What Limoniter can do", Command::Features), Sub("How To Code", HOW_TO_CODE), Item("Limoniter website", Command::Website), Item("Check for a newer Limoniter", Command::CheckUpdates), Item("Go back to the previous version", Command::GoBackVersion), Line, Item("About Limoniter", Command::About)];

/// The guide's pages, each a short walk through one kind of work.
pub(super) const GUIDE: &[Entry] = &[Item("Getting started", Command::Guide(Guide::GettingStarted)), Item("Working on a folder of code", Command::Guide(Guide::Folder)), Item("Assembling and running", Command::Guide(Guide::Assembling)), Item("Writing a novel or other long work", Command::Guide(Guide::Writing))];

pub(super) const MENUS: [(&str, &[Entry]); 10] = [("File", FILE), ("Edit", EDIT), ("Search", SEARCH), ("View", VIEW), ("Format", FORMAT), ("Code", CODE), ("Retro", RETRO), ("Tools", TOOLS), ("Window", WINDOW), ("Help", HELP_MENU)];

/// A shortcut as the menus show it. On a Mac it's in the Mac's own signs, with Cmd for Ctrl, and the few keys a
/// Mac uses differently: Cmd+[ and Cmd+] for back and forward, and Control and Option for the Alt letters.
pub(crate) fn shown_shortcut(shortcut: &str) -> String {
    if !cfg!(target_os = "macos") || shortcut.is_empty() {
        return shortcut.to_string();
    }
    mac_shortcut(shortcut)
}

/// The Mac's way of writing a shortcut: its signs in the order Control, Option, Shift, Cmd, then the key.
pub(super) fn mac_shortcut(shortcut: &str) -> String {
    match shortcut {
        "Alt+Left" => return "\u{2318}[".into(),
        "Alt+Right" => return "\u{2318}]".into(),
        "Ctrl+Tab" => return "\u{2303}Tab".into(),
        "Ctrl+Shift+Tab" => return "\u{2303}\u{21E7}Tab".into(),
        _ => {}
    }
    let parts: Vec<&str> = shortcut.split('+').collect();
    let (held, key) = parts.split_at(parts.len() - 1);
    let alt_letter = held == ["Alt"] && key[0].len() == 1;
    let has = |name: &str| held.contains(&name);
    let mut out = String::new();
    if alt_letter {
        out.push('\u{2303}');
    }
    if has("Alt") {
        out.push('\u{2325}');
    }
    if has("Shift") {
        out.push('\u{21E7}');
    }
    if has("Ctrl") {
        out.push('\u{2318}');
    }
    out += match key[0] {
        "Left" => "\u{2190}",
        "Right" => "\u{2192}",
        "Up" => "\u{2191}",
        "Down" => "\u{2193}",
        other => other,
    };
    out
}

/// Something chosen from a list that changes.
pub(super) enum Pick {
    Command(Command),
    /// A recent file, and the project it was in, to be opened first.
    RecentFile(PathBuf, Option<PathBuf>),
    Project(PathBuf),
    Play(PathBuf),
    AddOn(usize),
    Device(usize),
    RunOn(Option<usize>),
    /// A place to run the file in front, from Run on's list of every one that suits it.
    RunOnTarget(super::run_host::Target),
    /// Asks again where F9 runs the file in front's machine's programs, and remembers the answer.
    WhereF9Runs,
    WindowTheme(String),
    DocumentTheme(String),
    ThisDocumentTheme(Option<String>),
    Snippet(usize),
    Line(usize),
    UseLayout(usize),
    DeleteLayout(usize),
    /// A skin for LimAmp, from its Skin menu.
    LimAmpSkin(crate::limamp_look::Look),
}

/// One line in the command box.
pub(super) struct Found {
    pub path: String,
    pub shortcut: &'static str,
    pub command: Command,
    /// The menu it's in, that menu's sub-menu it's in, and the sub-menu inside that (all in English), for a profile
    /// to say it hides it.
    pub under: (&'static str, &'static str, &'static str),
    /// Where it was in the menus before they were tidied in 0.22, in English, if it moved: the command box finds it
    /// by those words too.
    pub was: Option<&'static str>,
}

#[derive(Default)]
pub(super) struct PaletteState {
    query: String,
    selected: usize,
    focus: bool,
    /// Whether the list should scroll to the chosen row this frame: only after the choice moved, never while the
    /// person is scrolling the list themselves.
    follow: bool,
    /// How far down the list is scrolled, for the tests to see.
    #[cfg(test)]
    pub(super) scrolled: f32,
}

impl PaletteState {
    pub(super) fn new() -> Self {
        Self { focus: true, follow: true, ..Self::default() }
    }

    pub(super) fn query_for_picture(&mut self, words: &str) {
        self.query = words.to_string();
    }
}

/// Commands found only by typing their whole name, never listed.
pub(super) fn hidden_commands(query: &str) -> Vec<Found> {
    if query.trim().eq_ignore_ascii_case("clambers") {
        vec![Found { path: "Clambers".into(), shortcut: "", command: Command::Clambers, under: ("", "", ""), was: None }]
    } else {
        Vec::new()
    }
}

/// Every command, with where it is in the menus, so the command box can find it by any of those words.
pub(super) fn every_command() -> Vec<Found> {
    with_old_places(commands_listed(true))
}

/// The same list with every name in English, whatever language is chosen: what's kept in the settings to say which
/// command a toolbar button is, so changing language doesn't lose the buttons.
pub(super) fn every_command_in_english() -> Vec<Found> {
    with_old_places(commands_listed(false))
}

/// The list with each moved command's place before 0.22 filled in. The menus are the same tables whatever the
/// language, so the nth command is the nth in English, and the places are worked out once.
fn with_old_places(mut listed: Vec<Found>) -> Vec<Found> {
    static WAS: std::sync::OnceLock<Vec<Option<String>>> = std::sync::OnceLock::new();
    let was = WAS.get_or_init(|| commands_listed(false).iter().map(|found| crate::menus_moved::was(&found.path)).collect());
    for (found, old) in listed.iter_mut().zip(was) {
        found.was = old.as_deref();
    }
    listed
}

/// Every command in the menus, in English, as the keys layer knows them: its place, the key the menus show, and the
/// first place in the menus that has the same command (a command listed twice is one command).
pub(crate) fn english_keys() -> Vec<(String, &'static str, String)> {
    let all = every_command_in_english();
    all.iter()
        .map(|found| {
            let first = all.iter().find(|other| other.command == found.command).map_or(&found.path, |other| &other.path);
            (found.path.clone(), found.shortcut, first.clone())
        })
        .collect()
}

/// A place in the menus, in English, as it is now. A place an older Limoniter kept (a toolbar button, a key of the
/// person's own) for a command that has moved since is read as the command's new place (see `crate::menus_moved`),
/// so nothing chosen before is lost. Anything else is given back as it is.
pub(crate) fn place_now(path: &str) -> String {
    static NOW: std::sync::OnceLock<std::collections::HashSet<String>> = std::sync::OnceLock::new();
    let path = path.trim();
    let now = NOW.get_or_init(|| every_command_in_english().into_iter().map(|found| found.path).collect());
    if now.contains(path) {
        return path.to_string();
    }
    crate::menus_moved::moved(path).unwrap_or_else(|| path.to_string())
}

fn commands_listed(translated: bool) -> Vec<Found> {
    type Under = (&'static str, &'static str, &'static str);
    fn walk(entries: &[Entry], path: &str, translated: bool, under: Under, out: &mut Vec<Found>) {
        for entry in entries {
            let named = |label: &str| {
                let label = if translated { crate::i18n::tr(label).to_string() } else { label.to_string() };
                if path.is_empty() { label } else { format!("{path} \u{203A} {label}") }
            };
            match entry {
                Item(label, command) => out.push(Found { path: named(label), shortcut: "", command: *command, under, was: None }),
                Keyed(label, command, key) => out.push(Found { path: named(label), shortcut: key, command: *command, under, was: None }),
                Check(label, flag) => out.push(Found { path: named(label), shortcut: "", command: Command::Toggle(*flag), under, was: None }),
                Sub(label, inner) => {
                    let inside = if under.1.is_empty() {
                        (under.0, *label, "")
                    } else if under.2.is_empty() {
                        (under.0, under.1, *label)
                    } else {
                        under
                    };
                    walk(inner, &named(label), translated, inside, out);
                }
                Entry::Live(..) | Line => {}
            }
        }
    }
    let mut out = Vec::new();
    for (title, entries) in MENUS {
        walk(entries, &if translated { crate::i18n::tr(title).to_string() } else { title.to_string() }, translated, (title, "", ""), &mut out);
    }
    out
}

/// Which commands match what's typed. Every word has to be there, in where the command is now or where it was before
/// the menus were tidied, and those whose own name starts with it come first.
pub(super) fn matching(query: &str, all: Vec<Found>) -> Vec<Found> {
    let words: Vec<String> = query.split_whitespace().map(str::to_lowercase).collect();
    let has_all = |text: &str| {
        let text = text.to_lowercase();
        words.iter().all(|word| text.contains(word.as_str()))
    };
    // The old place in the language chosen, a part at a time, as the menus said it then.
    let was_shown = |was: &str| was.split(" \u{203A} ").map(crate::i18n::tr).collect::<Vec<_>>().join(" \u{203A} ");
    let mut found: Vec<Found> = all.into_iter().filter(|each| has_all(&each.path) || each.was.is_some_and(|was| has_all(&was_shown(was)))).collect();
    if let Some(first) = words.first() {
        found.sort_by_key(|each| !each.path.rsplit('\u{203A}').next().unwrap_or("").trim().to_lowercase().starts_with(first.as_str()));
    }
    found
}

pub(super) const MENU_WIDTH: f32 = 250.0;

/// Commands that read or rewrite the file's text as text, so make no sense while it's shown as something else.
fn works_on_text(command: Command) -> bool {
    matches!(command, Command::Format(_) | Command::FormatDocument | Command::GraphMode | Command::UdgPictures | Command::OpenBasicListing)
        || TOKENISED_BASIC.iter().any(|entry| matches!(entry, Item(_, c) | Keyed(_, c, _) if *c == command))
}

impl Limoniter {
    fn panel_on(&self, panel: PanelFlag) -> bool {
        let p = &self.panels;
        match panel {
            PanelFlag::FileExplorer => p.file_explorer,
            PanelFlag::Project => p.project,
            PanelFlag::OpenFiles => p.open_files,
            PanelFlag::FileLists => p.file_lists,
            PanelFlag::Functions => p.functions,
            PanelFlag::Bookmarks => p.bookmarks,
            PanelFlag::Tags => p.tags,
            PanelFlag::TagLists => p.tag_lists,
            PanelFlag::Macros => p.macros,
            PanelFlag::Scripts => p.scripts,
            PanelFlag::History => p.history,
            PanelFlag::Todos => p.todos,
            PanelFlag::Manuscript => p.manuscript,
            PanelFlag::FilesChanging => p.files_changing,
            PanelFlag::Agents => p.agents,
            PanelFlag::Team => p.team,
            PanelFlag::Memory => p.memory,
            PanelFlag::FileProperties => p.file_properties,
            PanelFlag::Json => p.json_manager,
            PanelFlag::Xml => p.xml_manager,
            PanelFlag::Characters => p.ascii_table,
            PanelFlag::EncodingPreview => p.encoding_preview,
            PanelFlag::Clipboard => p.clipboard_history,
            PanelFlag::Strings => p.strings,
            PanelFlag::Inspector => p.inspector,
            PanelFlag::Structure => p.structure,
            PanelFlag::CallGraph => p.call_graph,
            PanelFlag::Instructions => p.instructions,
            PanelFlag::Variables => p.variables,
            PanelFlag::Database => p.database,
            PanelFlag::Console => self.python.open,
            PanelFlag::Tests => p.tests,
            PanelFlag::Containers => p.containers,
            PanelFlag::Catalogue => p.catalogue,
        }
    }

    fn panel_switch(&mut self, panel: PanelFlag) -> &mut bool {
        if panel == PanelFlag::Console {
            return &mut self.python.open;
        }
        let p = &mut self.panels;
        match panel {
            PanelFlag::FileExplorer => &mut p.file_explorer,
            PanelFlag::Project => &mut p.project,
            PanelFlag::OpenFiles => &mut p.open_files,
            PanelFlag::FileLists => &mut p.file_lists,
            PanelFlag::Functions => &mut p.functions,
            PanelFlag::Bookmarks => &mut p.bookmarks,
            PanelFlag::Tags => &mut p.tags,
            PanelFlag::TagLists => &mut p.tag_lists,
            PanelFlag::Macros => &mut p.macros,
            PanelFlag::Scripts => &mut p.scripts,
            PanelFlag::History => &mut p.history,
            PanelFlag::Todos => &mut p.todos,
            PanelFlag::Manuscript => &mut p.manuscript,
            PanelFlag::FilesChanging => &mut p.files_changing,
            PanelFlag::Agents => &mut p.agents,
            PanelFlag::Team => &mut p.team,
            PanelFlag::Memory => &mut p.memory,
            PanelFlag::FileProperties => &mut p.file_properties,
            PanelFlag::Json => &mut p.json_manager,
            PanelFlag::Xml => &mut p.xml_manager,
            PanelFlag::Characters => &mut p.ascii_table,
            PanelFlag::EncodingPreview => &mut p.encoding_preview,
            PanelFlag::Clipboard => &mut p.clipboard_history,
            PanelFlag::Strings => &mut p.strings,
            PanelFlag::Inspector => &mut p.inspector,
            PanelFlag::Structure => &mut p.structure,
            PanelFlag::CallGraph => &mut p.call_graph,
            PanelFlag::Instructions => &mut p.instructions,
            PanelFlag::Variables => &mut p.variables,
            PanelFlag::Database => &mut p.database,
            PanelFlag::Console => unreachable!("kept by python_host, above"),
            PanelFlag::Tests => &mut p.tests,
            PanelFlag::Containers => &mut p.containers,
            PanelFlag::Catalogue => &mut p.catalogue,
        }
    }

    pub(super) fn flag_on(&self, flag: Flag) -> bool {
        let doc = &self.docs[self.active];
        let v = &self.view;
        match flag {
            Flag::LineNumbers => v.line_numbers,
            Flag::Ruler => v.ruler,
            Flag::ColumnMarkers => v.column_markers,
            Flag::SpacesForTab => self.prefs.edit.spaces_for_tab,
            Flag::DocumentMap => v.document_map,
            Flag::Breadcrumbs => v.breadcrumbs,
            Flag::IndentGuides => v.indent_guides,
            Flag::HideComments => v.hide_comments,
            Flag::PanelsHide => v.panels_hide,
            Flag::Ghost(switch) => self.ghost_switch_on(switch),
            Flag::StackPanels => self.panels.stacked,
            Flag::OwnBrowser => self.prefs.own_browser,
            Flag::LimAmpPanel => self.limamp.prefs.open && self.limamp.prefs.dock != crate::limamp::Dock::Floating,
            Flag::SpotifyPanel => self.spotify_panel_on(),
            Flag::MachinesPanel => self.machines_panel_on(),
            Flag::StickyScroll => v.sticky_scroll,
            Flag::InlayHints => v.ide.inlay_hints,
            Flag::SemanticColours => v.ide.semantic_colours,
            Flag::BookmarkGutter => v.bookmark_gutter,
            Flag::FoldLines => v.fold_lines,
            Flag::LineChange => v.line_change,
            Flag::Whitespace => v.whitespace,
            Flag::LineEndings => v.line_endings,
            Flag::SourceView => v.source_view,
            Flag::ActiveLine => v.active_line,
            Flag::ActiveColumn => v.active_col,
            Flag::Rainbow => v.rainbow_parentheses,
            Flag::HighlightSelected => v.highlight_selected,
            Flag::HighlightWord => v.highlight_word,
            Flag::FileTabs => self.show_file_tabs,
            Flag::TabsScroll => self.prefs.tabs_scroll,
            Flag::SideTabs => self.side_tabs.on,
            Flag::SideTabsRight => self.side_tabs.right,
            Flag::Toolbar => self.toolbar.on,
            Flag::StatusBar => self.show_status,
            Flag::OutputWindow => self.show_results,
            Flag::WordWrap => v.word_wrap,
            Flag::ReadOnly => doc.text.read_only,
            Flag::ColumnMode => !doc.hex_mode && doc.text.column_mode(),
            Flag::AlwaysOnTop => self.always_on_top,
            Flag::FullScreen => self.full_screen,
            Flag::Spelling => self.prefs.spelling,
            Flag::Words(switch) => crate::app::words_host::switch_on(switch, &doc.text),
            Flag::GitBlame => self.git.blame_on,
            Flag::CycleCounts => crate::m6502_timing::shown(),
            Flag::AssistantPanel => self.assist_panel.open,
            Flag::Ribbon => v.ribbon,
            Flag::PhpLintOnSave => self.php.lint_on_save,
            Flag::Audioscape(AudioscapeFlag::On) => self.prefs.theme_music.on,
            Flag::Audioscape(AudioscapeFlag::Behind) => self.prefs.theme_music.pause_behind,
            Flag::Audioscape(AudioscapeFlag::NowPlaying) => self.prefs.theme_music.now_playing,
            Flag::Panel(panel) => self.panel_on(panel),
            Flag::Team(switch) => self.team_switch_on(switch),
        }
    }

    pub(super) fn toggle_flag(&mut self, flag: Flag, ui: &Ui) {
        let v = &mut self.view;
        let switch: &mut bool = match flag {
            Flag::LineNumbers => &mut v.line_numbers,
            Flag::Ruler => &mut v.ruler,
            Flag::ColumnMarkers => &mut v.column_markers,
            Flag::SpacesForTab => &mut self.prefs.edit.spaces_for_tab,
            Flag::DocumentMap => &mut v.document_map,
            Flag::Breadcrumbs => &mut v.breadcrumbs,
            Flag::IndentGuides => &mut v.indent_guides,
            Flag::HideComments => &mut v.hide_comments,
            Flag::PanelsHide => &mut v.panels_hide,
            Flag::StackPanels => &mut self.panels.stacked,
            Flag::OwnBrowser => &mut self.prefs.own_browser,
            Flag::StickyScroll => &mut v.sticky_scroll,
            Flag::InlayHints => &mut v.ide.inlay_hints,
            Flag::SemanticColours => &mut v.ide.semantic_colours,
            Flag::BookmarkGutter => &mut v.bookmark_gutter,
            Flag::FoldLines => &mut v.fold_lines,
            Flag::LineChange => &mut v.line_change,
            Flag::Whitespace => &mut v.whitespace,
            Flag::LineEndings => &mut v.line_endings,
            Flag::SourceView => &mut v.source_view,
            Flag::ActiveLine => &mut v.active_line,
            Flag::ActiveColumn => &mut v.active_col,
            Flag::Rainbow => &mut v.rainbow_parentheses,
            Flag::HighlightSelected => &mut v.highlight_selected,
            Flag::HighlightWord => &mut v.highlight_word,
            Flag::FileTabs => &mut self.show_file_tabs,
            Flag::TabsScroll => &mut self.prefs.tabs_scroll,
            Flag::SideTabs => &mut self.side_tabs.on,
            Flag::SideTabsRight => &mut self.side_tabs.right,
            Flag::Toolbar => &mut self.toolbar.on,
            Flag::StatusBar => &mut self.show_status,
            Flag::OutputWindow => &mut self.show_results,
            Flag::Ribbon => &mut v.ribbon,
            Flag::GitBlame => {
                self.git.blame_on = !self.git.blame_on;
                return;
            }
            Flag::Words(switch) => {
                crate::app::words_host::toggle(switch, &mut self.docs[self.active].text);
                return;
            }
            Flag::Team(switch) => {
                self.team_toggle(switch);
                return;
            }
            Flag::Ghost(switch) => {
                self.ghost_toggle(switch);
                return;
            }
            Flag::LimAmpPanel => {
                let on = self.limamp.prefs.open && self.limamp.prefs.dock != crate::limamp::Dock::Floating;
                self.limamp_run(if on { LimAmpAct::Toggle } else { LimAmpAct::DockPanel });
                return;
            }
            Flag::MachinesPanel => {
                self.toggle_machines_panel();
                return;
            }
            Flag::SpotifyPanel => {
                let on = self.spotify_panel_on();
                self.spotify_run(ui.ctx(), if on { SpotifyAct::Toggle } else { SpotifyAct::DockPanel });
                return;
            }
            Flag::Audioscape(which) => {
                let m = &mut self.prefs.theme_music;
                match which {
                    AudioscapeFlag::On => {
                        m.on = !m.on;
                        self.theme_music.paused = false;
                    }
                    AudioscapeFlag::Behind => m.pause_behind = !m.pause_behind,
                    AudioscapeFlag::NowPlaying => m.now_playing = !m.now_playing,
                }
                self.save_settings_if_changed();
                return;
            }
            Flag::PhpLintOnSave => {
                self.php.lint_on_save = !self.php.lint_on_save;
                return;
            }
            Flag::CycleCounts => {
                crate::m6502_timing::show(!crate::m6502_timing::shown());
                return;
            }
            Flag::AssistantPanel => {
                self.assist_panel.open = !self.assist_panel.open;
                return;
            }
            Flag::Spelling => {
                self.prefs.spelling = !self.prefs.spelling;
                // Asking again after Windows said it couldn't is worth a try: a dictionary may have been added since.
                self.spell_problem = None;
                return;
            }
            // These have more to do than change a value, so they go through their own commands.
            Flag::WordWrap => return self.run(Command::ToggleWrap, ui),
            Flag::ReadOnly => return self.run(Command::ToggleReadOnly, ui),
            Flag::ColumnMode => return self.run(Command::ToggleColumn, ui),
            Flag::AlwaysOnTop => return self.run(Command::AlwaysOnTop, ui),
            Flag::FullScreen => return self.run(Command::FullScreen, ui),
            Flag::Panel(PanelFlag::Macros) => return self.run(Command::ShowMacros, ui),
            Flag::Panel(PanelFlag::Scripts) => return self.run(Command::ShowScripts, ui),
            Flag::Panel(panel) => {
                let on = self.panel_switch(panel);
                *on = !*on;
                if matches!(panel, PanelFlag::Macros | PanelFlag::Scripts) {
                    self.library.refresh();
                }
                return;
            }
        };
        *switch = !*switch;
        // Tabs down the side are tabs, so choosing them shows the tabs.
        if flag == Flag::SideTabs && self.side_tabs.on {
            self.show_file_tabs = true;
        }
    }

    /// Whether a command can do anything now, so that menus and the command box can say so.
    pub(super) fn can(&self, command: Command) -> bool {
        let doc = &self.docs[self.active];
        let no_file = self.no_file();
        if no_file && !command.works_without_file() {
            return false;
        }
        // Reading and writing disks need Greaseweazle's gw program, which Set up Greaseweazle installs.
        if command.needs_gw() {
            return crate::greaseweazle::found_cached(&self.gw_prefs).is_some();
        }
        if let Some(roll) = &doc.roll {
            match command {
                Command::Undo => return roll.can_undo(),
                Command::Redo => return roll.can_redo(),
                Command::Cut | Command::Copy => return roll.has_picked(),
                Command::Paste | Command::SelectAll => return true,
                _ => {}
            }
        }
        if command == Command::EditInRoll {
            return !no_file && doc.roll.is_none() && (self.front_is_midi() || doc.tracker.is_some() || doc.is_module_file());
        }
        let hex = doc.hex_mode;
        let text = !hex && !no_file;
        let t = &doc.text;
        let selected = if hex { doc.hex.has_selection() } else { t.has_selection() || (self.prefs.edit.whole_line_copy && !t.is_block()) };
        let one_line = text && t.has_selection() && t.caret_line == t.anchor_line && !t.is_block();
        let has_project = self.project.is_some();
        // A file shown as something other than its text (a notebook, a table, the data viewer, a picture or a disk)
        // isn't offered what works on the text underneath: tokenising it as BASIC, or reformatting it.
        let shown_otherwise = (doc.notebook.is_some() && !doc.notebook_text) || doc.table.is_some() || doc.data.is_some() || doc.browser.is_some() || doc.paint.is_some() || doc.tracker.is_some() || doc.sound.is_some() || doc.chip.is_some() || doc.gamekit.is_some() || doc.synth.is_some() || doc.roll.is_some() || doc.catalogue.is_some() || doc.autodj.is_some() || doc.mac_tab;
        if shown_otherwise && works_on_text(command) {
            return false;
        }
        match command {
            Command::Undo if doc.paint.is_some() => doc.paint.as_ref().is_some_and(|p| p.editor.page.can_undo()),
            Command::Redo if doc.paint.is_some() => doc.paint.as_ref().is_some_and(|p| p.editor.page.can_redo()),
            Command::Undo if doc.synth.is_some() => doc.synth.as_ref().is_some_and(|s| s.can_undo()),
            Command::Redo if doc.synth.is_some() => doc.synth.as_ref().is_some_and(|s| s.can_redo()),
            Command::Paint(act) => self.paint_can(act),
            Command::Sound(cmd) => self.sound_can(cmd),
            Command::Undo => if hex { doc.hex.can_undo() } else { t.can_undo() },
            Command::Redo => if hex { doc.hex.can_redo() } else { t.can_redo() },
            Command::Copy | Command::Cut => selected,
            Command::GoBackVersion => self.can_go_back(),
            Command::FindNext | Command::FindPrevious => !self.find.find.is_empty(),
            Command::NavBack => self.jumps.can_go_back(),
            Command::NavForward => self.jumps.can_go_forward(),
            Command::LastChange | Command::NextChange => text && t.changed_line_count() > 0,
            Command::NextBookmark | Command::PreviousBookmark => text && !t.bookmarks().is_empty(),
            Command::CopyPath | Command::RenameFile | Command::ShowInExplorer | Command::OpenWithDefault | Command::OpenAsUdgs => doc.path.is_some(),
            Command::SendTo(n) if matches!(self.sends.devices.get(n).map(|d| &d.place), Some(crate::deploy::Place::Emulator { .. })) => !no_file,
            Command::SendTo(_) | Command::SendAgain | Command::SendAndRun => !no_file && doc.browser.is_none(),
            Command::SendRequest | Command::HttpClearCookies => !no_file && super::http_host::is_http_doc(doc),
            Command::RunOnMachine | Command::RunOnBuiltIn | Command::RunOnBuiltIn2600 | Command::RunOnBuiltInVectrex | Command::RunOn(_) | Command::RunInWindow(_) => !no_file,
            Command::FindUses | Command::RenameLabel => !no_file && (self.doc_cpu(self.active).is_some() || self.has_lsp()),
            Command::GoToDefinition | Command::PeekDefinition => !no_file,
            Command::QuickFix => self.has_lsp(),
            Command::ExpandSelection | Command::ShrinkSelection => text && doc.text_state.colours.tree_sitter.is_active(),
            Command::FormatDocument => self.has_lsp() || (text && crate::ext_formatters::chosen_near(&doc.language_name(), &self.formatter_choices_now(), doc.path.as_deref()).is_some()),
            Command::AssembleAndSave | Command::AssembleBinary => !no_file && self.doc_cpu(self.active).is_some(),
            Command::StopRunning => !self.running.sessions.is_empty() || !self.vamos_runs.is_empty(),
            Command::DebugStepBack => self.can_step_back(),
            Command::DebugVscodeSetup => self.has_vscode_launches(),
            Command::MachineMemory | Command::MachineScreen | Command::MachineBasicOut => self.reachable().is_some(),
            Command::MachineBasicIn => self.reachable().is_some() && doc.listing_of.is_some(),
            Command::GitCompareHead | Command::GitHistory | Command::GitStageChange | Command::GitMoveToList => self.git.repo.is_some() && doc.path.is_some(),
            Command::GitStageSelection => self.git.repo.is_some() && doc.path.is_some() && doc.text.has_selection(),
            Command::GitUndoChange => self.git.repo.is_some() && doc.path.is_some() && !doc.text.read_only,
            Command::GitUndoSelection => self.git.repo.is_some() && doc.path.is_some() && !doc.text.read_only && doc.text.has_selection(),
            Command::ResolveInMerge => text && doc.merge.is_none() && !t.is_disk_backed(),
            Command::ToggleTable => doc.table.is_some() || (text && doc.browser.is_none() && doc.data.is_none()),
            Command::QueryRows => !no_file && !hex && doc.data.is_none() && doc.browser.is_none() && (doc.table.is_some() || doc.text.delimited.is_some() || super::table_view::is_table_name(&doc.path_or_name())),
            Command::OpenInDataViewer => !no_file && !hex && doc.data.is_none() && doc.browser.is_none() && (doc.table.is_some() || super::table_view::is_table_name(&doc.path_or_name())),
            Command::Notebook(super::notebook_host::Act::AsText) => !no_file && super::notebook_host::is_notebook_name(&doc.path_or_name()) && !hex && doc.table.is_none() && doc.browser.is_none(),
            Command::Notebook(_) => self.notebook_shown(self.active),
            Command::Database(act) => self.database_can(act),
            Command::Team(act) => self.team_can(act),
            Command::Toggle(Flag::Team(TeamSwitch::AcceptAgentTasks)) => self.team.is_some(),
            Command::SwapClipboard | Command::SaveSelection => if hex { doc.hex.has_selection() } else { t.has_selection() },
            Command::SavePictureAsPng => doc.picture.is_some(),
            Command::TapeSound => !no_file && ((doc.listing_of.is_some() && !hex) || crate::media::tape_sound::may_make(&doc.path_or_name().to_string_lossy())),
            Command::AmigaIcon => doc.picture == Some(crate::pictures::Format::AmigaIcon),
            Command::SavePreviewAsPdf => !no_file && Self::pdf_preview_kind(doc).is_some(),
            Command::SaveScriptPdf | Command::SaveScriptFdx => !no_file && Self::is_screenplay(doc),
            Command::SaveDocumentAs(_) | Command::OpenAsDocument => doc.legacy.is_some(),
            Command::ReadAsDocument => !no_file && !doc.placeholder,
            Command::GraphMode | Command::UdgPictures => !no_file && self.is_spectrum_basic(self.active),
            Command::Assets(super::assets_host::Action::TidySvg) => text && !t.is_disk_backed(),
            Command::OpenBasicListing => !t.is_disk_backed() && preview::kind_for_file(doc.path.as_deref(), "", &t.format) == Some(preview::Kind::Basic),
            Command::SaveSpectrumTape | Command::SaveNextProgram | Command::SaveCommodoreProgram | Command::SaveBbcProgram | Command::SaveBbcZ80Program | Command::SaveBasicVProgram | Command::SaveArchimedesDisc | Command::SaveAmosProgram | Command::SaveStosProgram => text && !t.is_disk_backed(),
            Command::UsedFileBack | Command::UsedFileForward => self.docs.iter().filter(|doc| !doc.placeholder).count() > 1,
            Command::StopTool => self.tool_running(),
            Command::SplitFile => text && doc.path.is_some(),
            Command::EncryptFile => self.can_encrypt(),
            Command::DecryptFile => !no_file && doc.password.is_some(),
            Command::MoveToBin => !no_file && doc.path.is_some() && doc.merge.is_none(),
            Command::PartHistory => text && !t.is_disk_backed() && doc.narrow.is_none(),
            Command::Untag => text && self.tag_here_to_remove(),
            Command::NextTag | Command::PreviousTag => text && !t.tags().is_empty(),
            Command::ClearBookmarks | Command::CopyBookmarked | Command::CutBookmarked | Command::DeleteBookmarked | Command::DeleteUnbookmarked => text && !t.bookmarks().is_empty(),
            Command::InvertBookmarks => text && !t.is_disk_backed(),
            Command::Assist(_) => text && !t.is_disk_backed(),
            Command::ColumnFill | Command::ColumnCut | Command::ColumnDelete | Command::JustifyLeft | Command::JustifyCenter | Command::JustifyRight | Command::ColumnNumber => text && t.is_block(),
            Command::MakeSelections => text && !t.is_block(),
            Command::AddNextCopy | Command::SkipNextCopy | Command::CursorAbove | Command::CursorBelow => text,
            Command::FilterSelection => doc.filter.is_some() || one_line,
            Command::ExpandAll => text && t.has_folds(),
            Command::Narrow => text && doc.narrow.is_none(),
            Command::Widen => doc.narrow.is_some(),
            Command::HexInsertDelete => hex,
            Command::HexCopySelected => hex && doc.hex.has_selection(),
            Command::EditAsText | Command::SelectTextBlock => hex && doc.block.is_none(),
            Command::Comment | Command::Uncomment => text && tools::comment_marks(&doc.language_name()).is_some(),
            Command::DocComment => text && crate::doc_comments::style_for(&doc.language_name()).is_some(),
            Command::MarkdownToc | Command::MarkdownTable => text && t.markdown,
            Command::Upper | Command::Lower | Command::SentenceCase | Command::TitleCase => text && t.has_selection(),
            Command::PreviousTab | Command::NextTab => self.all_tabs().len() > 1,
            Command::SaveAll => self.docs.iter().any(|d| !d.placeholder && d.is_modified()),
            Command::ReopenClosed => !self.closed_tabs.is_empty(),
            Command::ReopenClosedAt(n) => n < self.closed_tabs.len(),
            Command::ProjectClose | Command::ProjectSettings | Command::ProjectAddFiles | Command::ProjectAddFolder | Command::ProjectBackup | Command::ProjectRestore => has_project,
            Command::ProjectSwitch | Command::ProjectNext => self.open_project_count() > 1 || (!has_project && self.open_project_count() > 0),
            Command::ProjectAll => self.open_project_count() > 1,
            Command::ProjectNone => has_project,
            Command::ProjectAddActive => has_project && doc.path.is_some(),
            Command::NewFromTemplate(_) | Command::ProjectAutosave(_) => has_project,
            Command::SaveAsTemplate => has_project && !no_file && text && !doc.placeholder,
            Command::RemoteProjectFetch | Command::RemoteProjectSync => self.remote_project.is_some(),
            Command::RemoteProjectTerminal => self.remote_project.as_ref().is_some_and(|p| p.origin.site.scheme.is_ssh()),
            Command::Corkboard | Command::ScenesOutline | Command::CompileManuscript => self.manuscript.book.is_some(),
            Command::PlayMacro | Command::PlayMacroTimes => self.current_macro.is_some(),
            Command::ZoomIn => self.view.font_size < 40.0,
            Command::ZoomOut => self.view.font_size > 8.0,
            Command::FoldRibbon => self.view.ribbon,
            Command::Toggle(Flag::ColumnMode) => text,
            Command::Toggle(Flag::ReadOnly) => !no_file,
            // Hex mode has its own versions of these, or they're about the file rather than its text.
            Command::New
            | Command::Open
            | Command::Save
            | Command::SaveAs
            | Command::CloseTab
            | Command::CloseAll
            | Command::CloseOthers
            | Command::Paste
            | Command::SelectAll
            | Command::Find
            | Command::Replace
            | Command::FindInFiles
            | Command::GoTo
            | Command::ToggleHex
            | Command::ViewRegular
            | Command::ViewHex
            | Command::ViewEbcdic
            | Command::Settings
            | Command::ColourPicker
            | Command::SaveSettingsFile
            | Command::SaveLayout
            | Command::GatherWindows
            | Command::CheckUpdates
            | Command::RestoreSettingsFile
            | Command::Print
            | Command::ReopenAs
            | Command::SaveCopyAs
            | Command::ChoosePreset
            | Command::InsertByte
            | Command::RecoverEdits
            | Command::ChooseFont
            | Command::WindowFont
            | Command::ShowFileLists
            | Command::AlwaysOnTop
            | Command::FullScreen
            | Command::NewInstance
            | Command::Help
            | Command::CommandPalette
            | Command::About
            | Command::ToggleWrap
            | Command::ToggleReadOnly
            | Command::TogglePreview
            | Command::SetPreview(_)
            | Command::ProjectOpen
            | Command::ProjectNew
            | Command::RecordMacro
            | Command::LoadMacro
            | Command::ShowMacros
            | Command::NewScript
            | Command::LoadScript
            | Command::ManageAddOns
            | Command::Extensions
            | Command::NewAddOn
            | Command::OpenRemote
            | Command::OpenRemoteFolder
            | Command::OpenSshTerminal
            | Command::OpenZipProject
            | Command::OpenWebProject
            | Command::ManageDevices
            | Command::AmigaSetup
            | Command::NewMachine
            | Command::PcTests
            | Command::SendToSlack
            | Command::Machines
            | Command::GetBios
            | Command::ScanBootBlocks
            | Command::GetBrainfile
            | Command::ChooseBrainfile
            | Command::NoBrainfile
            | Command::NextInstall
            | Command::Themes
            | Command::ThemeFromPicture
            | Command::NextBackdrop
            | Command::ThemeMusic(_)
            | Command::LimAmp(_)
            | Command::Spotify(_)
            | Command::Website
            | Command::AddOn(_)
            | Command::ShowScripts
            | Command::ShowHistory
            | Command::HidePanels
            | Command::InsertDate
            | Command::InsertTime
            | Command::InsertDateTime
            | Command::InsertIsoDate
            | Command::InsertFileName
            | Command::InsertFilePath
            | Command::InsertPageBreak
            | Command::InsertColor
            | Command::InsertFile
            | Command::Snippets
            | Command::RunTool
            // A folder can be opened, searched and worked in with nothing open yet.
            | Command::OpenFolder
            | Command::GoToFile
            | Command::GoToSymbol(true)
            | Command::SearchPanel
            | Command::ReplaceInFiles
            | Command::DragonDisk
            | Command::Checksums
            | Command::RomPatches
            | Command::Entropy
            | Command::RegexTester
            | Command::WebTool(_)
            | Command::Trainer
            | Command::SchemaCheck
            | Command::FlashSettings
            | Command::SerialTerminal
            | Command::EpromProgrammer
            | Command::GwSetup
            | Command::Formatters
            | Command::ServeFolder
            | Command::TimeSpent
            | Command::HowToCode
            | Command::HowToCodeExamples
            | Command::HowToCodeSpectrum
            | Command::HowToCodeSpectrumExamples
            | Command::HowToCode2600
            | Command::HowToCode2600Examples
            | Command::HowToCodeBbc
            | Command::HowToCodeBbcExamples
            | Command::AaaManual
            | Command::AaaManualExamples
            | Command::AutoDocs
            | Command::AmigaBootDisk
            | Command::AmigaNewProject
            | Command::RebuildNewProject
            | Command::RebuildWindow
            | Command::NewManuscript
            | Command::AmigaImportProject
            | Command::AmigaMakefiles
            | Command::ToggleTerminal
            | Command::NewImage
            | Command::OpenUrl
            | Command::OpenMindatLink
            | Command::LoadFromPaper
            | Command::Macintosh
            | Command::OpenModuleOnline
            | Command::CatalogueSearch
            | Command::CatalogueSearchZxdb
            | Command::Clambers
            | Command::DebugPhpListen
            | Command::UseClipboard(_)
            | Command::Features
            | Command::WslCommands
            | Command::WhatsNew
            | Command::AgentNew
            | Command::Usage
            | Command::HostRelay
            | Command::Guide(_)
            | Command::GitClone
            | Command::ToolbarButtons
            | Command::KeyboardShortcuts
            // With nothing open, it asks for a file to disassemble.
            | Command::Disassemble
            | Command::InvestigationNotes
            | Command::SaveDecrunched
            | Command::RasterDesigner
            // The Retro menu's tools and converters: each opens its own box, taking the file in front if it suits.
            | Command::PixelEditor
            | Command::TileMapEditor
            | Command::Mode7Editor
            | Command::RetroPictures
            | Command::OpenFromAudio
            | Command::ReadTape
            | Command::SoundEffects
            | Command::Synthesizer
            | Command::NewMidiSong
            | Command::Ripper
            | Command::TableGenerator
            | Command::GradientMaker
            | Command::DevTools(_)
            | Command::AmigaHardware
            | Command::AmigaBitplanes
            | Command::BlitterMinterms
            | Command::AmigaNdk
            | Command::AmigaTools
            | Command::Atari2600Graphics
            | Command::CartView
            | Command::AtariHardware
            | Command::StPictures
            | Command::AtariBlitter
            | Command::AtariTimers
            | Command::StTools
            | Command::C64Hardware
            | Command::C64Pictures
            | Command::C64RasterLines
            | Command::C64RasterIrqs
            | Command::C64Tools
            | Command::RestoreSamples
            | Command::ScreenDesigner
            | Command::NextPainter
            // The early computers' first programs, each a new file.
            | Command::NewUsual(_)
            // Boxes that choose their own files, or set things up, so want nothing open.
            | Command::CompareFiles
            | Command::CompareFolders
            | Command::CompareSessions
            | Command::ApplyPatch
            | Command::Merge
            | Command::ChooseAssembler
            | Command::Compilers
            | Command::SourceControl
            | Command::GitWizard
            | Command::GitUseTools
            | Command::GitStopTools
            | Command::NewTag
            | Command::EditTags
            | Command::CheckOpticos
            | Command::Toggle(_) => true,
            Command::Php(action) => self.php_can(action),
            Command::PyR(action) => self.python_can(action),
            // Tasks run in the project's folder, so need a project or a file in one.
            Command::BuildTask | Command::TestTask | Command::OutdatedPackages | Command::DebugTask(_) => has_project || !no_file,
            Command::EditTasks => has_project,
            // Catalogs are worked on from their description or a translation.
            Command::CatalogCheck | Command::CatalogMake | Command::CatalogFlexCat => doc.path.as_deref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cd") || e.eq_ignore_ascii_case("ct"))),
            Command::CatalogTranslation => doc.path.as_deref().is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("cd"))),
            _ => text,
        }
    }

    fn menu_item(&self, ui: &mut Ui, label: &str, shortcut: &str, command: Command, chosen: &mut Option<Command>) {
        // Paint's switches are ticked while they are on.
        if let Command::Paint(act) = command
            && let Some(mut on) = self.paint_ticked(act)
        {
            #[cfg(test)]
            super::ribbon_bar::note_drawn(ui.ctx(), false, command, self.can(command), Some(on));
            if ui.add_enabled(self.can(command), egui::Checkbox::new(&mut on, crate::i18n::tr(label))).clicked() {
                *chosen = Some(command);
                ui.close();
            }
            return;
        }
        #[cfg(test)]
        super::ribbon_bar::note_drawn(ui.ctx(), false, command, self.can(command), None);
        let button = Button::new(crate::i18n::tr(label)).shortcut_text(RichText::new(shown_shortcut(&super::keys_host::shown_for(command, shortcut))).color(theme::text_faint())).min_size(egui::vec2(MENU_WIDTH - 16.0, 0.0));
        let enabled = self.can(command);
        let response = ui.add_enabled(enabled, button);
        let response = if !enabled && command.needs_gw() { response.on_disabled_hover_text(crate::greaseweazle::missing_reason()) } else { response };
        if response.clicked() {
            *chosen = Some(command);
            ui.close();
        }
    }

    /// Draws a menu's entries. Opened out, every sub-menu is drawn in place, for a picture of everything or a test.
    pub(super) fn draw_entries(&mut self, ui: &mut Ui, entries: &[Entry], opened_out: bool, chosen: &mut Option<Command>, picks: &mut Vec<Pick>) {
        self.draw_entries_under(ui, entries, "", opened_out, chosen, picks);
    }

    /// Draws a menu's entries, as `draw_entries` does, knowing where they are in the menus ("Tools/Writing", in
    /// English), so the sub-menus inside that the profile hides are left out, as `profile_entries` leaves out the
    /// menu's own. A list that isn't a menu's (a ribbon drop-down of its own) has no place, and is drawn whole.
    fn draw_entries_under(&mut self, ui: &mut Ui, entries: &[Entry], under: &str, opened_out: bool, chosen: &mut Option<Command>, picks: &mut Vec<Pick>) {
        let kept;
        let entries = if under.is_empty() {
            entries
        } else {
            kept = self.profile_entries(under, entries);
            &kept
        };
        let inside = |label: &str| if under.is_empty() { String::new() } else { format!("{under}/{label}") };
        for entry in entries {
            match entry {
                Item(label, command) => self.menu_item(ui, label, "", *command, chosen),
                Keyed(label, command, key) => self.menu_item(ui, label, key, *command, chosen),
                Check(label, flag) => {
                    let mut on = self.flag_on(*flag);
                    #[cfg(test)]
                    super::ribbon_bar::note_drawn(ui.ctx(), false, Command::Toggle(*flag), self.can(Command::Toggle(*flag)), Some(on));
                    if ui.add_enabled(self.can(Command::Toggle(*flag)), egui::Checkbox::new(&mut on, crate::i18n::tr(label))).clicked() {
                        *chosen = Some(Command::Toggle(*flag));
                    }
                }
                Sub(label, inner) if opened_out => {
                    ui.label(RichText::new(crate::i18n::tr(label)).color(theme::text_dim()));
                    ui.indent(*label, |ui| self.draw_entries_under(ui, inner, &inside(label), true, chosen, picks));
                }
                // Laid open for a picture, a sub-menu shows as it does in a menu that's been clicked: a name and an arrow.
                Sub(label, _) if self.drawing_open => {
                    ui.add(Button::new(crate::i18n::tr(label)).shortcut_text(RichText::new(crate::i18n::tr("\u{203A}")).color(theme::text_faint())).min_size(egui::vec2(MENU_WIDTH - 16.0, 0.0)));
                }
                // Open recent: its tabs at the top change what it lists without closing it, and the tabs closed
                // lately follow the list.
                Sub(label, [Entry::Live(_, live @ Live::RecentFiles), rest @ ..]) => {
                    crate::fit::menu_button_kept_open(ui, crate::i18n::tr(label), |ui| {
                        ui.set_min_width(MENU_WIDTH);
                        self.live_entries(ui, *live, label, chosen, picks);
                        self.draw_entries_under(ui, rest, &inside(label), false, chosen, picks);
                    });
                }
                Sub(label, inner) => {
                    crate::fit::menu_button(ui, crate::i18n::tr(label), |ui| {
                        ui.set_min_width(MENU_WIDTH);
                        self.draw_entries_under(ui, inner, &inside(label), false, chosen, picks);
                    });
                }
                Entry::Live(label, live) if opened_out || matches!(*live, Live::TabSize | Live::TagList) => self.live_entries(ui, *live, label, chosen, picks),
                Entry::Live(label, _) if self.drawing_open => {
                    ui.add(Button::new(crate::i18n::tr(label)).shortcut_text(RichText::new(crate::i18n::tr("\u{203A}")).color(theme::text_faint())).min_size(egui::vec2(MENU_WIDTH - 16.0, 0.0)));
                }
                // The recent files' menu has tabs at its top, which change what it lists without closing it.
                Entry::Live(label, live @ Live::RecentFiles) => {
                    crate::fit::menu_button_kept_open(ui, crate::i18n::tr(label), |ui| {
                        ui.set_min_width(MENU_WIDTH);
                        self.live_entries(ui, *live, label, chosen, picks);
                    });
                }
                Entry::Live(label, live) => {
                    crate::fit::menu_button(ui, crate::i18n::tr(label), |ui| {
                        ui.set_min_width(MENU_WIDTH);
                        self.live_entries(ui, *live, label, chosen, picks);
                    });
                }
                Line => {
                    ui.separator();
                }
            }
        }
    }

    /// A list of the menus' entries in one of the ribbon's drop-downs, drawn as the menus draw it, with what's
    /// picked from it done. A list that changes, such as the recent files, is drawn in place. `under` is the menu
    /// the list is, in English, when it's a whole menu, so the profile's hidden sub-menus inside are left out.
    pub(super) fn drop_down_list(&mut self, ui: &mut Ui, entries: &[Entry], under: &str) -> Option<Command> {
        let mut chosen = None;
        let mut picks = Vec::new();
        ui.set_min_width(MENU_WIDTH);
        match entries {
            [Entry::Live(label, live)] => self.live_entries(ui, *live, label, &mut chosen, &mut picks),
            _ => self.draw_entries_under(ui, entries, under, false, &mut chosen, &mut picks),
        }
        self.carry_out(picks);
        chosen
    }

    fn live_entries(&mut self, ui: &mut Ui, live: Live, label: &str, chosen: &mut Option<Command>, picks: &mut Vec<Pick>) {
        let empty = |ui: &mut Ui, words: &str| {
            ui.label(RichText::new(words).color(theme::text_faint()));
        };
        let name_of = |path: &Path| path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned());
        match live {
            Live::RecentFiles => {
                // Two tabs: the recent projects, shown first each time the menu opens, and the recent files, grouped
                // by the project each was in.
                let mut tab = self.recent_lists.menu_tab(ui.ctx().cumulative_pass_nr());
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut tab, super::recent::Tab::Projects, crate::i18n::tr("Projects"));
                    ui.selectable_value(&mut tab, super::recent::Tab::Files, crate::i18n::tr("Files"));
                });
                self.recent_lists.choose_menu_tab(tab);
                ui.separator();
                if tab == super::recent::Tab::Projects {
                    self.recent_project_entries(ui, picks);
                    return;
                }
                if self.panels.recent.is_empty() {
                    empty(ui, crate::i18n::tr("Files you open will be listed here."));
                }
                let groups = super::recent::grouped(&self.panels.recent[..self.panels.recent.len().min(super::recent::MENU_FILES)], &self.recent_in);
                for group in &groups {
                    let heading = self.recent_lists.group_name(group);
                    ui.label(RichText::new(heading).size(11.5).color(theme::text_faint()));
                    for path in &group.files {
                        let folder = path.parent().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                        let button = Button::new(name_of(path)).shortcut_text(RichText::new(folder).color(theme::text_faint()));
                        if ui.add(button).on_hover_text(path.display().to_string()).clicked() {
                            picks.push(Pick::RecentFile(path.clone(), group.project.clone()));
                            ui.close();
                        }
                    }
                }
                if !self.panels.recent.is_empty() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        if ui.button(crate::i18n::tr("Clean up")).on_hover_text(crate::i18n::tr("Take files that are no longer there off the list")).clicked() {
                            picks.push(Pick::Command(Command::CleanRecent));
                            ui.close();
                        }
                        ui.label(RichText::new(crate::i18n::tr("|")).color(theme::text_faint()));
                        if ui.button(crate::i18n::tr("Clear list")).on_hover_text(crate::i18n::tr("Empty the list")).clicked() {
                            picks.push(Pick::Command(Command::ClearRecent));
                            ui.close();
                        }
                    });
                }
            }
            Live::RecentlyClosed => {
                if self.closed_tabs.is_empty() {
                    empty(ui, crate::i18n::tr("Tabs you close will be listed here."));
                }
                for (n, tab) in self.closed_tabs.iter().rev().enumerate() {
                    let folder = tab.path.parent().and_then(Path::file_name).map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    let button = Button::new(tab.name()).shortcut_text(RichText::new(folder).color(theme::text_faint()));
                    if ui.add(button).on_hover_text(tab.path.display().to_string()).clicked() {
                        picks.push(Pick::Command(Command::ReopenClosedAt(n)));
                        ui.close();
                    }
                }
            }
            Live::Tasks => {
                let tasks = self.tasks_here();
                if tasks.is_empty() {
                    empty(ui, crate::i18n::tr("No tasks here: none of Cargo.toml, a Makefile, package.json, go.mod or CMakeLists.txt above the file, and no project tasks."));
                }
                let folder = self.task_folder();
                for (index, task) in tasks.iter().enumerate() {
                    // A package.json script can also be run under the debugger, from the button beside it.
                    let debuggable = folder.as_deref().is_some_and(|f| crate::node_tools::script_of(f, &task.command).is_some());
                    ui.horizontal(|ui| {
                        if ui.add(Button::new(task.name.as_str()).shortcut_text(RichText::new(task.kind.label()).color(theme::text_faint()))).on_hover_text(&task.command).clicked() {
                            picks.push(Pick::Command(Command::RunTask(index)));
                            ui.close();
                        }
                        if debuggable && ui.button(crate::i18n::tr("Debug")).on_hover_text(crate::i18n::tr("Run this script under the debugger (js-debug)")).clicked() {
                            picks.push(Pick::Command(Command::DebugTask(index)));
                            ui.close();
                        }
                    });
                }
            }
            Live::NewAs => {
                // The kinds chosen last, first, then a line; they may have been taken off the list since.
                let recent: Vec<usize> = self.recent_new_kinds.iter().filter_map(|name| self.new_kinds.iter().position(|kind| kind.name == *name)).collect();
                for &index in &recent {
                    let kind = &self.new_kinds[index];
                    let ending = if kind.ending.is_empty() { String::new() } else { format!(".{}", kind.ending) };
                    if ui.add(Button::new(kind.name.as_str()).shortcut_text(RichText::new(ending).color(theme::text_faint()))).clicked() {
                        picks.push(Pick::Command(Command::NewAs(index)));
                        ui.close();
                    }
                }
                if !recent.is_empty() {
                    ui.separator();
                }
                if ui.button(crate::i18n::tr("Picture\u{2026}")).on_hover_text(crate::i18n::tr("A picture to paint in Limonite Paint")).clicked() {
                    picks.push(Pick::Command(Command::Paint(PaintAct::New)));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Tile map\u{2026}")).on_hover_text(crate::i18n::tr("Characters, tiles and a map of them for a game's levels, painted in Limonite Paint")).clicked() {
                    picks.push(Pick::Command(Command::Paint(PaintAct::NewTileMap)));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("Character set\u{2026}")).on_hover_text(crate::i18n::tr("A font or character set for a machine, painted as a sheet of glyphs in Limonite Paint")).clicked() {
                    picks.push(Pick::Command(Command::Paint(PaintAct::NewCharset)));
                    ui.close();
                }
                if ui.button(crate::i18n::tr("LimAmp skin\u{2026}")).on_hover_text(crate::i18n::tr("A skin for the LimAmp music player, painted sheet by sheet in Limonite Paint")).clicked() {
                    picks.push(Pick::Command(Command::Paint(PaintAct::NewSkin)));
                    ui.close();
                }
                ui.separator();
                // A sub-menu for each kind of machine, and the modern languages, so the list stays short.
                for group in super::new_kinds::GROUPS {
                    let members: Vec<usize> = self.new_kinds.iter().enumerate().filter(|(_, kind)| kind.group() == group).map(|(index, _)| index).collect();
                    // Creative writing always has the manuscript, even if its file kinds were taken off the list.
                    let writing = group == "Creative writing";
                    let music = group == "Music";
                    let games = group == "Games";
                    if members.is_empty() && !writing && !music && !games || !self.profile_shows(crate::profiles::Part::NewAs, group) {
                        continue;
                    }
                    crate::fit::menu_button(ui, crate::i18n::tr(group), |ui| {
                        if writing && ui.button(crate::i18n::tr("Manuscript (novel)\u{2026}")).on_hover_text(crate::i18n::tr("A folder of Markdown chapters with scenes, a corkboard, characters, places and word-count goals")).clicked() {
                            picks.push(Pick::Command(Command::NewManuscript));
                            ui.close();
                        }
                        if group == "Games" && ui.button(crate::i18n::tr("Platform game")).on_hover_text(crate::i18n::tr("A game made of rooms, tiles, actors and rules, designed here and played here, built as a release for each machine")).clicked() {
                            picks.push(Pick::Command(Command::Gamekit(super::gamekit_host::GamekitCmd::New)));
                            ui.close();
                        }
                        if group == "Games" && ui.button(crate::i18n::tr("Platform game: the example\u{2026}")).on_hover_text(crate::i18n::tr("An original three-room game with its Spectrum and Next pictures, put in a folder of its own: F5 plays it, F9 builds a release and runs it")).clicked() {
                            picks.push(Pick::Command(Command::Gamekit(super::gamekit_host::GamekitCmd::Example)));
                            ui.close();
                        }
                        if music {
                            for target in crate::tracker::doc::Target::CHOICES {
                                if ui.button(target.label()).on_hover_text(crate::i18n::tr("A song to write in Limoniter's tracker, saved as a .mod or an .xm")).clicked() {
                                    picks.push(Pick::Command(Command::Tracker(super::tracker_host::TrackerCmd::New(target))));
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui.button(crate::i18n::tr("MIDI song")).on_hover_text(crate::i18n::tr("A song to write in the piano roll with any of Limoniter's instruments, saved as a .mid or a .limsong")).clicked() {
                                picks.push(Pick::Command(Command::NewMidiSong));
                                ui.close();
                            }
                            if ui.button(crate::i18n::tr("Sound")).on_hover_text(crate::i18n::tr("A sound to record, draw or edit in Limoniter's sound editor, saved as WAV, FLAC, MP3 and more")).clicked() {
                                picks.push(Pick::Command(Command::Sound(SoundCmd::New)));
                                ui.close();
                            }
                            if ui.button(crate::i18n::tr("Synthesizer sound")).on_hover_text(crate::i18n::tr("A sound to make and play in Limoniter's FM synthesizer, saved as a .limfm")).clicked() {
                                picks.push(Pick::Command(Command::Synthesizer));
                                ui.close();
                            }
                            for machine in crate::chiptrack::Machine::ALL {
                                if ui.button(machine.label()).on_hover_text(crate::i18n::tr("A chip song to write in Limoniter's tracker, saved as a .lcs and exported as WAV or VGM")).clicked() {
                                    picks.push(Pick::Command(Command::Tracker(super::tracker_host::TrackerCmd::NewChip(machine))));
                                    ui.close();
                                }
                            }
                        }
                        for index in members {
                            let kind = &self.new_kinds[index];
                            let ending = if kind.ending.is_empty() { String::new() } else { format!(".{}", kind.ending) };
                            if ui.add(Button::new(kind.name.as_str()).shortcut_text(RichText::new(ending).color(theme::text_faint()))).clicked() {
                                picks.push(Pick::Command(Command::NewAs(index)));
                                ui.close();
                            }
                        }
                        // A C program for the Amiga is usually a project (makefiles for amiga-gcc, vbcc and SAS/C),
                        // so it's offered beside the single files.
                        if group == "Amiga" {
                            ui.separator();
                            if ui.button(crate::i18n::tr("New Amiga C project\u{2026}")).clicked() {
                                picks.push(Pick::Command(Command::AmigaNewProject));
                                ui.close();
                            }
                        }
                    });
                }
                // The project's own templates, under its name.
                let own = self.project_templates();
                if !own.is_empty()
                    && let Some(project) = &self.project
                {
                    crate::fit::menu_button(ui, project.name.as_str(), |ui| {
                        for (index, template) in own.iter().enumerate() {
                            let label = if template.folder { format!("{}/", template.name) } else { template.name.clone() };
                            if ui.button(label).clicked() {
                                picks.push(Pick::Command(Command::NewFromTemplate(index)));
                                ui.close();
                            }
                        }
                    });
                }
                ui.separator();
                if ui.button(crate::i18n::tr("Change this list\u{2026}")).clicked() {
                    picks.push(Pick::Command(Command::EditNewKinds));
                    ui.close();
                }
            }
            Live::RecentProjects => self.recent_project_entries(ui, picks),
            Live::ProjectAutosave => {
                // This project's own choice, which beats the settings'; None leaves it to them.
                let chosen = self.project.as_ref().and_then(|project| project.autosave);
                let mut choices: Vec<(Option<crate::settings::AutosaveChoice>, &str)> = vec![(None, "As in the settings"), (Some(crate::settings::AutosaveChoice::Off), "Not by themselves")];
                choices.extend(crate::settings::AutosaveWhen::ALL.into_iter().map(|when| (Some(crate::settings::AutosaveChoice::When(when)), when.label())));
                for (choice, label) in choices {
                    if ui.add_enabled(self.project.is_some(), Button::selectable(chosen == choice, crate::i18n::tr(label))).clicked() {
                        picks.push(Pick::Command(Command::ProjectAutosave(choice)));
                        ui.close();
                    }
                }
            }
            Live::ClaudeCode => {
                // Only there when a Claude Code in the terminal is connected to be told.
                if self.claude_connected() {
                    ui.separator();
                    if ui.add_enabled(!self.no_file(), Button::new(crate::i18n::tr("Mention in Claude Code"))).on_hover_text(crate::i18n::tr("Puts this file, and the lines selected, into Claude Code's prompt")).clicked() {
                        picks.push(Pick::Command(Command::MentionInClaude));
                        ui.close();
                    }
                }
            }
            Live::Macros | Live::Scripts => {
                self.library.refresh_if_stale();
                let items = if live == Live::Macros { &self.library.macros } else { &self.library.scripts };
                if items.is_empty() {
                    empty(ui, if live == Live::Macros { "No saved macros yet." } else { "No scripts yet." });
                }
                for item in items {
                    if ui.add_enabled(!self.no_file() || live == Live::Scripts, Button::new(item.name.as_str())).clicked() {
                        picks.push(Pick::Play(item.path.clone()));
                        ui.close();
                    }
                }
            }
            Live::LimAmpSkins => {
                let current = crate::limamp_look::Look::from_setting(self.limamp.prefs.skin.as_deref());
                match super::limamp_skin_menu::skin_items(ui, &current, &super::limamp_skin_menu::listed()) {
                    Some(super::limamp_skin_menu::Ask::Look(look)) => picks.push(Pick::LimAmpSkin(look)),
                    Some(super::limamp_skin_menu::Ask::Act(act)) => *chosen = Some(Command::LimAmp(act)),
                    None => {}
                }
            }
            Live::WindowThemes => {
                let groups = self.themes.groups(crate::theme_folders::Kind::Window);
                crate::theme_folders::grouped_menu(ui, &groups, |ui, name| {
                    if ui.radio(self.themes.window == name, name).clicked() {
                        picks.push(Pick::WindowTheme(name.to_string()));
                        ui.close();
                    }
                });
            }
            Live::DocumentThemes => {
                let groups = self.themes.groups(crate::theme_folders::Kind::Document);
                if !self.themes.rules.is_empty() {
                    empty(ui, crate::i18n::tr("For documents no rule picks a theme for. Themes and rules sets the rules."));
                }
                crate::theme_folders::grouped_menu(ui, &groups, |ui, name| {
                    if ui.radio(self.themes.document == name, name).clicked() {
                        picks.push(Pick::DocumentTheme(name.to_string()));
                        ui.close();
                    }
                });
            }
            Live::ThisDocumentTheme => {
                let usable = !self.no_file();
                let own = self.own_theme(self.active);
                if ui.add_enabled(usable, egui::RadioButton::new(own.is_none(), "As the rules say")).clicked() {
                    picks.push(Pick::ThisDocumentTheme(None));
                    ui.close();
                }
                let groups = self.themes.groups(crate::theme_folders::Kind::Document);
                crate::theme_folders::grouped_menu(ui, &groups, |ui, name| {
                    if ui.add_enabled(usable, egui::RadioButton::new(own.as_deref() == Some(name), name)).clicked() {
                        picks.push(Pick::ThisDocumentTheme(Some(name.to_string())));
                        ui.close();
                    }
                });
            }
            Live::Devices => {
                if self.sends.devices.is_empty() {
                    empty(ui, crate::i18n::tr("Devices you set up are listed here. Manage devices adds one: a card, a folder, a server, a Spectrum Next or an Ultimate 64."));
                }
                let usable = !self.no_file() && self.docs[self.active].browser.is_none();
                for number in 0..self.sends.devices.len() {
                    let device = self.sends.devices[number].clone();
                    let absent = matches!(&device.place, crate::deploy::Place::Card { label, .. } if self.sends.card_present(label) == Some(false));
                    let label = if absent { crate::i18n::tf!("{}  (not plugged in)", device.name) } else { device.name.clone() };
                    if ui.add_enabled(usable, Button::new(label)).on_hover_text(device.place.describe()).clicked() {
                        picks.push(Pick::Device(number));
                        ui.close();
                    }
                }
            }
            Live::Machines => {
                // What the file in front would run as, so each machine says whether it can take it.
                let hard_disk = if self.no_file() {
                    None
                } else if self.amiga_hard_disk_in_front().is_some() || self.amiga_cd_in_front().is_some() {
                    Some(super::run_host::Target::Amiga)
                } else {
                    self.pc_hard_disk_in_front().map(|_| super::run_host::Target::Pc)
                };
                let runnable = if self.no_file() || hard_disk.is_some() { None } else { self.runnable_quietly().ok().flatten() };
                let mut targets = vec![(super::run_host::Target::BuiltIn, super::run_host::BUILT_IN_NAME.to_string(), Pick::RunOn(None)), (super::run_host::Target::BuiltIn2600, super::run_host::BUILT_IN_2600_NAME.to_string(), Pick::Command(Command::RunOnBuiltIn2600)), (super::run_host::Target::BuiltInVectrex, super::run_host::BUILT_IN_VECTREX_NAME.to_string(), Pick::Command(Command::RunOnBuiltInVectrex))];
                // The file in front's machine, in Limoniter's window, when it has a libretro core.
                if let Some(machine) = runnable.as_ref().map(|run| run.machine).filter(|m| crate::retro::core_for(*m).is_some()) {
                    targets.push((super::run_host::Target::Retro(machine), crate::retro::target_name(machine), Pick::Command(Command::RunInWindow(machine))));
                }
                targets.extend((0..self.sends.devices.len()).map(|n| (super::run_host::Target::Device(n), self.sends.devices[n].name.clone(), Pick::RunOn(Some(n)))));
                // With a file in front, every place that could take it is offered, the built-in machines made for
                // it (the PC, the Mac, the Acorns...) first, as F9's box offers them.
                if let Some(machine) = hard_disk {
                    targets = vec![(machine, self.target_name(machine), Pick::RunOnTarget(machine))];
                } else if let Some(run) = runnable.as_ref() {
                    targets = self.targets_for(run).into_iter().map(|(target, name, _)| (target, name, Pick::RunOnTarget(target))).collect();
                }
                for (target, name, pick) in targets {
                    let suits = runnable.as_ref().map(|run| self.suits(target, run));
                    let button = ui.add_enabled(!matches!(suits, Some(Err(_))), Button::new(name));
                    let button = match &suits {
                        // A machine in Limoniter's window that lacks only a download can be installed from F9's box.
                        Some(Err(why)) if matches!(target, super::run_host::Target::Retro(_)) && runnable.as_ref().and_then(|run| crate::retro::missing(run.machine, run)).is_some_and(|missing| missing.button().is_some()) => button.on_disabled_hover_text(crate::i18n::tf!("{why} F9's Run on machine box can install it.")),
                        Some(Err(why)) => button.on_disabled_hover_text(why.as_str()),
                        _ => button,
                    };
                    if button.clicked() {
                        picks.push(pick);
                        ui.close();
                    }
                }
                // F9 runs where it was first told; this changes that for the file in front's machine.
                if let Some(run) = runnable.as_ref() {
                    ui.separator();
                    let now = self.running.default_for(run.machine).map(str::to_string);
                    let hover = match now {
                        Some(place) => crate::i18n::tf!("F9 runs {} programs on {place}. Choose another place, kept for next time.", run.machine.name()),
                        None => crate::i18n::tf!("Choose where F9 runs {} programs, kept for next time.", run.machine.name()),
                    };
                    if ui.button(crate::i18n::tr("Where F9 runs these\u{2026}")).on_hover_text(hover).clicked() {
                        picks.push(Pick::WhereF9Runs);
                        ui.close();
                    }
                }
            }
            Live::AddOns => {
                self.addons.refresh_if_stale();
                let commands = self.addons.commands();
                if commands.is_empty() {
                    empty(ui, crate::i18n::tr("Add-ons that are on list their commands here. Manage add-ons turns them on."));
                }
                for (number, listed) in commands.iter().enumerate() {
                    if ui.button(listed.title.as_str()).on_hover_text(crate::i18n::tf!("From {}", listed.addon)).clicked() {
                        picks.push(Pick::AddOn(number));
                        ui.close();
                    }
                }
            }
            Live::Snippets => {
                if self.snippets.is_empty() {
                    empty(ui, crate::i18n::tr("Snippets you make will be listed here."));
                }
                let usable = !self.no_file() && !self.docs[self.active].hex_mode;
                for (index, snippet) in self.snippets.iter().enumerate() {
                    let preview: String = snippet.body.chars().take(200).collect();
                    if ui.add_enabled(usable, Button::new(snippet.name.as_str())).on_hover_text(preview).clicked() {
                        picks.push(Pick::Snippet(index));
                        ui.close();
                    }
                }
            }
            Live::Layouts | Live::DeleteLayouts => {
                if self.layouts.is_empty() {
                    empty(ui, crate::i18n::tr("Layouts you save will be listed here."));
                }
                for (index, layout) in self.layouts.iter().enumerate() {
                    if ui.button(layout.name.as_str()).clicked() {
                        picks.push(if live == Live::Layouts { Pick::UseLayout(index) } else { Pick::DeleteLayout(index) });
                        ui.close();
                    }
                }
            }
            Live::SurroundSnippets => {
                // The snippets that take in the selection: those with $SELECTION in them.
                let usable = !self.no_file() && !self.docs[self.active].hex_mode;
                let mut any = false;
                for (index, snippet) in self.snippets.iter().enumerate().filter(|(_, s)| s.body.contains("$SELECTION")) {
                    any = true;
                    let preview: String = snippet.body.chars().take(200).collect();
                    if ui.add_enabled(usable, Button::new(snippet.name.as_str())).on_hover_text(preview).clicked() {
                        picks.push(Pick::Snippet(index));
                        ui.close();
                    }
                }
                if !any {
                    empty(ui, crate::i18n::tr("Snippets with $SELECTION in them will be listed here."));
                }
            }
            Live::TagList => {
                let usable = !self.no_file() && !self.docs[self.active].hex_mode;
                for tag in crate::own_tags::all() {
                    let mut job = egui::text::LayoutJob::default();
                    RichText::new(crate::i18n::tr("\u{25A0}  ")).color(tag.colour).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    RichText::new(tag.name.as_str()).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                    let mut button = Button::new(job);
                    if !tag.key.is_empty() {
                        button = button.shortcut_text(RichText::new(shown_shortcut(&tag.key)).color(theme::text_faint()));
                    }
                    let response = ui.add_enabled(usable, button);
                    let response = if tag.project { response.on_hover_text(crate::i18n::tr("Kept with this project")) } else { response };
                    if response.clicked() {
                        picks.push(Pick::Command(Command::Tag(tag.id)));
                        ui.close();
                    }
                }
            }
            Live::Tags => {
                let text = &self.docs[self.active].text;
                let tags = if self.docs[self.active].hex_mode || self.no_file() { Vec::new() } else { text.tags() };
                if tags.is_empty() {
                    empty(ui, crate::i18n::tr("Sections you tag with a colour will be listed here."));
                }
                // What's typed narrows the list to the tags whose name has it, or the lines that do.
                let filter_key = "tag-go-to-filter";
                let filter_id = ui.scope_id().with(filter_key);
                let mut typed = ui.data_mut(|data| data.get_temp::<String>(filter_id)).unwrap_or_default();
                if !tags.is_empty() {
                    let field = ui.add(egui::TextEdit::singleline(&mut typed).hint_text(crate::i18n::tr("Type a tag's name")).desired_width(MENU_WIDTH - 24.0));
                    if !field.has_focus() && typed.is_empty() && ui.memory(|m| m.focused().is_none()) {
                        field.request_focus();
                    }
                    ui.data_mut(|data| data.insert_temp(filter_id, typed.clone()));
                }
                let wanted = typed.trim().to_lowercase();
                let named: Vec<u8> = crate::own_tags::matching(&typed).into_iter().map(|t| t.id).collect();
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    let mut listed = 0;
                    for (first, last, colour) in tags {
                        let words: String = text.format.readable_text(&text.line(first)).trim().chars().take(48).collect();
                        let name = crate::own_tags::name(colour);
                        if !wanted.is_empty() && !named.contains(&colour) && !words.to_lowercase().contains(&wanted) {
                            continue;
                        }
                        listed += 1;
                        let mut job = egui::text::LayoutJob::default();
                        RichText::new(crate::i18n::tr("\u{25A0}  ")).color(crate::own_tags::colour(colour)).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                        RichText::new(crate::i18n::tf!("{}  ", name)).strong().append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                        RichText::new(crate::i18n::tf!("{}  ", first + 1)).color(theme::text_faint()).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                        RichText::new(if words.is_empty() { crate::i18n::tr("(blank line)").to_string() } else { words }).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                        if ui.button(job).on_hover_text(crate::i18n::tf!("Lines {} to {}", first + 1, last + 1)).clicked() {
                            picks.push(Pick::Line(first));
                            ui.close();
                        }
                    }
                    if listed == 0 && !wanted.is_empty() {
                        empty(ui, crate::i18n::tr("No tag has that name."));
                    }
                });
            }
            Live::Bookmarks => {
                let text = &self.docs[self.active].text;
                let marks = if self.docs[self.active].hex_mode || self.no_file() { Vec::new() } else { text.bookmarks() };
                if marks.is_empty() {
                    empty(ui, crate::i18n::tr("Lines you bookmark (Ctrl+Alt+K) will be listed here."));
                }
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for line in marks.into_iter().take(500) {
                        let words: String = text.format.readable_text(&text.line(line)).trim().chars().take(48).collect();
                        let mut job = egui::text::LayoutJob::default();
                        RichText::new(crate::i18n::tf!("{}  ", line + 1)).color(theme::text_faint()).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                        RichText::new(if words.is_empty() { crate::i18n::tr("(blank line)").to_string() } else { words }).append_to(&mut job, ui.style(), egui::FontSelection::Default, egui::Align::Center);
                        if ui.button(job).clicked() {
                            picks.push(Pick::Line(line));
                            ui.close();
                        }
                    }
                });
            }
            Live::TabSize => {
                ui.horizontal(|ui| {
                    ui.label(crate::i18n::tr(&*label));
                    ui.add(egui::DragValue::new(&mut self.view.tab_size).range(text_buffer::MIN_TAB_SIZE..=text_buffer::MAX_TAB_SIZE)).on_hover_text(crate::i18n::tr("Columns from one tab stop to the next, for all open files"));
                });
            }
        }
        let _ = chosen;
    }

    /// The recent projects, each by its name, with a folder opened as a project showing its folder faintly.
    fn recent_project_entries(&mut self, ui: &mut Ui, picks: &mut Vec<Pick>) {
        if self.recent_projects.is_empty() {
            ui.label(RichText::new(crate::i18n::tr("Projects you open will be listed here.")).color(theme::text_faint()));
        }
        for path in self.recent_projects.clone() {
            let (name, place, folder) = self.recent_lists.shown_as(&path);
            let faint = if folder { super::recent::shortened(&place, 40) } else { String::new() };
            if ui.add(Button::new(name).shortcut_text(RichText::new(faint).color(theme::text_faint()))).on_hover_text(place).clicked() {
                picks.push(Pick::Project(path));
                ui.close();
            }
        }
    }

    fn carry_out(&mut self, picks: Vec<Pick>) {
        for pick in picks {
            match pick {
                Pick::RecentFile(path, project) => self.open_recent_file(path, project),
                Pick::Project(path) => self.open_project_busy(&path),
                Pick::LimAmpSkin(look) => self.limamp_set_look(&look),
                Pick::Snippet(index) => self.insert_snippet(index),
                Pick::UseLayout(index) => self.apply_layout(index),
                Pick::DeleteLayout(index) => {
                    if index < self.layouts.len() {
                        self.layouts.remove(index);
                    }
                }
                Pick::Line(line) => {
                    let text = &mut self.doc().text;
                    text.move_caret(line, 0, false);
                    text.reveal = true;
                    self.pending_focus = true;
                }
                Pick::AddOn(number) => self.pending_command = Some(Command::AddOn(number)),
                Pick::Device(number) => self.pending_command = Some(Command::SendTo(number)),
                Pick::Command(command) => self.pending_command = Some(command),
                Pick::RunOn(None) => self.pending_command = Some(Command::RunOnBuiltIn),
                Pick::RunOn(Some(number)) => self.pending_command = Some(Command::RunOn(number)),
                Pick::RunOnTarget(target) => self.run_on_target(target),
                Pick::WhereF9Runs => self.ask_where_f9_runs(),
                Pick::WindowTheme(name) => {
                    self.themes.window = name;
                    self.save_settings_if_changed();
                }
                Pick::DocumentTheme(name) => {
                    self.themes.document = name;
                    self.save_settings_if_changed();
                }
                Pick::ThisDocumentTheme(name) => self.set_file_theme(self.active, name),
                Pick::Play(path) => {
                    if self.library.macros.iter().any(|item| item.path == path) {
                        self.current_macro = Some(script_host::CurrentMacro { name: path.file_stem().map_or_else(String::new, |n| n.to_string_lossy().into_owned()), path: Some(path.clone()), source: String::new() });
                    }
                    self.pending_play = Some((Some(path), scripting::Repeat::Once));
                }
            }
        }
    }


    /// The bar along the top: the menus, and the box that finds any command.
    pub(super) fn top_bar(&mut self, ui: &mut Ui) -> Option<Command> {
        let mut chosen = None;
        let mut picks = Vec::new();
        let mut first_menu_left = 0.0;
        self.bar_drawn.clear();
        egui::MenuBar::new().ui(ui, |ui| {
            ui.spacing_mut().button_padding = egui::vec2(9.0, 4.0);
            first_menu_left = ui.cursor().min.x;
            if self.sound_front() {
                // A sound being edited: the whole bar is the editor's.
                let first = self.sound_menus(ui, &mut chosen, &mut picks);
                ui.ctx().data_mut(|d| d.insert_temp(super::access_host::first_menu_key(), first));
            } else if self.paint_front() {
                // A picture being painted: the whole bar is Paint's, with the ribbon's tabs left out.
                let first = self.paint_menus(ui, &mut chosen, &mut picks);
                ui.ctx().data_mut(|d| d.insert_temp(super::access_host::first_menu_key(), first));
            } else if self.view.ribbon {
                // The ribbon's tabs take the menus' place.
                self.ribbon_tab_bar(ui, &mut chosen);
            } else {
                for (number, (title, entries)) in MENUS.iter().enumerate() {
                    if !self.profile_shows(crate::profiles::Part::Menu, title) {
                        continue;
                    }
                    self.bar_drawn.push(title);
                    let menu = crate::fit::menu_button(ui, crate::i18n::tr(title), |ui| {
                        ui.set_min_width(MENU_WIDTH);
                        self.draw_entries_under(ui, entries, title, false, &mut chosen, &mut picks);
                    });
                    if number == 0 {
                        ui.ctx().data_mut(|d| d.insert_temp(super::access_host::first_menu_key(), menu.response.id));
                    }
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if command_box(ui).clicked() {
                    chosen = Some(Command::CommandPalette);
                }
                ui.add_space(2.0);
                if self.ribbon_switch(ui) {
                    chosen = Some(Command::Toggle(Flag::Ribbon));
                }
            });
        });
        // For a picture, or a test: one menu laid open under the bar.
        if let Some((index, opened_out)) = self.shown_menu
            && let Some((title, entries)) = MENUS.get(index)
        {
            let top = ui.min_rect().max.y;
            egui::Area::new(ui.scope_id().with("shown-menu")).order(egui::Order::Foreground).fixed_pos(egui::pos2(first_menu_left + index as f32 * 52.0, top)).show(ui.ctx(), |ui| {
                egui::Frame::menu(ui.style()).show(ui, |ui| {
                    // As a menu opened by a click draws itself.
                    ui.style_mut().visuals.button_frame = false;
                    ui.set_min_width(MENU_WIDTH);
                    self.drawing_open = true;
                    crate::fit::menu_body(ui, |ui| self.draw_entries_under(ui, entries, title, opened_out, &mut chosen, &mut picks));
                    self.drawing_open = false;
                });
            });
        }
        self.carry_out(picks);
        chosen
    }

    // ---------- The command box ----------

    pub(super) fn palette_dialog(&mut self, ctx: &Context) -> bool {
        let Dialog::Palette(state) = &mut self.dialog else {
            return false;
        };
        let (up, down, enter, escape) = ctx.input(|i| (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::Enter), i.key_pressed(Key::Escape)));
        let (page_up, page_down) = ctx.input(|i| (i.key_pressed(Key::PageUp), i.key_pressed(Key::PageDown)));
        let query = state.query.clone();
        let mut all = every_command();
        self.addons.refresh_if_stale();
        all.extend(self.sends.devices.iter().enumerate().map(|(number, device)| Found { path: crate::i18n::tf!("Retro \u{203A} Send to device \u{203A} {}", device.name), shortcut: "", command: Command::SendTo(number), under: ("Retro", "Send to device", ""), was: None }));
        all.push(Found { path: crate::i18n::tf!("Retro \u{203A} Run on \u{203A} {}", super::run_host::BUILT_IN_NAME), shortcut: "", command: Command::RunOnBuiltIn, under: ("Retro", "Run on", ""), was: None });
        all.push(Found { path: crate::i18n::tf!("Retro \u{203A} Run on \u{203A} {}", super::run_host::BUILT_IN_2600_NAME), shortcut: "", command: Command::RunOnBuiltIn2600, under: ("Retro", "Run on", ""), was: None });
        all.push(Found { path: crate::i18n::tf!("Retro \u{203A} Run on \u{203A} {}", super::run_host::BUILT_IN_VECTREX_NAME), shortcut: "", command: Command::RunOnBuiltInVectrex, under: ("Retro", "Run on", ""), was: None });
        all.extend(self.sends.devices.iter().enumerate().map(|(number, device)| Found { path: crate::i18n::tf!("Retro \u{203A} Run on \u{203A} {}", device.name), shortcut: "", command: Command::RunOn(number), under: ("Retro", "Run on", ""), was: None }));
        all.extend(self.addons.commands().into_iter().enumerate().map(|(number, listed)| Found { path: crate::i18n::tf!("Tools \u{203A} Automate \u{203A} Add-ons \u{203A} {} \u{203A} {}", listed.addon, listed.title), shortcut: "", command: Command::AddOn(number), under: ("Tools", "Automate", "Add-ons"), was: None }));
        let mut found = hidden_commands(&query);
        found.extend(matching(&query, all));
        let usable: Vec<bool> = found.iter().map(|each| self.can(each.command)).collect();
        let by_profile: Vec<bool> = found.iter().map(|each| self.hidden_by_profile(each.under)).collect();
        let states: Vec<Option<bool>> = found.iter().map(|each| if let Command::Toggle(flag) = each.command { Some(self.flag_on(flag)) } else { None }).collect();
        let Dialog::Palette(state) = &mut self.dialog else {
            return false;
        };
        if down {
            state.selected = (state.selected + 1).min(found.len().saturating_sub(1));
        }
        if up {
            state.selected = state.selected.saturating_sub(1);
        }
        if page_down {
            state.selected += PALETTE_PAGE;
        }
        if page_up {
            state.selected = state.selected.saturating_sub(PALETTE_PAGE);
        }
        state.selected = state.selected.min(found.len().saturating_sub(1));
        // The list follows the chosen row only when the choice has just moved (or the box has just opened).
        let mut follow = std::mem::take(&mut state.follow) || up || down || page_up || page_down;
        let mut run = None;
        let mut closed = false;
        // As wide as it was last left: its right and left edges drag to widen it.
        let width = self.palette_width.clamp(MIN_PALETTE_WIDTH, MAX_PALETTE_WIDTH);
        let shown = crate::fit::Dialog::new(crate::i18n::tr("Find a command")).title_bar(false).collapsible(false).resizable([true, false]).default_width(width).min_width(MIN_PALETTE_WIDTH).max_width(MAX_PALETTE_WIDTH).anchor(egui::Align2::CENTER_TOP, [0.0, 64.0]).show(ctx, |ui| {
            // The box has no title bar, so it has a close button of its own beside the field.
            let (field, close) = ui
                .horizontal(|ui| {
                    let field = ui.add(egui::TextEdit::singleline(&mut state.query).hint_text(crate::i18n::tr("Type what you want to do, such as \u{201C}sort\u{201D} or \u{201C}wrap\u{201D}")).desired_width(ui.available_width() - 30.0).margin(egui::vec2(10.0, 8.0)).font(egui::FontId::proportional(16.0)));
                    let close = crate::access::called(ui.add(egui::Button::new(RichText::new(crate::i18n::tr("\u{D7}")).size(16.0).color(theme::text_dim())).frame(false)), "Close").on_hover_text(crate::i18n::tr("Close (Esc)")).clicked();
                    (field, close)
                })
                .inner;
            closed |= close;
            if state.focus {
                field.request_focus();
                state.focus = false;
            }
            if field.changed() {
                state.selected = 0;
                follow = true;
            }
            let field_id = field.id;
            ui.add_space(6.0);
            if found.is_empty() {
                ui.label(RichText::new(crate::i18n::tr("Nothing matches that. Try another word.")).color(theme::text_faint()));
            }
            let _list = egui::ScrollArea::vertical().max_height(400.0).show(ui, |ui| {
                for (index, each) in found.iter().enumerate() {
                    let here = index == state.selected;
                    let (rect, response) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 30.0), egui::Sense::click());
                    if here || response.hovered() {
                        ui.painter().rect_filled(rect, 6.0, if here { theme::selected() } else { theme::hover() });
                    }
                    if here && follow {
                        response.scroll_to_me(None);
                    }
                    let (place, name) = each.path.rsplit_once(" \u{203A} ").unwrap_or(("", each.path.as_str()));
                    let colour = if usable[index] { theme::text() } else { theme::text_disabled() };
                    let left = rect.min.x + 12.0;
                    let galley = ui.painter().layout_no_wrap(name.to_string(), egui::FontId::proportional(14.0), colour);
                    let name_width = galley.size().x;
                    ui.painter().galley(egui::pos2(left, rect.center().y - galley.size().y / 2.0), galley, colour);
                    let place_shown = if by_profile[index] { format!("{} ({})", place.replace(" \u{203A} ", " / "), crate::i18n::tr("hidden by your profile")) } else { place.replace(" \u{203A} ", " / ") };
                    ui.painter().text(egui::pos2(left + name_width + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, place_shown, egui::FontId::proportional(12.0), theme::text_faint());
                    let right = match states[index] {
                        Some(true) => "On".to_string(),
                        Some(false) => "Off".to_string(),
                        None => shown_shortcut(&super::keys_host::shown_for(each.command, each.shortcut)),
                    };
                    ui.painter().text(egui::pos2(rect.max.x - 12.0, rect.center().y), egui::Align2::RIGHT_CENTER, &right, egui::FontId::proportional(12.0), theme::text_faint());
                    // Read out as an option in a list, the one chosen being the field's active one, so a screen reader
                    // follows the arrows while the typing stays in the field.
                    let mut spoken = name.to_string();
                    if !place.is_empty() {
                        spoken += &format!(", in {}", place.replace(" \u{203A} ", ", "));
                    }
                    if by_profile[index] {
                        spoken += &format!(", {}", crate::i18n::tr("hidden by your profile"));
                    }
                    if !right.is_empty() {
                        spoken += &format!(", {right}");
                    }
                    crate::access::chosen(&response, egui::Role::ListBoxOption, here, &spoken);
                    if !usable[index] {
                        ui.ctx().accesskit_node_builder(response.id, |node| node.set_disabled());
                    }
                    if here {
                        ui.ctx().accesskit_node_builder(field_id, |node| node.set_active_descendant(response.id.accesskit_id()));
                    }
                    if response.clicked() && usable[index] {
                        run = Some(each.command);
                    }
                }
            });
            #[cfg(test)]
            {
                state.scrolled = _list.state.clamped_offset().y;
            }
            ui.add_space(4.0);
            ui.label(RichText::new(crate::i18n::tr("\u{2191} \u{2193} to choose, Enter to do it, Esc to close")).color(theme::text_faint()).size(11.5));
        });
        if let Some(shown) = shown {
            let now = shown.response.rect.width();
            if (now - self.palette_width).abs() > 1.0 && now >= MIN_PALETTE_WIDTH {
                // Kept with the settings when they're next saved.
                self.palette_width = now;
            }
        }
        if enter && let Some(index) = found.get(state.selected).map(|_| state.selected) && usable[index] {
            run = Some(found[index].command);
        }
        if escape || closed || run.is_some() {
            self.close_dialog();
        }
        self.dialog_was_palette = run.is_some();
        self.pending_command = run;
        true
    }

    pub(super) fn about(&mut self) {
        // Beside the program from the Windows installer; in share/doc/limoniter beside bin/ from the Linux packages.
        let exe = std::env::current_exe().ok();
        let folder = exe.as_deref().and_then(Path::parent);
        let beside = folder.map(|folder| folder.join("THIRD-PARTY-NOTICES.txt"));
        let shared = folder.and_then(Path::parent).map(|up| up.join("share/doc/limoniter/THIRD-PARTY-NOTICES.txt"));
        let notices = beside.into_iter().chain(shared).find(|path| path.is_file());
        self.dialog = Dialog::About { notices };
    }
}

/// Looks like a search box, and opens the command box.
fn command_box(ui: &mut Ui) -> egui::Response {
    let (rect, response) = ui.allocate_exact_size(egui::vec2(250.0, 24.0), egui::Sense::click());
    let back = if response.hovered() { theme::hover() } else { theme::field() };
    ui.painter().rect(rect, 7.0, back, egui::Stroke::new(1.0, theme::border()), egui::StrokeKind::Inside);
    ui.painter().text(egui::pos2(rect.min.x + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, crate::i18n::tr("Find a command\u{2026}"), egui::FontId::proportional(13.0), theme::text_faint());
    ui.painter().text(egui::pos2(rect.max.x - 10.0, rect.center().y), egui::Align2::RIGHT_CENTER, "F1", egui::FontId::proportional(12.0), theme::text_faint());
    crate::access::button(&response, "Find a command (F1)");
    response.on_hover_text(crate::i18n::tr("Find any command by what it does"))
}

/// The command box's narrowest and widest.
/// How far PageUp and PageDown move the choice in the command box.
const PALETTE_PAGE: usize = 10;
const MIN_PALETTE_WIDTH: f32 = 420.0;
const MAX_PALETTE_WIDTH: f32 = 1400.0;

#[cfg(test)]
mod mac_tests {
    #[test]
    fn shortcuts_are_shown_the_macs_way_there() {
        for (pc, mac) in [("Ctrl+S", "\u{2318}S"), ("Ctrl+Shift+S", "\u{21E7}\u{2318}S"), ("Ctrl+Alt+H", "\u{2325}\u{2318}H"), ("Alt+U", "\u{2303}\u{2325}U"), ("Alt+Left", "\u{2318}["), ("Ctrl+Tab", "\u{2303}Tab"), ("F6", "F6"), ("Shift+F3", "\u{21E7}F3")] {
            assert_eq!(super::mac_shortcut(pc), mac, "{pc}");
        }
    }
}

#[cfg(test)]
#[path = "menus_tests.rs"]
pub(super) mod tests;
