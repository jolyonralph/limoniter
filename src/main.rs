// A window with no console behind it, in the version people actually run.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aaa_manual;
mod about_demo;
mod acorn_common;
mod acorn_roms;
mod acorn_run;
mod atom_machine;
mod atom_tape;
mod bbc_disc;
mod bbc_keyboard;
mod bbc_asm;
mod bbc_help;
mod bbc_machine;
mod tube_second;
mod tube_ula;
mod bbc_tape;
mod bbc_teletext;
mod mode7_editor;
mod mode7_page;
mod bbc_video;
mod electron_machine;
mod mc6847;
mod about_sae;
mod about_sae_bobs;
mod across_lines;
mod ghost;
mod ghost_next;
mod ghost_settings;
mod ghost_view;
mod amiga_machine;
mod kickstart33;
mod amiga_bootblock_get;
mod image_replace;
mod amiga_bootblock_id;
mod amiga_bootblock_scan;
mod amiga_bootdisk;
mod amiga_catalog;
mod amiga_project;
mod arc_machine;
mod archimedes_run;
mod arc_roms;
mod arm2_cpu;
mod arm_disasm;
mod arm_modern;
mod amiga_bootdisk_ui;
mod amiga_copper;
mod asm_tests;
mod raster_designer;
mod amiga_aaa_hw;
mod amiga_debug;
mod amiga_own_debug;
mod amiga_hw;
mod amiga_icon;
mod amiga_vamos;
mod amiga_ndk;
mod autodocs;
mod gnu_as;
mod amiga_run;
mod st_run;
mod amiga_palette_ui;
mod amiga_source;
mod amiga_setup;
mod bios_get;
mod basic_starters;
mod rom_store;
mod amiga_tools;
mod ansi_art;
mod addons;
mod user_keys;
mod coming_from;
mod coming_from_jetbrains;
mod coming_from_keys;
mod coming_from_ultraedit;
mod coming_from_vim;
mod coming_from_vscode;
mod vsix;
mod vsix_grammar;
mod vsix_theme;
mod access;
mod app;
mod platform;
#[cfg(target_os = "macos")]
mod mac_open;
mod remote;
mod ftp;
mod remote_project;
mod remote_debug;
mod deploy;
mod wifi_stick;
mod next_listen;
mod big_jobs;
mod busy;
mod associations;
mod basic;
mod basic_extra;
mod basic_more;
mod opticbasic;
mod opticos_rom;
mod char_table;
mod clambers;
mod cli_assemble;
mod clip_bar;
mod clipboards;
mod charset;
mod lfont;
mod floppy_drives;
mod cd_drive;
mod own_disks;
mod font_sheet;
mod font_map;
mod font_files;
mod font_ttf;
mod code_format;
mod codec;
mod compare;
mod claude_ide;
mod review;
mod diff_engine;
mod compare_ai;
mod compare_git;
mod compare_rules;
mod compare_session;
mod compare_sync;
mod patch_apply;
mod columns;
mod conversions;
mod convert_data;
mod dev_cron;
mod dev_hash;
mod dev_tools;
mod dev_jwt;
mod dev_time;
mod dev_uuid;
mod console;
mod ebcdic;
mod explorer;
mod explorer_kept;
mod editorconfig;
mod emulators;
mod encoding_prefs;
mod encoding_ui;
#[cfg(test)]
mod fold_multi_tests;
mod find_files;
mod usages;
mod ffmpeg;
mod fit;
mod function_classes;
mod ext_formatters;
mod file_colours;
mod file_icons;
mod formatters;
mod gif;
mod gif_fit;
mod gif_tables;
mod gif_write;
mod git;
mod changelists;
mod git_lines;
mod git_schedule;
mod git_wsl;
mod git_setup;
mod merge3;
mod byte_store;
mod hex_buffer;
mod howtocode;
mod gamekit_next;
mod gamekit_zx;
mod howtocode_spectrum;
mod howtocode_2600;
mod howtocode_bbc;
mod highlight;
mod treesitter;
mod ts_editor;
mod i18n;
mod lang_files;
mod history_file;
mod file_password;
mod regex_syntax;
mod instance;
mod open_args;
mod wsl_command;
mod large_edits;
mod legacy_docs;
mod legacy_page;
mod line_store;
mod line_tools;
mod tag_lists;
mod media;
mod memory_map;
mod music_export;
mod audio_out;
mod audio_bus;
mod navigation;
mod panel_pictures;
mod panels;
mod pc;
mod pc_roms;
mod pc_tests;
mod slack;
mod slack_settings;
mod pc_starters;
mod machine_settings;
mod machine_store;
mod disk_take;
mod hard_disk;
mod machine_choice;
mod machine_launch;
mod disk_sets;
mod hd_copy;
mod machines_panel;
mod pictures;
mod paper_ai;
mod paper_check;
mod paper_fix;
mod paper_learn;
mod paper_pictures;
mod paper_prescan;
mod paper_read;
mod paper_screen;
mod paper_tab;
mod pdf;
mod pdf_read;
mod preview;
mod maths_view;
mod rich_view;
mod rtf;
mod rtf_edit;
mod visual_rtf_view;
mod visual_md;
mod visual_md_grid;
mod visual_md_pictures;
mod visual_md_table;
mod visual_md_view;
mod preview_pdf;
mod print;
mod protracker;
mod sample_restore;
mod ql;
mod ql_run;
mod cpm_run;
mod agon_run;
mod neo_run;
mod ql_source;
mod st_music;
mod st_packers;
mod amiga_crunch;
mod st_tools;
mod sid;
mod c64_tools;
mod project;
mod project_import;
mod profiles;
mod menus_moved;
mod project_prefs;
mod project_tabs;
mod popout;
mod full_screen;
mod project_bar;
mod own_tags;
mod reformat;
mod running;
mod oric;
mod machine_targets;
mod classic_mac;
mod cover_art;
mod tab_cover;
mod sound;
mod sound_queue;
mod sound_tags;
mod sound_tags_ui;
mod sound_edit;
mod sound_fade_ui;
mod raw_sound;
mod sound_autotune;
mod sound_autotune_ui;
mod sound_pitch;
mod sound_stretch;
mod instrument_library;
mod instrument_starters;
mod instrument_slots;
mod sound_delay;
mod sound_device;
mod sound_play;
mod sound_record;
mod tape_in;
mod tape_model;
mod tape_read;
mod theme_music;
mod theme_audio;
mod limamp;
mod limamp_eq;
mod limamp_follow;
mod autodj;
mod autodj_beats;
mod autodj_choose;
mod autodj_deck;
mod autodj_export;
mod autodj_fx;
mod autodj_key;
#[cfg(test)]
mod autodj_made;
mod autodj_phrase;
mod autodj_measure;
mod autodj_order;
mod autodj_pairs;
mod autodj_list;
mod autodj_rules;
mod autodj_request;
mod autodj_set;
mod autodj_says;
mod autodj_swap;
mod autodj_store;
mod autodj_tab;
mod autodj_vocal;
mod limamp_vis;
mod text_spectrum;
mod tape_cue;
mod decade_display;
mod limamp_look;
mod limamp_skin;
mod limamp_museum;
mod theme_skins;
mod ambient;
mod module_archive;
// Catalogues of old software, ZXDB first: the data and the API the ZXDB panel and the Paper tab are built on (0.23).
#[allow(dead_code)]
mod catalogue;
#[allow(dead_code)]
mod atari_legend;
#[allow(dead_code)]
mod catalogue_dat;
#[allow(dead_code)]
mod zxdb;
#[allow(dead_code)]
mod zxdb_import;
// The Software catalogue panel's state, an entry page's, the places the catalogue helps elsewhere, and the agents' tools.
mod catalogue_entry;
mod scene;
mod scene_find;
mod collection;
mod collection_panel;
mod catalogue_hooks;
mod catalogue_panel;
mod catalogue_tools;
// The sound engine: the delay measurement uses it now, and the MIDI editor will use the rest.
#[allow(dead_code)]
mod engine;
mod fm;
mod one_sound;
mod one_window;
mod now_playing;
#[cfg(target_os = "linux")]
mod now_playing_mpris;
#[cfg(windows)]
mod now_playing_windows;
mod play_link;
mod spotify;
mod spotify_api;
mod spotify_auth;
mod spotify_fake;
mod spotify_scape;
mod spotify_settings;
mod speaker;
mod asm;
mod assemblers;
mod boriel;
mod boriel_get;
mod c_starters;
mod compilers;
mod control_hints;
mod sasc;
mod c64_assemblers;
mod c64_hw;
mod c64_source;
mod zx_keyboard;
mod zx_graphics;
mod code_intel;
mod debug_panel;
mod zx_basic_debug;
mod dzrp;
mod disasm;
mod icl2900;
mod watchpoints;
mod workspace;
mod x86;
mod dev_browser;
mod live_server;
mod php_tools;
mod markdown_tools;
mod mermaid;
mod instruction_ref;
mod call_graph;
mod code_panels;
mod diagram;
mod path_complete;
mod pixel_editor;
mod zx_udg;
mod tile_ctm;
mod gamekit;
mod tile_map;
mod tile_map_editor;
mod tile_set;
mod zx_screen;
mod amiga_planar;
mod quantise;
mod c64_chars;
mod c64_converter;
mod c64_gfx;
mod paint;
mod next_install;
mod next_run;
mod next_screen;
mod next_tiles;
mod retro;
mod retro_mouse;
mod retro_convert;
mod retro_converter;
mod st_planar;
mod st_spectrum;
mod st_sprites;
mod st_converter;
mod amiga_sprites;
mod bitplane_tool;
mod blitter;
mod table_forms;
mod tags;
mod emmet;
mod env_file;
mod js_debug_get;
mod node_tools;
mod time_spent;
mod table_gen;
mod amiga_starters;
mod st_hw;
mod st_tos;
mod st_source;
mod st_blitter;
mod mfp_timer;
mod midi_arrange;
#[allow(dead_code)] // The MIDI editor will use the rest.
mod midi_doc;
mod midi_file;
mod midi_in;
mod midi_keys;
mod midi_learn;
mod midi_made;
mod midi_module;
mod midi_play;
mod midi_song;
mod soundfont;
mod st_starters;
mod m6502_timing;
mod m6809_timing;
mod m6502_cpu;
mod c64_raster;
mod c64_irq;
mod c64_starters;
mod profiler;
mod data_view;
mod data_table;
mod database;
mod jupyter;
mod sys_dialogs;
mod jsonl;
mod json_spans;
mod json_edit;
mod json_view;
mod src_map;
mod toml_src;
mod yaml_src;
mod notebook;
mod notebook_install;
mod notebook_output;
mod notebook_run;
mod notebook_vars;
mod py_env;
mod code_cells;
mod repl;
mod rmarkdown;
mod loupe;
mod lsp;
mod inlay;
mod semantic;
mod semantic_theme;
mod sticky;
mod minimap;
mod amiga_chips;
mod program_search;
mod dap;
mod doc_comments;
mod dragon_dos;
mod dragon_run;
mod vectrex;
mod m6809_cpu;
mod via6522;
mod vectrex_machine;
mod vectrex_screen;
mod sega;
mod sideways_rom;
mod gameboy;
mod nes;
mod apple2_run;
mod atari7800;
mod atari8_run;
mod cpc_run;
mod fantasy_carts;
mod binary_tools;
mod code_picture;
mod regex_tester;
mod status_items;
mod todo_panel;
mod agent_checkpoint;
mod agent_account;
mod agent_account_ui;
mod agent_mcp;
mod agent_pictures;
mod agent_env;
mod agent_profile;
mod agent_rules;
mod agent_rules_ui;
mod agent_limits;
mod agent_ask_tool;
mod agent_notes;
mod rebuild;
mod rebuild_acorn;
mod agent_claude;
mod agent_codex;
mod agent_codex_logs;
mod agent_flow;
mod agent_logs;
mod agent_panel;
mod agent_prompt;
mod agent_prompt_ui;
mod agent_session;
mod agent_worktree;
mod agent_team;
// Teams across computers: the contract between the engine (team_*.rs) and the window.
#[allow(dead_code)]
mod team;
#[allow(dead_code)]
mod team_engine;
#[allow(dead_code)]
mod team_envelope;
#[allow(dead_code)]
mod team_git;
#[allow(dead_code)]
mod team_invite;
#[allow(dead_code)]
mod team_keys;
#[allow(dead_code)]
mod team_link;
// The relay and direct links (phase 2): the team's own relay's mailbox, and iroh between members.
mod team_relay;
mod team_direct;
#[allow(dead_code)]
mod team_roster;
#[allow(dead_code)]
mod team_store;
// The window's side of teams that isn't the window itself: the copy of the team the Explorer, tabs and agents' tools
// read, the agents' team tools, my changes as line ranges, and the shared memory (`team_host.rs` is the window).
mod team_view;
mod team_tools;
mod team_changes;
mod team_memory;
mod team_digest;
mod agent_wsl;
mod agent_runas;
mod usage_logs;
mod usage_prices;
mod usage_project;
mod usage_status;
mod usage_week;
mod files_changing;
mod view_extras;
mod colour_edit;
mod colour_picker;
mod gradient;
mod chips;
mod chiptrack;
mod chiptune;
mod file_kinds;
mod fragile_files;
mod file_kinds_disks;
mod file_kinds_exe;
mod file_kinds_exe_amiga;
mod file_kinds_exe_dos;
mod file_kinds_exe_new;
mod file_kinds_disks_fs;
mod file_kinds_media;
mod file_kinds_media_anim;
mod file_kinds_media_sound;
mod image_format;
mod image_format_old;
mod image_format_web;
mod image_strip;
mod image_view;
mod image_meta;
mod image_tags;
mod gradient_css;
mod gradient_maker;
mod gradient_ui;
mod css_easing;
mod css_palette;
mod css_shadow;
mod css_units;
mod regex_explain;
mod web_memory;
mod web_tools_ui;
mod licence_files;
mod picture_resize;
mod webp_lossy;
mod qr_code;
mod references;
mod svg_tidy;
mod raster_lines;
mod terminal;
mod terminal_kept;
mod serial_link;
mod xmodem;
mod eprom;
mod curated_archive;
mod disk_notes;
mod greaseweazle;
mod greaseweazle_identify;
mod greaseweazle_dsk;
mod docking;
mod tasks;
mod vscode_project;
mod compose;
mod outdated;
mod http_file;
mod http_send;
mod test_output;
mod xdebug_get;
mod test_runners;
mod zx_machine;
mod z80_micro;
mod micro_roms;
mod zx80;
mod zx80_program;
mod zx81;
mod zx81_program;
mod ssem;
mod edsac;
mod pads;
mod pdp8;
mod pal8;
mod jupiter_ace;
mod msbasic_z80;
mod vz200;
mod aquarius;
mod enterprise;
mod machine_link;
mod debug_console;
mod trainer;
mod retro_screens;
mod region_history;
mod file_templates;
mod recovery;
mod rainbow;
mod csv_colours;
mod csv_query;
mod ribbon_icons;
mod ripper;
mod ripper_ui;
mod screen;
mod settings;
mod settings_file;
mod self_update;
mod update_check;
mod trash;
mod file_info;
mod inspect;
mod layouts;
mod emulator_get;
mod code_spelling;
mod spelling;
mod lyrics;
mod fountain;
mod manuscript;
mod manuscript_book;
mod manuscript_panel;
mod manuscript_board;
mod manuscript_blocks;
mod manuscript_compile;
mod manuscript_docx;
mod manuscript_epub;
mod manuscript_pdf;
mod zip_pack;
mod screenplay;
mod geo_basemap;
mod geo_actions;
mod geo_calc;
mod geo_coords;
mod geo_draw;
mod geo_editor;
mod geo_table_view;
mod geo_table;
mod geo_edit;
mod geo_formats;
mod geo_photos;
mod geo_shp;
mod geo_topo;
mod geo_wkt;
mod geo_xml;
mod geo_ops;
mod geo_math;
mod geo_proj;
mod geo_fgb;
mod geo_gtfs;
mod geo_tiff;
mod geo_scene;
mod geo_tiles;
mod geo_layers;
mod geo_layer_view;
mod geo_search;
mod geo_view;
mod mindat;
mod moving;
mod mindat_edit;
mod mindat_web;
mod geojson;
mod screenplay_pages;
mod screenplay_revise;
mod page_range;
mod screenplay_out;
mod fdx;
mod screenplay_panel;
mod same_word;
mod word_complete;
mod words;
mod words_prose;
mod readability;
mod name_maker;
mod words_verse;
mod strings_explorer;
mod structure;
mod structure_library;
mod structure_panel;
mod side_tabs;
mod tabs;
mod table;
mod lotus;
mod xlsx;
mod compound;
mod xls;
mod scripting;
mod text_block;
mod text_buffer;
mod text_objects;
mod vim;
mod section_keys;
#[cfg(test)]
mod stress_tests;
#[cfg(test)]
mod image_files_tests;
mod theme;
mod theme_folders;
mod theme_fade;
mod backdrop;
mod backdrop_gradient;
mod panel_backdrops;
mod backdrop_turns;
mod picture_theme;
mod picture_turn;
mod picture_skin;
mod picture_examples;
mod tools;
mod synth;
mod roll;
mod tracker;
mod trse;
mod rgc_basic;
// The 68000, a library of its own, for the Mac and for the Amiga.
use limoniter_m68000 as m68000_cpu;
use limoniter_m68030 as m68030_cpu;
mod m68k_disasm;
mod m68k_timing;
mod mac_drive;
mod mac_machine;
mod mac_roms;
mod atari2600;
mod atari2600_gfx;
mod atari2600_painter;
mod atari2600_machine;
mod atari2600_tia;
mod sfx;
mod sfx_designer;
mod amos;
mod stos;
mod undo_tree;
mod views;
mod video_convert;
mod video_gif;
mod video_play;
mod wrap;

use eframe::egui;

/// Where a failure is noted.
pub fn crash_log() -> std::path::PathBuf {
    std::env::temp_dir().join("limoniter-crash.log")
}

/// Says what happened, and that the edits are safe.
pub fn tell_about_crash() {
    crate::sys_dialogs::message_dialog()
        .set_title(crate::i18n::tr("Limoniter"))
        .set_level(rfd::MessageLevel::Error)
        .set_description(crate::i18n::tf!("Limoniter ran into a problem and has to close.\n\nYour unsaved changes have been kept, and will be offered back the next time Limoniter starts.\n\nDetails are in {}",
            crash_log().display()
        ))
        .show();
}

/// If the app ever fails, it leaves a note and gets the edits safe, rather than silently vanishing.
/// A background thread failing doesn't stop the window, so that's only noted.
fn report_crashes() {
    std::panic::set_hook(Box::new(|info| {
        use std::io::Write;
        let thread = std::thread::current();
        if let Ok(mut log) = std::fs::OpenOptions::new().create(true).append(true).open(crash_log()) {
            let _ = writeln!(log, "{} thread {:?}: {info}\n{}\n", chrono::Local::now().format("%Y-%m-%d %H:%M:%S"), thread.name(), std::backtrace::Backtrace::force_capture());
        }
        let on_main = thread.name() == Some("main");
        // A failure while drawing is caught by the window, which saves the very latest first.
        if on_main && !recovery::IN_FRAME.load(std::sync::atomic::Ordering::SeqCst) {
            recovery::flush_for_crash();
            tell_about_crash();
        }
    }));
}

/// The icon for the window and the taskbar. The program file has the same one built in, for Explorer.
/// The window's size: 1280 by 720, or for a picture, what LIMONITER_SHOT_SIZE says (1600x1000, say), for a panel
/// with more in it than fits the usual window.
fn screenshot_size(picture: bool) -> [f32; 2] {
    let asked = std::env::var("LIMONITER_SHOT_SIZE").ok().filter(|_| picture);
    asked.and_then(|size| {
        let (width, height) = size.split_once('x')?;
        Some([width.trim().parse::<f32>().ok()?.clamp(480.0, 4000.0), height.trim().parse::<f32>().ok()?.clamp(300.0, 3000.0)])
    })
    .unwrap_or([1280.0, 720.0])
}

fn window_icon() -> Option<egui::IconData> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(&include_bytes!("../data/icon.png")[..])).read_info().ok()?;
    let mut rgba = vec![0; reader.output_buffer_size()?];
    let frame = reader.next_frame(&mut rgba).ok()?;
    rgba.truncate(frame.buffer_size());
    (frame.color_type == png::ColorType::Rgba).then_some(egui::IconData { rgba, width: frame.width, height: frame.height })
}

fn main() -> eframe::Result {
    self_update::take_updated_from_environment();
    report_crashes();
    // The uninstaller's last request of the program. There's no window, and nobody to tell if it can't be done.
    if std::env::args_os().any(|arg| arg == "--unregister-file-types") {
        let _ = associations::remove_if_mine();
        return Ok(());
    }
    // A registration for Open with left pointing at a program that's gone (a renamed folder) is mended, so Windows
    // shows this one, with its icon. Nothing is waited for.
    std::thread::spawn(|| {
        let _ = associations::repair_if_moved();
    });
    // Claude Code's status line asking Limoniter for a line to show: no window, and nothing else printed.
    {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
        if usage_status::wanted(&args) {
            std::process::exit(usage_status::run_cli(&args));
        }
    }
    let all: Vec<std::ffi::OsString> = std::env::args_os().skip(1).collect();
    // How to open the files: where in them, in which window, and whether to wait for them to be closed.
    let (open_options, all) = match open_args::extract(all) {
        Ok(found) => found,
        Err(problem) => {
            eprintln!("{problem}\n\n{}", app::usage());
            std::process::exit(2);
        }
    };
    // On Windows, a copy of Limoniter finishing an update once the window has closed: no window of its own.
    if all.first().is_some_and(|arg| arg == self_update::FINISH) {
        std::process::exit(all.get(1).map_or(1, |plan| self_update::finish(std::path::Path::new(plan))));
    }
    // 68000 source made into an Amiga program, with no window.
    if cli_assemble::wanted(&all) {
        std::process::exit(cli_assemble::run(&all));
    }
    if all.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", app::usage());
        return Ok(());
    }
    // The version, and nothing else: no window, as scripts and installers expect.
    if all.iter().any(|arg| arg == "--version" || arg == "-V") {
        println!("Limoniter {}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    // An option Limoniter doesn't know is a mistake to be told, not a file to open in a window.
    if let Some(option) = app::unknown_option(&all) {
        eprintln!("{}\n\n{}", app::i18n_unknown_option(&option), app::usage());
        std::process::exit(2);
    }
    // A diff or merge for Git: a window of its own, which Git waits on, rather than a tab in one already open.
    let launch = match app::parse_tool_args(&all) {
        Ok(launch) => launch,
        Err(problem) => {
            eprintln!("{problem}\n\n{}", app::usage());
            std::process::exit(2);
        }
    };
    let mut files = Vec::new();
    let mut screenshot = None;
    let mut args = all.into_iter();
    while let Some(arg) = args.next() {
        if launch.is_some() && (arg == "--diff" || arg == "--merge") {
            for _ in 0..if arg == "--diff" { 2 } else { 4 } {
                args.next();
            }
        } else if arg == "--screenshot" {
            let Some(path) = args.next() else {
                eprintln!("--screenshot needs a file to save the picture to.");
                std::process::exit(2);
            };
            screenshot = Some(std::path::PathBuf::from(path));
            // A window that can never draw shouldn't leave this run hanging for ever.
            std::thread::spawn(|| {
                std::thread::sleep(std::time::Duration::from_secs(120));
                eprintln!("The picture wasn't ready in time.");
                std::process::exit(1);
            });
        } else if arg == "--" || arg.to_string_lossy().starts_with("-psn_") {
            // The end of the options; or macOS's own, which is no file.
        } else {
            // A Linux desktop gives files as file:// addresses, since the .desktop file takes links too.
            files.push(open_args::from_file_uri(std::path::Path::new(&arg)));
        }
    }
    let files: Vec<instance::Opening> = files.iter().map(|file| open_args::split_place(file, open_options.line)).collect();
    // Files opened from Explorer go to the window already open, unless each is to have a window of its own.
    if screenshot.is_none()
        && launch.is_none()
        && !files.is_empty()
        // Started by an update, as the old window closes: the files are this one's to open again.
        && self_update::updated().is_none()
        && !open_options.new_window
        && !settings::Prefs::from_settings(&app::read_settings_file()).new_window_per_file
        && let Some(folder) = app::settings_folder()
        && let Some(taken) = instance::hand_off(&folder, &instance::Request { files: files.clone(), wait: open_options.wait })
    {
        // For `git commit` and `$EDITOR`: hold on until the files have been closed.
        if open_options.wait {
            taken.wait_until_closed();
        }
        return Ok(());
    }
    let wait = open_options.wait && !files.is_empty() && screenshot.is_none() && launch.is_none();
    // Files double-clicked in Finder arrive as an Apple event, not on the command line.
    #[cfg(target_os = "macos")]
    mac_open::start();
    let mut viewport = egui::ViewportBuilder::default();
    if let Some(icon) = window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport: viewport
            .with_title("Limoniter")
            // On a Wayland desktop, what ties the window to its .desktop file, for its icon and name in the dock.
            .with_app_id("com.limoniter.Limoniter")
            .with_inner_size(screenshot_size(screenshot.is_some()))
            .with_min_inner_size([480.0, 300.0])
            .with_drag_and_drop(true)
            // A run that only takes a picture mustn't take the keyboard from whatever's being typed in.
            .with_active(screenshot.is_none()),
        ..Default::default()
    };
    let result = eframe::run_native("Limoniter", options, Box::new(move |cc| Ok(Box::new(app::Limoniter::new(cc, files, wait, screenshot, launch)))));
    // For git mergetool: whether the merge was finished, saved with no conflicts left.
    if let Some(code) = app::tool_exit_code() {
        std::process::exit(if result.is_err() { 1 } else { code });
    }
    result
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_window_has_its_icon() {
        let icon = super::window_icon().expect("the icon reads");
        assert_eq!((icon.width, icon.height), (64, 64));
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        assert!(icon.rgba.chunks(4).any(|pixel| pixel[3] == 255) && icon.rgba[3] == 0, "solid in the middle and clear in the corner");
    }
}
