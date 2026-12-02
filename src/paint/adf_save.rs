//! Saving a picture into an Amiga disk image (`.adf`): as an IFF picture, in a folder of the disk (made if it isn't
//! there), with a project icon beside it if asked, using the same ADF writing the disk browser has (`media::write`).
//!
//! Opening a picture the other way needs nothing here: the disk browser lists an ADF's files and opens a picture
//! from one as a picture.

use super::files;
use super::page::Page;
use crate::amiga_icon;
use crate::i18n::tr;
use crate::media::write::{Addition, Blank, ImageWriter};
use crate::media::{Entry, Volume};
use std::sync::Arc;

/// The kinds of new disk: 880K with the old or the fast file system, and the 1.76MB high density one.
pub const BLANKS: [Blank; 3] = [Blank::AmigaDd, Blank::AmigaDdFfs, Blank::AmigaHd];

/// A new, empty disk, named `label`.
pub fn blank_disk(kind: Blank, label: &str) -> Vec<u8> {
    kind.make(label)
}

/// A project icon for a picture: Workbench's own kind of icon for a file a program opens, which opens in MultiView.
pub fn project_icon() -> Result<Vec<u8>, String> {
    let mut icon = amiga_icon::Icon::read(&amiga_icon::own_program_icon())?;
    let mut details = icon.details();
    details.kind = 4;
    details.default_tool = "SYS:Utilities/MultiView".into();
    icon.set_details(&details);
    Ok(icon.to_bytes())
}

fn opened(writer: &dyn ImageWriter) -> Result<Box<dyn Volume>, String> {
    crate::media::open(Arc::new(writer.bytes().to_vec()), "disk.adf")
}

/// The folders of a path in the disk, each made if it isn't there; the last one's entry, None for the top.
fn folder_of(writer: &mut dyn ImageWriter, path: &str) -> Result<Option<Entry>, String> {
    let mut current: Option<Entry> = None;
    for part in path.split(['/', ':']).map(str::trim).filter(|p| !p.is_empty()) {
        let find = |writer: &dyn ImageWriter, current: &Option<Entry>| -> Result<Option<Entry>, String> { Ok(opened(writer)?.list(current.as_ref())?.into_iter().find(|e| e.is_dir && e.name.eq_ignore_ascii_case(part))) };
        current = match find(writer, &current)? {
            Some(e) => Some(e),
            None => {
                writer.make_folder(current.as_ref(), part)?;
                find(writer, &current)?
            }
        };
    }
    Ok(current)
}

/// The disk with the picture in it: as `name` (an IFF; any ".iff" is added) in the folder `folder`, and `name.info`
/// beside it when `icon` is set. A file of the same name is replaced.
pub fn save_into(disk: Vec<u8>, folder: &str, name: &str, iff: Vec<u8>, icon: bool) -> Result<Vec<u8>, String> {
    let name = name.trim();
    if name.is_empty() || name.contains(['/', ':']) {
        return Err(tr("The file's name on the disk can't be empty or hold a / or a :.").to_string());
    }
    let mut writer = crate::media::write::writer("disk.adf", disk)?;
    let at = folder_of(writer.as_mut(), folder)?;
    writer.add(at.as_ref(), &Addition { name: name.to_string(), bytes: iff, replace: true, ..Default::default() })?;
    if icon {
        writer.add(at.as_ref(), &Addition { name: amiga_icon::icon_name(name), bytes: project_icon()?, replace: true, ..Default::default() })?;
    }
    Ok(writer.bytes().to_vec())
}

/// The picture as an IFF, saved into the disk.
pub fn save_page_into(disk: Vec<u8>, folder: &str, name: &str, page: &Page, template: Option<&super::ilbm::Ilbm>, icon: bool) -> Result<Vec<u8>, String> {
    save_into(disk, folder, name, files::iff_bytes(page, template)?, icon)
}

/// The folders on a disk, as paths, for the box to offer (the top is not listed).
pub fn folders(disk: &[u8]) -> Result<Vec<String>, String> {
    let volume = crate::media::open(Arc::new(disk.to_vec()), "disk.adf")?;
    let mut out = Vec::new();
    let mut stack: Vec<(String, Option<Entry>)> = vec![(String::new(), None)];
    while let Some((path, entry)) = stack.pop() {
        for e in volume.list(entry.as_ref())? {
            if e.is_dir && out.len() < 500 {
                let p = if path.is_empty() { e.name.clone() } else { format!("{path}/{}", e.name) };
                out.push(p.clone());
                stack.push((p, Some(e)));
            }
        }
    }
    out.sort();
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paint::editor::new_page;
    use crate::paint::format;

    fn read(disk: &[u8], path: &[&str]) -> Option<Vec<u8>> {
        let volume = crate::media::open(Arc::new(disk.to_vec()), "disk.adf").ok()?;
        let mut at: Option<Entry> = None;
        for (n, part) in path.iter().enumerate() {
            let e = volume.list(at.as_ref()).ok()?.into_iter().find(|e| e.name == *part)?;
            if n + 1 == path.len() {
                return volume.read(&e).ok();
            }
            at = Some(e);
        }
        None
    }

    #[test]
    fn a_picture_goes_into_a_new_folder_of_a_blank_disk_with_its_icon() {
        let page = new_page(format::preset("amiga-lores-pal").unwrap());
        let disk = save_page_into(blank_disk(Blank::AmigaDdFfs, "Pics"), "Art/Sketches", "Castle", &page, None, true).unwrap();
        assert_eq!(disk.len(), 901_120);
        let iff = read(&disk, &["Art", "Sketches", "Castle"]).expect("the picture is on the disk");
        assert_eq!(iff, files::iff_bytes(&page, None).unwrap());
        let icon = read(&disk, &["Art", "Sketches", "Castle.info"]).expect("and its icon");
        let details = amiga_icon::Icon::read(&icon).unwrap().details();
        assert_eq!((details.kind, details.default_tool.as_str()), (4, "SYS:Utilities/MultiView"));
        assert_eq!(folders(&disk).unwrap(), ["Art", "Art/Sketches"]);
    }

    #[test]
    fn a_picture_of_the_same_name_is_replaced_and_no_icon_is_made_unless_asked() {
        let mut page = new_page(format::preset("amiga-lores-pal").unwrap());
        let one = save_page_into(blank_disk(Blank::AmigaDd, "D"), "", "Pic", &page, None, false).unwrap();
        assert!(read(&one, &["Pic.info"]).is_none());
        page.layers[0].mask.fill(255);
        if let crate::paint::page::Surface::Indexed(v) = &mut page.layers[0].surface {
            v[0] = 3;
        }
        let two = save_page_into(one, "", "Pic", &page, None, false).unwrap();
        assert_eq!(read(&two, &["Pic"]).unwrap(), files::iff_bytes(&page, None).unwrap());
    }

    #[test]
    fn a_name_that_cannot_be_a_file_name_and_a_disk_that_is_not_one_are_refused() {
        let page = new_page(format::preset("amiga-lores-pal").unwrap());
        assert!(save_page_into(blank_disk(Blank::AmigaDd, "D"), "", "a/b", &page, None, false).is_err());
        assert!(save_page_into(blank_disk(Blank::AmigaDd, "D"), "", "", &page, None, false).is_err());
        assert!(save_page_into(vec![0; 1000], "", "x", &page, None, false).is_err());
    }
}
