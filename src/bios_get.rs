//! Get BIOS files (Retro, Set up): the BIOS and firmware files a libretro core reads from its system folder, and the
//! ROMs the built-in Acorn machines need, downloaded from RetroBIOS (abdess.github.io/retrobios) when the person asks.
//! RetroBIOS lists, for RetroArch, every file each core reads, where it goes in the system folder, and its SHA-1; a
//! file is fetched from the project's GitHub repository and checked against that before it's written. A file already
//! in the folder is never replaced. The files are third-party system software, not RetroBIOS's or Limoniter's to give,
//! so the box first asks the person to confirm they understand that (see `agreed`). The window's side is
//! `bios_get_host`.

use crate::acorn_roms::{Part, Set};
use serde_json::Value;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

/// RetroBIOS's page of systems and the files each needs, where the files come from.
pub const SYSTEMS_PAGE: &str = "https://abdess.github.io/retrobios/systems/";
/// The files RetroBIOS installs for RetroArch, each with the cores that read it.
const LIST: &str = "https://abdess.github.io/retrobios/api/v1/manifests/retroarch.json";
/// Where a file in RetroBIOS's repository is fetched from, by its path there.
const RAW: &str = "https://raw.githubusercontent.com/Abdess/retrobios/main/";
/// Where a file too big for the repository is fetched from, by its name.
const LARGE: &str = "https://github.com/Abdess/retrobios/releases/download/large-files/";
/// How long the list is used before it's fetched again.
const LIST_KEPT: Duration = Duration::from_secs(24 * 60 * 60);

/// One file a core reads.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BiosFile {
    /// Where it goes, under the system folder: `kick34005.A500`, `Machines/Shared Roms/MSX.rom`.
    pub dest: String,
    pub sha1: String,
    pub size: u64,
    /// Where it's kept in RetroBIOS's repository.
    pub repo_path: String,
    /// The release download it's kept as instead, when it's too big for the repository.
    pub release_asset: Option<String>,
}

/// A folder of a core's own data that libretro publishes as a zip (blueMSX's Machines and Databases folders).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DataFolder {
    pub url: String,
    /// Where its files go, under the system folder ("" for the folder itself).
    pub dest: String,
    /// The files in it, where they are in the zip.
    pub files: Vec<String>,
}

/// What one core reads.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct CoreFiles {
    pub files: Vec<BiosFile>,
    pub data: Option<DataFolder>,
}

/// The files that make each core's machine start at all, by where they go: the rest are for other models, other
/// regions or extras. RetroBIOS marks few of them as required, since most cores start without them and say so; these
/// are the ones Limoniter's own words for each core name (see `retro::CORES`).
const NEEDED: &[(&str, &[&str])] = &[
    ("puae", &["kick34005.A500", "kick40068.A1200"]),
    ("atari800", &["ATARIXL.ROM", "ATARIBAS.ROM", "ATARIOSB.ROM"]),
    ("hatari", &["tos.img"]),
    ("minivmac", &["MacII.ROM"]),
    (
        "bluemsx",
        &[
            "Machines/Shared Roms/MSX.rom",
            "Machines/Shared Roms/MSX2.rom",
            "Machines/Shared Roms/MSX2EXT.rom",
            "Machines/Shared Roms/MSX2P.rom",
            "Machines/Shared Roms/MSX2PEXT.rom",
            "Machines/Shared Roms/MSX2PMUS.rom",
        ],
    ),
];

/// Whether a core's machine needs a file to start.
pub fn needed(core: &str, dest: &str) -> bool {
    NEEDED.iter().any(|(c, files)| *c == core && files.iter().any(|f| f.eq_ignore_ascii_case(dest)))
}

/// Whether a core needs its data folder: blueMSX can't start a machine without its Machines folder.
pub fn data_needed(core: &str) -> bool {
    core == "bluemsx"
}

/// Whether a file is a program or a library (capsimg.dll, say) rather than data: those are never downloaded, since
/// they'd run as code on this computer.
fn runs(entry: &Value, dest: &str) -> bool {
    let lower = dest.to_ascii_lowercase();
    entry["executable"].as_bool() == Some(true) || [".so", ".dll", ".dylib", ".exe", ".bat", ".cmd", ".sh", ".ps1"].iter().any(|e| lower.ends_with(e))
}

/// A place under a folder that stays in it: no `..`, no root, no drive.
fn safe(dest: &str) -> bool {
    !dest.is_empty() && !dest.contains(['\\', ':']) && Path::new(dest).components().all(|c| matches!(c, Component::Normal(_)))
}

fn text(value: &Value) -> String {
    value.as_str().unwrap_or_default().to_string()
}

/// The files each of `cores` reads, from RetroBIOS's list for RetroArch, in the order given. Where a file has
/// alternatives, the one read by the core is taken. Files whose place would be outside the system folder are left out,
/// and so are programs and libraries.
pub fn read_list(list: &str, cores: &[&str]) -> Result<Vec<(String, CoreFiles)>, String> {
    let json: Value = serde_json::from_str(list).map_err(|_| crate::i18n::tr("RetroBIOS's list of files wasn't what was expected.").to_string())?;
    let entries = json["files"].as_array().ok_or_else(|| crate::i18n::tr("RetroBIOS's list of files wasn't what was expected.").to_string())?;
    let reads = |value: &Value, core: &str| value["cores"].as_array().is_some_and(|all| all.iter().any(|c| c.as_str() == Some(core)));
    let file = |dest: &str, from: &Value| BiosFile {
        dest: dest.to_string(),
        sha1: text(&from["sha1"]).to_ascii_lowercase(),
        size: from["size"].as_u64().unwrap_or(0),
        repo_path: text(&from["repo_path"]),
        release_asset: from["release_asset"].as_str().filter(|a| !a.is_empty()).map(str::to_string),
    };
    let mut out = Vec::new();
    for core in cores {
        let mut files: Vec<BiosFile> = Vec::new();
        for entry in entries {
            let dest = text(&entry["dest"]);
            if !safe(&dest) || runs(entry, &dest) || files.iter().any(|f| f.dest == dest) {
                continue;
            }
            let from = if reads(entry, core) {
                Some(entry)
            } else {
                entry["alternatives"].as_array().and_then(|alts| alts.iter().find(|alt| reads(alt, core)))
            };
            if let Some(from) = from {
                let one = file(&dest, from);
                if one.sha1.len() == 40 && (one.release_asset.is_some() || !one.repo_path.is_empty()) {
                    files.push(one);
                }
            }
        }
        let data = json["data_directories"].as_array().and_then(|all| all.iter().find(|d| d["ref"].as_str() == Some(core))).and_then(|d| {
            let dest = text(&d["dest"]);
            let url = text(&d["url"]);
            let kind = text(&d["type"]);
            let files: Vec<String> = d["files"].as_object().map(|f| f.keys().cloned().collect()).unwrap_or_default();
            (url.starts_with("https://") && kind == "zip" && (dest.is_empty() || safe(&dest)) && !files.is_empty()).then_some(DataFolder { url, dest, files })
        });
        out.push((core.to_string(), CoreFiles { files, data }));
    }
    Ok(out)
}

/// A path with each part made safe for an address, the slashes kept.
fn encode(path: &str) -> String {
    let mut out = String::new();
    for byte in path.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~/".contains(&byte) {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// Where a file is downloaded from.
pub fn address(file: &BiosFile) -> String {
    match &file.release_asset {
        Some(asset) => format!("{LARGE}{}", encode(asset)),
        None => format!("{RAW}{}", encode(&file.repo_path)),
    }
}

/// Whether a file is in a folder already, by its name in any mix of capitals (as Windows and macOS find it).
pub fn here(folder: &Path, dest: &str) -> bool {
    let path = folder.join(dest);
    if path.is_file() {
        return true;
    }
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else { return false };
    let name = name.to_string_lossy();
    std::fs::read_dir(parent).is_ok_and(|entries| entries.flatten().any(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&name) && e.path().is_file()))
}

/// Whether a data folder's files are all in the system folder.
pub fn data_here(system: &Path, data: &DataFolder) -> bool {
    let base = if data.dest.is_empty() { system.to_path_buf() } else { system.join(&data.dest) };
    data.files.iter().filter(|f| safe(f)).all(|f| here(&base, f))
}

fn sha1_hex(bytes: &[u8]) -> String {
    use sha1::{Digest, Sha1};
    Sha1::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Writes a file that isn't there yet: to a name of its own first, then renamed, so a stopped download leaves nothing
/// under the real name.
fn write_new(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| crate::i18n::tf!("{} couldn't be made: {e}", parent.display()))?;
    }
    let mut part = path.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    std::fs::write(&part, bytes).map_err(|e| crate::i18n::tf!("{} couldn't be written: {e}", path.display()))?;
    std::fs::rename(&part, path).map_err(|e| {
        let _ = std::fs::remove_file(&part);
        crate::i18n::tf!("{} couldn't be written: {e}", path.display())
    })
}

/// Downloads one file into the system folder, checks it's the one RetroBIOS lists, and writes it. A file already
/// there is left as it is. The download is given in, so a test can stand in for it.
pub fn fetch_file(file: &BiosFile, system: &Path, get: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
    if !safe(&file.dest) {
        return Err(crate::i18n::tf!("{} would go outside the system folder, so it wasn't downloaded.", file.dest));
    }
    if here(system, &file.dest) {
        return Ok(());
    }
    let bytes = get(&address(file))?;
    if bytes.len() as u64 != file.size {
        return Err(crate::i18n::tf!("{} came as {} bytes, not the {} RetroBIOS lists, so it wasn't kept.", file.dest, bytes.len(), file.size));
    }
    if sha1_hex(&bytes) != file.sha1 {
        return Err(crate::i18n::tf!("{} isn't the file RetroBIOS lists (its SHA-1 is different), so it wasn't kept.", file.dest));
    }
    write_new(&system.join(&file.dest), &bytes)
}

/// Downloads a data folder's zip and writes the files in it that aren't in the system folder yet; how many it wrote.
/// Only the files RetroBIOS lists for it are taken.
pub fn fetch_data(data: &DataFolder, system: &Path, get: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<usize, String> {
    let bytes = get(&data.url)?;
    let zip = crate::media::zip::Zip::open(std::sync::Arc::new(bytes)).map_err(|e| crate::i18n::tf!("{} isn't a zip Limoniter can read: {e}", data.url))?;
    let base = if data.dest.is_empty() { system.to_path_buf() } else { system.join(&data.dest) };
    let mut written = 0;
    for name in &data.files {
        if !safe(name) || runs(&Value::Null, name) || here(&base, name) {
            continue;
        }
        if let Some(read) = zip.read_path(name) {
            write_new(&base.join(name), &read?)?;
            written += 1;
        }
    }
    if written == 0 && !data_here(system, data) {
        return Err(crate::i18n::tf!("{} didn't have the files expected in it.", data.url));
    }
    Ok(written)
}

/// Where the list is kept between uses.
fn list_file() -> Option<PathBuf> {
    crate::emulator_get::folder().map(|f| f.join("retrobios").join("retroarch.json"))
}

/// RetroBIOS's list for RetroArch: the copy kept, if it's less than a day old and `fresh` isn't asked for, or else
/// downloaded (and kept). When it can't be downloaded, an older copy is used if there is one.
pub fn load_list(fresh: bool, get: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<String, String> {
    let kept = list_file();
    let recent = kept.as_ref().and_then(|f| std::fs::metadata(f).ok()).and_then(|m| m.modified().ok()).and_then(|t| t.elapsed().ok()).is_some_and(|age| age < LIST_KEPT);
    if recent
        && !fresh
        && let Some(text) = kept.as_ref().and_then(|f| std::fs::read_to_string(f).ok())
    {
        return Ok(text);
    }
    match get(LIST).and_then(|bytes| String::from_utf8(bytes).map_err(|_| crate::i18n::tr("RetroBIOS's list of files wasn't what was expected.").to_string())) {
        Ok(text) => {
            read_list(&text, &[])?;
            if let Some(file) = &kept {
                let _ = write_new_or_replace(file, text.as_bytes());
            }
            Ok(text)
        }
        Err(problem) => kept.and_then(|f| std::fs::read_to_string(f).ok()).ok_or(problem),
    }
}

fn write_new_or_replace(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let _ = std::fs::remove_file(path);
    write_new(path, bytes)
}

/// One of the Acorn ROMs RetroBIOS keeps: the file, and the ROMs in it that the built-in machines use.
pub struct AcornFile {
    pub file: &'static str,
    pub repo_path: &'static str,
    pub size: u64,
    /// The parts it gives, each with where it is in the zip when the file is one.
    pub gives: &'static [(Part, Option<&'static str>)],
    /// The machines it's for.
    pub sets: &'static [Set],
}

/// The Acorn ROMs RetroBIOS keeps, as MAME's sets and b2 name them. Each is checked by what's in it (see
/// `acorn_roms::identify`) rather than by the file's own hash, since a zip can be packed again.
pub const ACORN: &[AcornFile] = &[
    AcornFile { file: "os12.rom", repo_path: "bios/Acorn/BBC Micro/os12.rom", size: 16384, gives: &[(Part::BbcMos, None)], sets: &[Set::Bbc] },
    AcornFile { file: "basic2.rom", repo_path: "bios/Acorn/BBC Micro/basic2.rom", size: 16384, gives: &[(Part::Basic, None)], sets: &[Set::Bbc] },
    AcornFile { file: "dfs-2.26.rom", repo_path: "bios/Acorn/BBC Micro/dfs-2.26.rom", size: 16384, gives: &[(Part::BbcDfs, None)], sets: &[Set::Bbc] },
    AcornFile { file: "bbcm.zip", repo_path: "bios/Acorn/BBC Micro/bbcm.zip", size: 298_715, gives: &[(Part::MasterMos, Some("mos320.ic24"))], sets: &[Set::Master] },
    AcornFile { file: "electron.zip", repo_path: "bios/Acorn/BBC Micro/electron.zip", size: 25_571, gives: &[(Part::ElectronMos, Some("os_basic.ic2"))], sets: &[Set::Electron] },
    AcornFile { file: "atom.zip", repo_path: "bios/Acorn/BBC Micro/atom.zip", size: 29_561, gives: &[(Part::AtomBasic, Some("abasic.ic20")), (Part::AtomFloat, Some("afloat.ic21"))], sets: &[Set::Atom] },
];

impl AcornFile {
    pub fn address(&self) -> String {
        format!("{RAW}{}", encode(self.repo_path))
    }

    /// Where a part is once the file is in `folder`: the file, or `file.zip#member`.
    fn place(&self, folder: &Path, member: Option<&str>) -> PathBuf {
        let path = folder.join(self.file);
        match member {
            Some(member) => PathBuf::from(format!("{}#{member}", path.display())),
            None => path,
        }
    }

    /// Whether every part it gives is chosen and right already.
    pub fn chosen(&self) -> bool {
        self.gives.iter().all(|(part, _)| matches!(crate::acorn_roms::rom(*part), Some(Ok(_))))
    }

    /// Whether a machine it's for still needs one of the parts it gives.
    pub fn needed(&self) -> bool {
        let chosen = crate::acorn_roms::chosen();
        self.gives.iter().any(|(part, _)| self.sets.iter().any(|set| set.needs(*part, &chosen)) && !matches!(crate::acorn_roms::rom(*part), Some(Ok(_))))
    }
}

/// The parts in an Acorn file's bytes, each checked to be one Limoniter knows exactly.
fn acorn_parts(file: &AcornFile, bytes: &[u8]) -> Result<(), String> {
    let zip = match file.gives.iter().any(|(_, member)| member.is_some()) {
        true => Some(crate::media::zip::Zip::open(std::sync::Arc::new(bytes.to_vec())).map_err(|e| crate::i18n::tf!("{} isn't a zip Limoniter can read: {e}", file.file))?),
        false => None,
    };
    for (part, member) in file.gives {
        let rom = match (member, &zip) {
            (Some(member), Some(zip)) => zip.read_path(member).unwrap_or_else(|| Err(crate::i18n::tf!("{member} isn't in {}.", file.file)))?,
            _ => bytes.to_vec(),
        };
        match crate::acorn_roms::identify(*part, &rom) {
            Ok(name) if name != "another edition" => {}
            _ => return Err(crate::i18n::tf!("{} from RetroBIOS isn't the ROM Limoniter expected, so it wasn't kept.", file.file)),
        }
    }
    Ok(())
}

/// Downloads an Acorn file into `folder` (unless it's there), checks what's in it, and chooses each part it gives
/// for the machines that have none chosen, or one that's gone. A part chosen by hand is left as it is.
pub fn fetch_acorn(file: &AcornFile, folder: &Path, get: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
    let path = folder.join(file.file);
    if !path.is_file() {
        let bytes = get(&file.address())?;
        acorn_parts(file, &bytes)?;
        write_new(&path, &bytes)?;
    }
    for (part, member) in file.gives {
        if !matches!(crate::acorn_roms::rom(*part), Some(Ok(_))) {
            crate::acorn_roms::choose_file(*part, &file.place(folder, *member))?;
        }
    }
    Ok(())
}

/// One of the files a machine can start with when several are kept side by side (the Amiga's Kickstarts), or what's
/// built into the core, with the core options that make it the one used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Variant {
    /// The file in the system folder, or None for what's built into the core.
    pub dest: Option<&'static str>,
    pub name: String,
    pub options: Vec<(&'static str, String)>,
}

/// The variants a core can be told to start with, whether their files are here or not. Only PUAE is set up this way
/// so far: each Kickstart with the Amiga model that suits it, as Set up the Amiga chooses them, and AROS.
pub fn variants(core: &str) -> Vec<Variant> {
    use crate::amiga_setup as amiga;
    if core != amiga::CORE {
        return Vec::new();
    }
    let mut all: Vec<Variant> = amiga::KNOWN
        .iter()
        .map(|k| Variant {
            dest: Some(k.file),
            name: crate::i18n::tf!("{} (PUAE's {} model)", k.name, k.model),
            options: vec![(amiga::OPTION_MODEL, k.model.to_string()), (amiga::OPTION_KICKSTART, if k.by_model { "auto".to_string() } else { k.file.to_string() })],
        })
        .collect();
    all.push(Variant { dest: None, name: crate::i18n::tr("AROS (free, built into PUAE)").into(), options: vec![(amiga::OPTION_MODEL, "A1200".into()), (amiga::OPTION_KICKSTART, amiga::AROS.into())] });
    all
}

/// Which of a core's variants its options choose now, if one does. A file chosen by the Kickstart option itself wins
/// over the model's own Kickstart; with "auto", the variant that the model alone picks.
pub fn variant_chosen(core: &str, prefs: &crate::retro::Prefs) -> Option<usize> {
    let options = prefs.options_for(core);
    let all = variants(core);
    all.iter().position(|v| v.options.iter().all(|(key, value)| options.iter().any(|(k, val)| k == key && val == value)))
}

/// Tells a core to start with a variant from now on.
pub fn choose_variant(core: &str, variant: &Variant, prefs: &mut crate::retro::Prefs) {
    for (key, value) in &variant.options {
        prefs.set_option(core, key, value);
    }
}

/// Where the Acorn ROMs downloaded are kept.
/// One of the MAME sets RetroBIOS keeps that hold the built-in VZ's or Aquarius's ROMs: the zip, its SHA-1 as
/// RetroBIOS lists it, and the ROMs Limoniter takes from it (see `micro_roms::assemble`).
pub struct MicroFile {
    pub file: &'static str,
    pub repo_path: &'static str,
    pub size: u64,
    pub sha1: &'static str,
    pub gives: &'static [crate::micro_roms::Needs],
}

/// The section of Get BIOS files for them, in place of a core's name.
pub const MICRO_SECTION: &str = "built-in-micro";

/// The VZ300's set (laser310.zip, whose 16K ROM is BASIC V2.0, which the VZ200 runs too) and the Aquarius's
/// (aquarius.zip, the system ROM and the character ROM).
pub const MICRO: &[MicroFile] = &[
    MicroFile { file: "laser310.zip", repo_path: "bios/VTech/Laser 310/laser310.zip", size: 26_514, sha1: "e43c9c1ac25aba224fac7cce0d5269346ad02a25", gives: &[crate::micro_roms::Needs::Vz] },
    MicroFile { file: "aquarius.zip", repo_path: "bios/Mattel/Aquarius/aquarius.zip", size: 15_286, sha1: "e549c95af34bae7652ce270ca065e81cbef1ecc7", gives: &[crate::micro_roms::Needs::Aquarius, crate::micro_roms::Needs::AquariusChars] },
];

impl MicroFile {
    pub fn address(&self) -> String {
        format!("{RAW}{}", encode(self.repo_path))
    }

    /// Whether every ROM it gives is chosen and right already.
    pub fn chosen(&self) -> bool {
        self.gives.iter().all(|needs| matches!(crate::micro_roms::rom(*needs), Some(Ok(_))))
    }
}

/// Where the zips for the built-in VZ and Aquarius are kept.
pub fn micro_folder() -> Option<PathBuf> {
    crate::emulator_get::folder().map(|f| f.join("micro-roms"))
}

/// Downloads a set into `folder` (unless it's there), checks it by its SHA-1 and by the ROMs in it, and chooses each
/// ROM it gives that has none chosen, or one that's gone.
pub fn fetch_micro(file: &MicroFile, folder: &Path, get: &dyn Fn(&str) -> Result<Vec<u8>, String>) -> Result<(), String> {
    let path = folder.join(file.file);
    if !path.is_file() {
        let bytes = get(&file.address())?;
        if sha1_hex(&bytes) != file.sha1 {
            return Err(crate::i18n::tf!("{} from RetroBIOS isn't the file its list says, so it wasn't kept.", file.file));
        }
        write_new(&path, &bytes)?;
    }
    for needs in file.gives {
        if !matches!(crate::micro_roms::rom(*needs), Some(Ok(_))) {
            crate::micro_roms::choose_file(*needs, &path)?;
        }
    }
    Ok(())
}

pub fn acorn_folder() -> Option<PathBuf> {
    crate::emulator_get::folder().map(|f| f.join("acorn-roms"))
}

thread_local! {
    /// Whether the person has said they understand, as a test leaves it, in place of the file.
    static TEST_AGREED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The file that says the person has said they understand, kept on its own so an older Limoniter saving its settings
/// can't drop it.
fn agreed_file() -> Option<PathBuf> {
    crate::settings::data_folder().map(|d| d.join("retrobios-understood.txt"))
}

/// Whether the person has said they understand that the files are third-party, may not be free to use, and that
/// checking they may use them is theirs to do. Asked once, the first time the box is opened.
pub fn agreed() -> bool {
    if cfg!(test) {
        return TEST_AGREED.with(|a| a.get());
    }
    agreed_file().is_some_and(|f| f.is_file())
}

/// Keeps that the person has said they understand.
pub fn agree() {
    if cfg!(test) {
        TEST_AGREED.with(|a| a.set(true));
        return;
    }
    if let Some(file) = agreed_file() {
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let seconds = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
        let _ = std::fs::write(file, format!("The person ticked I understand in Get BIOS files at {seconds} seconds after 1970 (UTC).\n"));
    }
}

#[cfg(test)]
pub(crate) fn forget_agreed_for_tests() {
    TEST_AGREED.with(|a| a.set(false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    fn sha1_of(bytes: &[u8]) -> String {
        sha1_hex(bytes)
    }

    fn scratch(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("limoniter-bios-get-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn list() -> String {
        serde_json::json!({
            "platform": "retroarch",
            "files": [
                {"dest": "MacII.ROM", "sha1": sha1_of(b"mac"), "size": 3, "repo_path": "bios/Apple/Macintosh II/MacII.ROM", "cores": null,
                 "alternatives": [{"sha1": sha1_of(b"mac"), "size": 3, "repo_path": "bios/Apple/Macintosh II/MacII.ROM", "cores": ["minivmac"]}]},
                {"dest": "MacIIx.ROM", "sha1": sha1_of(b"macx"), "size": 4, "repo_path": "bios/Apple/Macintosh II/MacIIx.ROM", "cores": ["minivmac"]},
                {"dest": "tos.img", "sha1": sha1_of(b"tos"), "size": 3, "repo_path": "bios/Atari/ST/tos.img", "cores": null,
                 "alternatives": [{"sha1": sha1_of(b"other"), "size": 5, "repo_path": "bios/Atari/ST/other.img", "cores": ["hatari2014"]},
                                  {"sha1": sha1_of(b"tos"), "size": 3, "repo_path": "bios/Atari/ST/tos.img", "cores": ["hatari"]}]},
                {"dest": "../escape.rom", "sha1": sha1_of(b"x"), "size": 1, "repo_path": "bios/x", "cores": ["hatari"]},
                {"dest": "big.bin", "sha1": sha1_of(b"big"), "size": 3, "repo_path": "bios/Big/big.bin", "cores": ["minivmac"], "storage": "release", "release_asset": "big.bin"},
                {"dest": "Machines/Shared Roms/MSX.rom", "sha1": sha1_of(b"msx"), "size": 3, "repo_path": "bios/Microsoft/MSX/MSX.rom", "cores": ["bluemsx"]},
                {"dest": "capsimg.dll", "sha1": sha1_of(b"dll"), "size": 3, "repo_path": "bios/Commodore/Amiga/capsimg.dll", "cores": ["hatari"]},
                {"dest": "tool", "sha1": sha1_of(b"tool"), "size": 4, "repo_path": "bios/x/tool", "cores": ["hatari"], "executable": true}
            ],
            "data_directories": [
                {"ref": "bluemsx", "dest": "", "url": "https://buildbot.libretro.com/assets/system/blueMSX.zip", "type": "zip",
                 "files": {"Machines/MSX/config.ini": {"sha1": "x", "size": 1}, "Databases/msxromdb.xml": {"sha1": "y", "size": 1}}}
            ]
        })
        .to_string()
    }

    #[test]
    fn a_vz_or_aquarius_set_is_kept_only_if_its_sha1_is_the_lists() {
        let folder = std::env::temp_dir().join(format!("limoniter-test-data-micro-sets-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let wrong = |_: &str| Ok(b"not the zip".to_vec());
        let problem = fetch_micro(&MICRO[0], &folder, &wrong).unwrap_err();
        assert!(problem.contains("laser310.zip"), "{problem}");
        assert!(!folder.join("laser310.zip").exists(), "nothing kept");
        assert!(MICRO.iter().all(|m| m.sha1.len() == 40 && m.address().starts_with(RAW) && m.address().contains("Laser%20310") == (m.file == "laser310.zip")));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_list_gives_each_core_the_files_it_reads_and_keeps_them_in_the_system_folder() {
        let cores = read_list(&list(), &["minivmac", "hatari", "bluemsx", "stella"]).unwrap();
        let names = |i: usize| cores[i].1.files.iter().map(|f| f.dest.as_str()).collect::<Vec<_>>();
        assert_eq!(cores[0].0, "minivmac");
        assert_eq!(names(0), ["MacII.ROM", "MacIIx.ROM", "big.bin"], "a file read through an alternative counts");
        assert_eq!(names(1), ["tos.img"], "the file outside the system folder, the library and the program are left out");
        assert_eq!(cores[1].1.files[0].repo_path, "bios/Atari/ST/tos.img", "the alternative the core reads is the one taken");
        assert_eq!(cores[0].1.files[2].release_asset.as_deref(), Some("big.bin"));
        let data = cores[2].1.data.as_ref().expect("blueMSX's folders");
        assert_eq!(data.files.len(), 2);
        assert!(cores[3].1.files.is_empty() && cores[3].1.data.is_none());
        assert!(read_list("not json", &["puae"]).is_err());
    }

    #[test]
    fn addresses_keep_the_slashes_and_make_spaces_and_hashes_safe() {
        let file = |repo: &str, asset: Option<&str>| BiosFile { dest: "x".into(), sha1: String::new(), size: 0, repo_path: repo.into(), release_asset: asset.map(str::to_string) };
        assert_eq!(address(&file("bios/Apple/Macintosh II/MacII.ROM", None)), "https://raw.githubusercontent.com/Abdess/retrobios/main/bios/Apple/Macintosh%20II/MacII.ROM");
        assert_eq!(address(&file("bios/A/7800 BIOS (U).rom", None)), "https://raw.githubusercontent.com/Abdess/retrobios/main/bios/A/7800%20BIOS%20%28U%29.rom");
        assert_eq!(address(&file("bios/x#y+z", None)), "https://raw.githubusercontent.com/Abdess/retrobios/main/bios/x%23y%2Bz");
        assert_eq!(address(&file("bios/big", Some("dsi nand.bin"))), "https://github.com/Abdess/retrobios/releases/download/large-files/dsi%20nand.bin");
    }

    #[test]
    fn only_places_inside_the_folder_are_safe() {
        assert!(safe("tos.img") && safe("Machines/Shared Roms/MSX.rom"));
        assert!(!safe("") && !safe("../x") && !safe("/etc/x") && !safe("a/../../x") && !safe("C:x") && !safe("a\\b"));
    }

    #[test]
    fn a_file_is_checked_written_where_it_goes_and_never_written_over() {
        let system = scratch("fetch");
        let asked = RefCell::new(Vec::new());
        let get = |address: &str| -> Result<Vec<u8>, String> {
            asked.borrow_mut().push(address.to_string());
            Ok(b"msx".to_vec())
        };
        let file = BiosFile { dest: "Machines/Shared Roms/MSX.rom".into(), sha1: sha1_of(b"msx"), size: 3, repo_path: "bios/Microsoft/MSX/MSX.rom".into(), release_asset: None };
        fetch_file(&file, &system, &get).unwrap();
        assert_eq!(std::fs::read(system.join("Machines/Shared Roms/MSX.rom")).unwrap(), b"msx");
        assert!(!system.join("Machines/Shared Roms/MSX.rom.part").exists());
        assert_eq!(asked.borrow().len(), 1);
        // Already there: nothing is downloaded and the file is left alone, even one named in other capitals.
        fetch_file(&file, &system, &get).unwrap();
        std::fs::write(system.join("macii.rom"), b"mine").unwrap();
        let mac = BiosFile { dest: "MacII.ROM".into(), sha1: sha1_of(b"mac"), size: 3, repo_path: "bios/m".into(), release_asset: None };
        fetch_file(&mac, &system, &get).unwrap();
        assert_eq!(asked.borrow().len(), 1);
        assert_eq!(std::fs::read(system.join("macii.rom")).unwrap(), b"mine");
        assert!(here(&system, "MacII.ROM"));
        // The wrong bytes are refused and nothing is written.
        let tos = BiosFile { dest: "tos.img".into(), sha1: sha1_of(b"tos"), size: 3, repo_path: "bios/t".into(), release_asset: None };
        assert!(fetch_file(&tos, &system, &get).unwrap_err().contains("SHA-1"));
        let short = BiosFile { size: 4, ..tos.clone() };
        assert!(fetch_file(&short, &system, &get).unwrap_err().contains("3 bytes"));
        assert!(!system.join("tos.img").exists() && !system.join("tos.img.part").exists());
        // A place outside the folder is refused before anything is downloaded.
        let out = BiosFile { dest: "../out.rom".into(), ..tos };
        assert!(fetch_file(&out, &system, &get).is_err());
        assert_eq!(asked.borrow().len(), 3);
        let _ = std::fs::remove_dir_all(&system);
    }

    #[test]
    fn a_data_folder_writes_only_the_listed_files_that_are_missing() {
        let system = scratch("data");
        let mut zip = crate::zip_pack::Zip::new();
        zip.add("Machines/MSX/config.ini", b"new", true);
        zip.add("Databases/msxromdb.xml", b"db", true);
        zip.add("Other/unlisted.txt", b"no", true);
        let bytes = zip.finish();
        std::fs::create_dir_all(system.join("Machines/MSX")).unwrap();
        std::fs::write(system.join("Machines/MSX/config.ini"), b"mine").unwrap();
        let data = DataFolder { url: "https://example.invalid/blueMSX.zip".into(), dest: String::new(), files: vec!["Machines/MSX/config.ini".into(), "Databases/msxromdb.xml".into()] };
        assert!(!data_here(&system, &data));
        let written = fetch_data(&data, &system, &|_| Ok(bytes.clone())).unwrap();
        assert_eq!(written, 1);
        assert_eq!(std::fs::read(system.join("Machines/MSX/config.ini")).unwrap(), b"mine", "the person's own file is kept");
        assert_eq!(std::fs::read(system.join("Databases/msxromdb.xml")).unwrap(), b"db");
        assert!(!system.join("Other").exists());
        assert!(data_here(&system, &data));
        let _ = std::fs::remove_dir_all(&system);
    }

    #[test]
    fn the_needed_files_are_the_ones_each_machine_starts_with() {
        assert!(needed("minivmac", "MacII.ROM") && !needed("minivmac", "MacIIx.ROM"));
        assert!(needed("puae", "kick34005.A500") && !needed("puae", "kick40060.CD32"));
        assert!(needed("hatari", "tos.img") && !needed("fuse", "fuse/48.rom"));
        assert!(data_needed("bluemsx") && !data_needed("puae"));
        // Each core named has a row in Limoniter's table of cores.
        for (core, _) in NEEDED {
            assert!(crate::retro::CORES.iter().any(|c| c.core == *core), "{core} isn't one of Limoniter's cores");
        }
    }

    #[test]
    fn the_amiga_keeps_several_kickstarts_and_is_told_which_to_start_with() {
        let all = variants("puae");
        assert!(variants("hatari").is_empty());
        let a1200 = all.iter().position(|v| v.dest == Some("kick40068.A1200")).unwrap();
        let three_oh = all.iter().position(|v| v.dest == Some("kick39106.A1200")).unwrap();
        let aros = all.iter().position(|v| v.dest.is_none()).unwrap();
        let mut prefs = crate::retro::Prefs::default();
        assert_eq!(variant_chosen("puae", &prefs), None);
        choose_variant("puae", &all[a1200], &mut prefs);
        assert_eq!(variant_chosen("puae", &prefs), Some(a1200));
        // Kickstart 3.0 shares the A1200 model with 3.1, so the Kickstart option names its file and tells them apart.
        choose_variant("puae", &all[three_oh], &mut prefs);
        assert_eq!(variant_chosen("puae", &prefs), Some(three_oh));
        assert!(prefs.options_for("puae").contains(&("puae_kickstart".to_string(), "kick39106.A1200".to_string())));
        choose_variant("puae", &all[aros], &mut prefs);
        assert_eq!(variant_chosen("puae", &prefs), Some(aros));
        assert!(crate::amiga_setup::aros_chosen(&prefs));
        // Each Kickstart file a variant names is one RetroBIOS's list gives PUAE, under the same name.
        for v in &all {
            if let Some(dest) = v.dest {
                assert!(dest.starts_with("kick"), "{dest}");
            }
        }
    }

    /// RetroBIOS's real list, and one small file from it, downloaded and checked (`cargo test -- --ignored`, online).
    #[test]
    #[ignore]
    fn the_real_list_reads_and_a_file_from_it_comes_down_checked() {
        let text = load_list(true, &crate::emulator_get::get).unwrap();
        let cores = read_list(&text, &["atari800", "minivmac", "puae"]).unwrap();
        assert!(cores.iter().all(|(_, files)| !files.files.is_empty()));
        let basic = cores[0].1.files.iter().find(|f| f.dest == "ATARIBAS.ROM").unwrap();
        let system = scratch("live");
        fetch_file(basic, &system, &crate::emulator_get::get).unwrap();
        assert_eq!(std::fs::metadata(system.join("ATARIBAS.ROM")).unwrap().len(), basic.size);
        let _ = std::fs::remove_dir_all(&system);
    }

    #[test]
    fn understanding_is_asked_until_it_is_given() {
        forget_agreed_for_tests();
        assert!(!agreed());
        agree();
        assert!(agreed());
        forget_agreed_for_tests();
    }

    #[test]
    fn the_acorn_files_give_the_parts_their_machines_need() {
        for file in ACORN {
            assert!(file.address().starts_with(RAW) && !file.address().contains(' '));
            for (part, member) in file.gives {
                assert!(file.sets.iter().any(|set| set.parts().contains(part)), "{} gives a part none of its machines has", file.file);
                assert_eq!(member.is_some(), file.file.ends_with(".zip"));
            }
        }
        for set in [Set::Bbc, Set::Master, Set::Electron, Set::Atom] {
            assert!(ACORN.iter().any(|f| f.sets.contains(&set)), "nothing for {}", set.machine());
        }
        // A file whose ROM isn't one Limoniter knows is refused, and nothing is written or chosen.
        let folder = scratch("acorn");
        let wrong = fetch_acorn(&ACORN[0], &folder, &|_| Ok(vec![0u8; 16384]));
        assert!(wrong.is_err());
        assert!(!folder.join("os12.rom").exists());
        let _ = std::fs::remove_dir_all(&folder);
    }
}
