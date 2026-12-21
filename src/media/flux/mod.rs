//! Flux images of floppy disks: what a Greaseweazle, SuperCard Pro or KryoFlux board saw the disk's magnetic field
//! do, rather than the sectors a disk controller would have read. They keep everything, copy protection and
//! unreadable sectors too, which makes them the archivist's format; to see what's on the disk, the flux has to be
//! turned back into bit cells (pll.rs), the cells into sectors in whatever encoding the disk was written in
//! (mfm.rs for IBM FM and MFM and the Amiga's MFM, gcr.rs for Commodore's and Apple's GCR), and the sectors into a
//! plain image of the disk, which then opens as the file system it holds, as an ImageDisk or Teledisk image does.
//!
//! Most images hold several revolutions of each track, so a sector that doesn't read cleanly on one may on another:
//! the first good copy of each is kept, and those that never read cleanly are listed and left as zeros. The plain
//! image is offered as a file too, so it can be saved for an emulator or another tool.
//!
//! The containers: SuperCard Pro (`.scp`, also what the Greaseweazle writes), HxC (`.hfe`, bit cells rather than
//! flux) and KryoFlux stream files (`trackNN.S.raw`, a file a track, so a whole folder or ZIP of them is one disk).

mod gcr;
mod hfe;
mod kryoflux;
mod mfm;
mod pll;
mod recover;
mod scp;

use super::{Entry, InfoSection, Source, Volume};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

/// A track's flux: the times between changes, in nanoseconds, every revolution read one after another.
pub struct Flux {
    pub gaps: Vec<f32>,
    pub revolutions: usize,
    /// Where in `gaps` the index hole passed: each revolution runs from one to the next. Empty when the image
    /// doesn't say.
    pub index: Vec<usize>,
}

impl Flux {
    /// Each whole revolution's gaps, from index to index.
    pub fn revolutions(&self) -> Vec<&[f32]> {
        self.index.windows(2).filter(|w| w[0] < w[1] && w[1] <= self.gaps.len()).map(|w| &self.gaps[w[0]..w[1]]).collect()
    }
}

/// A sector as decoded from a track.
#[derive(Clone, Debug)]
pub struct Found {
    /// The track its own header gives (an IBM ID field's cylinder, an Amiga or 1541 track number).
    pub cylinder: u8,
    pub head: u8,
    pub id: u8,
    pub size: usize,
    /// None when its data didn't pass its check.
    pub data: Option<Vec<u8>>,
}

/// The flux image formats.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Scp,
    Hfe,
    KryoFlux,
}

/// A flux image's format, from its signature: "SCP", HxC's "HXCPICFE" or "HXCHFEV3", or a KryoFlux stream's
/// out-of-band block with a `.raw` ending.
pub fn detect(head: &[u8], ending: &str) -> Option<Kind> {
    if scp::looks_like(head) {
        Some(Kind::Scp)
    } else if hfe::looks_like(head) {
        Some(Kind::Hfe)
    } else if ending == "raw" && kryoflux::looks_like(head) {
        Some(Kind::KryoFlux)
    } else {
        None
    }
}

enum Container {
    Scp(scp::Scp),
    Hfe(hfe::Hfe),
    KryoFlux(kryoflux::Files),
}

impl Container {
    fn places(&self) -> Vec<(u8, u8)> {
        match self {
            Container::Scp(scp) => scp.places(),
            Container::Hfe(hfe) => hfe.places(),
            Container::KryoFlux(files) => files.places(),
        }
    }

    /// A track's flux, and anything its reader reported going wrong.
    fn flux(&self, place: (u8, u8)) -> Result<(Flux, Option<String>), String> {
        match self {
            Container::Scp(scp) => scp.flux(place).map(|f| (f, None)),
            Container::Hfe(hfe) => hfe.flux(place).map(|f| (f, None)),
            Container::KryoFlux(files) => kryoflux::decode(&files.read(place)?),
        }
    }

    fn name(&self) -> &'static str {
        match self {
            Container::Scp(_) => "SuperCard Pro (SCP) flux",
            Container::Hfe(_) => "HxC (HFE) bit cells",
            Container::KryoFlux(kryoflux::Files::Single(..)) => "KryoFlux stream (one track)",
            Container::KryoFlux(_) => "KryoFlux stream files",
        }
    }

    fn about(&self) -> Vec<(String, String)> {
        let mut rows = vec![("Format".to_string(), self.name().to_string())];
        match self {
            Container::Scp(scp) => {
                rows.push(("Version".into(), format!("{}.{}", scp.version >> 4, scp.version & 15)));
                rows.push((crate::i18n::tr("Disk type").into(), format!("&{:02X}", scp.disk_type)));
                rows.push((crate::i18n::tr("Revolutions a track").into(), scp.revolutions().to_string()));
                rows.push((crate::i18n::tr("Timing resolution").into(), format!("{} ns", scp.tick())));
            }
            Container::Hfe(hfe) => {
                rows.push(("Version".into(), hfe.version().to_string()));
                rows.push((crate::i18n::tr("Bit rate").into(), format!("{} kbit/s", hfe.bit_rate)));
                rows.push((crate::i18n::tr("Encoding it gives").into(), format!("&{:02X}", hfe.encoding)));
                rows.push((crate::i18n::tr("Interface mode").into(), format!("&{:02X}", hfe.interface)));
            }
            Container::KryoFlux(_) => {}
        }
        rows.push((crate::i18n::tr("Tracks in the image").into(), self.places().len().to_string()));
        rows
    }
}

/// The encodings a disk can be decoded as.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Family {
    Ibm,
    Amiga,
    Commodore,
    Apple,
    /// DOS 3.2's 13 sectors a track.
    Apple13,
    /// The Macintosh's 400K and 800K disks.
    Sony,
}

/// What came of one track.
#[derive(Default)]
struct TrackRead {
    found: Vec<Found>,
    /// Nanoseconds a cell, as the loop started.
    cell: Option<f64>,
    fm: bool,
    revolutions: usize,
    trouble: Option<String>,
}

/// Decodes a track's flux in one family of encodings, the loop starting from the track's own shortest gap, times
/// `nudge` (1 for the first try).
fn decode(flux: &Flux, family: Family, pull: pll::Loop, nudge: f64) -> TrackRead {
    let mut read = TrackRead { revolutions: flux.revolutions, ..TrackRead::default() };
    let Some(peak) = pll::shortest_peak(&flux.gaps).map(|p| p * nudge) else {
        return read;
    };
    let good = |found: &[Found]| found.iter().filter(|f| f.data.is_some()).count();
    match family {
        Family::Ibm => {
            // MFM's shortest gap is two cells; FM's one. A track with no good MFM sectors may be FM, as the TRS-80's
            // first track is on an otherwise double density disk.
            let mfm = mfm::ibm_mfm(&pll::cells(&flux.gaps, peak / 2.0, pull));
            if good(&mfm) > 0 {
                (read.found, read.cell) = (mfm, Some(peak / 2.0));
                return read;
            }
            let fm = mfm::ibm_fm(&pll::cells(&flux.gaps, peak, pull));
            if good(&fm) > 0 || fm.len() > mfm.len() {
                (read.found, read.cell, read.fm) = (fm, Some(peak), true);
            } else {
                (read.found, read.cell) = (mfm, Some(peak / 2.0));
            }
        }
        Family::Amiga => (read.found, read.cell) = (mfm::amiga(&pll::cells(&flux.gaps, peak / 2.0, pull)), Some(peak / 2.0)),
        Family::Commodore => {
            (read.found, read.cell) = (gcr::commodore(&pll::cells(&flux.gaps, peak, pull)), Some(peak));
            // Noisy 1541 tracks read better with spurious short gaps merged away, as Greaseweazle also does.
            if good(&read.found) == 0 {
                let filtered = pll::low_pass(&flux.gaps, (peak * 0.77) as f32);
                let again = gcr::commodore(&pll::cells(&filtered, peak, pull));
                if good(&again) > 0 {
                    read.found = again;
                }
            }
        }
        Family::Apple => (read.found, read.cell) = (gcr::apple(&pll::cells(&flux.gaps, peak, pull)), Some(peak)),
        Family::Apple13 => (read.found, read.cell) = (gcr::apple13(&pll::cells(&flux.gaps, peak, pull)), Some(peak)),
        Family::Sony => (read.found, read.cell) = (gcr::sony(&pll::cells(&flux.gaps, peak, pull)), Some(peak)),
    }
    read
}

/// Runs `work` on each item on all the computer's cores, keeping the results in order.
pub(crate) fn in_parallel<T: Sync, R: Send + Default>(items: &[T], work: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let next = AtomicUsize::new(0);
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, 16).min(items.len().max(1));
    let mut results: Vec<R> = (0..items.len()).map(|_| R::default()).collect();
    let parts: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads)
            .map(|_| {
                scope.spawn(|| {
                    let mut done = Vec::new();
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(item) = items.get(i) else { break };
                        done.push((i, work(item)));
                    }
                    done
                })
            })
            .collect();
        handles.into_iter().filter_map(|h| h.join().ok()).collect()
    });
    for (i, result) in parts.into_iter().flatten() {
        results[i] = result;
    }
    results
}

/// A list of places, shortened past eight.
fn list(places: &[String]) -> String {
    if places.len() > 8 { format!("{} and {} more", places[..8].join("; "), places.len() - 8) } else { places.join("; ") }
}

/// A disk decoded from its flux: its file system if Limoniter knows it, and the plain image of its sectors.
pub struct FluxDisk {
    what: String,
    inner: Option<Box<dyn Volume>>,
    plain: Arc<Vec<u8>>,
    plain_name: String,
    /// For an Amiga disk with tracks that aren't AmigaDOS's: the whole disk as UAE's extended ADF.
    extended: Option<Arc<Vec<u8>>>,
    notes: Vec<String>,
    info: Vec<InfoSection>,
}

/// An entry's `extra` for the plain image of the whole disk.
pub const WHOLE_DISK: u64 = u64::MAX;
/// An entry's `extra` for an Amiga disk as an extended ADF, its own tracks kept as they are.
pub const EXTENDED_DISK: u64 = u64::MAX - 1;

/// The sectors decoded from a flux image, as the plain image of the disk (an `.adf`, `.st`, `.d64` and so on), with
/// the name it's offered under; None when nothing could be decoded.
pub fn decoded_image(volume: &dyn Volume) -> Option<(String, Vec<u8>)> {
    // An Amiga disk with tracks of its own runs as the extended ADF, which keeps them.
    let entries = volume.list(None).ok()?;
    let whole = entries.iter().find(|e| e.extra == EXTENDED_DISK).or_else(|| entries.iter().find(|e| e.extra == WHOLE_DISK))?.clone();
    let bytes = volume.read(&whole).ok()?;
    Some((whole.name, bytes))
}

/// Opens a flux image as the disk it holds.
pub fn open(source: Arc<dyn Source>, kind: Kind, name: &str) -> Result<Box<dyn Volume>, String> {
    let container = match kind {
        Kind::Scp => Container::Scp(scp::Scp::open(source)?),
        Kind::Hfe => Container::Hfe(hfe::Hfe::open(source)?),
        Kind::KryoFlux => {
            let place = kryoflux::place_of(name).map_or((0, 0), |(_, place)| place);
            Container::KryoFlux(kryoflux::Files::Single(place, source))
        }
    };
    Ok(Box::new(read_disk(container, Vec::new())))
}

/// Opens a KryoFlux stream file on disk as the whole set it belongs to, or None when it isn't one.
pub fn open_stream_folder(path: &Path) -> Option<Result<Box<dyn Volume>, String>> {
    let name = path.file_name()?.to_string_lossy().into_owned();
    kryoflux::place_of(&name)?;
    let mut head = [0u8; 4];
    std::io::Read::read_exact(&mut std::fs::File::open(path).ok()?, &mut head).ok()?;
    if !kryoflux::looks_like(&head) {
        return None;
    }
    let files = kryoflux::folder_set(path)?;
    Some(Ok(Box::new(read_disk(Container::KryoFlux(files), Vec::new())) as Box<dyn Volume>))
}

/// Opens a ZIP archive holding one disk's KryoFlux stream files as that disk, or None when it doesn't hold one.
pub fn open_zip_set(source: Arc<dyn Source>) -> Option<Result<Box<dyn Volume>, String>> {
    let files = kryoflux::zip_set(source)?;
    let note = crate::i18n::tr("The KryoFlux stream files were read from a ZIP archive.").to_string();
    Some(Ok(Box::new(read_disk(Container::KryoFlux(files), vec![note])) as Box<dyn Volume>))
}

/// A flux image's file (or one of a KryoFlux set's) as the tracks it holds.
fn container_of(path: &Path) -> Result<Container, String> {
    let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    if kryoflux::place_of(&name).is_some()
        && let Some(files) = kryoflux::folder_set(path)
    {
        return Ok(Container::KryoFlux(files));
    }
    let source: Arc<dyn Source> = Arc::new(super::FileSource::open(path)?);
    let head = source.read_vec(0, source.len().min(64) as usize)?;
    let ending = path.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default();
    match detect(&head, &ending) {
        Some(Kind::Scp) => Ok(Container::Scp(scp::Scp::open(source)?)),
        Some(Kind::Hfe) => Ok(Container::Hfe(hfe::Hfe::open(source)?)),
        Some(Kind::KryoFlux) => Ok(Container::KryoFlux(kryoflux::Files::Single(kryoflux::place_of(&name).map_or((0, 0), |(_, p)| p), source))),
        None => Err(crate::i18n::tf!("{name} isn't a flux image (SuperCard Pro, HxC or KryoFlux).")),
    }
}

/// Opens several reads of the same disk as one: each sector is taken from whichever read has it, the first read's
/// first, and sectors none has right are got back from all their readings together.
pub fn open_combined(paths: &[std::path::PathBuf]) -> Result<Box<dyn Volume>, String> {
    let containers = paths.iter().map(|p| container_of(p)).collect::<Result<Vec<_>, _>>()?;
    if containers.is_empty() {
        return Err(crate::i18n::tr("There's no read to open.").into());
    }
    let names: Vec<String> = paths.iter().filter_map(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).collect();
    let note = crate::i18n::tf!("{} reads of the disk combined: {}.", paths.len(), names.join(", "));
    Ok(Box::new(read_disks(containers, vec![note])))
}

/// The encoding, chosen on a few tracks spread over the disk by which gives the most good sector bytes.
fn family_of(container: &Container, places: &[(u8, u8)]) -> Option<Family> {
    let mut probes: Vec<(u8, u8)> = [0, 1, places.len() / 4, places.len() / 2, places.len() * 3 / 4, places.len().saturating_sub(4)].iter().filter_map(|i| places.get(*i).copied()).collect();
    probes.dedup();
    let probe_flux = in_parallel(&probes, |place| container.flux(*place).ok().map(|(flux, _)| flux));
    let families = [Family::Ibm, Family::Amiga, Family::Commodore, Family::Apple, Family::Apple13, Family::Sony];
    let scores: Vec<usize> = families
        .iter()
        .map(|family| {
            let reads = in_parallel(&probe_flux, |flux| flux.as_ref().map(|f| decode(f, *family, pll::QUICK, 1.0).found.iter().filter(|s| s.data.is_some()).map(|s| s.size).sum::<usize>()).unwrap_or(0));
            reads.iter().sum()
        })
        .collect();
    drop(probe_flux);
    (0..families.len()).max_by_key(|&i| (scores[i], std::cmp::Reverse(i))).filter(|&i| scores[i] > 0).map(|i| families[i])
}

/// The encoding and the sectors of a SuperCard Pro image of only some of a disk's tracks, with where each was read.
pub fn glance(path: &Path) -> Result<(Option<Family>, Vec<((u8, u8), Found)>), String> {
    let container = Container::Scp(scp::Scp::open(Arc::new(super::FileSource::open(path)?))?);
    let places = container.places();
    let Some(family) = family_of(&container, &places) else { return Ok((None, Vec::new())) };
    let reads = in_parallel(&places, |place| {
        let Ok((flux, _)) = container.flux(*place) else { return Vec::new() };
        let mut found = decode(&flux, family, pll::QUICK, 1.0).found;
        found.extend(decode(&flux, family, pll::STEADY, 1.0).found);
        found
    });
    Ok((Some(family), places.iter().zip(reads).flat_map(|(place, found)| found.into_iter().map(move |f| (*place, f))).collect()))
}

/// Reads every track, works out the encoding, lays out the sectors and opens the disk inside.
fn read_disk(container: Container, notes: Vec<String>) -> FluxDisk {
    read_disks(vec![container], notes)
}

/// A sector's place as its header gives it.
type Key = (u8, u8, u8);

/// The good sectors in what was found.
fn good_keys(found: &[Found]) -> std::collections::BTreeSet<Key> {
    found.iter().filter(|f| f.data.is_some()).map(|f| (f.cylinder, f.head, f.id)).collect()
}

/// A track decoded from each read of it, the first read's sectors first.
fn decode_reads(containers: &[Container], place: (u8, u8), family: Family, pull: pll::Loop, nudge: f64) -> (TrackRead, Vec<std::collections::BTreeSet<Key>>) {
    let mut merged = TrackRead::default();
    let mut by_read = Vec::new();
    for (n, container) in containers.iter().enumerate() {
        match container.flux(place) {
            Ok((flux, trouble)) => {
                let read = decode(&flux, family, pull, nudge);
                by_read.push(good_keys(&read.found));
                if n == 0 {
                    merged.trouble = trouble;
                    merged.revolutions = read.revolutions;
                    merged.fm = read.fm;
                }
                merged.cell = merged.cell.or(read.cell);
                merged.found.extend(read.found);
            }
            Err(problem) => {
                by_read.push(Default::default());
                if n == 0 {
                    merged.trouble = Some(problem);
                }
            }
        }
    }
    (merged, by_read)
}

/// The name of the read a sector came from, for a disk made from several.
fn read_name(n: usize) -> String {
    match n {
        1 => crate::i18n::tr("from the second read").to_string(),
        2 => crate::i18n::tr("from the third read").to_string(),
        n => crate::i18n::tf!("from read {}", n + 1),
    }
}

/// Reads every track of one or more reads of the same disk, works out the encoding, takes each sector from whichever
/// read has it (or gets it back from them all, see recover.rs), lays out the sectors and opens the disk inside.
fn read_disks(containers: Vec<Container>, mut notes: Vec<String>) -> FluxDisk {
    let container = &containers[0];
    let mut places = container.places();
    for other in &containers[1..] {
        for place in other.places() {
            if !places.contains(&place) {
                places.push(place);
            }
        }
    }
    let mut info = vec![InfoSection { title: crate::i18n::tr("Flux image").into(), rows: container.about() }];
    if containers.len() > 1 {
        info[0].rows.push((crate::i18n::tr("Reads combined").into(), containers.len().to_string()));
    }
    let best = family_of(container, &container.places());
    let Some(family) = best else {
        notes.push(crate::i18n::tr("No sectors in an encoding Limoniter knows (IBM FM or MFM, Amiga MFM, Commodore GCR, Apple II 6-and-2 or 5-and-3 GCR, Macintosh GCR) could be decoded from the flux.").into());
        return FluxDisk { what: container.name().to_string(), inner: None, plain: Arc::new(Vec::new()), plain_name: String::new(), extended: None, notes, info };
    };
    // Every track, with the quick loop; then any track with a bad sector, or fewer good ones than most tracks have,
    // again with the steady loop, keeping whatever it adds.
    let first: Vec<(TrackRead, Vec<std::collections::BTreeSet<Key>>)> = in_parallel(&places, |place| decode_reads(&containers, *place, family, pll::QUICK, 1.0));
    let (mut reads, mut by_read): (Vec<TrackRead>, Vec<Vec<std::collections::BTreeSet<Key>>>) = first.into_iter().unzip();
    // Sectors are counted once each, however many revolutions read them.
    let good = |read: &TrackRead| good_keys(&read.found).len();
    let unread = |read: &TrackRead| read.found.iter().any(|f| f.data.is_none() && !read.found.iter().any(|g| g.data.is_some() && (g.cylinder, g.head, g.id) == (f.cylinder, f.head, f.id)));
    let mut counts: BTreeMap<usize, usize> = BTreeMap::new();
    for read in &reads {
        *counts.entry(good(read)).or_default() += 1;
    }
    let usual = counts.iter().filter(|(n, _)| **n > 0).max_by_key(|(_, times)| **times).map_or(0, |(n, _)| *n);
    // Tracks short of sectors are tried again: with the steady loop, then with the clock started a little slow
    // and a little fast, in case the shortest gap misled it.
    for (pull, nudge) in [(pll::STEADY, 1.0), (pll::QUICK, 0.96), (pll::QUICK, 1.04), (pll::STEADY, 0.96), (pll::STEADY, 1.04)] {
        let again: Vec<usize> = (0..reads.len()).filter(|&i| reads[i].cell.is_some() && (good(&reads[i]) < usual || unread(&reads[i]))).collect();
        let more = in_parallel(&again, |&i| decode_reads(&containers, places[i], family, pull, nudge));
        for (&i, (extra, extra_by)) in again.iter().zip(more) {
            reads[i].found.extend(extra.found);
            for (set, more) in by_read[i].iter_mut().zip(extra_by) {
                set.extend(more);
            }
        }
    }
    // Sectors no reading has right are got back, where they can be, from all the readings together.
    let mut got_back: Vec<String> = Vec::new();
    if matches!(family, Family::Amiga | Family::Ibm) {
        let stuck: Vec<usize> = (0..reads.len()).filter(|&i| !reads[i].fm && reads[i].cell.is_some() && unread(&reads[i])).collect();
        let found = in_parallel(&stuck, |&i| {
            let cell = reads[i].cell.unwrap_or(2000.0);
            let copies: Vec<mfm::Copy> = containers
                .iter()
                .filter_map(|c| c.flux(places[i]).ok())
                .flat_map(|(flux, _)| {
                    let cells = pll::cells(&flux.gaps, cell, pll::QUICK);
                    if family == Family::Amiga { mfm::amiga_copies(&cells) } else { mfm::ibm_mfm_copies(&cells) }
                })
                .collect();
            recover::get_back(&copies, &good_keys(&reads[i].found))
        });
        for (&i, got) in stuck.iter().zip(found) {
            for sector in got {
                got_back.push(crate::i18n::tf!("track {} side {} sector {} {}", sector.cylinder, sector.head, sector.id, sector.how));
                reads[i].found.push(Found { cylinder: sector.cylinder, head: sector.head, id: sector.id, size: sector.size, data: Some(sector.data) });
            }
        }
    }
    // With several reads, the sectors the first didn't have, and which read they came from.
    if containers.len() > 1 {
        for sets in &by_read {
            let mut before = sets[0].clone();
            for (n, set) in sets.iter().enumerate().skip(1) {
                for key in set.difference(&before) {
                    got_back.push(crate::i18n::tf!("track {} side {} sector {} {}", key.0, key.1, key.2, read_name(n)));
                }
                before.extend(set.iter().copied());
            }
        }
    }
    if !got_back.is_empty() {
        notes.push(crate::i18n::tf!("Sectors got back: {}.", list(&got_back)));
    }
    for (place, read) in places.iter().zip(&reads) {
        if let Some(trouble) = &read.trouble {
            notes.push(crate::i18n::tf!("Track {} side {}: {trouble}.", place.0, place.1));
        }
    }
    let mut cells: Vec<f64> = reads.iter().filter(|r| good(r) > 0).filter_map(|r| r.cell).collect();
    cells.sort_by(f64::total_cmp);
    let revolutions = reads.iter().map(|r| r.revolutions).max().unwrap_or(0);
    let fm_tracks = reads.iter().filter(|r| r.fm && good(r) > 0).count();
    let mfm_tracks = reads.iter().filter(|r| !r.fm && good(r) > 0).count();
    let encoding = match family {
        Family::Ibm if fm_tracks > 0 && mfm_tracks > 0 => "IBM MFM, with FM tracks",
        Family::Ibm if fm_tracks > 0 => "IBM FM",
        Family::Ibm => "IBM MFM",
        Family::Amiga => "Amiga MFM",
        Family::Commodore => "Commodore 1541 GCR",
        Family::Apple => "Apple II 6-and-2 GCR",
        Family::Apple13 => "Apple II 5-and-3 GCR (DOS 3.2)",
        Family::Sony => "Macintosh 3.5-inch GCR",
    };
    let track_cells: Vec<Option<f64>> = reads.iter().map(|r| r.cell).collect();
    let found: Vec<((u8, u8), Found)> = places.iter().zip(reads).flat_map(|(place, read)| read.found.into_iter().map(move |f| (*place, f))).collect();
    let mut laid = match family {
        Family::Ibm => lay_out_ibm(&found),
        Family::Amiga => lay_out_amiga(&found),
        Family::Commodore => lay_out_commodore(&found),
        Family::Apple => lay_out_apple(&found),
        Family::Apple13 => lay_out_apple13(&found),
        Family::Sony => lay_out_sony(&found),
    };
    let mut rows = vec![("Encoding".to_string(), encoding.to_string())];
    if let Some(cell) = cells.get(cells.len() / 2) {
        rows.push((crate::i18n::tr("Bit cell").into(), format!("{:.2} \u{B5}s", cell / 1000.0)));
    }
    if revolutions > 0 {
        rows.push((crate::i18n::tr("Revolutions read").into(), revolutions.to_string()));
    }
    // The disk inside, from the whole layout; failing that, for an IBM disk whose sides were written differently
    // (a single-sided BBC disk whose other side still holds an old PC format), from either side alone.
    let mut opened = laid.as_ref().ok().map(|laid| laid.open(Arc::new(laid.bytes.clone())));
    if family == Family::Ibm && matches!(opened, Some(Err(_))) {
        for head in 0..2 {
            let side: Vec<((u8, u8), Found)> = found.iter().filter(|((_, h), _)| *h == head).cloned().collect();
            if side.len() == found.len() {
                continue;
            }
            if let Ok(alone) = lay_out_ibm(&side)
                && let Ok(volume) = alone.open(Arc::new(alone.bytes.clone()))
            {
                notes.push(crate::i18n::tf!("Only side {head} holds a file system Limoniter knows, so the disk is laid out from that side alone."));
                (laid, opened) = (Ok(alone), Some(Ok(volume)));
                break;
            }
        }
    }
    match laid {
        Ok(laid) => {
            rows.push(("Layout".into(), laid.shape.clone()));
            rows.push((crate::i18n::tr("Sectors read cleanly").into(), format!("{} of {}", laid.good, laid.expected)));
            if !laid.bad.is_empty() {
                rows.push((crate::i18n::tr("Never read cleanly").into(), list(&laid.bad)));
            }
            if !got_back.is_empty() {
                rows.push((crate::i18n::tr("Got back").into(), list(&got_back)));
            }
            // An Amiga disk with tracks AmigaDOS didn't write (a game's own loader, copy protection) is offered as an
            // extended ADF too, which keeps those tracks as they are.
            let median = cells.get(cells.len() / 2).copied().unwrap_or(2000.0);
            let extended = (family == Family::Amiga && laid.ending == "adf" && laid.bytes.len() == 901_120).then(|| amiga_extended(container, &places, &track_cells, &found, &laid.bytes, median)).flatten();
            if let Some(extended) = &extended {
                rows.push((crate::i18n::tr("Tracks of its own").into(), list(&extended.raw)));
                notes.push(crate::i18n::tf!("{} track(s) aren't ordinary AmigaDOS tracks (a game's own loader or copy protection): {}. They're kept as they are in the extended ADF, which is what F9 runs.", extended.raw.len(), list(&extended.raw)));
                if !extended.weak.is_empty() {
                    notes.push(crate::i18n::tf!("Some of those tracks read differently each time round ({}): weak bits, a copy protection that an extended ADF can't hold. This game needs the .scp itself, in an emulator that takes flux.", list(&extended.weak)));
                }
            }
            info.push(InfoSection { title: "Decoded".into(), rows });
            notes.extend(laid.notes.iter().cloned());
            let inner = match opened.unwrap_or_else(|| Err(String::new())) {
                Ok(volume) => Some(super::damage::wrap(volume, laid.gaps.clone())),
                Err(problem) => {
                    notes.push(crate::i18n::tf!("{problem} The decoded sectors are offered as a plain image to look at in hex or save."));
                    None
                }
            };
            FluxDisk { what: format!("{} \u{B7} {encoding} \u{B7} {}", container.name(), laid.shape), inner, plain: Arc::new(laid.bytes), plain_name: crate::i18n::tf!("Decoded disk.{}", laid.ending), extended: extended.map(|e| Arc::new(e.bytes)), notes, info }
        }
        Err(problem) => {
            info.push(InfoSection { title: "Decoded".into(), rows });
            notes.push(problem);
            FluxDisk { what: format!("{} \u{B7} {encoding}", container.name()), inner: None, plain: Arc::new(Vec::new()), plain_name: String::new(), extended: None, notes, info }
        }
    }
}

/// An Amiga disk as UAE's extended ADF, when some of its tracks aren't AmigaDOS's.
struct Extended {
    bytes: Vec<u8>,
    /// The tracks kept as raw MFM, by place.
    raw: Vec<String>,
    /// Those whose revolutions differ where they shouldn't.
    weak: Vec<String>,
}

/// How many cells in a revolution break MFM's rules (two 1s together, or more than three 0s): fewest is the clearest.
fn mfm_faults(cells: &[u8]) -> usize {
    let mut faults = 0;
    let mut zeros = 0;
    for pair in cells.windows(2) {
        if pair[0] == 1 && pair[1] == 1 {
            faults += 1;
        }
        zeros = if pair[1] == 0 { zeros + 1 } else { 0 };
        if zeros == 4 {
            faults += 1;
        }
    }
    faults
}

/// Whether two revolutions of a track differ where they shouldn't: most of the first is found again in the second,
/// but some stretches can't be found at all, as weak bits read at random give.
fn weak_bits(first: &[u8], second: &[u8]) -> bool {
    const BLOCK: usize = 2048;
    const KEY: usize = 64;
    let (mut matched, mut lost) = (0, 0);
    // The first and last blocks are left out: where a revolution starts depends on the index hole's timing.
    for block in (BLOCK..first.len().saturating_sub(2 * BLOCK)).step_by(BLOCK) {
        let found = (0..4).any(|part| {
            let at = block + part * (BLOCK / 4);
            let key = &first[at..at + KEY];
            let from = at.saturating_sub(4096);
            let to = (at + 4096).min(second.len().saturating_sub(KEY));
            (from..to).any(|j| &second[j..j + KEY] == key)
        });
        if found { matched += 1 } else { lost += 1 }
    }
    lost > 0 && matched * 10 >= (matched + lost) * 6
}

/// The extended ADF of an Amiga disk, if any of its tracks (as read) isn't an ordinary AmigaDOS track: a track with
/// no AmigaDOS sectors of its own, or written with a shorter bit cell to fit more on (a long track). Those are kept as
/// the raw MFM of their clearest revolution, from the index hole round; the rest as their sectors.
fn amiga_extended(container: &Container, places: &[(u8, u8)], cells: &[Option<f64>], found: &[((u8, u8), Found)], adf: &[u8], median: f64) -> Option<Extended> {
    let mut odd: Vec<(usize, (u8, u8), f64)> = Vec::new();
    for (i, place) in places.iter().enumerate() {
        let track = usize::from(place.0) * 2 + usize::from(place.1);
        if track >= 160 || i >= cells.len() {
            continue;
        }
        let own = found.iter().any(|(p, f)| p == place && usize::from(f.cylinder) * 2 + usize::from(f.head) == track && f.id < 11);
        let long = cells[i].is_some_and(|cell| cell < median * 0.96);
        if !own || long {
            odd.push((track, *place, if long { cells[i].unwrap_or(median) } else { median }));
        }
    }
    if odd.is_empty() {
        return None;
    }
    let raw_tracks = in_parallel(&odd, |(_, place, cell)| {
        let Ok((flux, _)) = container.flux(*place) else { return None };
        let mut revolutions: Vec<Vec<u8>> = flux.revolutions().iter().map(|rev| pll::cells(rev, *cell, pll::QUICK)).collect();
        if revolutions.is_empty() {
            revolutions.push(pll::cells(&flux.gaps, *cell, pll::QUICK));
        }
        revolutions.retain(|r| r.len() >= 1024);
        let weak = revolutions.len() >= 2 && weak_bits(&revolutions[0], &revolutions[1]);
        let best = revolutions.into_iter().min_by_key(|r| mfm_faults(r) * 1000 / r.len().max(1))?;
        Some((best, weak))
    });
    let mut tracks: Vec<Option<Vec<u8>>> = vec![None; 160];
    let (mut raw, mut weak) = (Vec::new(), Vec::new());
    for ((track, place, _), cells) in odd.iter().zip(raw_tracks) {
        let Some((cells, wobbly)) = cells else { continue };
        let name = crate::i18n::tf!("track {} side {}", place.0, place.1);
        if wobbly {
            weak.push(name.clone());
        }
        raw.push(name);
        tracks[*track] = Some(cells);
    }
    if raw.is_empty() {
        return None;
    }
    Some(Extended { bytes: extended_adf(adf, &tracks), raw, weak })
}

/// UAE's extended ADF, as PUAE's disk.c reads it: "UAE-1ADF", two bytes kept, the number of tracks (two bytes), then
/// for each track two bytes kept, the revolutions less one, its type (0 an AmigaDOS track of 11 sectors, 1 raw MFM),
/// its length in the file and its length in bits (four bytes each); then each track's bytes. Raw tracks are their
/// cells packed eight to a byte, first cell highest, to an even length.
fn extended_adf(adf: &[u8], raw: &[Option<Vec<u8>>]) -> Vec<u8> {
    let mut out = b"UAE-1ADF".to_vec();
    out.extend([0, 0]);
    out.extend((raw.len() as u16).to_be_bytes());
    let mut bodies: Vec<Vec<u8>> = Vec::new();
    for (track, cells) in raw.iter().enumerate() {
        let (kind, body, bits) = match cells {
            Some(cells) => {
                let mut bytes: Vec<u8> = cells.chunks(8).map(|c| c.iter().enumerate().fold(0u8, |b, (i, cell)| b | ((cell & 1) << (7 - i)))).collect();
                if bytes.len() % 2 == 1 {
                    bytes.push(0);
                }
                (1u8, bytes, cells.len())
            }
            None => {
                let sectors = adf.get(track * 5632..track * 5632 + 5632).map_or_else(|| vec![0; 5632], <[u8]>::to_vec);
                (0u8, sectors, 5632 * 8)
            }
        };
        out.extend([0, 0, 0, kind]);
        out.extend((body.len() as u32).to_be_bytes());
        out.extend((bits as u32).to_be_bytes());
        bodies.push(body);
    }
    for body in bodies {
        out.extend(body);
    }
    out
}

/// An extended ADF as a plain one: its AmigaDOS tracks as they are, and any AmigaDOS sectors on its raw tracks
/// decoded into their places, so its files can be listed. A raw track with none is left as zeros.
pub fn extended_to_adf(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let bad = || crate::i18n::tr("This extended ADF is cut short or damaged.").to_string();
    if !bytes.starts_with(b"UAE-1ADF") {
        return Err(crate::i18n::tr("This isn't an extended ADF.").into());
    }
    let count = usize::from(u16::from_be_bytes([*bytes.get(10).ok_or_else(bad)?, *bytes.get(11).ok_or_else(bad)?]));
    let mut at = 12 + count * 12;
    let mut adf = vec![0u8; 160 * 5632];
    for track in 0..count {
        let head = bytes.get(12 + track * 12..24 + track * 12).ok_or_else(bad)?;
        let length = u32::from_be_bytes([head[4], head[5], head[6], head[7]]) as usize;
        let bits = u32::from_be_bytes([head[8], head[9], head[10], head[11]]) as usize;
        let body = bytes.get(at..at + length).ok_or_else(bad)?;
        at += length;
        if track >= 160 {
            continue;
        }
        if head[3] == 0 {
            let take = length.min(5632);
            adf[track * 5632..track * 5632 + take].copy_from_slice(&body[..take]);
            continue;
        }
        // The track's cells, twice round, so a sector across where it was cut still reads.
        let cells: Vec<u8> = (0..bits.min(length * 8)).map(|i| (body[i / 8] >> (7 - i % 8)) & 1).collect();
        for sector in mfm::amiga(&[cells.clone(), cells].concat()) {
            if usize::from(sector.cylinder) * 2 + usize::from(sector.head) == track
                && sector.id < 11
                && let Some(data) = sector.data
            {
                let slot = track * 5632 + usize::from(sector.id) * 512;
                adf[slot..slot + 512].copy_from_slice(&data);
            }
        }
    }
    Ok(adf)
}

/// A decoded disk laid out as a plain image.
struct Laid {
    bytes: Vec<u8>,
    shape: String,
    notes: Vec<String>,
    good: usize,
    expected: usize,
    /// Where the sectors that never read cleanly are, for File properties.
    bad: Vec<String>,
    ending: &'static str,
    /// The tracks' shape, for the IBM disks whose file system needs telling it.
    tracks: Option<super::cpm::Shape>,
    /// The sectors that never read cleanly, where they are in `bytes`, to say which files they damage.
    gaps: Vec<super::damage::Gap>,
}

impl Laid {
    fn open(&self, disk: Arc<dyn Source>) -> Result<Box<dyn Volume>, String> {
        match (self.ending, self.tracks) {
            ("img", Some(tracks)) => super::sectors::open_inner(disk, tracks),
            ("adf", _) => Ok(Box::new(super::amiga::open_adf(disk)?)),
            ("d64", _) => Ok(Box::new(super::cbm::Disk::open(disk, super::cbm::Kind::D64)?)),
            ("d71", _) => Ok(Box::new(super::cbm::Disk::open(disk, super::cbm::Kind::D71)?)),
            (ending, _) => super::open(disk, &format!("disk.{ending}")),
        }
    }
}

/// The note for sectors that never read cleanly, listed by place.
fn missing_note(missing: &[String]) -> Option<String> {
    (!missing.is_empty()).then(|| crate::i18n::tf!("Sectors that never decoded cleanly from the flux are zeros here: {}.", list(missing)))
}

/// IBM sectors, by the track their ID fields give when the disk's IDs agree with where they were read (or with half
/// of it, for a 40-track disk read in an 80-track drive), else by where they were read; then laid out as an ImageDisk
/// image's are.
fn lay_out_ibm(found: &[((u8, u8), Found)]) -> Result<Laid, String> {
    let good: Vec<&((u8, u8), Found)> = found.iter().filter(|(_, f)| f.data.is_some()).collect();
    let agreeing = good.iter().filter(|((cylinder, _), f)| f.cylinder == *cylinder || f.cylinder == cylinder / 2).count();
    let by_id = agreeing * 10 >= good.len() * 8;
    let mut tracks: BTreeMap<(u8, u8), BTreeMap<(u8, usize), Option<Vec<u8>>>> = BTreeMap::new();
    for ((cylinder, head), sector) in found {
        let key = (if by_id { sector.cylinder } else { *cylinder }, *head);
        let slot = tracks.entry(key).or_default().entry((sector.id, sector.size)).or_default();
        if slot.is_none() {
            slot.clone_from(&sector.data);
        }
    }
    // A sector number and size whose data never read anywhere on the disk is taken for a copy protection's
    // decoy, not part of the disk, so it doesn't change the layout.
    let readable: std::collections::BTreeSet<(u8, usize)> = good.iter().map(|(_, f)| (f.id, f.size)).collect();
    let mut decoys = 0;
    for sectors in tracks.values_mut() {
        let before = sectors.len();
        sectors.retain(|key, data| data.is_some() || readable.contains(key));
        decoys += before - sectors.len();
    }
    tracks.retain(|_, sectors| !sectors.is_empty());
    let bad: Vec<String> = tracks.iter().flat_map(|((c, h), sectors)| sectors.iter().filter(|(_, d)| d.is_none()).map(move |((id, _), _)| crate::i18n::tf!("track {c} side {h} sector {id}"))).collect();
    let sectors: super::sectors::Tracks = tracks
        .into_iter()
        .map(|(key, sectors)| (key, sectors.into_iter().map(|((id, size), data)| super::sectors::Sector { id, size, data, error: false }).collect()))
        .collect();
    let laid = super::sectors::lay_out(&sectors)?;
    let expected = laid.bytes.len() / laid.tracks.sector_size.max(1) as usize;
    let mut notes: Vec<String> = laid.notes.iter().map(|n| n.replace("Sectors that couldn't be read when the image was made", "Sectors that never decoded cleanly from the flux")).collect();
    if decoys > 0 {
        notes.push(crate::i18n::tf!("{decoys} sector ID(s) whose data never read on any track, as copy protection writes, aren't part of the disk here."));
    }
    let good = expected.saturating_sub(count_missing(&sectors, &laid.tracks));
    Ok(Laid { shape: laid.shape, notes, good, expected, bad, ending: "img", tracks: Some(laid.tracks), bytes: laid.bytes, gaps: laid.gaps })
}

/// How many of the laid-out sectors had no good copy: the slots of the usual geometry with no data. The first
/// sector number is found as the layout finds it, from the run of numbers most tracks have.
fn count_missing(tracks: &super::sectors::Tracks, shape: &super::cpm::Shape) -> usize {
    let size = shape.sector_size as usize;
    let mut runs: BTreeMap<(u8, usize), usize> = BTreeMap::new();
    for sectors in tracks.values() {
        let mut ids: Vec<u8> = sectors.iter().filter(|s| s.size == size).map(|s| s.id).collect();
        ids.sort_unstable();
        ids.dedup();
        if let Some(&first) = ids.first() {
            let length = ids.iter().enumerate().take_while(|(i, id)| usize::from(**id) == usize::from(first) + i).count();
            *runs.entry((first, length)).or_default() += 1;
        }
    }
    let first = runs.iter().filter(|((_, length), _)| *length as u64 == shape.per_track).max_by_key(|(_, count)| **count).map_or(0, |((first, _), _)| *first);
    let heads: std::collections::BTreeSet<u8> = tracks.keys().map(|(_, h)| *h).collect();
    let cylinders = tracks.iter().filter(|(_, s)| !s.is_empty()).map(|((c, _), _)| *c).max().map_or(0, |c| usize::from(c) + 1);
    let mut missing = 0;
    for cylinder in 0..cylinders {
        for head in &heads {
            let sectors = tracks.get(&(cylinder as u8, *head)).map(Vec::as_slice).unwrap_or_default();
            for n in 0..shape.per_track as usize {
                let id = usize::from(first) + n;
                if !sectors.iter().any(|s| usize::from(s.id) == id && s.size == size && s.data.is_some()) {
                    missing += 1;
                }
            }
        }
    }
    missing
}

/// Amiga sectors into an ADF: 80 cylinders of two sides, 11 sectors a track (22 for a high density disk).
fn lay_out_amiga(found: &[((u8, u8), Found)]) -> Result<Laid, String> {
    let per_track = if found.iter().any(|(_, f)| f.data.is_some() && f.id >= 11) { 22 } else { 11 };
    let mut bytes = vec![0u8; 160 * per_track * 512];
    let mut have = vec![false; 160 * per_track];
    let mut seen_bad = std::collections::BTreeSet::new();
    let mut beyond = 0;
    for (_, sector) in found {
        let track = usize::from(sector.cylinder) * 2 + usize::from(sector.head);
        if usize::from(sector.id) >= per_track {
            continue;
        }
        if track >= 160 {
            beyond += usize::from(sector.data.is_some());
            continue;
        }
        let slot = track * per_track + usize::from(sector.id);
        match &sector.data {
            Some(data) if !have[slot] => {
                bytes[slot * 512..slot * 512 + 512].copy_from_slice(data);
                have[slot] = true;
            }
            None => {
                seen_bad.insert(slot);
            }
            _ => {}
        }
    }
    let place = |slot: usize| crate::i18n::tf!("track {} side {} sector {}", slot / per_track / 2, slot / per_track % 2, slot % per_track);
    let missing: Vec<String> = (0..have.len()).filter(|s| !have[*s]).map(place).collect();
    let gaps = (0..have.len()).filter(|s| !have[*s]).map(|s| super::damage::Gap { place: place(s), at: s as u64 * 512, len: 512 }).collect();
    let bad = seen_bad.into_iter().filter(|s| !have[*s]).map(place).collect();
    let mut notes: Vec<String> = missing_note(&missing).into_iter().collect();
    if beyond > 0 {
        notes.push(crate::i18n::tf!("{beyond} sector(s) on tracks past the 80th aren't part of an ADF and are left out."));
    }
    let good = have.iter().filter(|h| **h).count();
    let shape = crate::i18n::tf!("80 tracks, 2 sides, {per_track} \u{D7} 512-byte sectors");
    Ok(Laid { bytes, shape, notes, good, expected: have.len(), bad, ending: "adf", tracks: None, gaps })
}

/// The sectors on a 1541 track.
fn sectors_1541(track: u8) -> usize {
    match track {
        1..=17 => 21,
        18..=24 => 19,
        25..=30 => 18,
        _ => 17,
    }
}

/// Commodore sectors into a D64: 35 tracks, or 40 when the extra five were used, by the zone's sector count. A
/// 1571's double-sided disk, whose second side's headers number its tracks 36 to 70, goes into a D71: the first
/// side's 35 tracks, then the second's.
fn lay_out_commodore(found: &[((u8, u8), Found)]) -> Result<Laid, String> {
    let double = found.iter().any(|((_, head), f)| *head == 1 && f.data.is_some() && (36..=70).contains(&f.cylinder));
    let tracks: u8 = if double {
        70
    } else if found.iter().any(|(_, f)| f.data.is_some() && (36..=40).contains(&f.cylinder)) {
        40
    } else {
        35
    };
    // Each track's sectors are as many as its zone's, the second side's as the first's.
    let per_track = |track: u8| sectors_1541(if double && track > 35 { track - 35 } else { track });
    let start = |track: u8| (1..track).map(per_track).sum::<usize>();
    let total = start(tracks + 1);
    let mut bytes = vec![0u8; total * 256];
    let mut have = vec![false; total];
    let mut seen_bad = std::collections::BTreeSet::new();
    for ((_, head), sector) in found {
        // A single-sided disk's tracks are all on the first side; on a 1571's, the side must agree with the number.
        let side_fits = !double || (*head == 1) == (sector.cylinder > 35);
        if !side_fits || sector.cylinder == 0 || sector.cylinder > tracks || usize::from(sector.id) >= per_track(sector.cylinder) {
            continue;
        }
        let slot = start(sector.cylinder) + usize::from(sector.id);
        match &sector.data {
            Some(data) if !have[slot] => {
                bytes[slot * 256..slot * 256 + 256].copy_from_slice(data);
                have[slot] = true;
            }
            None => {
                seen_bad.insert(slot);
            }
            _ => {}
        }
    }
    let place = |slot: usize| {
        let track = (1..=tracks).rfind(|t| start(*t) <= slot).unwrap_or(1);
        format!("track {track} sector {}", slot - start(track))
    };
    let missing: Vec<String> = (0..total).filter(|s| !have[*s]).map(place).collect();
    let gaps = (0..total).filter(|s| !have[*s]).map(|s| super::damage::Gap { place: place(s), at: s as u64 * 256, len: 256 }).collect();
    let bad = seen_bad.into_iter().filter(|s| !have[*s]).map(place).collect();
    let good = have.iter().filter(|h| **h).count();
    let shape = if double { crate::i18n::tr("1571, 2 sides of 35 tracks, 17 to 21 \u{D7} 256-byte sectors").to_string() } else { crate::i18n::tf!("{tracks} tracks, 17 to 21 \u{D7} 256-byte sectors") };
    Ok(Laid { bytes, shape, notes: missing_note(&missing).into_iter().collect(), good, expected: total, bad, ending: if double { "d71" } else { "d64" }, tracks: None, gaps })
}

/// Apple II sectors into a DOS-ordered image of 35 tracks of 16: DOS 3.3 numbers its sectors in a different order
/// from the physical ones on the disk, which a `.do` image keeps.
fn lay_out_apple(found: &[((u8, u8), Found)]) -> Result<Laid, String> {
    const DOS_ORDER: [usize; 16] = [0, 7, 14, 6, 13, 5, 12, 4, 11, 3, 10, 2, 9, 1, 8, 15];
    let mut bytes = vec![0u8; 35 * 16 * 256];
    let mut have = vec![false; 35 * 16];
    let mut seen_bad = std::collections::BTreeSet::new();
    for (_, sector) in found {
        if sector.cylinder >= 35 || sector.id >= 16 {
            continue;
        }
        let slot = usize::from(sector.cylinder) * 16 + DOS_ORDER[usize::from(sector.id)];
        match &sector.data {
            Some(data) if !have[slot] => {
                bytes[slot * 256..slot * 256 + 256].copy_from_slice(data);
                have[slot] = true;
            }
            None => {
                seen_bad.insert(slot);
            }
            _ => {}
        }
    }
    let place = |slot: usize| format!("track {} sector {}", slot / 16, DOS_ORDER.iter().position(|l| *l == slot % 16).unwrap_or(0));
    let missing: Vec<String> = (0..have.len()).filter(|s| !have[*s]).map(place).collect();
    let bad = seen_bad.into_iter().filter(|s| !have[*s]).map(place).collect();
    let good = have.iter().filter(|h| **h).count();
    Ok(Laid { bytes, shape: crate::i18n::tr("35 tracks, 16 \u{D7} 256-byte sectors").into(), notes: missing_note(&missing).into_iter().collect(), good, expected: have.len(), bad, ending: "do", tracks: None, gaps: Vec::new() })
}

/// DOS 3.2 sectors into an image of 35 tracks of 16 sectors, as a 13-sector WOZ disk is read: each sector in its
/// own place, the last three of each track left as zeros, so DOS 3.2's catalogue is found where DOS 3.3's is.
fn lay_out_apple13(found: &[((u8, u8), Found)]) -> Result<Laid, String> {
    let mut bytes = vec![0u8; 35 * 16 * 256];
    let mut have = vec![false; 35 * 13];
    let mut seen_bad = std::collections::BTreeSet::new();
    for (_, sector) in found {
        if sector.cylinder >= 35 || sector.id >= 13 {
            continue;
        }
        let (slot, place) = (usize::from(sector.cylinder) * 16 + usize::from(sector.id), usize::from(sector.cylinder) * 13 + usize::from(sector.id));
        match &sector.data {
            Some(data) if !have[place] => {
                bytes[slot * 256..slot * 256 + 256].copy_from_slice(data);
                have[place] = true;
            }
            None => {
                seen_bad.insert(place);
            }
            _ => {}
        }
    }
    let name = |place: usize| format!("track {} sector {}", place / 13, place % 13);
    let missing: Vec<String> = (0..have.len()).filter(|p| !have[*p]).map(name).collect();
    let bad = seen_bad.into_iter().filter(|p| !have[*p]).map(name).collect();
    let good = have.iter().filter(|h| **h).count();
    Ok(Laid { bytes, shape: crate::i18n::tr("35 tracks, 13 \u{D7} 256-byte sectors").into(), notes: missing_note(&missing).into_iter().collect(), good, expected: have.len(), bad, ending: "do", tracks: None, gaps: Vec::new() })
}

/// Macintosh sectors into a disk of 512-byte blocks: 80 tracks of 12 sectors on the outside down to 8 on the
/// inside, each track's sides in turn, as the Sony driver numbers its blocks. Two sides make an 800K disk.
fn lay_out_sony(found: &[((u8, u8), Found)]) -> Result<Laid, String> {
    let sides = if found.iter().any(|(_, f)| f.head == 1 && f.data.is_some()) { 2 } else { 1 };
    let per_track = |track: usize| super::woz::SONY_SECTORS[track / 16];
    let start = |track: usize, side: usize| (0..track).map(|t| per_track(t) * sides).sum::<usize>() + if side > 0 { side * per_track(track) } else { 0 };
    let total = start(80, 0);
    let mut bytes = vec![0u8; total * 512];
    let mut have = vec![false; total];
    let mut seen_bad = std::collections::BTreeSet::new();
    for (_, sector) in found {
        let (track, side, id) = (usize::from(sector.cylinder), usize::from(sector.head), usize::from(sector.id));
        if track >= 80 || side >= sides || id >= per_track(track) {
            continue;
        }
        let slot = start(track, side) + id;
        match &sector.data {
            Some(data) if !have[slot] => {
                bytes[slot * 512..slot * 512 + 512].copy_from_slice(data);
                have[slot] = true;
            }
            None => {
                seen_bad.insert(slot);
            }
            _ => {}
        }
    }
    let place = |slot: usize| {
        let (mut track, mut side) = (0, 0);
        while track < 79 && start(track, side) + per_track(track) <= slot {
            (track, side) = if side + 1 < sides { (track, side + 1) } else { (track + 1, 0) };
        }
        let id = slot - start(track, side);
        if sides == 2 { crate::i18n::tf!("track {track} side {side} sector {id}") } else { format!("track {track} sector {id}") }
    };
    let missing: Vec<String> = (0..total).filter(|s| !have[*s]).map(place).collect();
    let bad = seen_bad.into_iter().filter(|s| !have[*s]).map(place).collect();
    let good = have.iter().filter(|h| **h).count();
    // A Mac disk opens as its file system by its bytes; a ProDOS one (an Apple IIgs disk) as a ProDOS-order image.
    let ending = if super::mac::kind_of(&bytes[..bytes.len().min(4096)]).is_some() { "img" } else { "po" };
    Ok(Laid { bytes, shape: crate::i18n::tf!("{}K, 80 tracks, {sides} side(s), 8 to 12 \u{D7} 512-byte sectors", total / 2), notes: missing_note(&missing).into_iter().collect(), good, expected: total, bad, ending, tracks: None, gaps: Vec::new() })
}


impl Volume for FluxDisk {
    fn label(&self) -> Option<String> {
        self.inner.as_ref()?.label()
    }

    fn describe(&self) -> String {
        match &self.inner {
            Some(inner) => format!("{} \u{B7} {}", self.what, inner.describe()),
            None => self.what.clone(),
        }
    }

    fn list(&self, dir: Option<&Entry>) -> Result<Vec<Entry>, String> {
        if let Some(dir) = dir {
            return self.inner.as_ref().ok_or(crate::i18n::tr("This disk has no folders Limoniter can read."))?.list(Some(dir));
        }
        let mut entries = match &self.inner {
            Some(inner) => inner.list(None)?,
            None => Vec::new(),
        };
        if !self.plain.is_empty() {
            let mut whole = Entry::file(self.plain_name.clone(), self.plain.len() as u64, 0);
            whole.extra = WHOLE_DISK;
            whole.kind = crate::i18n::tr("Disk image").into();
            whole.detail = crate::i18n::tr("the sectors decoded from the flux, as a plain image").into();
            entries.push(whole);
        }
        if let Some(extended) = &self.extended {
            let mut whole = Entry::file(crate::i18n::tr("Decoded disk (extended).adf").into(), extended.len() as u64, 0);
            whole.extra = EXTENDED_DISK;
            whole.kind = crate::i18n::tr("Disk image").into();
            whole.detail = crate::i18n::tr("UAE's extended ADF: the AmigaDOS tracks as sectors, the others as they are").into();
            entries.push(whole);
        }
        Ok(entries)
    }

    fn read(&self, entry: &Entry) -> Result<Vec<u8>, String> {
        if entry.extra == WHOLE_DISK {
            return Ok(self.plain.as_ref().clone());
        }
        if entry.extra == EXTENDED_DISK
            && let Some(extended) = &self.extended
        {
            return Ok(extended.as_ref().clone());
        }
        self.inner.as_ref().ok_or(crate::i18n::tr("That isn't on this disk."))?.read(entry)
    }

    fn notes(&self) -> Vec<String> {
        let mut notes = self.notes.clone();
        if let Some(inner) = &self.inner {
            notes.extend(inner.notes());
        }
        notes
    }

    fn info(&self) -> Vec<InfoSection> {
        let mut info = self.info.clone();
        if let Some(inner) = &self.inner {
            info.extend(inner.info());
        }
        info
    }

    fn text_preset(&self, entry: &Entry) -> Option<&'static str> {
        self.inner.as_ref().filter(|_| entry.extra < EXTENDED_DISK).and_then(|inner| inner.text_preset(entry))
    }

    fn reading_bytes(&self, entry: &Entry, bytes: Vec<u8>) -> Vec<u8> {
        match &self.inner {
            Some(inner) if entry.extra < EXTENDED_DISK => inner.reading_bytes(entry, bytes),
            _ => bytes,
        }
    }

    fn extents(&self, entry: &Entry) -> Option<Vec<(u64, u64)>> {
        self.inner.as_ref().filter(|_| entry.extra < EXTENDED_DISK)?.extents(entry)
    }

    fn structure(&self) -> Vec<(String, Vec<(u64, u64)>)> {
        self.inner.as_ref().map(|inner| inner.structure()).unwrap_or_default()
    }

    fn damage(&self, entry: &Entry) -> Option<String> {
        self.inner.as_ref().filter(|_| entry.extra < EXTENDED_DISK)?.damage(entry)
    }

    fn picture(&self) -> Option<Vec<u8>> {
        self.inner.as_ref().and_then(|inner| inner.picture())
    }
}

/// Raw copies of the tracks that tell a disk's kind, made from plain images as a drive would read them.
#[cfg(test)]
pub(crate) mod made {
    use super::*;
    use mfm::tests::{Write, amiga_track, ibm_fm_track, ibm_mfm_track};

    /// How a disk is recorded by a PC's kind of controller.
    #[derive(Clone, Copy)]
    pub struct Shape {
        pub heads: u8,
        pub per_track: u8,
        /// 128 bytes doubled this many times.
        pub code: u8,
        pub first: u8,
        pub cell: f64,
        pub fm: bool,
        /// How many of the drive's tracks there are to one of the disk's.
        pub step: u8,
    }

    const CYLINDERS: [u8; 5] = [0, 1, 2, 39, 40];

    fn copy(track: impl Fn(u8, u8) -> Option<(Vec<u8>, f64)>) -> Vec<u8> {
        let places = CYLINDERS.iter().flat_map(|c| [(*c, 0), (*c, 1)]);
        let tracks: Vec<((u8, u8), Vec<f32>)> = places.filter_map(|(c, h)| track(c, h).map(|(cells, cell)| ((c, h), pll::tests::gaps_of(&[cells.clone(), cells].concat(), cell, 0.03, 0.1)))).collect();
        scp::tests::scp_of(&tracks, 1)
    }

    /// A disk that's never been formatted: noise.
    pub fn noise() -> Vec<u8> {
        let mut seed = 1u32;
        let mut gap = || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            1500.0 + (seed >> 16) as f32 / 8.0
        };
        let tracks: Vec<((u8, u8), Vec<f32>)> = CYLINDERS.iter().map(|c| ((*c, 0), (0..40_000).map(|_| gap()).collect())).collect();
        scp::tests::scp_of(&tracks, 1)
    }

    pub fn ibm(image: &[u8], shape: Shape) -> Vec<u8> {
        let size = 128usize << shape.code;
        let long = size * usize::from(shape.per_track);
        copy(|cylinder, head| {
            let on = cylinder / shape.step;
            let at = (usize::from(on) * usize::from(shape.heads) + usize::from(head)) * long;
            if head >= shape.heads || cylinder % shape.step != 0 || at + long > image.len() {
                return None;
            }
            let sectors: Vec<Write> = (0..shape.per_track).map(|n| Write { cylinder: on, head, id: shape.first + n, code: shape.code, data: &image[at + usize::from(n) * size..][..size] }).collect();
            Some((if shape.fm { ibm_fm_track(&sectors) } else { ibm_mfm_track(&sectors) }, shape.cell))
        })
    }

    /// A track a game writes its own way: its own sync word, then its own bytes, as a trackloader reads them.
    pub fn own_track(seed: u32) -> Vec<u8> {
        let mut cells = Vec::new();
        super::mfm::tests::mfm_bytes(&mut cells, &[0; 300]);
        cells.extend((0..16).rev().map(|i| ((0x8914u16 >> i) & 1) as u8));
        let mut state = seed;
        let bytes: Vec<u8> = (0..6000)
            .map(|_| {
                state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                (state >> 16) as u8
            })
            .collect();
        super::mfm::tests::mfm_bytes(&mut cells, &bytes);
        super::mfm::tests::mfm_bytes(&mut cells, &[0; 300]);
        cells
    }

    /// An Amiga disk whose cylinder 1, side 1 is written a game's own way, as a copy protected game's is.
    pub fn amiga_protected(adf: &[u8]) -> Vec<u8> {
        copy(|cylinder, head| {
            let track = usize::from(cylinder) * 2 + usize::from(head);
            if track == 3 {
                return Some((own_track(7), 2000.0));
            }
            let sectors: Vec<&[u8]> = (0..11).map(|s| &adf[(track * 11 + s) * 512..][..512]).collect();
            Some((amiga_track(track as u8, &sectors), 2000.0))
        })
    }

    pub fn amiga(adf: &[u8]) -> Vec<u8> {
        copy(|cylinder, head| {
            let track = usize::from(cylinder) * 2 + usize::from(head);
            let sectors: Vec<&[u8]> = (0..11).map(|s| &adf[(track * 11 + s) * 512..][..512]).collect();
            Some((amiga_track(track as u8, &sectors), 2000.0))
        })
    }

    pub fn commodore(d64: &[u8], step: u8) -> Vec<u8> {
        copy(|cylinder, head| {
            let track = cylinder / step + 1;
            if head == 1 || cylinder % step != 0 || track > 35 {
                return None;
            }
            let at: usize = (1..track).map(sectors_1541).sum();
            let sectors: Vec<Vec<u8>> = (0..sectors_1541(track)).map(|s| d64[(at + s) * 256..][..256].to_vec()).collect();
            Some((gcr::tests::commodore_track(track, &sectors), if track < 18 { 3250.0 } else { 3500.0 }))
        })
    }

    /// An image in DOS's order, or ProDOS's.
    pub fn apple(image: &[u8], prodos: bool) -> Vec<u8> {
        const DOS: [usize; 16] = [0, 7, 14, 6, 13, 5, 12, 4, 11, 3, 10, 2, 9, 1, 8, 15];
        const PRODOS: [usize; 16] = [0, 8, 1, 9, 2, 10, 3, 11, 4, 12, 5, 13, 6, 14, 7, 15];
        copy(|cylinder, head| {
            if head == 1 || cylinder >= 35 {
                return None;
            }
            let order = if prodos { PRODOS } else { DOS };
            let sectors: Vec<Vec<u8>> = (0..16).map(|s| image[(usize::from(cylinder) * 16 + order[s]) * 256..][..256].to_vec()).collect();
            Some((gcr::tests::apple_track(cylinder, &sectors), 4000.0))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::{fixture, names};
    use super::mfm::tests::{Write, amiga_track, ibm_fm_track, ibm_mfm_track};
    use super::*;
    use pll::tests::gaps_of;

    /// The gaps for a track's cells, at `cell` nanoseconds, with drift and jitter as a real drive's.
    fn flux_of(cells: &[u8], cell: f64) -> Vec<f32> {
        gaps_of(cells, cell, 0.03, 0.1)
    }

    /// The order a PC's sectors are written in, with or without a 2:1 interleave.
    fn pc_order(interleave: bool) -> Vec<u8> {
        if interleave { (0..9).map(|i| (i * 2 % 9) as u8 + 1).collect() } else { (1..=9).collect() }
    }

    /// A PC disk's cylinders, two sides of nine 512-byte sectors, as IBM MFM cells in the order a PC formats them.
    fn pc_tracks(disk: &[u8], interleave: bool) -> Vec<((u8, u8), Vec<u8>)> {
        let mut out = Vec::new();
        for track in 0..disk.len() / (9 * 512) {
            let (cylinder, head) = ((track / 2) as u8, (track % 2) as u8);
            let sectors: Vec<Write> = pc_order(interleave).iter().map(|&id| Write { cylinder, head, id, code: 2, data: &disk[track * 4608 + (usize::from(id) - 1) * 512..][..512] }).collect();
            out.push(((cylinder, head), ibm_mfm_track(&sectors)));
        }
        out
    }

    /// Flips two data cells partway through a sector's data field on an interleaved PC track.
    fn spoil(cells: &mut [u8], sector: u8) {
        let position = pc_order(true).iter().position(|s| *s == sector).unwrap();
        let at = 80 * 16 + position * (12 + 3 + 7 + 22 + 12 + 3 + 1 + 512 + 2 + 40) * 16 + (12 + 3 + 7 + 22 + 12 + 3 + 1 + 100) * 16;
        cells[at + 1] ^= 1;
        cells[at + 3] ^= 1;
    }

    #[test]
    fn a_pc_disk_in_scp_flux_opens_as_its_fat_volume() {
        let disk = fixture("fat12.img");
        let mut tracks = pc_tracks(&disk, true);
        // Track 3 side 1's sector 4 is spoilt in the first revolution only: the second's copy is the one kept.
        // Track 7 side 0's sector 2 is spoilt in both: it's listed and left as zeros.
        let mut gaps: Vec<((u8, u8), Vec<f32>)> = Vec::new();
        for (place, cells) in tracks.iter_mut() {
            let mut first = cells.clone();
            if *place == (3, 1) {
                spoil(&mut first, 4);
            }
            if *place == (7, 0) {
                spoil(&mut first, 2);
                spoil(cells, 2);
            }
            let mut both = first;
            both.extend(cells.iter());
            gaps.push((*place, flux_of(&both, 2000.0)));
        }
        let image = scp::tests::scp_of(&gaps, 1);
        assert!(super::super::is_image("disk.scp", &image[..0x8800], image.len() as u64));
        let volume = super::super::open(Arc::new(image), "disk.scp").unwrap();
        assert_eq!(volume.describe(), "SuperCard Pro (SCP) flux \u{B7} IBM MFM \u{B7} 40 tracks, 2 sides, 9 \u{D7} 512-byte sectors numbered from 1 \u{B7} FAT12 \u{B7} TESTVOL");
        assert_eq!(volume.notes(), ["Sectors that never decoded cleanly from the flux are zeros here: track 7 side 0 sector 2.", "1 sector missing: no file is damaged. They're in no file listed: free space, or a file's header that's lost."]);
        let files = volume.list(None).unwrap();
        let whole = files.iter().find(|f| f.name == "Decoded disk.img").unwrap();
        let mut expected = disk.clone();
        expected[(7 * 2) * 4608 + 512..][..512].fill(0);
        assert_eq!(volume.read(whole).unwrap(), expected);
        let decoded = &volume.info()[1];
        assert!(decoded.rows.contains(&("Sectors read cleanly".into(), "719 of 720".into())), "{decoded:?}");
        assert!(decoded.rows.contains(&("Never read cleanly".into(), "track 7 side 0 sector 2".into())), "{decoded:?}");
        // The FAT volume inside reads as the image itself does.
        let plain = super::super::open(Arc::new(fixture("fat12.img")), "fat12.img").unwrap();
        assert_eq!(names(&files[..files.len() - 1]), names(&plain.list(None).unwrap()));
    }

    #[test]
    fn an_amiga_disk_in_hfe_cells_opens_as_its_adf() {
        let adf = fixture("ofs.adf");
        let mut cylinders = Vec::new();
        for cylinder in 0..80 {
            let mut sides = Vec::new();
            for head in 0..2 {
                let track = cylinder * 2 + head;
                let sectors: Vec<&[u8]> = (0..11).map(|s| &adf[(track * 11 + s) * 512..][..512]).collect();
                sides.push(amiga_track(track as u8, &sectors));
            }
            cylinders.push(sides);
        }
        let image = hfe::tests::hfe_of(&cylinders, 250);
        let volume = super::super::open(Arc::new(image), "game.hfe").unwrap();
        assert!(volume.describe().starts_with("HxC (HFE) bit cells \u{B7} Amiga MFM \u{B7} 80 tracks, 2 sides, 11 \u{D7} 512-byte sectors \u{B7} "), "{}", volume.describe());
        assert!(volume.notes().is_empty(), "{:?}", volume.notes());
        let files = volume.list(None).unwrap();
        let whole = files.iter().find(|f| f.name == "Decoded disk.adf").unwrap();
        assert_eq!(volume.read(whole).unwrap(), adf);
        // F9 runs it as that .adf, on the Amiga.
        let (name, decoded) = decoded_image(&*volume).unwrap();
        assert!(name.ends_with(".adf") && decoded == adf);
        assert_eq!(crate::running::Runnable::from_file("game.adf", decoded).unwrap().machine, crate::running::Machine::Amiga);
        let plain = super::super::open(Arc::new(adf), "ofs.adf").unwrap();
        assert_eq!(names(&files[..files.len() - 1]), names(&plain.list(None).unwrap()));
    }

    #[test]
    fn a_commodore_disk_decodes_zone_by_zone_into_a_d64() {
        let d64 = fixture("test.d64");
        let mut gaps = Vec::new();
        let mut at = 0;
        for track in 1..=35u8 {
            let count = sectors_1541(track);
            let sectors: Vec<Vec<u8>> = (0..count).map(|s| d64[(at + s) * 256..][..256].to_vec()).collect();
            at += count;
            let cells = gcr::tests::commodore_track(track, &sectors);
            // The 1541's four speed zones: 3.25 microseconds a cell on the outside to 4 on the inside.
            let cell = match track {
                1..=17 => 3250.0,
                18..=24 => 3500.0,
                25..=30 => 3750.0,
                _ => 4000.0,
            };
            // A 1541 disk read in a 96 tpi drive: the tracks are on every other cylinder.
            gaps.push((((track - 1) * 2, 0), flux_of(&[cells.clone(), cells].concat(), cell)));
        }
        let volume = super::super::open(Arc::new(scp::tests::scp_of(&gaps, 1)), "c64.scp").unwrap();
        assert!(volume.describe().contains("Commodore 1541 GCR"), "{}", volume.describe());
        let files = volume.list(None).unwrap();
        assert_eq!(names(&files), ["HELLO", "NOTES", "Decoded disk.d64"]);
        assert_eq!(volume.read(&files[2]).unwrap(), d64);
    }

    #[test]
    fn an_apple_disk_at_hfe_double_rate_decodes_into_dos_order() {
        const DOS_ORDER: [usize; 16] = [0, 7, 14, 6, 13, 5, 12, 4, 11, 3, 10, 2, 9, 1, 8, 15];
        let disk = super::super::apple2::tests::dos33_disk();
        let mut cylinders = Vec::new();
        for track in 0..35u8 {
            let sectors: Vec<Vec<u8>> = (0..16).map(|physical| disk[(usize::from(track) * 16 + DOS_ORDER[physical]) * 256..][..256].to_vec()).collect();
            // HFE keeps Apple disks at twice their rate: each cell as itself and a 0.
            let cells: Vec<u8> = gcr::tests::apple_track(track, &sectors).into_iter().flat_map(|c| [c, 0]).collect();
            cylinders.push(vec![cells]);
        }
        let volume = super::super::open(Arc::new(hfe::tests::hfe_of(&cylinders, 250)), "apple.hfe").unwrap();
        assert!(volume.describe().contains("Apple II 6-and-2 GCR"), "{}", volume.describe());
        let files = volume.list(None).unwrap();
        let whole = files.iter().find(|f| f.name == "Decoded disk.do").unwrap();
        assert_eq!(volume.read(whole).unwrap(), disk);
        let plain = super::super::open(Arc::new(disk), "disk.do").unwrap();
        assert_eq!(names(&files[..files.len() - 1]), names(&plain.list(None).unwrap()));
    }

    /// An HP 150 disk (sixteen 256-byte sectors a track, one side) written in FM, as KryoFlux stream files in a
    /// folder: opening any one of them opens the disk, as does a ZIP of them.
    #[test]
    fn single_density_kryoflux_streams_open_as_a_set() {
        let disk = super::super::sectors::tests::hp150_disk();
        let folder = std::env::temp_dir().join(format!("limoniter-kryoflux-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut streams = Vec::new();
        for track in 0..disk.len() / 4096 {
            let sectors: Vec<Write> = (0..16).map(|id| Write { cylinder: track as u8, head: 0, id, code: 1, data: &disk[track * 4096 + usize::from(id) * 256..][..256] }).collect();
            let stream = kryoflux::tests::stream_of(&flux_of(&ibm_fm_track(&sectors), 4000.0), 2);
            let name = format!("track{track:02}.0.raw");
            std::fs::write(folder.join(&name), &stream).unwrap();
            streams.push((name, stream));
        }
        let path = folder.join("track05.0.raw");
        let volume = super::super::open_file(&path).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(volume.describe(), "KryoFlux stream files \u{B7} IBM FM \u{B7} 66 tracks, 1 side, 16 \u{D7} 256-byte sectors numbered from 0 \u{B7} FAT12 \u{B7} MAESTRO_APL");
        let files = volume.list(None).unwrap();
        assert_eq!(names(&files), ["HELLO.TXT", "NAMELESS", "Decoded disk.img"]);
        assert_eq!(volume.read(&files[2]).unwrap(), disk);
        // A ZIP of them, in a folder, opens as the disk too.
        let zip = stored_zip(&streams.iter().map(|(n, s)| (format!("Disk 1/{n}"), s.clone())).collect::<Vec<_>>());
        let zipped = super::super::open(Arc::new(zip), "disk1.zip").unwrap();
        assert!(zipped.describe().starts_with("KryoFlux stream files \u{B7} IBM FM"), "{}", zipped.describe());
        assert_eq!(zipped.read(&zipped.list(None).unwrap()[2]).unwrap(), disk);
        // A lone stream is its one track.
        let (name, stream) = &streams[3];
        assert!(super::super::is_image(name, &stream[..64], stream.len() as u64));
        let one = super::super::open(Arc::new(stream.clone()), name).unwrap();
        assert!(one.describe().starts_with("KryoFlux stream (one track) \u{B7} IBM FM"), "{}", one.describe());
        assert!(!super::super::is_image("notes.raw", b"plain bytes", 11));
    }

    /// A ZIP archive of files stored as they are.
    fn stored_zip(files: &[(String, Vec<u8>)]) -> Vec<u8> {
        let (mut out, mut directory) = (Vec::new(), Vec::new());
        for (name, bytes) in files {
            let at = out.len() as u32;
            let sizes = [(bytes.len() as u32).to_le_bytes(), (bytes.len() as u32).to_le_bytes()].concat();
            out.extend(b"PK\x03\x04\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
            out.extend(&sizes);
            out.extend((name.len() as u16).to_le_bytes());
            out.extend([0, 0]);
            out.extend(name.as_bytes());
            out.extend(bytes);
            directory.extend(b"PK\x01\x02\x14\0\x14\0\0\0\0\0\0\0\0\0\0\0\0\0");
            directory.extend(&sizes);
            directory.extend((name.len() as u16).to_le_bytes());
            directory.extend([0u8; 12]);
            directory.extend(at.to_le_bytes());
            directory.extend(name.as_bytes());
        }
        let start = out.len() as u32;
        out.extend(&directory);
        out.extend(b"PK\x05\x06\0\0\0\0");
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((files.len() as u16).to_le_bytes());
        out.extend((directory.len() as u32).to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0, 0]);
        out
    }

    #[test]
    fn odd_and_damaged_flux_images_give_errors_or_notes_never_panics() {
        let disk = fixture("fat12.img");
        let tracks = pc_tracks(&disk[..4 * 4608], false);
        let gaps: Vec<((u8, u8), Vec<f32>)> = tracks.iter().map(|(p, c)| (*p, flux_of(c, 2000.0))).collect();
        let scp = scp::tests::scp_of(&gaps, 1);
        let hfe = hfe::tests::hfe_of(&[tracks.iter().map(|(_, c)| c.clone()).take(2).collect()], 250);
        let stream = kryoflux::tests::stream_of(&gaps[0].1, 1);
        for (name, image) in [("x.scp", scp), ("x.hfe", hfe), ("track00.0.raw", stream)] {
            for seed in 0..40u32 {
                let mut bytes = image.clone();
                let mut state = seed.wrapping_mul(2_654_435_761);
                for _ in 0..16 {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12345);
                    // The headers and tables are where damage does the most.
                    let span = if seed % 2 == 0 { 2048.min(bytes.len()) } else { bytes.len() };
                    let at = state as usize % span;
                    bytes[at] = (state >> 16) as u8;
                }
                if let Ok(volume) = super::super::open(Arc::new(bytes.clone()), name) {
                    let _ = volume.describe();
                    let _ = volume.info();
                    for entry in volume.list(None).unwrap_or_default() {
                        let _ = volume.read(&entry);
                    }
                }
                bytes.truncate(state as usize % bytes.len());
                if let Ok(volume) = super::super::open(Arc::new(bytes), name) {
                    let _ = volume.list(None);
                }
            }
        }
        // Flux with no disk on it: a note, not a disk.
        let noise: Vec<f32> = (0..50_000).map(|n| 1000.0 + ((n * 7919) % 6000) as f32).collect();
        let volume = super::super::open(Arc::new(scp::tests::scp_of(&[((0, 0), noise)], 1)), "blank.scp").unwrap();
        assert!(volume.list(None).unwrap().is_empty());
        assert!(volume.notes()[0].starts_with("No sectors in an encoding Limoniter knows"));
    }
    /// Real flux images, from ../testmedia/flux or the folder LIMONITER_FLUX names: every .scp and .hfe file and
    /// every folder of KryoFlux streams is opened, its decoded image written to LIMONITER_FLUX_OUT (if given) to be
    /// compared with what Greaseweazle's `gw convert` makes of it, and a line about each printed. Skipped when the
    /// folder isn't there. The few in testmedia take a second; a big sweep is best run with --release.
    #[test]
    fn real_flux_images_decode_without_trouble() {
        let root = std::env::var("LIMONITER_FLUX").map_or_else(|_| std::path::PathBuf::from("../testmedia/flux"), std::path::PathBuf::from);
        if !root.is_dir() {
            return;
        }
        let out = std::env::var("LIMONITER_FLUX_OUT").ok().map(std::path::PathBuf::from);
        let mut images = Vec::new();
        let mut folders = vec![root.clone()];
        while let Some(folder) = folders.pop() {
            let mut streams = Vec::new();
            for item in std::fs::read_dir(&folder).unwrap().flatten() {
                let path = item.path();
                let name = path.file_name().unwrap().to_string_lossy().to_lowercase();
                if path.is_dir() {
                    folders.push(path);
                } else if name.ends_with(".scp") || name.ends_with(".hfe") {
                    images.push(path);
                } else if kryoflux::place_of(&name).is_some() {
                    streams.push(path);
                }
            }
            streams.sort();
            images.extend(streams.into_iter().next());
        }
        images.sort();
        for path in images {
            let shown = path.strip_prefix(&root).unwrap().to_string_lossy().into_owned();
            let started = std::time::Instant::now();
            match super::super::open_file(&path) {
                Ok(volume) => {
                    let files = volume.list(None).unwrap_or_default();
                    let decoded = volume.info().iter().find(|s| s.title == "Decoded").map(|s| s.rows.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("; ")).unwrap_or_default();
                    println!("{shown}\t{:.1}s\t{}\t{decoded}", started.elapsed().as_secs_f64(), volume.describe());
                    if let (Some(out), Some(whole)) = (&out, files.iter().find(|f| f.extra == WHOLE_DISK)) {
                        let target = out.join(format!("{}.{}", shown.replace('/', "__"), whole.name.rsplit('.').next().unwrap_or("img")));
                        std::fs::write(target, volume.read(whole).unwrap()).unwrap();
                    }
                }
                Err(problem) => println!("{shown}\tREFUSED\t{problem}"),
            }
        }
    }

    /// Where an Amiga track's sector's data longwords start, in the cells `amiga_track` makes: 300 bytes of gap,
    /// then each sector is two bytes of zeros, two sync words and 270 longwords, its data from the fifteenth.
    fn amiga_data_cell(sector: usize) -> usize {
        4800 + sector * (32 + 32 + 270 * 32) + 64 + 14 * 32
    }

    /// An Amiga disk's 160 tracks as SuperCard Pro flux of several revolutions, each revolution's cells (and the
    /// bit cell, in nanoseconds) as `change` makes them from the track's own.
    fn amiga_scp(adf: &[u8], revolutions: usize, change: impl Fn(usize, usize, Vec<u8>) -> (Vec<u8>, f64)) -> Vec<u8> {
        let tracks: Vec<((u8, u8), Vec<Vec<f32>>)> = (0..160)
            .map(|track| {
                let sectors: Vec<&[u8]> = (0..11).map(|s| &adf[(track * 11 + s) * 512..][..512]).collect();
                let cells = amiga_track(track as u8, &sectors);
                let revs = (0..revolutions).map(|rev| {
                    let (cells, cell) = change(track, rev, cells.clone());
                    flux_of(&cells, cell)
                });
                (((track / 2) as u8, (track % 2) as u8), revs.collect())
            })
            .collect();
        scp::tests::scp_of_revolutions(&tracks)
    }

    /// Flips data bits of a sector's data, by longword and bit, with the clock cells either side made right again,
    /// so the flux is good MFM that reads as the wrong bit (a lone extra change would be taken for noise).
    fn flip(mut cells: Vec<u8>, spots: &[(usize, usize, usize)]) -> Vec<u8> {
        for &(sector, long, bit) in spots {
            let at = amiga_data_cell(sector) + long * 32 + bit * 2 + 1;
            cells[at] ^= 1;
            cells[at - 1] = u8::from(cells[at - 2] == 0 && cells[at] == 0);
            cells[at + 1] = u8::from(cells[at] == 0 && cells[at + 2] == 0);
        }
        cells
    }

    /// A file of the OFS fixture, and the track and sector of its last block.
    fn ofs_file() -> (Entry, usize, usize) {
        let plain = super::super::open(Arc::new(fixture("ofs.adf")), "ofs.adf").unwrap();
        let file = plain.list(None).unwrap().into_iter().find(|e| !e.is_dir && e.size > 600).expect("a file of more than a block");
        let block = (plain.extents(&file).unwrap().last().unwrap().0 / 512) as usize;
        (file, block / 11, block % 11)
    }

    #[test]
    fn a_sector_no_revolution_reads_marks_the_file_it_belongs_to() {
        let adf = fixture("ofs.adf");
        let (file, track, sector) = ofs_file();
        // The same cell wrong every time round: nothing can get it back.
        let image = amiga_scp(&adf, 2, |t, _, cells| (if t == track { flip(cells, &[(sector, 10, 3)]) } else { cells }, 2000.0));
        let volume = super::super::open(Arc::new(image), "game.scp").unwrap();
        let notes = volume.notes();
        assert!(notes.iter().any(|n| n == &format!("1 sector missing: this file is damaged: {}.", file.name)), "{notes:?}");
        let listed = volume.list(None).unwrap();
        let entry = listed.iter().find(|e| e.name == file.name).unwrap();
        assert!(volume.damage(entry).unwrap().starts_with(&format!("Damaged: track {} side {} sector {sector}", track / 2, track % 2)), "{:?}", volume.damage(entry));
        assert!(listed.iter().filter(|e| e.name != file.name).all(|e| volume.damage(e).is_none()));
    }

    #[test]
    fn sectors_no_revolution_reads_are_got_back_by_majority_or_by_trying() {
        let adf = fixture("ofs.adf");
        let (_, track, sector) = ofs_file();
        // Three revolutions, each wrong somewhere else: the majority is right.
        let image = amiga_scp(&adf, 3, |t, rev, cells| (if t == track { flip(cells, &[(sector, 5 + rev * 40, 3 + rev)]) } else { cells }, 2000.0));
        let volume = super::super::open(Arc::new(image), "three.scp").unwrap();
        let (_, decoded) = decoded_image(&*volume).unwrap();
        assert_eq!(decoded, adf);
        let place = format!("track {} side {} sector {sector}", track / 2, track % 2);
        assert!(volume.notes().iter().any(|n| n == &format!("Sectors got back: {place} by a bit-by-bit majority of 3 readings.")), "{:?}", volume.notes());
        // Two revolutions, wrong in different bits: no majority, but only one of the four ways passes the checksum.
        let image = amiga_scp(&adf, 2, |t, rev, cells| (if t == track { flip(cells, &[(sector, 5 + rev * 195, 3 + rev * 6)]) } else { cells }, 2000.0));
        let volume = super::super::open(Arc::new(image), "two.scp").unwrap();
        assert_eq!(decoded_image(&*volume).unwrap().1, adf);
        assert!(volume.notes().iter().any(|n| n == &format!("Sectors got back: {place} by trying the 4 ways its 2 doubtful bits could be, across 2 readings.")), "{:?}", volume.notes());
        assert!(volume.info()[1].rows.iter().any(|(k, _)| k == "Got back"));
    }

    #[test]
    fn two_reads_of_a_disk_combined_take_each_sector_from_whichever_has_it() {
        let adf = fixture("ofs.adf");
        let folder = std::env::temp_dir().join(format!("limoniter-combine-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        // Each read has a sector the other hasn't, wrong the same way every time round.
        let spoil = |sector| [(sector, 10, 3), (sector, 11, 5), (sector, 12, 7)];
        let first = amiga_scp(&adf, 2, |t, _, cells| (if t == 3 { flip(cells, &spoil(2)) } else { cells }, 2000.0));
        let second = amiga_scp(&adf, 2, |t, _, cells| (if t == 90 { flip(cells, &spoil(9)) } else { cells }, 2000.0));
        let (a, b) = (folder.join("first.scp"), folder.join("second.scp"));
        std::fs::write(&a, first).unwrap();
        std::fs::write(&b, second).unwrap();
        // Alone, each misses a sector (these are empty ones, so the image itself looks the same).
        let alone = super::super::open_file(&a).unwrap();
        assert!(alone.info()[1].rows.contains(&("Sectors read cleanly".into(), "1759 of 1760".into())), "{:?}", alone.info());
        let both = open_combined(&[a.clone(), b.clone()]).unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        assert_eq!(decoded_image(&*both).unwrap().1, adf);
        assert!(both.info()[1].rows.contains(&("Sectors read cleanly".into(), "1760 of 1760".into())), "{:?}", both.info());
        let notes = both.notes();
        assert_eq!(notes[0], "2 reads of the disk combined: first.scp, second.scp.");
        assert!(notes.iter().any(|n| n == "Sectors got back: track 1 side 1 sector 2 from the second read."), "{notes:?}");
        assert!(both.info()[0].rows.contains(&("Reads combined".into(), "2".into())));
    }

    #[test]
    fn a_protected_amiga_disk_becomes_an_extended_adf_that_runs() {
        let adf = fixture("ofs.adf");
        // Track 11 is a game's own; track 30 a long track, its cells written shorter to fit more on.
        let image = amiga_scp(&adf, 2, |t, _, cells| match t {
            11 => (made::own_track(5), 2000.0),
            30 => (cells, 1860.0),
            _ => (cells, 2000.0),
        });
        let volume = super::super::open(Arc::new(image), "game.scp").unwrap();
        let notes = volume.notes();
        assert!(notes.iter().any(|n| n.starts_with("2 track(s) aren't ordinary AmigaDOS tracks") && n.contains("track 5 side 1; track 15 side 0")), "{notes:?}");
        assert!(!notes.iter().any(|n| n.contains("weak bits")), "{notes:?}");
        let (name, extended) = decoded_image(&*volume).unwrap();
        assert_eq!(name, "Decoded disk (extended).adf");
        assert!(extended.starts_with(b"UAE-1ADF\0\0\0\xA0"));
        // Each track's entry: its type, length in the file and in bits; the game's own track holds its sync.
        let entry = |t: usize| &extended[12 + t * 12..24 + t * 12];
        assert_eq!(entry(0), [0, 0, 0, 0, 0, 0, 0x16, 0, 0, 0, 0xB0, 0]);
        assert_eq!((entry(11)[3], entry(30)[3]), (1, 1));
        let start: usize = 12 + 160 * 12 + (0..11).map(|t| u32::from_be_bytes(entry(t)[4..8].try_into().unwrap()) as usize).sum::<usize>();
        let own = &extended[start..start + u32::from_be_bytes(entry(11)[4..8].try_into().unwrap()) as usize];
        let bits: Vec<u8> = own.iter().flat_map(|b| (0..8).rev().map(move |i| (b >> i) & 1)).collect();
        let sync: Vec<u8> = (0..16).rev().map(|i| ((0x8914u16 >> i) & 1) as u8).collect();
        assert!(bits.windows(16).any(|w| w == sync.as_slice()), "the game's own sync is kept");
        // Opened, it's the disk again: the long track's sectors decode from its raw bits; the game's own track has none.
        let mut expected = adf.clone();
        expected[11 * 5632..12 * 5632].fill(0);
        assert_eq!(extended_to_adf(&extended).unwrap(), expected);
        let reopened = super::super::open(Arc::new(extended.clone()), "game.adf").unwrap();
        assert!(reopened.describe().starts_with("Amiga floppy (extended ADF)"), "{}", reopened.describe());
        // F9 runs it on the Amiga.
        assert_eq!(crate::running::Runnable::from_file("game.adf", extended).unwrap().machine, crate::running::Machine::Amiga);
    }

    #[test]
    fn weak_bits_say_the_flux_is_needed() {
        let adf = fixture("ofs.adf");
        // Track 11's second revolution reads differently in one stretch, as weak bits do.
        let image = amiga_scp(&adf, 2, |t, rev, cells| match (t, rev) {
            (11, 0) => (made::own_track(5), 2000.0),
            (11, _) => {
                let mut cells = made::own_track(5);
                let other = made::own_track(99);
                cells[40_000..52_000].copy_from_slice(&other[40_000..52_000]);
                (cells, 2000.0)
            }
            _ => (cells, 2000.0),
        });
        let volume = super::super::open(Arc::new(image), "weak.scp").unwrap();
        assert!(volume.notes().iter().any(|n| n.contains("weak bits") && n.contains("track 5 side 1") && n.contains(".scp")), "{:?}", volume.notes());
    }

    #[test]
    fn a_1571_disk_decodes_both_sides_into_a_d71() {
        let d64 = fixture("test.d64");
        let mut gaps = Vec::new();
        for track in 1..=70u8 {
            let zone = if track > 35 { track - 35 } else { track };
            let count = sectors_1541(zone);
            // The second side holds the first's sectors again, each byte turned over, so the two can't be mixed up.
            let first = (1..zone).map(sectors_1541).sum::<usize>();
            let sectors: Vec<Vec<u8>> = (0..count).map(|s| d64[(first + s) * 256..][..256].iter().map(|b| if track > 35 { !b } else { *b }).collect()).collect();
            let cells = gcr::tests::commodore_track(track, &sectors);
            gaps.push(((zone - 1, u8::from(track > 35)), flux_of(&[cells.clone(), cells].concat(), 3500.0)));
        }
        let volume = super::super::open(Arc::new(scp::tests::scp_of(&gaps, 1)), "c128.scp").unwrap();
        assert!(volume.describe().contains("1571, 2 sides of 35 tracks"), "{}", volume.describe());
        let files = volume.list(None).unwrap();
        let whole = volume.read(files.iter().find(|f| f.name == "Decoded disk.d71").unwrap()).unwrap();
        let mut expected = d64.clone();
        expected.extend(d64.iter().map(|b| !b));
        assert_eq!(whole, expected);
    }

    /// Flux made by Greaseweazle's `gw convert` from a 1571 disk and a Mac 400K disk (mk1571.sh and mkmac.sh), and
    /// a DOS 3.2 disk's WOZ bits as flux (woz2scp.py), in ../testmedia/flux/made beside the disks they came from:
    /// each decodes to its disk exactly. Skipped when the folder isn't there.
    #[test]
    fn greaseweazle_made_flux_decodes_to_its_disks() {
        let root = std::path::Path::new("../testmedia/flux/made");
        if !root.is_dir() {
            return;
        }
        let decoded = |name: &str, plain: &str| {
            let bytes = std::fs::read(root.join(name)).unwrap();
            let volume = super::super::open(Arc::new(bytes), name).unwrap();
            let files = volume.list(None).unwrap();
            let whole = files.iter().find(|f| f.name == plain).unwrap_or_else(|| panic!("{name}: {:?}", names(&files)));
            (volume.describe(), volume.read(whole).unwrap())
        };
        let (what, disk) = decoded("gw-1571.scp", "Decoded disk.d71");
        assert!(what.contains("Commodore 1571 disk"), "{what}");
        assert_eq!(disk, std::fs::read(root.join("gw-1571.d71")).unwrap());
        let (what, disk) = decoded("gw-mac400.scp", "Decoded disk.img");
        assert!(what.contains("Macintosh 3.5-inch GCR \u{B7} 400K") && what.contains("MFS"), "{what}");
        assert_eq!(disk, std::fs::read(root.join("gw-mac400.img")).unwrap());
        let (what, _) = decoded("woz-dos32.scp", "Decoded disk.do");
        assert!(what.contains("5-and-3 GCR (DOS 3.2)") && what.contains("Apple II DOS 3.2"), "{what}");
    }
}
