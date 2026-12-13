use super::*;
use crate::catalogue::Source;

/// A folder of the test's own, empty.
fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-dats-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn crc_of(bytes: &[u8]) -> String {
    format!("{:08x}", crate::dev_hash::crc32(bytes))
}

fn md5_of(bytes: &[u8]) -> String {
    crate::dev_hash::hash(crate::dev_hash::Kind::Md5, bytes)
}

fn sha1_of(bytes: &[u8]) -> String {
    crate::dev_hash::hash(crate::dev_hash::Kind::Sha1, bytes)
}

const MANIC: &[u8] = b"Manic Miner as a tape: pretend these are the bytes of the file";
const MANIC_CRACKED: &[u8] = b"Manic Miner as a tape, cracked: a different file, the same name";
const JETPAC: &[u8] = b"Jetpac as a tape, 16K";
const PITFALL: &[u8] = b"Pitfall for the 2600, 4K of it";

/// A TOSEC list in their own style: the DOCTYPE, the category TOSEC, game names that are the file names.
fn tosec_spectrum() -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE datafile PUBLIC "-//Logiqx//DTD ROM Management Datafile//EN" "http://www.logiqx.com/Dats/datafile.dtd">

<datafile>
	<header>
		<name>Sinclair ZX Spectrum - Games - [TZX]</name>
		<description>Sinclair ZX Spectrum - Games - [TZX] (TOSEC-v2025-01-15)</description>
		<category>TOSEC</category>
		<version>2025-01-15</version>
		<author>Duncan Twain</author>
		<email>contact@tosecdev.org</email>
		<homepage>TOSEC</homepage>
		<url>http://www.tosecdev.org</url>
	</header>
	<game name="Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K)">
		<description>Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K)</description>
		<rom name="Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K).tzx" size="{manic_size}" crc="{manic_crc}" md5="{manic_md5}" sha1="{manic_sha1}"/>
	</game>
	<game name="Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K)[cr Fred &amp; Co][t +3][a]">
		<description>Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K)[cr Fred &amp; Co][t +3][a]</description>
		<rom name="Manic Miner v1.1 (1983)(Bug-Byte)(GB)(48K)[cr Fred &amp; Co][t +3][a].tzx" size="{cracked_size}" crc="{cracked_crc}" md5="{cracked_md5}" sha1="{cracked_sha1}"/>
	</game>
	<game name="Jetpac (1983)(Ultimate Play The Game)(16K)[b]">
		<description>Jetpac (1983)(Ultimate Play The Game)(16K)[b]</description>
		<rom name="Jetpac (1983)(Ultimate Play The Game)(16K)[b].tzx" size="{jet_size}" crc="{jet_crc}" sha1="{jet_sha1}"/>
	</game>
	<game name="Pssst (19xx)(-)(128K)">
		<description>Pssst</description>
		<rom name="Pssst (19xx)(-)(128K).tzx" size="10" crc="0000abcd"/>
	</game>
</datafile>
"#,
        manic_size = MANIC.len(),
        manic_crc = crc_of(MANIC),
        manic_md5 = md5_of(MANIC),
        manic_sha1 = sha1_of(MANIC),
        cracked_size = MANIC_CRACKED.len(),
        cracked_crc = crc_of(MANIC_CRACKED),
        cracked_md5 = md5_of(MANIC_CRACKED),
        cracked_sha1 = sha1_of(MANIC_CRACKED),
        jet_size = JETPAC.len(),
        jet_crc = crc_of(JETPAC),
        jet_sha1 = sha1_of(JETPAC),
    )
}

/// A ClrMamePro text list, the form older No-Intro and Redump lists and many others come in, with a No-Intro name.
fn nointro_atari_2600() -> String {
    format!(
        r#"clrmamepro (
	name "Atari - 2600"
	description "Atari - 2600"
	version 20251101-123456
	author "No-Intro"
	homepage "No-Intro"
	url "www.no-intro.org"
)

game (
	name "Adventure (USA)"
	description "Adventure (USA)"
	rom ( name "Adventure (USA).a26" size 4096 crc deadbeef md5 00000000000000000000000000000001 sha1 0000000000000000000000000000000000000002 )
)
game (
	name "Pitfall! (USA) (Rev 1)"
	description "Pitfall! (USA) (Rev 1)"
	year 1982
	manufacturer "Activision"
	rom ( name "Pitfall! (USA) (Rev 1).a26" size {size} crc {crc} sha1 {sha1} )
)
"#,
        size = PITFALL.len(),
        crc = crc_of(PITFALL),
        sha1 = sha1_of(PITFALL),
    )
}

/// A list for a machine Limoniter doesn't know.
fn other_machine() -> String {
    r#"<?xml version="1.0"?><datafile><header><name>Philips - Videopac+</name><version>1</version><author>Someone</author></header><game name="Quest (Europe)"><rom name="q.bin" size="1" crc="1"/></game></datafile>"#.to_string()
}

fn write(folder: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = folder.join(name);
    std::fs::write(&path, bytes).unwrap();
    path
}

fn query(text: &str) -> Query {
    Query { text: text.to_string(), ..Default::default() }
}

#[test]
fn a_tosec_list_is_read_with_its_own_details() {
    let dat = parse_dat(tosec_spectrum().as_bytes()).unwrap();
    assert_eq!(dat.header.name, "Sinclair ZX Spectrum - Games - [TZX]");
    assert_eq!(dat.header.version, "2025-01-15");
    assert_eq!(dat.header.author, "Duncan Twain");
    assert_eq!(dat.header.homepage, "TOSEC");
    assert_eq!(dat.header.category, "TOSEC");
    assert_eq!(dat.games.len(), 4);
    let cracked = &dat.games[1];
    // The XML's own escapes are undone.
    assert!(cracked.name.contains("Fred & Co"));
    let file = &cracked.files[0];
    assert_eq!(file.size, Some(MANIC_CRACKED.len() as u64));
    assert_eq!(file.crc, Some(crate::dev_hash::crc32(MANIC_CRACKED)));
    assert_eq!(file.md5.as_deref(), Some(md5_of(MANIC_CRACKED).as_str()));
    assert_eq!(file.sha1.as_deref(), Some(sha1_of(MANIC_CRACKED).as_str()));
    // A file the list gives only some checksums of.
    assert!(dat.games[2].files[0].md5.is_none() && dat.games[2].files[0].sha1.is_some());
    // A short CRC is read as a number (leading zeros left out by some lists).
    assert_eq!(dat.games[3].files[0].crc, Some(0xabcd));
}

#[test]
fn a_clrmamepro_list_is_read() {
    let dat = parse_dat(nointro_atari_2600().as_bytes()).unwrap();
    assert_eq!(dat.header.name, "Atari - 2600");
    assert_eq!(dat.header.version, "20251101-123456");
    assert_eq!(dat.header.author, "No-Intro");
    assert_eq!(dat.header.url, "www.no-intro.org");
    assert_eq!(dat.games.len(), 2);
    assert_eq!(dat.games[0].name, "Adventure (USA)");
    assert_eq!(dat.games[0].files[0].size, Some(4096));
    assert_eq!(dat.games[0].files[0].crc, Some(0xdeadbeef));
    assert_eq!(dat.games[1].year.as_deref(), Some("1982"));
    assert_eq!(dat.games[1].manufacturer.as_deref(), Some("Activision"));
    // Quoted words keep their spaces and brackets.
    assert_eq!(dat.games[1].files[0].name, "Pitfall! (USA) (Rev 1).a26");
}

#[test]
fn text_that_is_no_list_is_refused_and_a_bom_is_forgiven() {
    assert!(parse_dat(b"just some words").is_err());
    assert!(parse_dat(b"<html><body>no</body></html>").is_err());
    let mut bytes = b"\xEF\xBB\xBF".to_vec();
    bytes.extend_from_slice(tosec_spectrum().as_bytes());
    assert_eq!(parse_dat(&bytes).unwrap().games.len(), 4);
}

#[test]
fn tosec_names_are_taken_apart_and_their_flags_said_plainly() {
    let name = parse_tosec("Manic Miner v1.1 (1983)(Bug-Byte)(GB)(en-fr)(48K)(CW)(Disk 1 of 2 Side A)[cr Fred][t +3][a2][h Bob][!]");
    assert_eq!(name.title, "Manic Miner");
    assert_eq!(name.version.as_deref(), Some("v1.1"));
    assert_eq!(name.year.as_deref(), Some("1983"));
    assert_eq!(name.year_number(), Some(1983));
    assert_eq!(name.publisher.as_deref(), Some("Bug-Byte"));
    assert_eq!(name.countries, vec!["GB"]);
    assert_eq!(name.languages, vec!["en", "fr"]);
    assert_eq!(name.requirements, vec!["48K"]);
    assert_eq!(name.copyright.as_deref(), Some("commercial, with a licence"));
    assert_eq!(name.parts, vec!["Disk 1 of 2 Side A"]);
    assert_eq!(name.flags, vec!["cracked by Fred", "trained with +3", "alternate", "hacked by Bob", "verified good dump"]);
    assert!(!name.bad);
    assert_eq!(name.plain(), "Disk 1 of 2 Side A, cracked by Fred, trained with +3, alternate, hacked by Bob, verified good dump");

    let bad = parse_tosec("Jetpac (1983)(Ultimate Play The Game)[b][o][aka Jet Pac][Z64 Part 1-2]");
    assert!(bad.bad);
    assert_eq!(bad.flags, vec!["bad dump", "over dump", "also known as Jet Pac", "Z64 Part 1-2"]);

    // An unknown year and publisher, a demo, a prototype, a translation and a pirate copy.
    let odd = parse_tosec("Thing Rev 3 (19xx)(-)(demo-playable)(proto)[tr de][p Pirates][u][v Joshi]");
    assert_eq!(odd.title, "Thing");
    assert_eq!(odd.version.as_deref(), Some("Rev 3"));
    assert_eq!(odd.year.as_deref(), Some("19xx"));
    assert_eq!(odd.year_number(), None);
    assert_eq!(odd.publisher, None);
    assert_eq!(odd.demo.as_deref(), Some("demo (playable)"));
    assert_eq!(odd.development.as_deref(), Some("prototype"));
    assert_eq!(odd.flags, vec!["translated into de", "pirate copy by Pirates", "under dump", "virus called Joshi"]);

    // A name that isn't in the convention is all title.
    let plain = parse_tosec("Just a name");
    assert_eq!((plain.title.as_str(), plain.year, plain.publisher), ("Just a name", None, None));
    // A title with a bracket at the start keeps it.
    assert_eq!(parse_tosec("[BIOS] Boot (1990)(Acme)").title, "[BIOS] Boot");
}

#[test]
fn list_names_become_limoniter_machines() {
    assert_eq!(machines_for("Sinclair ZX Spectrum - Tapes - [TZX]", true), SPECTRUMS);
    assert_eq!(machines_for("Commodore C64 - Games - [D64]", true), &["c64"]);
    assert_eq!(machines_for("Commodore C64DTV - Games", true), &[] as &[&str]);
    assert_eq!(machines_for("Commodore Amiga - Games - [ADF]", true), &["amiga"]);
    assert_eq!(machines_for("Atari ST - Games - [MSA]", true), &["atarist"]);
    assert_eq!(machines_for("Atari 2600 & VCS - Games - [ROM]", true), &["atari2600"]);
    assert_eq!(machines_for("Dragon Data Dragon - Games - [CAS]", true), DRAGONS);
    assert_eq!(machines_for("Philips Videopac+ - Games", true), &[] as &[&str]);
    // No-Intro's names, with the brackets it adds.
    assert_eq!(machines_for("Atari - 2600", false), &["atari2600"]);
    assert_eq!(machines_for("Nintendo - Nintendo Entertainment System (Headered)", false), &["nes"]);
    assert_eq!(machines_for("Sega - Mega Drive - Genesis", false), &["megadrive"]);
    assert_eq!(machines_for("Sega - SG-1000", false), &["sg1000"]);
    assert_eq!(machines_for("Microsoft - MSX2", false), &["msx"]);
    assert_eq!(machines_for("Sony - PlayStation", false), &[] as &[&str]);
    // Every machine named is one Limoniter has.
    for (_, machines) in TOSEC_SYSTEMS.iter().chain(PLAIN_SYSTEMS) {
        for id in *machines {
            assert!(crate::running::Machine::from_id(id).is_some(), "{id}");
            assert!(MACHINES.contains(id), "{id}");
        }
    }
    for id in MACHINES {
        assert!(crate::running::Machine::from_id(id).is_some(), "{id}");
    }
    // A Spectrum game's own words narrow its machines.
    assert_eq!(machines_of_game(SPECTRUMS, &["128K".to_string()]), vec!["spectrum128"]);
    assert_eq!(machines_of_game(SPECTRUMS, &["+3".to_string(), "48K".to_string()]), vec!["spectrum+3", "spectrum48"]);
    assert_eq!(machines_of_game(SPECTRUMS, &[]), SPECTRUMS.to_vec());
    assert_eq!(machines_of_game(&["c64"], &["128K".to_string()]), vec!["c64"]);
}

#[test]
fn lists_are_added_from_files_and_a_zip_and_the_unknown_are_counted() {
    let folder = temp("add");
    let zip = crate::geo_shp::zip_write(&[
        ("lists/nointro.dat".to_string(), nointro_atari_2600().into_bytes()),
        ("lists/other.dat".to_string(), other_machine().into_bytes()),
        ("readme.txt".to_string(), b"not a list".to_vec()),
        ("TOSEC-PIX/pictures.dat".to_string(), tosec_spectrum().replace("Games", "Pictures").into_bytes()),
    ]);
    let tosec = write(&folder, "tosec.dat", tosec_spectrum().as_bytes());
    let zipped = write(&folder, "lists.zip", &zip);
    let broken = write(&folder, "broken.dat", b"nonsense");
    let progress = Progress::default();
    let added = add_lists(&folder, &[tosec, zipped, broken], &progress).unwrap();
    assert_eq!(added.lists, 2);
    assert_eq!(added.games, 6);
    assert_eq!(added.files, 6);
    assert_eq!(added.left_out, 1, "the Videopac list");
    assert_eq!(added.unreadable.len(), 1);
    assert!(added.unreadable[0].contains("broken.dat"));
    assert!(added.describe().contains("left out"));

    let source = DatSource::new(folder.clone());
    assert!(source.installed());
    let lists = source.lists().unwrap();
    assert_eq!(lists.len(), 2);
    let tosec_list = lists.iter().find(|l| l.family == "TOSEC").unwrap();
    assert_eq!((tosec_list.version.as_str(), tosec_list.author.as_str(), tosec_list.homepage.as_str()), ("2025-01-15", "Duncan Twain", "TOSEC"));
    assert_eq!(tosec_list.machines, SPECTRUMS.to_vec());
    let nointro = lists.iter().find(|l| l.family == "No-Intro").unwrap();
    assert_eq!((nointro.name.as_str(), nointro.machines.clone()), ("Atari - 2600", vec!["atari2600"]));
    assert!(source.credit().contains("TOSEC") && source.credit().contains("No-Intro"));
    assert!(source.about().unwrap().contains('2'));

    // Adding a list again replaces it rather than doubling it.
    let again = add_lists(&folder, &[folder.join("tosec.dat")], &progress).unwrap();
    assert_eq!(again.lists, 1);
    assert_eq!(source.lists().unwrap().iter().map(|l| l.games).sum::<u64>(), 6);
}

#[test]
fn a_zip_in_a_zip_is_opened_once_but_no_deeper() {
    let folder = temp("nested");
    let inner = crate::geo_shp::zip_write(&[("nointro.dat".to_string(), nointro_atari_2600().into_bytes())]);
    let deeper = crate::geo_shp::zip_write(&[("again.dat".to_string(), tosec_spectrum().into_bytes())]);
    let inner_with_deeper = crate::geo_shp::zip_write(&[("a.dat".to_string(), nointro_atari_2600().into_bytes()), ("deeper.zip".to_string(), deeper)]);
    let outer = crate::geo_shp::zip_write(&[("inner.zip".to_string(), inner), ("more/inner2.zip".to_string(), inner_with_deeper)]);
    let added = add_lists(&folder, &[write(&folder, "outer.zip", &outer)], &Progress::default()).unwrap();
    // Both inner zips hold the same No-Intro list, which is kept once; the zip in the inner zip isn't opened.
    assert_eq!(added.lists, 2, "each time it's added");
    assert_eq!(DatSource::new(folder).lists().unwrap().len(), 1);
    assert_eq!(added.games, 4);
}

#[test]
fn a_file_is_named_by_its_crc_and_size_and_confirmed_by_md5_or_sha1() {
    let folder = temp("recognise");
    add_lists(&folder, &[write(&folder, "tosec.dat", tosec_spectrum().as_bytes()), write(&folder, "nointro.dat", nointro_atari_2600().as_bytes())], &Progress::default()).unwrap();
    let source = DatSource::new(folder);

    // The very file: its CRC and size, with the MD5 and SHA-1 agreeing.
    let hits = source.recognise(MANIC, "whatever.tzx").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!(hits[0].title, "Manic Miner");
    assert_eq!(hits[0].year, Some(1983));
    assert_eq!(hits[0].publisher.as_deref(), Some("Bug-Byte"));
    assert_eq!(hits[0].why, Why::Checksum);
    assert_eq!(hits[0].source, SOURCE_ID);
    assert_eq!(hits[0].machine.as_deref(), Some("Sinclair ZX Spectrum - Games - [TZX]"));
    assert_eq!(hits[0].machines, vec!["spectrum48"]);
    assert!(hits[0].availability.text.contains("TOSEC") && hits[0].availability.text.contains("Sinclair ZX Spectrum - Games - [TZX]"));

    // The dump with flags says them.
    let cracked = source.recognise(MANIC_CRACKED, "x").unwrap();
    assert_eq!(cracked.len(), 1);
    assert!(cracked[0].availability.text.contains("cracked by Fred & Co") && cracked[0].availability.text.contains("trained with +3") && cracked[0].availability.text.contains("alternate"));

    // A list with only a SHA-1 confirms by it: the same CRC and size with other bytes is refused.
    assert_eq!(source.recognise(JETPAC, "j").unwrap()[0].title, "Jetpac");
    // (A forged file with the same CRC isn't easy to make, so the list is told a different SHA-1 below.)
    // A No-Intro list with a CRC and SHA-1 does the same.
    let pitfall = source.recognise(PITFALL, "x.a26").unwrap();
    assert_eq!((pitfall[0].title.as_str(), pitfall[0].year), ("Pitfall!", Some(1982)));
    assert_eq!(pitfall[0].publisher.as_deref(), Some("Activision"));
    assert_eq!(pitfall[0].machines, vec!["atari2600"]);
    // A file that isn't in any list.
    assert!(source.recognise(b"nothing like it", "n").unwrap().is_empty());
    // The same through the catalogue's own recognise.
    let all: Vec<std::sync::Arc<dyn Source>> = vec![std::sync::Arc::new(DatSource::new(source.folder().to_path_buf()))];
    assert_eq!(crate::catalogue::recognise(&all, MANIC, "m")[0].title, "Manic Miner");
}

#[test]
fn a_matching_crc_and_size_with_a_different_checksum_is_not_the_file() {
    let folder = temp("collision");
    // A list that says Manic Miner's CRC and size but another MD5 and SHA-1: a collision, or a bad list.
    let list = format!(
        r#"<datafile><header><name>Commodore - Amiga</name><version>1</version></header>
<game name="Impostor"><rom name="a.adf" size="{}" crc="{}" md5="{}" sha1="{}"/></game>
<game name="Genuine"><rom name="b.adf" size="{}" crc="{}" md5="{}"/></game></datafile>"#,
        MANIC.len(),
        crc_of(MANIC),
        md5_of(JETPAC),
        sha1_of(JETPAC),
        JETPAC.len(),
        crc_of(JETPAC),
        md5_of(JETPAC)
    );
    add_lists(&folder, &[write(&folder, "amiga.dat", list.as_bytes())], &Progress::default()).unwrap();
    let source = DatSource::new(folder);
    assert!(source.recognise(MANIC, "a").unwrap().is_empty());
    assert_eq!(source.recognise(JETPAC, "b").unwrap()[0].title, "Genuine");
}

#[test]
fn a_list_without_crcs_is_recognised_by_sha1_or_md5() {
    let folder = temp("nocrc");
    let list = format!(
        r#"<datafile><header><name>Commodore - Amiga</name><version>1</version><author>Someone</author></header>
<game name="By Sha"><rom name="a.adf" size="{}" sha1="{}"/></game>
<game name="By Md5"><rom name="b.adf" size="{}" md5="{}"/></game></datafile>"#,
        MANIC.len(),
        sha1_of(MANIC),
        JETPAC.len(),
        md5_of(JETPAC)
    );
    add_lists(&folder, &[write(&folder, "amiga.dat", list.as_bytes())], &Progress::default()).unwrap();
    let source = DatSource::new(folder);
    assert_eq!(source.recognise(MANIC, "a").unwrap()[0].title, "By Sha");
    assert_eq!(source.recognise(JETPAC, "b").unwrap()[0].title, "By Md5");
    assert!(source.recognise(MANIC_CRACKED, "c").unwrap().is_empty());
}

#[test]
fn titles_are_found_with_the_filters_and_the_good_dumps_come_first() {
    let folder = temp("search");
    add_lists(&folder, &[write(&folder, "tosec.dat", tosec_spectrum().as_bytes()), write(&folder, "nointro.dat", nointro_atari_2600().as_bytes())], &Progress::default()).unwrap();
    let source = DatSource::new(folder);
    let hits = source.search(&query("manic miner")).unwrap();
    assert_eq!(hits.len(), 2);
    assert!(!hits[0].availability.text.contains("cracked"), "the dump with no flags comes first: {:?}", hits[0].availability.text);
    assert!(hits[1].availability.text.contains("cracked"));
    // Words are matched as word starts, case aside; a publisher's name finds its games.
    assert_eq!(source.search(&query("MANI")).unwrap().len(), 2);
    let by_publisher = source.search(&query("ultimate")).unwrap();
    assert_eq!(by_publisher[0].title, "Jetpac");
    assert_eq!(by_publisher[0].why, Why::Publisher("Ultimate Play The Game".to_string()));
    // Filters.
    let mut q = query("");
    q.machine = Some("atari2600".to_string());
    assert_eq!(source.search(&q).unwrap().iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), vec!["Adventure", "Pitfall!"]);
    q.machine = Some("spectrum128".to_string());
    q.years = Some((1983, 1983));
    // Pssst says 128K, but has no year; the others say 48K or 16K.
    assert!(source.search(&q).unwrap().is_empty());
    q.years = None;
    assert_eq!(source.search(&q).unwrap().iter().map(|h| h.title.as_str()).collect::<Vec<_>>(), vec!["Pssst"]);
    q.machine = Some("spectrum48".to_string());
    q.years = Some((1983, 1983));
    assert_eq!(source.search(&q).unwrap().len(), 3);
    q.genre = Some("Games".to_string());
    assert_eq!(source.search(&q).unwrap().len(), 3);
    q.genre = Some("Demos".to_string());
    assert!(source.search(&q).unwrap().is_empty());
    // Nothing to ask is nothing found; type-ins and availability aren't in a list.
    assert!(source.search(&query("")).unwrap().is_empty());
    let mut type_ins = query("manic");
    type_ins.type_ins_only = true;
    assert!(source.search(&type_ins).unwrap().is_empty());
    let mut available = query("manic");
    available.status = vec![Status::Available];
    assert!(source.search(&available).unwrap().is_empty());
    available.status = vec![Status::Unknown];
    assert_eq!(source.search(&available).unwrap().len(), 2);
    // Most hits.
    let mut few = query("manic");
    few.most = 1;
    assert_eq!(source.search(&few).unwrap().len(), 1);
    assert_eq!(source.genres().unwrap(), vec!["Games"]);
    // Through the catalogue's own search, which asks a source only for the machines it has.
    let all: Vec<std::sync::Arc<dyn Source>> = vec![std::sync::Arc::new(DatSource::new(source.folder().to_path_buf()))];
    let mut spectrum = query("jetpac");
    spectrum.machine = Some("spectrum48".to_string());
    assert_eq!(crate::catalogue::search(&all, &spectrum).unwrap()[0].title, "Jetpac");
    spectrum.machine = Some("bbc".to_string());
    assert!(crate::catalogue::search(&all, &spectrum).unwrap().is_empty());
}

#[test]
fn searching_works_without_fts5_too() {
    let folder = temp("plain");
    crate::zxdb_import::NO_FTS.with(|f| f.set(true));
    let added = add_lists(&folder, &[write(&folder, "tosec.dat", tosec_spectrum().as_bytes())], &Progress::default());
    crate::zxdb_import::NO_FTS.with(|f| f.set(false));
    added.unwrap();
    let source = DatSource::new(folder);
    let db = source.open().unwrap();
    assert_eq!(meta(&db, "search").as_deref(), Some("plain"));
    drop(db);
    assert_eq!(source.search(&query("manic mi")).unwrap().len(), 2);
    assert_eq!(source.search(&query("ultimate jet")).unwrap()[0].title, "Jetpac");
}

#[test]
fn an_entry_has_the_games_files_the_flags_and_the_lists_credit() {
    let folder = temp("entry");
    add_lists(&folder, &[write(&folder, "tosec.dat", tosec_spectrum().as_bytes())], &Progress::default()).unwrap();
    let source = DatSource::new(folder);
    let hit = source.search(&query("manic")).unwrap().into_iter().find(|h| h.availability.text.contains("cracked")).unwrap();
    let entry = source.entry(hit.id).unwrap().unwrap();
    assert_eq!(entry.title, "Manic Miner v1.1");
    assert_eq!(entry.year, Some(1983));
    assert_eq!(entry.machines, vec!["spectrum48"]);
    assert_eq!(entry.genre.as_deref(), Some("Games"));
    assert_eq!(entry.releases[0].publishers[0].name, "Bug-Byte");
    assert_eq!(entry.downloads.len(), 1);
    let file = &entry.downloads[0];
    assert_eq!((file.kind, file.size, file.fetchable), (FileKind::Tape, Some(MANIC_CRACKED.len() as u64), false));
    assert_eq!(file.md5.as_deref(), Some(md5_of(MANIC_CRACKED).as_str()));
    assert!(file.refused.is_some());
    assert!(entry.notes.iter().any(|n| n.kind == "List" && n.text.contains("Sinclair ZX Spectrum - Games - [TZX]") && n.text.contains("Duncan Twain") && n.text.contains("2025-01-15")));
    assert!(entry.notes.iter().any(|n| n.kind == "This dump" && n.text.contains("cracked by Fred & Co")));
    assert!(entry.notes.iter().any(|n| n.kind == "Region" && n.text == "GB"));
    assert!(source.entry(999_999).unwrap().is_none());
    assert!(source.label(1).unwrap().is_none());
    // Nothing can be fetched: a list holds no files.
    assert!(source.fetch_file(file, &Progress::default()).is_err());
}

#[test]
fn nothing_added_means_not_installed_and_a_different_format_is_started_again() {
    let folder = temp("empty");
    let source = DatSource::new(folder.clone());
    assert!(!source.installed());
    assert!(source.search(&query("x")).is_err());
    add_lists(&folder, &[write(&folder, "a.dat", nointro_atari_2600().as_bytes())], &Progress::default()).unwrap();
    assert!(source.installed());
    // A database kept by another version of Limoniter is thrown away when lists are added.
    Connection::open(database_path(&folder)).unwrap().execute("UPDATE meta SET value = '0' WHERE key = 'format'", []).unwrap();
    assert!(!source.installed());
    assert!(source.recognise(b"x", "x").is_err());
    let added = add_lists(&folder, &[folder.join("a.dat")], &Progress::default()).unwrap();
    assert_eq!(added.lists, 1);
    assert!(source.installed());
}

#[test]
fn a_stopped_addition_keeps_nothing_new() {
    let folder = temp("stopped");
    add_lists(&folder, &[write(&folder, "a.dat", nointro_atari_2600().as_bytes())], &Progress::default()).unwrap();
    let progress = Progress::default();
    progress.stop();
    assert!(add_lists(&folder, &[write(&folder, "t.dat", tosec_spectrum().as_bytes())], &progress).is_err());
    let lists = DatSource::new(folder).lists().unwrap();
    assert_eq!(lists.len(), 1, "the earlier list is still there and the new one isn't");
}

// ---------- TOSEC from the web (here, from files) ----------

/// TOSEC's downloads page, a folder page for two packs (the greater date is the newer) and the newest pack: a zip of
/// the kind the site gives, with TOSEC's folder, the pictures' folder and one of CUE sheets.
fn tosec_site(name: &str) -> (PathBuf, String) {
    let site = temp(name);
    let root = site.to_string_lossy().replace('\\', "/");
    let base = format!("file://{}{root}", if root.starts_with('/') { "" } else { "/" });
    std::fs::create_dir_all(site.join("downloads/category")).unwrap();
    // The newest folder isn't the one listed first or last.
    std::fs::write(
        site.join("downloads.html"),
        format!(r#"<html><a href="{base}/downloads/category/58-2024-05-17">2024-05-17</a><a href="{base}/downloads/category/59-2025-03-13">2025-03-13</a><a href="{base}/downloads/category/22-datfiles">DATs</a><a href="{base}/downloads/category/20-2013-04-13">old</a></html>"#),
    )
    .unwrap();
    std::fs::write(
        site.join("downloads/category/59-2025-03-13"),
        format!(r#"<html><a href="{base}/pack-partial.zip?download=118:tosec-iso-only">ISO</a> <a href="{base}/pack.zip?download=117:tosec-dat-pack-complete-4743-tosec-v2025-03-13&amp;x=1">Complete</a></html>"#),
    )
    .unwrap();
    std::fs::write(site.join("downloads/category/58-2024-05-17"), format!(r#"<a href="{base}/old.zip?download=1:tosec-dat-pack-complete-old">Complete</a>"#)).unwrap();
    let videopac = other_machine().replace("Philips - Videopac+", "Philips Videopac+ - Games").replace("<header>", "<header><category>TOSEC</category>");
    let pack = crate::geo_shp::zip_write(&[
        ("TOSEC/Sinclair ZX Spectrum - Games - [TZX] (TOSEC-v2025-01-15_CM).dat".to_string(), tosec_spectrum().into_bytes()),
        ("TOSEC/Philips Videopac+ - Games (TOSEC-v2020-01-01_CM).dat".to_string(), videopac.into_bytes()),
        ("TOSEC-PIX/Sinclair ZX Spectrum - Games - Pictures (TOSEC-v2020-01-01).dat".to_string(), tosec_spectrum().replace("[TZX]", "[PIX]").into_bytes()),
        ("CUEs/readme.dat".to_string(), b"nothing".to_vec()),
    ]);
    std::fs::write(site.join("pack.zip"), pack).unwrap();
    (site.clone(), format!("{base}/downloads.html"))
}

#[test]
fn the_newest_pack_is_found_from_the_downloads_page() {
    let (_, page) = tosec_site("newest");
    let pack = newest_pack(&page).unwrap();
    assert_eq!(pack.version, "2025-03-13");
    // The folder's complete pack, not the first link, with the page's &amp; undone.
    assert!(pack.address.ends_with("/pack.zip?download=117:tosec-dat-pack-complete-4743-tosec-v2025-03-13&x=1"), "{}", pack.address);
    assert!(newest_pack("file:///no/such/page.html").is_err());
}

#[test]
fn links_are_made_whole() {
    assert_eq!(resolve("https://www.tosecdev.org/downloads", "/downloads/category/59-2025-03-13?download=117:x&amp;y=2"), "https://www.tosecdev.org/downloads/category/59-2025-03-13?download=117:x&y=2");
    assert_eq!(resolve("https://a.org/x/page", "other"), "https://a.org/x/other");
    assert_eq!(resolve("https://a.org/x/page", "https://b.org/z"), "https://b.org/z");
    assert_eq!(resolve("file:///tmp/a/page.html", "/tmp/b/c"), "file:///tmp/b/c");
}

#[test]
fn tosec_is_fetched_and_only_the_known_machines_kept() {
    let (site, page) = tosec_site("fetch");
    let folder = site.join("kept");
    // Some older TOSEC list that the new pack doesn't have is replaced; a list the person added is not.
    let old = tosec_spectrum().replace("Sinclair ZX Spectrum - Games - [TZX]", "Sinclair ZX81 - Games - [P]");
    add_lists(&folder, &[write(&site, "old.dat", old.as_bytes()), write(&site, "nointro.dat", nointro_atari_2600().as_bytes())], &Progress::default()).unwrap();
    assert_eq!(DatSource::new(folder.clone()).lists().unwrap().len(), 2);
    let progress = Progress::default();
    let added = fetch_tosec(&folder, &page, &progress).unwrap();
    assert_eq!(added.lists, 1, "the Spectrum list; the pictures' list and the CUE folder are skipped");
    assert_eq!(added.left_out, 1, "the Videopac list");
    assert_eq!(added.games, 4);
    assert!(!folder.join("tosec-pack.zip").exists(), "the pack is removed once it's read");
    let source = DatSource::new(folder.clone());
    let names: Vec<String> = source.lists().unwrap().into_iter().map(|l| l.name).collect();
    assert_eq!(names, vec!["Atari - 2600".to_string(), "Sinclair ZX Spectrum - Games - [TZX]".to_string()]);
    assert_eq!(source.recognise(MANIC, "m").unwrap()[0].title, "Manic Miner");

    // The update check: not due right after fetching; due a month later, when it says the newer version, if any.
    let db = Connection::open(database_path(&folder)).unwrap();
    assert_eq!(meta(&db, "tosec_version").as_deref(), Some("2025-03-13"));
    drop(db);
    assert_eq!(check_tosec(&folder, &page, now() + 3600).unwrap(), None);
    let later = now() + CHECK_EVERY + 10;
    assert_eq!(check_tosec(&folder, &page, later).unwrap(), None, "the same version isn't news");
    // Asked again at once, it isn't due.
    assert_eq!(check_tosec(&folder, &page, later + 1).unwrap(), None);
    let listing = std::fs::read_to_string(site.join("downloads.html")).unwrap();
    let newer = page.replace("downloads.html", "downloads/category/60-2026-01-01");
    std::fs::write(site.join("downloads.html"), listing.replace("</html>", &format!("<a href=\"{newer}\">new</a></html>"))).unwrap();
    std::fs::write(site.join("downloads/category/60-2026-01-01"), "<a href=\"x.zip?download=3:complete\">Complete</a>").unwrap();
    assert_eq!(check_tosec(&folder, &page, later + 2 * CHECK_EVERY).unwrap().as_deref(), Some("2026-01-01"));
}

#[test]
fn a_pack_that_cant_be_fetched_leaves_the_lists_alone() {
    let (site, page) = tosec_site("badfetch");
    let folder = site.join("kept");
    add_lists(&folder, &[write(&site, "nointro.dat", nointro_atari_2600().as_bytes())], &Progress::default()).unwrap();
    std::fs::write(site.join("pack.zip"), b"PK\x03\x04 this is damaged").unwrap();
    assert!(fetch_tosec(&folder, &page, &Progress::default()).is_err());
    assert!(!folder.join("tosec-pack.zip").exists());
    assert_eq!(DatSource::new(folder).lists().unwrap().len(), 1);
}

#[test]
fn the_web_is_never_reached_by_the_tests() {
    assert!(newest_pack("https://www.tosecdev.org/downloads").is_err());
}

// ---------- The real pack ----------

/// Run with `--ignored --nocapture` and `LIMONITER_TOSEC_PACK` set to the complete pack's zip (about 100 MB).
#[test]
#[ignore]
fn the_real_tosec_pack_is_kept_and_answers() {
    let Ok(pack) = std::env::var("LIMONITER_TOSEC_PACK") else {
        eprintln!("LIMONITER_TOSEC_PACK isn't set: nothing to do.");
        return;
    };
    let folder = temp("real");
    let started = std::time::Instant::now();
    let db = open_for_writing(&folder).unwrap();
    let zip = crate::media::FileSource::open(Path::new(&pack)).and_then(|s| crate::media::zip::Zip::open(std::sync::Arc::new(s))).unwrap();
    let mut importer = Importer::begin(&db, "TOSEC test", Some("TOSEC")).unwrap();
    add_from_zip(&mut importer, &zip, "TOSEC", &|n| n.starts_with("TOSEC/") || n.starts_with("TOSEC-ISO/"), &Progress::default(), 0, 1000, 0).unwrap();
    let added = importer.finish().unwrap();
    drop(db);
    let size = std::fs::metadata(database_path(&folder)).unwrap().len();
    eprintln!("{} lists, {} games, {} files, {} left out, {} unreadable, in {:.1} s; {:.1} MB", added.lists, added.games, added.files, added.left_out, added.unreadable.len(), started.elapsed().as_secs_f64(), size as f64 / 1e6);
    assert!(added.lists > 500 && added.games > 500_000, "{added:?}");
    let source = DatSource::new(folder);
    let timed = std::time::Instant::now();
    let hits = source.search(&query("manic miner")).unwrap();
    eprintln!("Manic Miner: {} hits in {:.0} ms; first {:?} ({:?})", hits.len(), timed.elapsed().as_secs_f64() * 1000.0, hits[0].title, hits[0].availability.text);
    assert!(hits.iter().any(|h| h.title == "Manic Miner" && h.machines.contains(&"spectrum48")));
    let mut spectrum = query("jet set willy");
    spectrum.machine = Some("spectrum48".to_string());
    assert!(!source.search(&spectrum).unwrap().is_empty());
    // A real entry's own checksums: the lookup a file takes.
    let db = source.open().unwrap();
    let (crc, size, game): (i64, i64, i64) = db.query_row("SELECT crc, size, game_id FROM files WHERE crc IS NOT NULL AND md5 IS NOT NULL LIMIT 1 OFFSET 100000", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    let timed = std::time::Instant::now();
    let rows: i64 = db.query_row("SELECT COUNT(*) FROM files WHERE crc = ?1 AND size = ?2", [crc, size], |r| r.get(0)).unwrap();
    eprintln!("crc+size lookup: {rows} rows in {:.2} ms (game {game})", timed.elapsed().as_secs_f64() * 1000.0);
    let plan: String = db.prepare("EXPLAIN QUERY PLAN SELECT game_id FROM files WHERE crc = 1 AND size = 2").unwrap().query_map([], |r| r.get::<_, String>(3)).unwrap().filter_map(Result::ok).collect::<Vec<_>>().join("; ");
    eprintln!("plan: {plan}");
    assert!(plan.contains("files_crc"));
}
