//! The menus as tidied in 0.22: every command of 0.21's menus still in them, each at the place the table of moves
//! (`crate::menus_moved`) says, and found by the command box by its old words as well as its new place.

use super::*;

/// The menus of 0.21, every command's place in English, a line each: the place, the profiles whose menus showed it
/// (R, M and W), and its key.
pub(crate) const MENUS_0_21: &str = include_str!("menus_0_21.tsv");

/// Each of 0.21's places, with the profiles that showed it.
/// The list was made on Linux: two items are named for the system they run on ("Move to the Recycle Bin…" and "Show
/// in Explorer" on Windows, Finder on a Mac), so their places are read with this system's names.
pub(crate) fn places_0_21() -> Vec<(&'static str, &'static str)> {
    static PLACES: std::sync::OnceLock<Vec<(&'static str, &'static str)>> = std::sync::OnceLock::new();
    PLACES
        .get_or_init(|| {
            let here = |place: &'static str| -> &'static str {
                let named = place.replace("Move to the Trash\u{2026}", crate::trash::MOVE_TO_BIN).replace("Show in the file manager", crate::platform::SHOW_IN_FILE_MANAGER);
                if named == place { place } else { Box::leak(named.into_boxed_str()) }
            };
            MENUS_0_21.lines().filter_map(|line| line.split('\t').collect::<Vec<_>>().get(..2).map(|parts| (here(parts[0]), parts[1]))).collect()
        })
        .clone()
}

fn places_now() -> Vec<String> {
    every_command_in_english().into_iter().map(|found| found.path).collect()
}

/// Commands added since 0.21, so not in its menus. 0.23: Retro, Load from paper. 0.24: Visual editing, the Auto DJ tab, Open as a document, Investigation notes, Rebuild a program and its rounds. 0.25: How To Code for the Atari 2600, and for the BBC Micro and the Electron, BBC BASIC V programs and Archimedes discs, the Mode 7 teletext editor, the Macintosh. 0.27: the AAA Programming Manual.
const NEWER_THAN_0_21: &[Command] = &[Command::PcTests, Command::SendToSlack, Command::Synthesizer, Command::NewMidiSong, Command::EditInRoll, Command::SaveBasicVProgram, Command::SaveArchimedesDisc, Command::HowToCode2600, Command::HowToCode2600Examples, Command::HowToCodeBbc, Command::HowToCodeBbcExamples, Command::AaaManual, Command::AaaManualExamples, Command::LoadFromPaper, Command::GetBios, Command::ScanBootBlocks, Command::GetBrainfile, Command::ChooseBrainfile, Command::NoBrainfile, Command::ProjectNone, Command::SetPreview(crate::settings::PreviewView::Visual), Command::OpenAsDocument, Command::ReadAsDocument, Command::LimAmp(LimAmpAct::AutoDjTab), Command::InvestigationNotes, Command::RebuildNewProject, Command::RebuildWindow, Command::Mode7Editor, Command::Macintosh, Command::Assets(crate::app::assets_host::Action::CropGif), Command::Assets(crate::app::assets_host::Action::ConvertVideos), Command::Assets(crate::app::assets_host::Action::GifFromVideo), Command::EditAsText, Command::SelectTextBlock];

#[test]
fn every_command_of_0_21_is_still_in_the_menus() {
    let old = places_0_21();
    assert_eq!(old.len(), 801, "the list of 0.21's menus is whole");
    let now = places_now();
    let lost: Vec<String> = old.iter().filter(|(place, _)| !now.contains(&place_now(place))).map(|(place, _)| format!("{place} (looked for at {})", place_now(place))).collect();
    assert!(lost.is_empty(), "{} commands dropped out of the menus:\n{}", lost.len(), lost.join("\n"));
    // Nothing new came in by the way: every command now is one of 0.21's. (A command can be in one more place than
    // before, as How To Code is in Retro as well as Help.)
    // Commands that came after 0.21 (each with the release that added it) aren't in its list, and are no loss.
    let all: Vec<_> = every_command_in_english().into_iter().filter(|found| !NEWER_THAN_0_21.contains(&found.command)).collect();
    let arrived: Vec<Command> = old.iter().filter_map(|(place, _)| all.iter().find(|found| found.path == place_now(place))).map(|found| found.command).collect();
    // Commands put in the menus since 0.22: each release's work adds its own here.
    let added_since: [&str; 9] = ["Code \u{203A} Run \u{203A} Open web pages in Limoniter's own browser window", "View \u{203A} Panels \u{203A} Software catalogue", "File \u{203A} Open retro \u{203A} From the software catalogue\u{2026}", "File \u{203A} Open retro \u{203A} From ZXDB\u{2026}", "Code \u{203A} Assistant \u{203A} Finish my code as I type (AI completion)", "Code \u{203A} Assistant \u{203A} In this language", "Code \u{203A} Assistant \u{203A} In this project", "Edit \u{203A} Select \u{203A} Expand selection", "Edit \u{203A} Select \u{203A} Shrink selection"];
    // 0.26's editor: inlay hints and semantic colours; its saved machines, and the Machines panel.
    let added_since: Vec<&str> = added_since.iter().copied().chain(["View \u{203A} Show \u{203A} Inlay hints", "View \u{203A} Show \u{203A} Semantic colours", "Retro \u{203A} Machines \u{203A} New machine\u{2026}", "Retro \u{203A} Machines \u{203A} Open, copy, rename or delete\u{2026}", "View \u{203A} Panels \u{203A} Machines", "Retro \u{203A} Machines \u{203A} Machines panel", "Window \u{203A} Machines"]).collect();
    // Preview is back where 0.21 had it, and stays in Show as too.
    let added_since: Vec<&str> = added_since.into_iter().chain(["View \u{203A} Show as \u{203A} Preview \u{203A} On or off", "View \u{203A} Show as \u{203A} Preview \u{203A} Off", "View \u{203A} Show as \u{203A} Preview \u{203A} Beside the text", "View \u{203A} Show as \u{203A} Preview \u{203A} Instead of the text"]).collect();
    let new: Vec<&str> = all.iter().filter(|found| !arrived.contains(&found.command)).map(|found| found.path.as_str()).filter(|place| !added_since.contains(place)).collect();
    assert!(new.is_empty(), "commands that weren't in 0.21's menus: {new:?}");
    let more: Vec<&str> = all.iter().map(|found| found.path.as_str()).filter(|place| !old.iter().any(|(was, _)| place_now(was) == *place)).filter(|place| !added_since.contains(place)).collect();
    assert_eq!(more, ["Retro \u{203A} How To Code \u{203A} Writing Amiga demos", "Retro \u{203A} How To Code \u{203A} The ZX Spectrum"], "the only places that are a second place for a command");
}

#[test]
fn each_move_is_from_a_place_that_has_gone_to_one_that_is_there() {
    let now = places_now();
    let under = |menu: &str| now.iter().any(|place| place.starts_with(&format!("{menu} \u{203A} ")));
    let old: Vec<&str> = places_0_21().into_iter().map(|(place, _)| place).collect();
    for (from, to) in crate::menus_moved::every_move() {
        assert!(!now.iter().any(|place| place == from) && !under(from), "{from} is still there");
        assert!(now.iter().any(|place| place == to) || under(to), "{to} isn't there");
        assert!(old.iter().any(|place| place == from || place.starts_with(&format!("{from} \u{203A} "))), "{from} wasn't in 0.21's menus");
    }
}

#[test]
fn a_moved_place_is_the_same_command_as_its_neighbours_say() {
    // Spot checks that each kind of move lands on the right command: a single move, a renamed one, one leaving a
    // sub-menu that otherwise moved whole, and a whole sub-menu.
    let command_at = |place: &str| every_command_in_english().into_iter().find(|found| found.path == place_now(place)).map(|found| found.command);
    assert!(command_at("File \u{203A} Run on machine") == Some(Command::RunOnMachine));
    assert!(command_at("File \u{203A} Open mindat link\u{2026}") == Some(Command::OpenMindatLink));
    assert!(command_at("File \u{203A} Run on \u{203A} Assemblers\u{2026}") == Some(Command::ChooseAssembler));
    assert!(command_at("File \u{203A} Run on \u{203A} Its memory") == Some(Command::MachineMemory));
    assert!(command_at("Tools \u{203A} Music \u{203A} Restore 8-bit samples\u{2026}") == Some(Command::RestoreSamples));
    assert!(command_at("Tools \u{203A} LimAmp \u{203A} Play") == Some(Command::LimAmp(super::super::limamp_host::Act::Play)));
    assert!(command_at("Tools \u{203A} Team \u{203A} Join a team\u{2026}") == Some(Command::Team(TeamAct::Join)));
    assert!(command_at("Tools \u{203A} Team \u{203A} Invite someone\u{2026}") == Some(Command::Team(TeamAct::Invite)));
    assert!(command_at("View \u{203A} LimAmp music player") == Some(Command::LimAmp(super::super::limamp_host::Act::Toggle)));
    assert!(command_at("Edit \u{203A} Read-only") == Some(Command::Toggle(Flag::ReadOnly)));
    // A place that never was is given back as it is.
    assert_eq!(place_now("File \u{203A} Nothing like it"), "File \u{203A} Nothing like it");
    assert_eq!(place_now("File \u{203A} Save"), "File \u{203A} Save");
}

#[test]
fn the_command_box_finds_a_moved_command_by_its_new_place_and_its_old_words() {
    let path_of = |query: &str, command: Command| matching(query, every_command()).into_iter().find(|found| found.command == command).map(|found| found.path);
    // By where it is now.
    assert_eq!(path_of("open a link mindat", Command::OpenMindatLink).as_deref(), Some("File \u{203A} Open a link \u{203A} A mindat.org link\u{2026}"));
    assert_eq!(path_of("show as hex", Command::ViewHex).as_deref(), Some("View \u{203A} Show as \u{203A} Hex \u{203A} As hex"));
    assert_eq!(path_of("load from paper", Command::LoadFromPaper).as_deref(), Some("Retro \u{203A} Load from paper (a magazine's PDF or pictures)\u{2026}"));
    // By the words it had before, which aren't in its new place.
    assert!(path_of("open from audio", Command::OpenFromAudio).is_some());
    assert!(path_of("save the picture as png", Command::SavePictureAsPng).is_some());
    assert!(path_of("write to a floppy", Command::GwWrite).is_some());
    assert!(path_of("markdown: table of contents", Command::MarkdownToc).is_some());
    // A command that didn't move has no old place, and words that were never anywhere find nothing.
    assert!(every_command().iter().find(|found| found.command == Command::Save).is_some_and(|found| found.was.is_none()));
    assert!(matching("no such thing at all", every_command()).is_empty());
}

#[test]
fn the_old_place_is_known_for_each_moved_command() {
    let found = every_command_in_english();
    let at = |place: &str| found.iter().find(|each| each.path == place).and_then(|each| each.was);
    assert_eq!(at("Retro \u{203A} Run on machine"), Some("File \u{203A} Run on machine"));
    assert_eq!(at("Retro \u{203A} Run on \u{203A} Its memory"), Some("File \u{203A} Run on \u{203A} Its memory"));
    assert_eq!(at("Retro \u{203A} Set up \u{203A} Assemblers\u{2026}"), Some("File \u{203A} Run on \u{203A} Assemblers\u{2026}"));
    assert_eq!(at("Tools \u{203A} Music and sound \u{203A} LimAmp \u{203A} Play"), Some("Tools \u{203A} LimAmp \u{203A} Play"));
    assert_eq!(at("Tools \u{203A} Music and sound \u{203A} Restore 8-bit samples\u{2026}"), Some("Tools \u{203A} Music \u{203A} Restore 8-bit samples\u{2026}"));
    assert_eq!(at("File \u{203A} Save"), None);
    // Every old place worked out is a place 0.21 had.
    let old: Vec<&str> = places_0_21().into_iter().map(|(place, _)| place).collect();
    for each in &found {
        if let Some(was) = each.was.filter(|_| !NEWER_THAN_0_21.contains(&each.command)) {
            assert!(old.contains(&was), "{} was at {was}, which 0.21 didn't have", each.path);
        }
    }
}

#[test]
fn the_new_sub_menus_are_where_the_design_puts_them() {
    let top = |title: &str| MENUS.iter().find(|(name, _)| *name == title).map(|(_, entries)| *entries).unwrap();
    let subs = |entries: &[Entry]| entries.iter().filter_map(|entry| if let Sub(label, _) = entry { Some(*label) } else { None }).collect::<Vec<_>>();
    for name in ["Open recent", "Open remote", "Open retro", "Open a link", "Save elsewhere", "Export", "This file"] {
        assert!(subs(top("File")).contains(&name), "File, {name}");
    }
    for name in ["Show as", "Panels", "Tabs", "Bars", "Writing"] {
        assert!(subs(top("View")).contains(&name), "View, {name}");
    }
    assert_eq!(subs(top("Code")), ["Tasks", "Run", "Git", "Project", "Assistant", "Languages", "Developer tools"]);
    assert_eq!(subs(top("Tools")), ["AI agents", "Team", "Compare", "Pictures and colour", "Music and sound", "Writing", "Automate", "References", "Settings"]);
    assert_eq!(&subs(top("Retro"))[..3], ["Run on", "Send to device", "Set up"]);
    // LimAmp is no longer the first thing in View, and Format no longer saves as anything.
    assert!(!matches!(top("View").first(), Some(Item(label, _)) if label.contains("LimAmp")));
    assert!(!top("Format").iter().any(|entry| matches!(entry, Item(label, _) if label.starts_with("Save"))));
}

/// Every place the table of moves names, old and new, for the notes.
#[test]
#[ignore = "writes the table of moves for NOTES.md"]
fn write_the_table_of_moves() {
    let rows: Vec<String> = places_0_21().into_iter().filter(|(place, _)| place_now(place) != *place).map(|(place, _)| format!("| {place} | {} |", place_now(place))).collect();
    std::fs::write(std::env::temp_dir().join("menus-moved.md"), rows.join("\n")).unwrap();
}
