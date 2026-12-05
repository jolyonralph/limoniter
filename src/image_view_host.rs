//! What the picture Details ask the window to do: open a map, save the report, open a picture found inside the file.
//! The drawing is in `image_view`, the report as text and JSON in `image_strip`.

use super::*;
use crate::image_strip;
use crate::image_view::Act;

impl Limoniter {
    /// The active tab's file name, without the place in an image it may have come from.
    fn picture_file_name(&self) -> String {
        let doc = &self.docs[self.active];
        let whole = doc.path_or_name().file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        whole.rsplit('\u{203A}').next().unwrap_or(&whole).trim().to_string()
    }

    pub(super) fn image_details_act(&mut self, act: Act) {
        let name = self.picture_file_name();
        let stem = Path::new(&name).file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| "picture".into());
        let folder = self.docs[self.active].path.as_deref().and_then(Path::parent).map(Path::to_path_buf);
        match act {
            Act::Map(lat, lon, alt) => {
                let text = image_strip::geojson_point(lat, lon, alt, &name);
                self.open_bytes_as_new(&format!("{stem}-location.geojson"), text.into_bytes());
            }
            Act::SaveJson(json) => {
                let mut picker = crate::sys_dialogs::file_dialog().set_title(crate::i18n::tr("Save the details as JSON")).set_file_name(format!("{stem}-details.json")).add_filter("JSON", &["json"]);
                if let Some(f) = folder {
                    picker = picker.set_directory(f);
                }
                if let Some(target) = picker.save_file()
                    && let Err(e) = codec::write_file(&target, json.as_bytes())
                {
                    self.message("Save as JSON", crate::i18n::tf!("Couldn't save {}.\n\n{e}", target.display()));
                }
            }
            Act::Open(label, bytes) => {
                let ending = if bytes.starts_with(&[0xFF, 0xD8]) { "jpg" } else if bytes.starts_with(b"\x89PNG") { "png" } else if bytes.starts_with(b"GIF8") { "gif" } else if bytes.starts_with(b"BM") { "bmp" } else { "bin" };
                let clean: String = label.chars().map(|c| if c.is_alphanumeric() { c } else { '-' }).collect::<String>().trim_matches('-').to_lowercase();
                self.open_bytes_as_new(&format!("{stem}-{clean}.{ending}"), bytes);
            }
        }
    }
}
