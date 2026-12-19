//! Turning a picture into fewer colours, shared by the Amiga and Atari ST converters: scaling it to the screen
//! (with the pixel's shape in mind), finding a palette (median cut refined by k-means in Oklab, a perceptual colour
//! space, with some colours kept as they are), and giving each pixel its colour, dithered if asked.

/// A picture to convert: red, green, blue and alpha, row by row.
#[derive(Clone, Debug, PartialEq)]
pub struct Image {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

/// How the picture is made to fit the screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// All of it, stretched to fill the screen.
    Stretch,
    /// All of it, keeping its shape, with black round it.
    Whole,
    /// Filling the screen, keeping its shape, its edges cut off.
    Fill,
}

impl Fit {
    pub const ALL: [Self; 3] = [Self::Fill, Self::Whole, Self::Stretch];

    pub fn name(self) -> &'static str {
        match self {
            Self::Stretch => "Stretch to fit",
            Self::Whole => "Fit inside, black round it",
            Self::Fill => "Fill, cutting the edges off",
        }
    }
}

/// How pixels are worked out when the picture is scaled.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Filter {
    Nearest,
    /// The average of the pixels each covers.
    Box,
    Bilinear,
    Lanczos,
}

impl Filter {
    pub const ALL: [Self; 4] = [Self::Lanczos, Self::Bilinear, Self::Box, Self::Nearest];

    pub fn name(self) -> &'static str {
        match self {
            Self::Nearest => "Nearest (sharp, blocky)",
            Self::Box => "Box (averaging)",
            Self::Bilinear => "Bilinear",
            Self::Lanczos => "Lanczos 3 (sharpest smooth)",
        }
    }

    /// How far the filter reaches, in pixels of the side it's measured on, and its weight at a distance.
    fn support(self) -> f32 {
        match self {
            Self::Nearest | Self::Box => 0.5,
            Self::Bilinear => 1.0,
            Self::Lanczos => 3.0,
        }
    }

    fn weight(self, x: f32) -> f32 {
        let x = x.abs();
        match self {
            Self::Nearest | Self::Box => {
                if x <= 0.5 {
                    1.0
                } else {
                    0.0
                }
            }
            Self::Bilinear => (1.0 - x).max(0.0),
            Self::Lanczos => {
                if x < 1e-6 {
                    1.0
                } else if x < 3.0 {
                    let p = std::f32::consts::PI * x;
                    3.0 * p.sin() * (p / 3.0).sin() / (p * p)
                } else {
                    0.0
                }
            }
        }
    }
}

/// How colours between the palette's are made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dither {
    None,
    /// A Bayer 8x8 pattern.
    Ordered,
    /// A 64x64 texture of high-pass filtered noise.
    BlueNoise,
    /// A 64x64 texture grown by Ulichney's void-and-cluster method.
    VoidAndCluster,
    FloydSteinberg,
    Atkinson,
    Stucki,
    JarvisJudiceNinke,
    Sierra,
    Ostromoukhov,
}

/// A share of a pixel's error, for the pixel `dx` along and `dy` below it, out of a divisor.
type Share = (isize, usize, u32);

const FLOYD_STEINBERG: [Share; 4] = [(1, 0, 7), (-1, 1, 3), (0, 1, 5), (1, 1, 1)];
const ATKINSON: [Share; 6] = [(1, 0, 1), (2, 0, 1), (-1, 1, 1), (0, 1, 1), (1, 1, 1), (0, 2, 1)];
const STUCKI: [Share; 12] = [(1, 0, 8), (2, 0, 4), (-2, 1, 2), (-1, 1, 4), (0, 1, 8), (1, 1, 4), (2, 1, 2), (-2, 2, 1), (-1, 2, 2), (0, 2, 4), (1, 2, 2), (2, 2, 1)];
const JARVIS_JUDICE_NINKE: [Share; 12] = [(1, 0, 7), (2, 0, 5), (-2, 1, 3), (-1, 1, 5), (0, 1, 7), (1, 1, 5), (2, 1, 3), (-2, 2, 1), (-1, 2, 3), (0, 2, 5), (1, 2, 3), (2, 2, 1)];
const SIERRA: [Share; 10] = [(1, 0, 5), (2, 0, 3), (-2, 1, 2), (-1, 1, 4), (0, 1, 5), (1, 1, 4), (2, 1, 2), (-1, 2, 2), (0, 2, 3), (1, 2, 2)];

impl Dither {
    pub const ALL: [Self; 10] = [Self::None, Self::Ordered, Self::BlueNoise, Self::VoidAndCluster, Self::FloydSteinberg, Self::Atkinson, Self::Stucki, Self::JarvisJudiceNinke, Self::Sierra, Self::Ostromoukhov];

    pub fn name(self) -> &'static str {
        match self {
            Self::None => "None",
            Self::Ordered => "Ordered (Bayer)",
            Self::BlueNoise => "Blue noise",
            Self::VoidAndCluster => "Void-and-cluster",
            Self::FloydSteinberg => "Floyd\u{2013}Steinberg",
            Self::Atkinson => "Atkinson",
            Self::Stucki => "Stucki",
            Self::JarvisJudiceNinke => "Jarvis\u{2013}Judice\u{2013}Ninke",
            Self::Sierra => "Sierra",
            Self::Ostromoukhov => "Ostromoukhov",
        }
    }

    /// A line about it for a hover tip (the caller translates it).
    pub fn note(self) -> &'static str {
        match self {
            Self::None => "Each pixel takes the nearest colour, so smooth areas show bands.",
            Self::Ordered => "A regular crosshatch pattern: fast, steady from picture to picture, but the pattern shows.",
            Self::BlueNoise => "A fixed texture of fine, even grain with no clumps or regular patterns.",
            Self::VoidAndCluster => "A fixed texture grown to spread dots as evenly as possible: smooth, with no pattern.",
            Self::FloydSteinberg => "The classic: passes each pixel's error on to four neighbours.",
            Self::Atkinson => "Passes on only three quarters of the error: crisper, with clean light and dark areas.",
            Self::Stucki => "Spreads the error over twelve neighbours: smoother and a little sharper than Floyd\u{2013}Steinberg.",
            Self::JarvisJudiceNinke => "Spreads the error widely and evenly, for smooth gradients.",
            Self::Sierra => "Spreads the error over ten neighbours: smooth, with little noise.",
            Self::Ostromoukhov => "Adapts how the error is shared to how bright the pixel is, for fewer stripes and worms.",
        }
    }

    /// Whether the dither works by passing each pixel's error on to the pixels not yet done.
    pub fn is_diffusion(self) -> bool {
        matches!(self, Self::FloydSteinberg | Self::Atkinson | Self::Stucki | Self::JarvisJudiceNinke | Self::Sierra | Self::Ostromoukhov)
    }

    /// For the kinds that use a pattern, where the pixel at (x, y) falls from 0 to 1: the colour moves up
    /// when it's above this. None for no dither and for the diffusing kinds.
    pub fn threshold(self, x: usize, y: usize) -> Option<f32> {
        match self {
            Self::Ordered => Some((bayer(x, y) + 0.5) / 64.0),
            Self::BlueNoise => Some(blue_noise()[(y % TEXTURE) * TEXTURE + x % TEXTURE]),
            Self::VoidAndCluster => Some(void_and_cluster()[(y % TEXTURE) * TEXTURE + x % TEXTURE]),
            _ => None,
        }
    }

    /// A kernel with fixed shares, and what they're divided by. Ostromoukhov's shares change with the level.
    pub fn kernel(self) -> Option<(&'static [Share], u32)> {
        match self {
            Self::FloydSteinberg => Some((&FLOYD_STEINBERG, 16)),
            Self::Atkinson => Some((&ATKINSON, 8)),
            Self::Stucki => Some((&STUCKI, 42)),
            Self::JarvisJudiceNinke => Some((&JARVIS_JUDICE_NINKE, 48)),
            Self::Sierra => Some((&SIERRA, 32)),
            _ => None,
        }
    }

    /// Passes a pixel's error on to the pixels after it. `backwards` is for rows done right to left, and `level`
    /// is the pixel's brightness (0 to 255), which Ostromoukhov's shares depend on.
    #[allow(clippy::too_many_arguments)]
    pub fn spread(self, work: &mut [[f32; 3]], width: usize, height: usize, x: usize, y: usize, backwards: bool, error: [f32; 3], level: f32) {
        let mut add = |dx: isize, dy: usize, share: f32| {
            let nx = if backwards { x as isize - dx } else { x as isize + dx };
            let ny = y + dy;
            if nx < 0 || nx as usize >= width || ny >= height {
                return;
            }
            let at = &mut work[ny * width + nx as usize];
            for c in 0..3 {
                at[c] += error[c] * share;
            }
        };
        if let Some((kernel, divisor)) = self.kernel() {
            for &(dx, dy, share) in kernel {
                add(dx, dy, share as f32 / divisor as f32);
            }
        } else if self == Self::Ostromoukhov {
            let [right, behind, below] = ostromoukhov_shares(level);
            add(1, 0, right);
            add(-1, 1, behind);
            add(0, 1, below);
        }
    }
}

/// The share of the error that goes right, below behind and below, for a pixel of this brightness.
fn ostromoukhov_shares(level: f32) -> [f32; 3] {
    // The table covers the dark half; the bright half mirrors it.
    let i = level.clamp(0.0, 255.0) as usize;
    let row = OSTROMOUKHOV[if i > 127 { 255 - i } else { i }];
    let total = (row[0] + row[1] + row[2]) as f32;
    [row[0] as f32 / total, row[1] as f32 / total, row[2] as f32 / total]
}

/// Victor Ostromoukhov's table of error shares from "A Simple and Efficient Error-Diffusion Algorithm"
/// (SIGGRAPH 2001), Appendix I: for the input levels 0 to 127 the weights of the pixel to the right, below behind
/// and below. Levels 128 to 255 use the row for 255 minus the level. Checked entry by entry against two copies:
/// the paper's own table and the one in libpipi's `ostromoukhov.c`.
const OSTROMOUKHOV: [[u32; 3]; 128] = [
    [13, 0, 5],
    [13, 0, 5],
    [21, 0, 10],
    [7, 0, 4],
    [8, 0, 5],
    [47, 3, 28],
    [23, 3, 13],
    [15, 3, 8],
    [22, 6, 11],
    [43, 15, 20],
    [7, 3, 3],
    [501, 224, 211],
    [249, 116, 103],
    [165, 80, 67],
    [123, 62, 49],
    [489, 256, 191],
    [81, 44, 31],
    [483, 272, 181],
    [60, 35, 22],
    [53, 32, 19],
    [237, 148, 83],
    [471, 304, 161],
    [3, 2, 1],
    [481, 314, 185],
    [354, 226, 155],
    [1389, 866, 685],
    [227, 138, 125],
    [267, 158, 163],
    [327, 188, 220],
    [61, 34, 45],
    [627, 338, 505],
    [1227, 638, 1075],
    [20, 10, 19],
    [1937, 1000, 1767],
    [977, 520, 855],
    [657, 360, 551],
    [71, 40, 57],
    [2005, 1160, 1539],
    [337, 200, 247],
    [2039, 1240, 1425],
    [257, 160, 171],
    [691, 440, 437],
    [1045, 680, 627],
    [301, 200, 171],
    [177, 120, 95],
    [2141, 1480, 1083],
    [1079, 760, 513],
    [725, 520, 323],
    [137, 100, 57],
    [2209, 1640, 855],
    [53, 40, 19],
    [2243, 1720, 741],
    [565, 440, 171],
    [759, 600, 209],
    [1147, 920, 285],
    [2311, 1880, 513],
    [97, 80, 19],
    [335, 280, 57],
    [1181, 1000, 171],
    [793, 680, 95],
    [599, 520, 57],
    [2413, 2120, 171],
    [405, 360, 19],
    [2447, 2200, 57],
    [11, 10, 0],
    [158, 151, 3],
    [178, 179, 7],
    [1030, 1091, 63],
    [248, 277, 21],
    [318, 375, 35],
    [458, 571, 63],
    [878, 1159, 147],
    [5, 7, 1],
    [172, 181, 37],
    [97, 76, 22],
    [72, 41, 17],
    [119, 47, 29],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [4, 1, 1],
    [65, 18, 17],
    [95, 29, 26],
    [185, 62, 53],
    [30, 11, 9],
    [35, 14, 11],
    [85, 37, 28],
    [55, 26, 19],
    [80, 41, 29],
    [155, 86, 59],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [5, 3, 2],
    [305, 176, 119],
    [155, 86, 59],
    [105, 56, 39],
    [80, 41, 29],
    [65, 32, 23],
    [55, 26, 19],
    [335, 152, 113],
    [85, 37, 28],
    [115, 48, 37],
    [35, 14, 11],
    [355, 136, 109],
    [30, 11, 9],
    [365, 128, 107],
    [185, 62, 53],
    [25, 8, 7],
    [95, 29, 26],
    [385, 112, 103],
    [65, 18, 17],
    [395, 104, 101],
    [4, 1, 1]
];

/// How wide and tall the blue noise textures are.
const TEXTURE: usize = 64;

/// A small deterministic generator, so the textures come out the same every time.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        // SplitMix64.
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
}

/// A Gaussian's weights from the centre outwards, wide enough that what's left out doesn't matter.
fn gaussian(sigma: f64, reach: usize) -> Vec<f64> {
    (0..=reach).map(|d| (-((d * d) as f64) / (2.0 * sigma * sigma)).exp()).collect()
}

/// 64x64 thresholds from 0 to 1, each rank 0 to 4095 appearing once (as (rank + 0.5) / 4096), made by taking white
/// noise, removing its blurred, slowly changing part so that only fine grain is left, and ranking the result. Made on
/// first use.
pub fn blue_noise() -> &'static [f32] {
    static TEXTURE_OF_NOISE: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    TEXTURE_OF_NOISE.get_or_init(|| {
        let cells = TEXTURE * TEXTURE;
        let mut random = Random(0x0B1E_5EED_0001);
        let white: Vec<f64> = (0..cells).map(|_| (random.next() >> 11) as f64 / (1u64 << 53) as f64).collect();
        // Blur across then down, wrapping round the edges so that the texture tiles.
        let weights = gaussian(1.5, 6);
        let blur = |from: &[f64], along_x: bool| -> Vec<f64> {
            let mut out = vec![0.0; cells];
            for y in 0..TEXTURE {
                for x in 0..TEXTURE {
                    let (mut sum, mut total) = (0.0, 0.0);
                    for (d, w) in weights.iter().enumerate() {
                        for sign in if d == 0 { &[1isize][..] } else { &[-1isize, 1][..] } {
                            let o = (d as isize * sign).rem_euclid(TEXTURE as isize) as usize;
                            let i = if along_x { y * TEXTURE + (x + o) % TEXTURE } else { ((y + o) % TEXTURE) * TEXTURE + x };
                            sum += from[i] * w;
                            total += w;
                        }
                    }
                    out[y * TEXTURE + x] = sum / total;
                }
            }
            out
        };
        let blurred = blur(&blur(&white, true), false);
        let high: Vec<f64> = white.iter().zip(&blurred).map(|(w, b)| w - b).collect();
        let mut order: Vec<usize> = (0..cells).collect();
        order.sort_by(|&a, &b| high[a].total_cmp(&high[b]).then(a.cmp(&b)));
        let mut out = vec![0.0f32; cells];
        for (rank, &cell) in order.iter().enumerate() {
            out[cell] = (rank as f32 + 0.5) / cells as f32;
        }
        out
    })
}

/// 64x64 thresholds from 0 to 1 by Robert Ulichney's void-and-cluster method ("The void-and-cluster method for
/// dither array generation", 1993): dots are placed one by one in the biggest empty space, with a Gaussian measuring
/// how crowded each place is, so that they're as even as can be at every density. Made on first use.
pub fn void_and_cluster() -> &'static [f32] {
    static TEXTURE_OF_DOTS: std::sync::OnceLock<Vec<f32>> = std::sync::OnceLock::new();
    TEXTURE_OF_DOTS.get_or_init(|| {
        let cells = TEXTURE * TEXTURE;
        // How crowded each place is by the dots in `on`, kept up to date as dots come and go.
        let reach = 9isize;
        let weights = gaussian(1.5, reach as usize);
        let side = TEXTURE as isize;
        let mut crowd = vec![0.0f64; cells];
        let change = |crowd: &mut [f64], cell: usize, sign: f64| {
            let (cx, cy) = ((cell % TEXTURE) as isize, (cell / TEXTURE) as isize);
            for dy in -reach..=reach {
                for dx in -reach..=reach {
                    let (nx, ny) = ((cx + dx).rem_euclid(side) as usize, (cy + dy).rem_euclid(side) as usize);
                    crowd[ny * TEXTURE + nx] += sign * weights[dx.unsigned_abs()] * weights[dy.unsigned_abs()];
                }
            }
        };
        // The most crowded dot, or the emptiest place without one. The first wins a tie, so it's deterministic.
        let tightest = |crowd: &[f64], on: &[bool]| (0..cells).filter(|&i| on[i]).fold((0, f64::MIN), |best, i| if crowd[i] > best.1 { (i, crowd[i]) } else { best }).0;
        let largest_void = |crowd: &[f64], on: &[bool]| (0..cells).filter(|&i| !on[i]).fold((0, f64::MAX), |best, i| if crowd[i] < best.1 { (i, crowd[i]) } else { best }).0;

        // An uneven start of about a tenth of the cells, made even by moving dots from the tightest cluster to the
        // largest void until that would put it back where it was.
        let mut on = vec![false; cells];
        let mut random = Random(0x0DD5_EED5_0002);
        let mut count = 0;
        while count < cells / 10 {
            let i = (random.next() % cells as u64) as usize;
            if !on[i] {
                on[i] = true;
                change(&mut crowd, i, 1.0);
                count += 1;
            }
        }
        loop {
            let cluster = tightest(&crowd, &on);
            on[cluster] = false;
            change(&mut crowd, cluster, -1.0);
            let void = largest_void(&crowd, &on);
            on[void] = true;
            change(&mut crowd, void, 1.0);
            if void == cluster {
                break;
            }
        }

        // Rank the dots of the start by taking them away, tightest first, and the rest by adding them, biggest
        // void first.
        let mut rank = vec![0usize; cells];
        let mut dots = on.clone();
        let mut dots_crowd = crowd.clone();
        for r in (0..count).rev() {
            let cluster = tightest(&dots_crowd, &dots);
            dots[cluster] = false;
            change(&mut dots_crowd, cluster, -1.0);
            rank[cluster] = r;
        }
        for r in count..cells {
            let void = largest_void(&crowd, &on);
            on[void] = true;
            change(&mut crowd, void, 1.0);
            rank[void] = r;
        }
        rank.iter().map(|&r| (r as f32 + 0.5) / cells as f32).collect()
    })
}

/// How bright a colour looks (0 to 255), for the dithers whose shares depend on it.
pub fn level_of(p: [f32; 3]) -> f32 {
    0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]
}

// Colour spaces.

pub fn linear_of(level: f32) -> f32 {
    let c = (level / 255.0).clamp(0.0, 1.0);
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

pub fn srgb_of(linear: f32) -> f32 {
    let c = linear.clamp(0.0, 1.0);
    255.0 * if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 }
}

/// sRGB levels (0 to 255) in Björn Ottosson's Oklab, where distances follow how different colours look.
pub fn oklab(rgb: [f32; 3]) -> [f32; 3] {
    let [r, g, b] = rgb.map(linear_of);
    let l = (0.412_221_46 * r + 0.536_332_55 * g + 0.051_445_995 * b).cbrt();
    let m = (0.211_903_5 * r + 0.680_699_5 * g + 0.107_396_96 * b).cbrt();
    let s = (0.088_302_46 * r + 0.281_718_85 * g + 0.629_978_7 * b).cbrt();
    [
        0.210_454_26 * l + 0.793_617_8 * m - 0.004_072_047 * s,
        1.977_998_5 * l - 2.428_592_2 * m + 0.450_593_7 * s,
        0.025_904_037 * l + 0.782_771_77 * m - 0.808_675_77 * s,
    ]
}

pub fn distance(a: [f32; 3], b: [f32; 3]) -> f32 {
    (a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2) + (a[2] - b[2]).powi(2)
}

pub fn as_f32(c: [u8; 3]) -> [f32; 3] {
    c.map(f32::from)
}

// Scaling.

/// The picture scaled to a screen `tw` by `th` whose pixels are `aspect` as wide as they're tall, as sRGB levels,
/// its see-through parts on black.
pub fn scale(image: &Image, tw: usize, th: usize, aspect: f32, fit: Fit, filter: Filter) -> Vec<[f32; 3]> {
    scale_at(image, tw, th, aspect, fit, filter, [0.5, 0.5])
}

/// As `scale`, with the part of the picture kept when filling chosen: `at` is how far across and down the cut
/// falls, from 0 (keep the left or top) to 1 (keep the right or bottom).
pub fn scale_at(image: &Image, tw: usize, th: usize, aspect: f32, fit: Fit, filter: Filter, at: [f32; 2]) -> Vec<[f32; 3]> {
    let mut out = vec![[0.0f32; 3]; tw * th];
    if image.width == 0 || image.height == 0 {
        return out;
    }
    let (sw, sh) = (image.width as f32, image.height as f32);
    // The screen's shape in square units, and where on it and from where in the picture the picture goes.
    let (shown_w, shown_h) = (tw as f32 * aspect, th as f32);
    let (mut src, mut dst) = ([0.0, 0.0, sw, sh], [0usize, 0, tw, th]);
    match fit {
        Fit::Stretch => {}
        Fit::Whole => {
            let k = (shown_w / sw).min(shown_h / sh);
            let (w, h) = (((sw * k / aspect).round() as usize).clamp(1, tw), ((sh * k).round() as usize).clamp(1, th));
            dst = [(tw - w) / 2, (th - h) / 2, w, h];
        }
        Fit::Fill => {
            let k = (shown_w / sw).max(shown_h / sh);
            let (w, h) = (shown_w / k, shown_h / k);
            src = [(sw - w) * at[0], (sh - h) * at[1], w, h];
        }
    }
    // In linear light, so that averaging light and dark doesn't come out too dark.
    let linear: Vec<[f32; 3]> = image
        .rgba
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| {
            let alpha = f32::from(p[3]) / 255.0;
            [linear_of(f32::from(p[0])) * alpha, linear_of(f32::from(p[1])) * alpha, linear_of(f32::from(p[2])) * alpha]
        })
        .collect();
    let across = weights(filter, src[0], src[2], dst[2], image.width);
    let down = weights(filter, src[1], src[3], dst[3], image.height);
    // Across first, for each source row, then down.
    let mut wide = vec![[0.0f32; 3]; dst[2] * image.height];
    for y in 0..image.height {
        for (x, taps) in across.iter().enumerate() {
            let mut sum = [0.0f32; 3];
            for &(at, w) in taps {
                let p = linear[y * image.width + at];
                for c in 0..3 {
                    sum[c] += p[c] * w;
                }
            }
            wide[y * dst[2] + x] = sum;
        }
    }
    for (y, taps) in down.iter().enumerate() {
        for x in 0..dst[2] {
            let mut sum = [0.0f32; 3];
            for &(at, w) in taps {
                let p = wide[at * dst[2] + x];
                for c in 0..3 {
                    sum[c] += p[c] * w;
                }
            }
            out[(dst[1] + y) * tw + dst[0] + x] = sum.map(srgb_of);
        }
    }
    out
}

/// For each of `count` new pixels covering `length` old ones from `start`, the old pixels it takes and how much.
fn weights(filter: Filter, start: f32, length: f32, count: usize, size: usize) -> Vec<Vec<(usize, f32)>> {
    let step = length / count as f32;
    // Shrinking, the filter is widened to cover every old pixel; enlarging, it stays its own width.
    let stretch = step.max(1.0);
    let reach = filter.support() * stretch;
    (0..count)
        .map(|i| {
            let centre = start + (i as f32 + 0.5) * step;
            if filter == Filter::Nearest {
                return vec![((centre.floor().max(0.0) as usize).min(size - 1), 1.0)];
            }
            let first = (centre - reach - 0.5).floor().max(0.0) as usize;
            let last = ((centre + reach + 0.5).ceil() as usize).min(size);
            let mut taps: Vec<(usize, f32)> = (first..last).map(|at| (at, filter.weight((at as f32 + 0.5 - centre) / stretch))).filter(|&(_, w)| w != 0.0).collect();
            let total: f32 = taps.iter().map(|t| t.1).sum();
            if taps.is_empty() || total.abs() < 1e-6 {
                return vec![((centre.floor().max(0.0) as usize).min(size - 1), 1.0)];
            }
            for tap in &mut taps {
                tap.1 /= total;
            }
            taps
        })
        .collect()
}

// Finding a palette.

/// A colour seen in the picture, how often, and where in Oklab.
#[derive(Clone, Copy)]
struct Sample {
    rgb: [f32; 3],
    lab: [f32; 3],
    weight: f32,
}

/// The picture's colours, gathered five bits a level, each its colours' average.
fn samples(pixels: &[[f32; 3]]) -> Vec<Sample> {
    let mut bins: std::collections::HashMap<u32, ([f64; 3], u32)> = std::collections::HashMap::new();
    for p in pixels {
        let q = p.map(|v| (v.clamp(0.0, 255.0) as u32) >> 3);
        let entry = bins.entry(q[0] << 10 | q[1] << 5 | q[2]).or_insert(([0.0; 3], 0));
        for c in 0..3 {
            entry.0[c] += f64::from(p[c]);
        }
        entry.1 += 1;
    }
    let mut keys: Vec<u32> = bins.keys().copied().collect();
    keys.sort_unstable();
    keys.into_iter()
        .map(|k| {
            let (sum, n) = bins[&k];
            let rgb = sum.map(|v| (v / f64::from(n)) as f32);
            Sample { rgb, lab: oklab(rgb), weight: n as f32 }
        })
        .collect()
}

/// `count` colours for these samples by median cut in Oklab: the box with most spread split at its median.
fn median_cut(samples: &[Sample], count: usize) -> Vec<[f32; 3]> {
    if samples.is_empty() || count == 0 {
        return vec![[0.0; 3]; count];
    }
    let spread = |b: &[Sample]| -> (f32, usize) {
        let mut best = (0.0, 0);
        for axis in 0..3 {
            let lo = b.iter().map(|s| s.lab[axis]).fold(f32::MAX, f32::min);
            let hi = b.iter().map(|s| s.lab[axis]).fold(f32::MIN, f32::max);
            let weight: f32 = b.iter().map(|s| s.weight).sum();
            let score = (hi - lo) * weight.sqrt();
            if score > best.0 {
                best = (score, axis);
            }
        }
        best
    };
    let mut boxes: Vec<Vec<Sample>> = vec![samples.to_vec()];
    while boxes.len() < count {
        let Some((at, (score, axis))) = boxes.iter().enumerate().filter(|(_, b)| b.len() > 1).map(|(i, b)| (i, spread(b))).max_by(|a, b| a.1.0.total_cmp(&b.1.0)) else {
            break;
        };
        if score <= 0.0 {
            break;
        }
        let mut b = boxes.swap_remove(at);
        b.sort_by(|p, q| p.lab[axis].total_cmp(&q.lab[axis]));
        let total: f32 = b.iter().map(|s| s.weight).sum();
        let mut run = 0.0;
        let mut cut = 1;
        for (i, s) in b.iter().enumerate() {
            run += s.weight;
            if run >= total / 2.0 {
                cut = (i + 1).clamp(1, b.len() - 1);
                break;
            }
        }
        let rest = b.split_off(cut);
        boxes.push(b);
        boxes.push(rest);
    }
    let mut colours: Vec<[f32; 3]> = boxes
        .iter()
        .map(|b| {
            let total: f32 = b.iter().map(|s| s.weight).sum();
            let mut c = [0.0; 3];
            for s in b {
                for i in 0..3 {
                    c[i] += s.rgb[i] * s.weight / total;
                }
            }
            c
        })
        .collect();
    // Fewer colours in the picture than asked for: the rest black, unused.
    colours.resize(count, [0.0; 3]);
    colours
}

/// A palette for the picture: `slots` long, the given colours where a slot has one, the rest found from the picture.
/// `snap` turns a colour into the nearest the hardware's palette holds. With `half` (the Amiga's extra half-brite),
/// each colour also stands for the one it makes.
pub fn find_palette(pixels: &[[f32; 3]], slots: &[Option<[u8; 3]>], snap: &dyn Fn([f32; 3]) -> [u8; 3], half: Option<&dyn Fn([u8; 3]) -> [u8; 3]>) -> Vec<[u8; 3]> {
    let ehb = half.is_some();
    let samples = samples(pixels);
    let free: Vec<usize> = (0..slots.len()).filter(|&i| slots[i].is_none()).collect();
    let mut centres: Vec<[f32; 3]> = slots.iter().map(|s| s.map_or([0.0; 3], as_f32)).collect();
    // With extra half-brite, dark colours can be the half-bright ones of colours twice as bright, so the colours
    // are first found as if they were.
    let seeds = if ehb {
        samples
            .iter()
            .map(|s| {
                let rgb = if s.rgb.iter().all(|&v| v < 128.0) { s.rgb.map(|v| v * 2.0) } else { s.rgb };
                Sample { rgb, lab: oklab(rgb), weight: s.weight }
            })
            .collect()
    } else {
        samples.clone()
    };
    for (&slot, colour) in free.iter().zip(median_cut(&seeds, free.len())) {
        centres[slot] = colour;
    }
    // Lloyd's k-means: each sample to its nearest colour, each free colour moved to its samples' average.
    for _ in 0..16 {
        let mut candidates: Vec<[f32; 3]> = centres.iter().map(|&c| oklab(c)).collect();
        if let Some(half) = half {
            candidates.extend(centres.iter().map(|&c| oklab(as_f32(half(snap(c))))));
        }
        let n = centres.len();
        let mut sums = vec![([0.0f64; 3], 0.0f64); n];
        let mut worst = (0.0f32, None);
        for s in &samples {
            let (best, d) = nearest(&candidates, s.lab);
            if d * s.weight > worst.0 {
                worst = (d * s.weight, Some(s.rgb));
            }
            // A half-bright colour's sample counts towards its full colour at twice its levels.
            let (slot, k) = if best >= n { (best - n, 2.0) } else { (best, 1.0) };
            for c in 0..3 {
                sums[slot].0[c] += f64::from((s.rgb[c] * k).min(255.0) * s.weight);
            }
            sums[slot].1 += f64::from(s.weight);
        }
        let mut moved = 0.0f32;
        let mut reseeded = false;
        for &slot in &free {
            let (sum, w) = sums[slot];
            let next = if w > 0.0 {
                sum.map(|v| (v / w) as f32)
            } else if let (false, Some(colour)) = (reseeded, worst.1) {
                // An unused colour goes where the picture is worst served.
                reseeded = true;
                colour
            } else {
                centres[slot]
            };
            moved = moved.max(distance(next, centres[slot]));
            centres[slot] = next;
        }
        if moved < 0.25 {
            break;
        }
    }
    let mut palette: Vec<[u8; 3]> = centres.into_iter().map(snap).collect();
    // The found colours in order of brightness, round the kept ones.
    let mut found: Vec<[u8; 3]> = free.iter().map(|&i| palette[i]).collect();
    found.sort_by(|a, b| oklab(as_f32(*a))[0].total_cmp(&oklab(as_f32(*b))[0]));
    for (&slot, colour) in free.iter().zip(found) {
        palette[slot] = colour;
    }
    palette
}

/// For a machine that picks its colours from a set (the BBC Micro's 8, the CGA's 16, an Atari's 128): the free places
/// of `palette` chosen again from `pool` so that the picture is served best, each a different colour. Finding colours
/// freely and taking each one's nearest in the set can land two places on the same colour (two reds for a picture
/// with red and orange) and leave a colour the picture needs unused; this swaps colours in and out while that helps.
pub fn choose_from_pool(pixels: &[[f32; 3]], palette: &mut [[u8; 3]], free: &[usize], pool: &[[u8; 3]]) {
    let mut distinct: Vec<[u8; 3]> = Vec::new();
    for &c in pool {
        if !distinct.contains(&c) {
            distinct.push(c);
        }
    }
    // A set as big as a whole colour depth is as good as no set: the colours found are already its own.
    if free.is_empty() || pixels.is_empty() || distinct.is_empty() || distinct.len() > 1024 {
        return;
    }
    // The picture's colours, four bits a level, so that a big picture is quick.
    let mut bins: std::collections::HashMap<u16, ([f64; 3], f32)> = std::collections::HashMap::new();
    for p in pixels {
        let q = p.map(|v| (v.clamp(0.0, 255.0) as u16) >> 4);
        let entry = bins.entry(q[0] << 8 | q[1] << 4 | q[2]).or_insert(([0.0; 3], 0.0));
        for c in 0..3 {
            entry.0[c] += f64::from(p[c]);
        }
        entry.1 += 1.0;
    }
    let samples: Vec<([f32; 3], f32)> = bins.values().map(|(sum, n)| (oklab(sum.map(|v| (v / f64::from(*n)) as f32)), *n)).collect();
    // Each sample's distance from each colour of the set, and from each colour that stays.
    let labs: Vec<[f32; 3]> = distinct.iter().map(|&c| oklab(as_f32(c))).collect();
    let far: Vec<Vec<f32>> = samples.iter().map(|(lab, _)| labs.iter().map(|&c| distance(c, *lab)).collect()).collect();
    let kept: Vec<f32> = samples
        .iter()
        .map(|(lab, _)| (0..palette.len()).filter(|i| !free.contains(i)).map(|i| distance(oklab(as_f32(palette[i])), *lab)).fold(f32::MAX, f32::min))
        .collect();
    let error = |chosen: &[usize]| -> f64 {
        samples.iter().enumerate().map(|(s, (_, w))| f64::from(chosen.iter().map(|&c| far[s][c]).fold(kept[s], f32::min) * w)).sum()
    };
    let place = |c: [u8; 3]| distinct.iter().position(|&d| d == c).unwrap_or(0);
    // Start from the colours found, each the set's nearest; a colour taken twice gives way to the best unused one.
    let mut chosen: Vec<usize> = Vec::with_capacity(free.len());
    for &slot in free {
        let at = place(palette[slot]);
        if !chosen.contains(&at) {
            chosen.push(at);
            continue;
        }
        let spare = (0..distinct.len()).filter(|c| !chosen.contains(c)).min_by(|&a, &b| {
            let mut with_a = chosen.clone();
            with_a.push(a);
            let mut with_b = chosen.clone();
            with_b.push(b);
            error(&with_a).total_cmp(&error(&with_b))
        });
        // A set smaller than the places: the rest can only repeat.
        chosen.push(spare.unwrap_or(at));
    }
    // Then each place tries every other colour of the set, keeping a change that serves the picture better.
    let mut best = error(&chosen);
    for _ in 0..8 {
        let mut better = false;
        for k in 0..chosen.len() {
            for c in 0..distinct.len() {
                if chosen.contains(&c) {
                    continue;
                }
                let was = chosen[k];
                chosen[k] = c;
                let e = error(&chosen);
                if e < best - 1e-9 {
                    best = e;
                    better = true;
                } else {
                    chosen[k] = was;
                }
            }
        }
        if !better {
            break;
        }
    }
    // In order of brightness, as the colours found are.
    let mut colours: Vec<[u8; 3]> = chosen.into_iter().map(|c| distinct[c]).collect();
    colours.sort_by(|a, b| oklab(as_f32(*a))[0].total_cmp(&oklab(as_f32(*b))[0]));
    for (&slot, c) in free.iter().zip(colours) {
        palette[slot] = c;
    }
}

/// The nearest of `colours` (in Oklab) and its distance squared.
pub fn nearest(colours: &[[f32; 3]], lab: [f32; 3]) -> (usize, f32) {
    let mut best = (0, f32::MAX);
    for (i, c) in colours.iter().enumerate() {
        let d = distance(*c, lab);
        if d < best.1 {
            best = (i, d);
        }
    }
    best
}

// Choosing each pixel's value.

/// Bayer's 8x8 ordered dither, thresholds from 0 to 63: each 2x2 block's place (0, 2 / 3, 1) at the finest
/// scale weighs most, so that neighbouring thresholds are far apart.
pub fn bayer(x: usize, y: usize) -> f32 {
    let mut v = 0;
    for bit in 0..3 {
        let (xb, yb) = ((x >> bit) & 1, (y >> bit) & 1);
        v += (((xb ^ yb) << 1) | yb) << (2 * (2 - bit));
    }
    v as f32
}

/// How far the ordered dither moves a level, for a palette of this many colours.
pub fn ordered_spread(colours: usize, strength: f32) -> f32 {
    strength * 255.0 / (colours.max(2) as f32).cbrt()
}

/// Each pixel's colour: the place in `colours` of the one it's given.
pub fn choose(pixels: &[[f32; 3]], width: usize, height: usize, colours: &[[u8; 3]], dither: Dither, strength: f32) -> Vec<u8> {
    let labs: Vec<[f32; 3]> = colours.iter().map(|&c| oklab(as_f32(c))).collect();
    let mut values = vec![0u8; width * height];
    match dither {
        Dither::None => {
            let mut known: std::collections::HashMap<[u32; 3], u8> = std::collections::HashMap::new();
            for (value, p) in values.iter_mut().zip(pixels) {
                *value = *known.entry(p.map(f32::to_bits)).or_insert_with(|| nearest(&labs, oklab(*p)).0 as u8);
            }
        }
        _ if dither.is_diffusion() => {
            let mut work: Vec<[f32; 3]> = pixels.to_vec();
            for y in 0..height {
                // Serpentine: every other row right to left, so the error doesn't drift one way.
                let backwards = y % 2 == 1;
                for i in 0..width {
                    let x = if backwards { width - 1 - i } else { i };
                    let p = work[y * width + x].map(|v| v.clamp(0.0, 255.0));
                    let chosen = nearest(&labs, oklab(p)).0;
                    values[y * width + x] = chosen as u8;
                    let error: [f32; 3] = std::array::from_fn(|c| (p[c] - f32::from(colours[chosen][c])) * strength);
                    dither.spread(&mut work, width, height, x, y, backwards, error, level_of(p));
                }
            }
        }
        _ => {
            let spread = ordered_spread(colours.len(), strength);
            for y in 0..height {
                for x in 0..width {
                    let offset = (dither.threshold(x, y).unwrap_or(0.5) - 0.5) * spread;
                    let p = pixels[y * width + x].map(|v| (v + offset).clamp(0.0, 255.0));
                    values[y * width + x] = nearest(&labs, oklab(p)).0 as u8;
                }
            }
        }
    }
    values
}

/// The average Oklab difference between pixels and what's shown for them.
pub fn average_error(pixels: &[[f32; 3]], rgba: &[u8]) -> f32 {
    if pixels.is_empty() {
        return 0.0;
    }
    let total: f64 = pixels.iter().zip(rgba.as_chunks::<4>().0).map(|(p, q)| f64::from(distance(oklab(*p), oklab([q[0], q[1], q[2]].map(f32::from))).sqrt())).sum();
    (total / pixels.len() as f64) as f32
}

/// A name usable as a label in C and assembler.
pub fn identifier(name: &str) -> String {
    let mut out: String = name.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    if out.is_empty() || out.starts_with(|c: char| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    out
}

// Bringing pictures in.

/// A picture from a PNG, a JPEG, a GIF (its first frame), or any of the older machines' formats Limoniter reads.
pub fn read_picture(name: &str, bytes: &[u8]) -> Result<Image, String> {
    if bytes.starts_with(b"\x89PNG") {
        let (width, height, rgba) = crate::zx_screen::read_png(bytes)?;
        return Ok(Image { width, height, rgba });
    }
    if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return read_jpeg(bytes);
    }
    if is_webp(bytes) {
        return read_webp(bytes);
    }
    let format = crate::pictures::detect(name, bytes).ok_or(crate::i18n::tr("It isn't a picture Limoniter knows: PNG, JPEG, WebP, GIF, IFF and older machines' pictures can be brought in."))?;
    let picture = crate::pictures::decode_named(format, name, bytes)?;
    Ok(Image { width: picture.width, height: picture.height, rgba: picture.rgba })
}

/// Whether the bytes are a WebP picture (a RIFF file of the WEBP kind).
pub fn is_webp(bytes: &[u8]) -> bool {
    bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP"
}

/// A WebP picture, lossy or lossless, with or without alpha (the first frame of an animated one), as RGBA.
pub fn read_webp(bytes: &[u8]) -> Result<Image, String> {
    let bad = |e: image_webp::DecodingError| crate::i18n::tf!("This isn't a WebP picture Limoniter can read: {e}");
    let mut decoder = image_webp::WebPDecoder::new(std::io::Cursor::new(bytes)).map_err(bad)?;
    let (width, height) = decoder.dimensions();
    let size = decoder.output_buffer_size().ok_or_else(|| crate::i18n::tr("This WebP picture is too big.").to_string())?;
    let mut buf = vec![0u8; size];
    decoder.read_image(&mut buf).map_err(bad)?;
    let (width, height) = (width as usize, height as usize);
    let rgba = if decoder.has_alpha() { buf } else { buf.as_chunks::<3>().0.iter().flat_map(|p| [p[0], p[1], p[2], 255]).collect() };
    Ok(Image { width, height, rgba })
}

pub(crate) fn read_jpeg(bytes: &[u8]) -> Result<Image, String> {
    use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
    let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(bytes), options);
    let rgba = decoder.decode().map_err(|e| crate::i18n::tf!("The JPEG couldn't be read: {e:?}"))?;
    let (width, height) = decoder.dimensions().ok_or(crate::i18n::tr("The JPEG has no size."))?;
    if rgba.len() < width * height * 4 {
        return Err(crate::i18n::tr("The JPEG ended early.").into());
    }
    Ok(Image { width, height, rgba })
}

#[cfg(test)]
mod dither_tests {
    use super::*;

    #[test]
    fn every_kernel_passes_on_what_it_says() {
        for d in Dither::ALL {
            let Some((kernel, divisor)) = d.kernel() else { continue };
            let total: u32 = kernel.iter().map(|k| k.2).sum();
            let expected = if d == Dither::Atkinson { divisor * 6 / 8 } else { divisor };
            assert_eq!(total, expected, "{d:?}");
            // Only to pixels still to come: on the row, to the right; below, anywhere.
            assert!(kernel.iter().all(|&(dx, dy, _)| dy > 0 || dx > 0), "{d:?}");
        }
        assert!(Dither::Ostromoukhov.kernel().is_none() && Dither::Ostromoukhov.is_diffusion());
    }

    #[test]
    fn spreading_backwards_mirrors_it() {
        let mut forwards = vec![[0.0f32; 3]; 7 * 3];
        let mut backwards = forwards.clone();
        Dither::Stucki.spread(&mut forwards, 7, 3, 3, 0, false, [42.0, 0.0, 0.0], 100.0);
        Dither::Stucki.spread(&mut backwards, 7, 3, 3, 0, true, [42.0, 0.0, 0.0], 100.0);
        for y in 0..3 {
            for x in 0..7 {
                assert_eq!(forwards[y * 7 + x], backwards[y * 7 + 6 - x]);
            }
        }
        assert_eq!(forwards[3 + 1][0], 8.0);
    }

    #[test]
    fn the_ostromoukhov_table_is_whole() {
        assert_eq!(OSTROMOUKHOV.len(), 256 / 2);
        assert!(OSTROMOUKHOV.iter().all(|r| r.iter().sum::<u32>() > 0));
        // Its shares always add up to everything, and a level and its opposite share alike.
        for level in 0..256 {
            let [a, b, c] = ostromoukhov_shares(level as f32);
            assert!((a + b + c - 1.0).abs() < 1e-5);
            assert_eq!([a, b, c], ostromoukhov_shares((255 - level) as f32));
        }
        // Spot checks against the paper's Appendix I: level 0 is 13, 0, 5; level 11 is 501, 224, 211.
        assert_eq!(OSTROMOUKHOV[0], [13, 0, 5]);
        assert_eq!(OSTROMOUKHOV[11], [501, 224, 211]);
        assert_eq!(OSTROMOUKHOV[127], [4, 1, 1]);
    }

    fn ranks(texture: &[f32]) -> Vec<usize> {
        let mut seen: Vec<usize> = texture.iter().map(|t| (t * 4096.0 - 0.5).round() as usize).collect();
        seen.sort_unstable();
        seen
    }

    #[test]
    fn both_noise_textures_hold_every_rank_once() {
        for texture in [blue_noise(), void_and_cluster()] {
            assert_eq!(texture.len(), 4096);
            assert_eq!(ranks(texture), (0..4096).collect::<Vec<_>>());
        }
        assert_ne!(blue_noise(), void_and_cluster());
    }

    /// How uneven the dots of a texture are: the biggest empty circle's radius when the darkest `share` of cells are lit
    /// (wrapping round the edges), found by the distance from each cell to its nearest lit one.
    fn biggest_gap(texture: &[f32], share: f32) -> f32 {
        let lit: Vec<(isize, isize)> = (0..4096).filter(|&i| texture[i] < share).map(|i| ((i % 64) as isize, (i / 64) as isize)).collect();
        let wrap = |d: isize| d.abs().min(64 - d.abs());
        (0..4096)
            .map(|i| {
                let (x, y) = ((i % 64) as isize, (i / 64) as isize);
                lit.iter().map(|&(a, b)| ((wrap(x - a).pow(2) + wrap(y - b).pow(2)) as f32).sqrt()).fold(f32::MAX, f32::min)
            })
            .fold(0.0, f32::max)
    }

    #[test]
    fn void_and_cluster_leaves_no_big_gaps() {
        let texture = void_and_cluster();
        // A quarter lit: evenly spaced dots would be two apart, so no place should be much more than that from one.
        let bayer_texture: Vec<f32> = (0..4096).map(|i| (bayer(i % 8, (i / 64) % 8) + 0.5) / 64.0).collect();
        let (ours, theirs) = (biggest_gap(texture, 0.25), biggest_gap(&bayer_texture, 0.25));
        assert!(ours <= 3.0 && ours <= theirs + 1.0, "{ours} against Bayer's {theirs}");
        // And no 2x2 block of it is all among the darkest quarter, which would be a clump.
        for y in 0..64 {
            for x in 0..64 {
                let at = |dx: usize, dy: usize| texture[((y + dy) % 64) * 64 + (x + dx) % 64];
                assert!(!(at(0, 0) < 0.25 && at(1, 0) < 0.25 && at(0, 1) < 0.25 && at(1, 1) < 0.25), "a clump at {x}, {y}");
            }
        }
        // Built once, and quickly.
        let started = std::time::Instant::now();
        let _ = void_and_cluster();
        assert!(started.elapsed().as_millis() < 100);
    }

    #[test]
    fn thresholds_are_only_for_the_patterned_kinds() {
        for d in Dither::ALL {
            let t = d.threshold(5, 9);
            assert_eq!(t.is_some(), matches!(d, Dither::Ordered | Dither::BlueNoise | Dither::VoidAndCluster), "{d:?}");
            assert!(!(d.is_diffusion() && t.is_some()));
            if let Some(t) = t {
                assert!((0.0..=1.0).contains(&t));
                // They repeat every 64.
                assert_eq!(d.threshold(5 + 64, 9 + 128), Some(t));
            }
            assert!(!d.note().is_empty() && !d.name().is_empty());
        }
    }

    #[test]
    fn every_dither_keeps_the_average_of_a_grey_ramp() {
        let (width, height) = (128, 64);
        let pixels: Vec<[f32; 3]> = (0..width * height).map(|i| [((i % width) * 255 / (width - 1)) as f32; 3]).collect();
        let mean = |p: &[[f32; 3]]| p.iter().map(|c| f64::from(c[0])).sum::<f64>() / p.len() as f64;
        // The patterns move each pixel's level and then take the nearest colour in Oklab, where the middle of
        // black and white is brighter than half, so they all come out lighter than the input by the same amount;
        // the diffusing kinds correct for it and keep the average.
        let mut bayer_mean = None;
        for d in Dither::ALL {
            if d == Dither::None {
                continue;
            }
            // The patterns' strength is scaled for palettes of many colours; with two, this makes them span the range.
            let strength = if d.is_diffusion() { 1.0 } else { 2f32.cbrt() };
            let values = choose(&pixels, width, height, &[[0, 0, 0], [255, 255, 255]], d, strength);
            let shown: Vec<[f32; 3]> = values.iter().map(|&v| [f32::from(v) * 255.0; 3]).collect();
            let (before, after) = (mean(&pixels) / 255.0, mean(&shown) / 255.0);
            if d.is_diffusion() {
                assert!((before - after).abs() < 0.03, "{d:?}: {before} became {after}");
            } else {
                let expected = *bayer_mean.get_or_insert(after);
                assert!((expected - after).abs() < 0.03, "{d:?}: {after}, but Bayer's {expected}");
            }
        }
    }
}

#[cfg(test)]
mod webp_tests {
    /// A small WebP, lossless, with a see-through corner.
    fn sample() -> Vec<u8> {
        let mut rgba = Vec::new();
        for y in 0..4u8 {
            for x in 0..6u8 {
                rgba.extend_from_slice(&[x * 40, y * 60, 200, if x == 0 && y == 0 { 0 } else { 255 }]);
            }
        }
        let mut out = Vec::new();
        image_webp::WebPEncoder::new(&mut out).encode(&rgba, 6, 4, image_webp::ColorType::Rgba8).unwrap();
        out
    }

    #[test]
    fn a_webp_is_read_wherever_pictures_are() {
        let bytes = sample();
        assert!(super::is_webp(&bytes));
        // Backdrops, picture themes and the converters.
        let image = super::read_picture("x.webp", &bytes).unwrap();
        assert_eq!((image.width, image.height), (6, 4));
        assert_eq!(&image.rgba[..4], &[0, 0, 200, 0], "its alpha kept");
        assert_eq!(&image.rgba[4 * 7..4 * 8], &[40, 60, 200, 255]);
        // The picture viewer and the converters' detection.
        assert_eq!(crate::pictures::detect("x.webp", &bytes), Some(crate::pictures::Format::Webp));
        let picture = crate::pictures::decode(crate::pictures::Format::Webp, &bytes).unwrap();
        assert_eq!((picture.width, picture.height), (6, 4));
        assert!(super::read_webp(b"RIFF\x10\0\0\0WEBPnonsense").is_err(), "a broken one says so");
    }
}
