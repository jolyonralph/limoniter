//! Example themes made from pictures that are free to use, built in with their pictures as backdrops. The pictures
//! are kept as the JPEGs they were given as and decoded only when a theme using one is drawn. The colours were found
//! once, with Themes, New from a picture, and are kept here as they were, so nothing is worked out at start-up.

use crate::backdrop::{Backdrop, Fit};
use crate::picture_theme::{Made, Words};
use crate::theme::{DocumentTheme, WindowTheme};

pub fn picture_bytes(name: &str) -> Option<&'static [u8]> {
    Some(match name {
        "aurora" => include_bytes!("../data/theme-pictures/aurora.jpg"),
        "blue-marble" => include_bytes!("../data/theme-pictures/blue-marble.jpg"),
        "earthrise" => include_bytes!("../data/theme-pictures/earthrise.jpg"),
        "great-wave" => include_bytes!("../data/theme-pictures/great-wave.jpg"),
        "wheat-field" => include_bytes!("../data/theme-pictures/wheat-field.jpg"),
        _ => return None,
    })
}

/// One example theme.
pub struct Example {
    pub name: &'static str,
    pub picture: &'static str,
    pub light: bool,
    /// Who made the picture, and where it's from, and what lets Limoniter use it.
    pub credit: &'static str,
    /// Background, window, text, accent, then comment, string, keyword, number, function, type, constant.
    colours: [[u8; 3]; 11],
    /// Strength, brightness, contrast, saturation, blur, tint, then the fit and where it sits.
    settings: [i32; 6],
    fit: Fit,
    position: u8,
    /// How much larger than the fit, in percent.
    zoom: i32,
}

impl Example {
    pub fn made(&self) -> Made {
        let c = &self.colours;
        Made { light: self.light, back: c[0], window: c[1], text: c[2], accent: c[3], words: Words { comment: c[4], string: c[5], keyword: c[6], number: c[7], function: c[8], kind: c[9], constant: c[10] } }
    }

    pub fn backdrop(&self) -> Backdrop {
        let [strength, brightness, contrast, saturation, blur, tint] = self.settings;
        Backdrop { strength, brightness, contrast, saturation, blur, tint, fit: self.fit, position: self.position, zoom: self.zoom, ..Backdrop::new(&format!("{}{}", crate::backdrop::BUILT_IN, self.picture)) }
    }

    pub fn themes(&self) -> (WindowTheme, DocumentTheme) {
        let (window, mut document) = crate::picture_theme::themes_from(self.name, &self.made());
        document.backdrop = Some(self.backdrop());
        (window, document)
    }
}

/// The examples, in the order they're listed.
pub const EXAMPLES: &[Example] = &[
    Example {
        name: "Aurora",
        picture: "aurora",
        light: false,
        credit: "The aurora borealis seen from the International Space Station, 30 October 2024. NASA, public domain.",
        colours: [[17, 15, 15], [13, 10, 10], [238, 225, 225], [110, 200, 150], [140, 120, 120], [188, 145, 208], [105, 184, 143], [214, 141, 152], [131, 164, 228], [195, 159, 87], [74, 182, 199]],
        settings: [85, 10, 10, 30, 3, 5],
        fit: Fit::Fill,
        position: 4,
        zoom: 100,
    },
    Example {
        name: "Blue Marble",
        picture: "blue-marble",
        light: false,
        credit: "The Blue Marble, seen by the Apollo 17 crew, 7 December 1972. NASA, public domain.",
        colours: [[15, 15, 15], [11, 11, 11], [238, 225, 228], [90, 140, 220], [139, 120, 125], [195, 159, 87], [127, 166, 227], [213, 138, 171], [89, 185, 158], [181, 148, 213], [147, 177, 107]],
        settings: [50, 10, 10, 30, 6, 8],
        fit: Fit::Fill,
        position: 4,
        zoom: 100,
    },
    Example {
        name: "Earthrise",
        picture: "earthrise",
        light: false,
        credit: "Earthrise, photographed by William Anders from Apollo 8, 24 December 1968. NASA, public domain.",
        colours: [[15, 15, 15], [11, 11, 11], [238, 225, 228], [190, 217, 237], [139, 120, 125], [211, 149, 98], [103, 173, 221], [117, 182, 131], [200, 142, 195], [73, 184, 184], [174, 168, 91]],
        settings: [100, 25, 10, 30, 2, 0],
        fit: Fit::Fill,
        position: 4,
        zoom: 170,
    },
    Example {
        name: "The Great Wave",
        picture: "great-wave",
        light: true,
        credit: "Katsushika Hokusai, Under the Wave off Kanagawa (The Great Wave), about 1830-32. The Metropolitan Museum of Art, CC0.",
        colours: [[244, 243, 236], [238, 236, 229], [29, 27, 19], [38, 67, 98], [112, 108, 91], [120, 96, 27], [52, 102, 154], [142, 73, 105], [0, 117, 93], [108, 85, 148], [147, 77, 56]],
        settings: [42, 0, 5, 25, 6, 15],
        fit: Fit::Fill,
        position: 4,
        zoom: 100,
    },
    Example {
        name: "Wheat Field",
        picture: "wheat-field",
        light: true,
        credit: "Vincent van Gogh, Wheat Field with Cypresses, 1889. The Metropolitan Museum of Art, CC0.",
        colours: [[238, 239, 234], [232, 232, 227], [26, 27, 19], [150, 120, 30], [104, 106, 91], [86, 93, 155], [120, 97, 6], [67, 112, 64], [9, 110, 136], [135, 75, 119], [147, 77, 56]],
        settings: [42, 0, 5, 25, 6, 15],
        fit: Fit::Fill,
        position: 3,
        zoom: 114,
    },
];

/// The example theme of this name, if it is one.
pub fn example(name: &str) -> Option<&'static Example> {
    EXAMPLES.iter().find(|e| e.name == name)
}

#[cfg(test)]
#[path = "picture_examples_tests.rs"]
mod tests;
