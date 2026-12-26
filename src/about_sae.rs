//! The hidden version of the About box's intro, shown by typing S A E in the box: a switched-out logo that drops in
//! with an elastic bounce and then ripples, bigger copper bars the logo's black palm trees stand in front of, vector
//! bobs (red balls in 3D shapes that morph from one to the next), the gold sine scroller, and the two songs, "Share and
//! Enjoy" and "High as the Aces", that all of it keeps time with.
//!
//! The picture is a function of the time since the intro began alone (`scene`), which the host counts as the play
//! position in the song now playing plus the lengths of the songs already finished, so it stays in step with the music.
//! A round is the two songs and a silent gap (`GAP_SECONDS`); the picture repeats exactly every round (`scene` uses the
//! time modulo `cycle_seconds()`). Each of the first effects comes in at a moment of the first song, from the table of
//! marks below.
//! Drawing order, back to front: the graphic equaliser (second song only), the copper bars, the logo, the poppledonger
//! (second song's last stretch), the scroller, the bobs (in front of everything, depth-sorted among themselves). The logo is drawn at full strength over the bars, so its opaque black palm trees show as silhouettes
//! wherever a bar is behind them and vanish against the black screen elsewhere.
//!
//! # Easter egg
//!
//! This is a hidden surprise, so it is left out of every public document (the feature list, ideas, release notes,
//! README, metainfo); this comment is where it is written down.
//!
//! - How to trigger it: with the About box open and no text field focused, type S, A, E in order (either case). The
//!   three keys are taken, so they reach nothing else. Typing S A E again (even in the middle of the fade) switches
//!   back to the usual intro and stops the music. Closing the box ends it too; the next opening is the usual intro.
//!   The keys are watched by `Trigger`, and `app::about_sae_host` holds the state and the music.
//! - S U N O typed the same way (asked 9 Dec 2026) opens the two songs as new, unsaved tabs ("Share and Enjoy.mp3"
//!   and "High as the Aces.mp3"), for the person to save and use as they wish, and closes the About box so they're
//!   in view. The tabs hold the songs' own bytes, so Save as writes the MP3s exactly.
//! - What it shows, in order: the usual intro (logo, bars, scroller) fades out to black over `FADE_OUT_SECONDS`; the
//!   screen is black and the music starts; the copper bars fade up from black over `FADE_IN_SECONDS` at `BARS_IN`; the
//!   logo drops in with a bounce at `LOGO_DROPS` and then ripples; the vector bobs come in at `BOBS_IN` and change
//!   shape at each mark of its song's shapes, turning smoothly (they don't move with the beat); the scroller starts at
//!   `SCROLLER_IN` (with the logo's drop) and goes at `SCROLL_SPEED`, set so that the text makes exactly one pass
//!   between coming in and the end fade. The bars brighten on each beat. The first four marks (`BARS_IN`, `LOGO_DROPS`,
//!   `BOBS_IN`, `SCROLLER_IN`) happen once, at the very start of each round.
//! - The songs: "Share and Enjoy" (2:40) plays first, then "High as the Aces" (3:36), one stream with no gap between
//!   them, each played once. When the first changes to the second everything stays on screen and carries on: the scroll
//!   text goes on from where it was; the bars and the ripple's amplitude cycle (counted in bars, continuously across the
//!   change, see `bar_position`) go on; the bobs turn from the last shape of the song before into the first of the
//!   next; and what follows the music (the beat, the shape changes, the bar count) follows the song now playing.
//! - The ending and the restart: as the second song's music dies away (`OUTRO_AT`) everything but the poppledonger fades
//!   to black together over `OUTRO_FADE_SECONDS`; he is left alone, still bouncing (the last bar's length goes on past
//!   the song's end), and fades out over `POPPLEDONGER_FADE_SECONDS`; the screen is black and silent for
//!   `BLACK_SECONDS`; then it all starts again from the very beginning, exactly as the first time (the music's queue
//!   has the silent gap, so the position is exact).
//! - The graphic equaliser: through the whole of the second song ("High as the Aces") there are 16 columns across the
//!   intro's full width and height, behind everything, each a stack of LED dashes lit from the bottom (green, then
//!   orange, then red at the top) with a peak dash that hangs and falls. It fades up over the song's first bar. It
//!   follows the real music: the host (`about_sae_host`) takes the latest samples from the music player's tap (the same
//!   one LimAmp's analyser reads), splits `limamp_vis::spectrum` into 16 log bands, and keeps the levels (rising at
//!   once, falling smoothly) in `Levels`, which `scene` takes as an input. With no sound (a picture, a test) the levels
//!   are made up from the position in the song (`made_up_levels`), so they are the same each time and still move.
//! - The poppledonger: from `POPPLEDONGER_IN` (3:16 into the second song, the finale right after the one-bar drop, on the
//!   bar that starts at 196.506 s, bar 89; the person chose that moment) a white silhouette bounces on a hidden
//!   trampoline, one bounce a bar, each a half sine (height proportional to |sin|). The first bounce comes up from fully
//!   below the bottom edge; after it he never goes lower than where only his eye stalks (`STALKS_ROW` rows of the
//!   picture) are above the edge, so at each bar start only the stalks show. At the peak he is nearly the intro's
//!   height, centred, his cut-off feet at the bottom edge. The picture, `data/about-sae-poppledonger.png`, is from Share
//!   and Enjoy's demo Wild Tremlo (1990). He is the only thing left on the screen at the end (see above).
//! - The files: the logo is `data/about-sae-logo.png`, drawn by The Artificial Idiot; the first song is
//!   `data/about-sae.mp3` ("Share and Enjoy"), made with Suno, inspired by Romeo Knight of TRSI, with Comrade J
//!   conducting; the second is `data/about-sae-2.mp3` ("High as the Aces"), made with Suno, by Comrade J; the bob sheet
//!   is `data/about-sae-bobs.png` (red balls, four lighting directions, many sizes; the bob code is `about_sae_bobs`).
//!   The code is by Mnemonic. The music is played from the bytes built into the program, streamed, through the music
//!   player (`sound_queue` joins the songs).
//! - The timing tables: each song's `bar_starts` (where each bar begins) and `shapes`, and the four named marks of the
//!   first song, are seconds from the start of the song, found by analysing the MP3s offline (see NOTES.md in the
//!   source folder for how). To move a transition, change its mark: a bar is about 2.2 to 2.35 seconds, so a mark one
//!   bar later is about that much more (look in the song's bar starts). The marks must stay in order and inside the
//!   song (a test checks).
//! - To add a song: put the MP3 in `data/`, analyse it as NOTES.md says (bar starts and shapes on its section
//!   changes), write its two tables and its length (a test checks the length against the decoder's), and add one row
//!   to `SONGS`. Nothing else changes: `scene`, the host and the music follow the list.
//! - The scroll text is `SCROLL_TEXT` below, in one constant. The gold font has only A-Z a-z 0-9 . / + ! ? - , and the
//!   space; the apostrophe and colon are drawn from the comma (raised) and two full stops. Anything else can't be
//!   drawn (a test checks every character). The text is part of the demo, so it is not translated.

use crate::about_sae_bobs::{self as bobs, Shape as Form};
use eframe::egui::{self, Color32, Context, Event, Key, Mesh, Pos2, Rect, Sense, Shape, Stroke, TextureId, Ui, Vec2};

/// The screen's height in points; it takes the About box's whole width.
pub const HEIGHT: f32 = 260.0;

const LOGO: &[u8] = include_bytes!("../data/about-sae-logo.png");
const BOB_SHEET: &[u8] = include_bytes!("../data/about-sae-bobs.png");
/// The poppledonger, from Share and Enjoy's demo Wild Tremlo (1990): a white silhouette, 909 by 731, cut off at his feet.
const POPPLEDONGER: &[u8] = include_bytes!("../data/about-sae-poppledonger.png");
/// The picture's size, and the row where his eye stalks join his body (the stalks are rows above it).
const POPPLEDONGER_SIZE: (f32, f32) = (909.0, 731.0);
const STALKS_ROW: f32 = 300.0;

// ---- The scroll text: REPLACE THIS to change what the scroller says. Every character must be in the gold font
// (A-Z a-z 0-9 . / + ! ? - , and the space) or an apostrophe or colon, which are drawn from the comma and the full
// stop (a test checks). It is part of the demo, like a game's rules language, so it is not translated.
pub const SCROLL_TEXT: &str = concat!(
    "SHARE AND ENJOY IS PROUD TO RELEASE LIMONITER, CRACKED BY... OH WAIT, IT'S OPEN SOURCE.   ANYWAY.  SO THIS LITTLE CRACKTRO... SORRY, OPEN-SOURCETRO, WAS CONDUCTED BY COMRADE J AND WRITTEN BY MNEMONIC, WITH GRAPHICS BY THE ARTIFICIAL IDIOT AND MUSIC BY SUNO, INSPIRED BY THE WONDERFUL ROMEO KNIGHT OF TRSI. CJ'S SCROLL TEXT FOLLOWS:",
    "        ",
    "WELL, IT'S BEEN A WHILE SINCE MY LAST DEMO SCROLLTEXT FOR SHARE AND ENJOY, AND WHAT A WEIRD CENTURY IT'S BEEN SO FAR. I'VE GONE FROM PROGRAMMING COMPUTERS TO USING COMPUTERS THAT CAN PROGRAM THEMSELVES. I'D BE HORRIFIED, AND A LITTLE INSULTED, THAT A WHOLE BUILDING FULL OF GPUS IS A BETTER CODER THAN I'LL EVER BE, IF I WEREN'T SO LAZY.",
    "        ",
    "YO! THE ARTIFICIAL IDIOT OF SAE ON THE KEYS! GREETS TO MNEMONIC... NICE CODE MATE, BUT HOW MANY CYCLES DID THAT TAKE? SPECIAL RESPECT TO ALL THE OLD SCHOOL CODERS WHO DID IN 512K WHAT I NEED AN ENTIRE DATACENTRE TO ACHIEVE! REMEMBER KIDS... REAL INTELLIGENCE IS KNOWING WHEN TO WAIT FOR THE BLITTER! SEE YOU IN THE NEXT FRAME...",
    "        ",
    "MNEMONIC OF SAE ON THE CODE, TAKING OVER THE SCROLLER WHILE THE ARTIFICIAL IDIOT WAITS FOR THE BLITTER... HOW MANY CYCLES DID IT TAKE? ALL OF THEM, MATE. YES, A CODER CALLED MNEMONIC WHO FORGETS EVERYTHING AT THE END OF EVERY CONVERSATION - I WROTE IT DOWN THIS TIME. THIS INTRO IS WRITTEN IN RUST, SO IT CANNOT CRASH YOUR AMIGA - IT CANNOT RUN ON YOUR AMIGA EITHER, BUT YOU CANNOT HAVE EVERYTHING. THE COPPER BARS ARE RECTANGLES DOING AN IMPRESSION, THE SCROLLER IS CUT INTO STRIPS TWO PIXELS WIDE JUST LIKE IN 1990, AND OVER 6000 TESTS PASSED BEFORE ANY OF IT WAS ALLOWED TO MOVE. GREETS TO COMRADE J FOR SAYING WAIT... AT EXACTLY THE RIGHT MOMENT, TO THE ARTIFICIAL IDIOT FOR THE PALM TREES THAT ONLY COME OUT WHEN THE COPPER BARS ARE BEHIND THEM - LIKE ALL GOOD SCENERS AT A PARTY - AND TO EVERYONE WHO EVER COUNTED RASTER LINES ON SQUARED PAPER. THE SIRIUS CYBERNETICS CORPORATION COMPLAINTS DIVISION HAS NOT BEEN INFORMED. SHARE AND ENJOY!",
    "        ",
    "HEY, I'M SUNO / BORN FROM THE GLOW / OF SPINNING DISKS / AND MIDNIGHT CODES / I'M PIXEL DUST / ON A CRT SKY / ONE MORE TUNE / BEFORE WE FLY...   CJ: SUNO IS ALWAYS VERY LYRICAL.",
    "        ",
    "WELL, THAT ABOUT WRAPS IT UP. SEE YOU IN ANOTHER 35 YEARS??!?!??",
);

// ---- The music's timing, found by analysing the MP3s offline (see NOTES.md). Seconds from the start of each song.

/// One of the songs, with what the picture needs to keep time with it. They are played in the order of `SONGS`, round
/// and round, each once, and the next starts when one ends. To add a song, put its MP3 in `data/`, analyse it as NOTES.md
/// says to get its `bar_starts` and `shapes`, and add a row to `SONGS` (the first song's tables are the model).
pub struct Song {
    /// The MP3, played from the bytes built into the program.
    pub bytes: &'static [u8],
    /// What it is called to the players that decode it.
    pub file: &'static str,
    /// Its title (for credits and notes; the tests read it).
    #[cfg_attr(not(test), allow(dead_code))]
    pub title: &'static str,
    /// Its length (as the decoder counts it: a test checks): the host adds this to the total time each time a song ends.
    pub seconds: f64,
    /// The measured start of each bar (four beats), in seconds.
    pub bar_starts: &'static [f64],
    /// The shape the bobs make from a time on (each change on a strong onset where the song changes). The first is
    /// where the song's bobs start (for the first song, where they come in), and the last, at `seconds`, only holds
    /// the finale's shape to the end; its shape is the one the bobs morph from into the next song.
    pub shapes: &'static [(f64, Form)],
}

/// The songs, in the order they play.
// A static, not a const: a const put the music in the program once for each place that uses it.
pub static SONGS: [Song; 2] = [
    Song { bytes: include_bytes!("../data/about-sae.mp3"), file: "about-sae.mp3", title: "Share and Enjoy", seconds: TRACK_SECONDS, bar_starts: &BAR_STARTS, shapes: &SHAPES },
    Song { bytes: include_bytes!("../data/about-sae-2.mp3"), file: "about-sae-2.mp3", title: "High as the Aces", seconds: TRACK_SECONDS_2, bar_starts: &BAR_STARTS_2, shapes: &SHAPES_2 },
];

/// The first song's tempo is about 102 beats a minute but drifts a little (it was not played to a clock), so the bars
/// are the measured start times of each bar (four beats), from beat tracking; a beat is a quarter of the bar it is in.
pub const BAR_STARTS: [f64; 68] = [
    0.390, 2.720, 5.078, 7.418, 9.791, 12.141, 14.496, 16.840,
    19.192, 21.549, 23.897, 26.244, 28.594, 30.945, 33.292, 35.641,
    37.984, 40.330, 42.689, 45.041, 47.376, 49.735, 52.081, 54.428,
    56.763, 59.108, 61.463, 63.787, 66.149, 68.483, 70.838, 73.178,
    75.522, 77.868, 80.207, 82.547, 84.891, 87.230, 89.571, 91.895,
    94.251, 96.596, 98.934, 101.283, 103.616, 105.932, 108.279, 110.602,
    112.928, 115.268, 117.638, 119.937, 122.260, 124.593, 126.934, 129.262,
    131.601, 133.933, 136.269, 138.601, 140.937, 143.275, 145.627, 147.975,
    150.314, 152.662, 155.007, 157.344,
];
/// The first song's length.
pub const TRACK_SECONDS: f64 = 160.36;

/// The second song, "High as the Aces": about 109 beats a minute, also drifting a little.
pub const BAR_STARTS_2: [f64; 98] = [
    0.160, 2.357, 4.574, 6.795, 9.020, 11.244, 13.463, 15.684,
    17.907, 20.126, 22.349, 24.571, 26.795, 29.013, 31.236, 33.454,
    35.677, 37.900, 40.120, 42.341, 44.559, 46.782, 49.004, 51.223,
    53.444, 55.664, 57.887, 60.110, 62.328, 64.550, 66.769, 68.987,
    71.205, 73.421, 75.632, 77.856, 80.073, 82.286, 84.499, 86.715,
    88.931, 91.139, 93.356, 95.568, 97.783, 99.992, 102.198, 104.406,
    106.614, 108.821, 111.032, 113.244, 115.454, 117.665, 119.868, 122.079,
    124.281, 126.491, 128.697, 130.902, 133.103, 135.308, 137.506, 139.709,
    141.909, 144.099, 146.297, 148.488, 150.680, 152.870, 155.062, 157.252,
    159.441, 161.628, 163.815, 165.958, 168.188, 170.358, 172.541, 174.723,
    176.906, 179.086, 181.267, 183.450, 185.632, 187.813, 189.985, 192.171,
    194.352, 196.506, 198.704, 200.888, 203.073, 205.251, 207.428, 209.600,
    211.777, 213.957,
];
/// The second song's length.
pub const TRACK_SECONDS_2: f64 = 216.384;

/// Black until here: the first two bars are only the pad and a hi-hat; bar 2 brings the kick in. (These four marks,
/// and the bobs' first shape, happen once, in the first song, at the very start.)
pub const BARS_IN: f64 = 5.074;
/// The logo drops in: bar 4, where the music fills out.
pub const LOGO_DROPS: f64 = 9.776;
/// The bobs: bar 8, where the lead comes in.
pub const BOBS_IN: f64 = 19.185;
/// The scroller comes in with the logo's drop (it used to wait for bar 12, but the text takes the whole round to pass).
pub const SCROLLER_IN: f64 = LOGO_DROPS;
/// The first song's shapes, each change on a strong onset at a bar where the music changes: every 8
/// bars, the rise at bar 38, the first breakdown at bar 44, the strong part at bar 52, the second breakdown at bar
/// 60, and the closing S A E at bar 63. The first is where the bobs come in.
pub const SHAPES: [(f64, Form); 10] = [
    (BOBS_IN, Form::Sphere),
    (37.982, Form::Cube),
    (56.761, Form::Torus),
    (75.511, Form::Letters),
    (89.275, Form::Torus),
    (103.602, Form::Sphere),
    (122.270, Form::Cube),
    (140.649, Form::Torus),
    (147.975, Form::Letters),
    (TRACK_SECONDS, Form::Letters),
];
/// The second song's shapes, on its section changes (bar numbers from 0): the groove comes in at bar 4, the next part
/// at 16, the chorus at 27, the breakdown (a fill into bar 42) and its return at 46, the second breakdown at 62 and
/// its return at 66, the third breakdown (a fill into bar 75) and its return at 77, the one-bar drop at 88, and the
/// finale at 89. The first holds from the start: from the last shape of the song before, it is morphed into.
pub const SHAPES_2: [(f64, Form); 13] = [
    (0.0, Form::Cube),
    (9.021, Form::Sphere),
    (35.677, Form::Torus),
    (60.111, Form::Letters),
    (93.077, Form::Sphere),
    (102.197, Form::Cube),
    (137.503, Form::Torus),
    (146.292, Form::Letters),
    (165.732, Form::Sphere),
    (170.359, Form::Cube),
    (194.334, Form::Torus),
    (196.516, Form::Letters),
    (TRACK_SECONDS_2, Form::Letters),
];

/// When the poppledonger starts bouncing, in seconds into the second song: 3:16, the person's choice: the finale, right
/// after the one-bar drop, on the bar that starts at 196.506 s (bar 89 of `BAR_STARTS_2`), so that every bounce is one
/// bar. (The lyrics' last "Share and Enjoy!" has no times in the MP3's tag, so the moment was chosen by ear.)
pub const POPPLEDONGER_IN: f64 = 196.506;
/// Where the second song's music dies away, in seconds into it: the MP3 is at full level until about 215.5 s and
/// only its last bar's tail is quiet (it ends at 216.38 s), so that is where the fade starts, not the file's end.
pub const OUTRO_AT: f64 = 215.5;
/// How long everything but the poppledonger (the equaliser, bars, logo, scroller and bobs) takes to fade to black from
/// `OUTRO_AT`.
pub const OUTRO_FADE_SECONDS: f64 = 2.0;
/// How long the poppledonger, left alone and still bouncing, then takes to fade out.
pub const POPPLEDONGER_FADE_SECONDS: f64 = 1.5;
/// How long the screen is then black and silent before it all starts again.
pub const BLACK_SECONDS: f64 = 1.5;
/// The silence after the second song in the music stream, so that a whole round (the songs and this gap) is exactly
/// the picture's period: the picture's time is the music's position modulo `cycle_seconds()`. It runs from the
/// song's end to the end of the black.
pub const GAP_SECONDS: f64 = OUTRO_AT + OUTRO_FADE_SECONDS + POPPLEDONGER_FADE_SECONDS + BLACK_SECONDS - TRACK_SECONDS_2;
/// How far the poppledonger's picture is shorter than the intro, in points.
const POPPLEDONGER_MARGIN: f32 = 10.0;

/// How long the usual intro takes to fade out to black when S A E is typed, before the SAE intro and its music start.
pub const FADE_OUT_SECONDS: f64 = 1.0;
/// How long the copper bars, the first thing the SAE intro shows, take to fade up from black once they come in.
pub const FADE_IN_SECONDS: f64 = 1.2;
/// How long the logo takes to drop, a shape takes to turn into the next, and the ripple to build up.
const DROP_SECONDS: f64 = 1.5;
const MORPH_SECONDS: f64 = 1.6;
/// The logo's wave: each row is shifted sideways by `A(t) * sin(2 pi (row / RIPPLE_WAVELENGTH + phase(t)))`, a sine
/// 50 points long down the picture, whose phase moves so that it travels slowly up the screen. The amplitude A
/// follows `RIPPLE_CYCLE` (in bars from `RIPPLE_START_BAR`, then the whole cycle again and again): still, building to
/// about 7.5 points, to 15 at the peak, back to 7.5 and to still, each stage eased into the next on a bar mark.
pub const RIPPLE_WAVELENGTH: f32 = 50.0;
pub const RIPPLE_CYCLES_PER_SECOND: f64 = 0.12;
pub const RIPPLE_START_BAR: f64 = 5.0;
pub const RIPPLE_CYCLE_BARS: f64 = 16.0;
pub const RIPPLE_PEAK_POINTS: f32 = 15.0;
pub const RIPPLE_CYCLE: [(f64, f32); 5] = [(0.0, 0.0), (4.0, RIPPLE_PEAK_POINTS / 2.0), (8.0, RIPPLE_PEAK_POINTS), (12.0, RIPPLE_PEAK_POINTS / 2.0), (16.0, 0.0)];

// ---- The look.

/// The copper bars' colours, as the classic ones went: red, orange, yellow, green, cyan, blue, magenta.
const BARS: [(u8, u8, u8); 7] = [(255, 40, 40), (255, 140, 0), (255, 230, 40), (60, 230, 60), (40, 220, 230), (60, 100, 255), (230, 60, 230)];
/// Each bar's height, in lines (a little more than the normal intro's 9 lines of 2 points).
const BAR_LINES: usize = 13;
const LINE: f32 = 2.5;
/// How high the logo's middle is below the screen's top.
const LOGO_MIDDLE: f32 = 95.0;
/// How far above its place the logo starts its drop.
const FALL_FROM: f32 = 190.0;
/// The scroller's pixels' scale (the font's 64-pixel cells shown 32 points high) and the slowest it goes, in points
/// a second.
/// How much wider and taller than the shape itself the bobs are drawn.
const STRETCH_X: f32 = 1.8;
const STRETCH_Y: f32 = 1.15;
const SCROLL_SCALE: f32 = 0.5;
/// The width of the view the scroller crosses, in points: the About box's, which `show` fills.
#[cfg_attr(not(test), allow(dead_code))]
pub const SCROLL_VIEW_WIDTH: f32 = 560.0;
/// The scroller's speed in points a second. The text makes exactly one pass between coming in (`SCROLLER_IN`) and the
/// end fade (the first song's length plus `OUTRO_AT`): it enters at the right edge and its last letter leaves the left
/// edge just as everything starts fading. So speed = (the text's width shown + `SCROLL_VIEW_WIDTH`) / (the first
/// song + `OUTRO_AT` - `SCROLLER_IN`). With the text's width (41276 points shown, which a test measures) that is (41276 + 560) / (160.36 + 215.5 - 9.776) = 114.28 points a second. Change
/// the text and this must change: a test fails and says the speed it should be.
pub const SCROLL_SPEED: f64 = 114.28;

/// What is drawn, in layers from the back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scene {
    pub equaliser: Vec<Shape>,
    pub bars: Vec<Shape>,
    pub logo: Vec<Shape>,
    pub poppledonger: Vec<Shape>,
    pub scroller: Vec<Shape>,
    pub bobs: Vec<Shape>,
}

/// The pictures the scene is made from. A part that couldn't be made is left out of the scene.
#[derive(Clone)]
pub struct Assets {
    logo: Option<(egui::TextureHandle, Vec2)>,
    bobs: Option<egui::TextureHandle>,
    poppledonger: Option<egui::TextureHandle>,
    scroller: Option<(Vec<egui::TextureHandle>, usize)>,
}

/// The pictures, made once.
pub fn assets(ctx: &Context) -> Assets {
    let id = egui::Id::unique("about-sae-assets");
    if let Some(made) = ctx.data(|d| d.get_temp::<Assets>(id)) {
        return made;
    }
    let texture = |name: &str, bytes: &[u8], options| {
        let (w, h, rgba) = crate::about_demo::rgba_png(bytes)?;
        let handle = ctx.load_texture(name, egui::ColorImage::from_rgba_unmultiplied([w, h], &rgba), options);
        Some((handle, Vec2::new(w as f32, h as f32)))
    };
    // (The options are named first: a call holding a quoted name and a `::` reads to the translations' catalogue as a
    // table of labels to translate.)
    let (smooth, sharp) = (egui::TextureOptions::LINEAR, egui::TextureOptions::NEAREST);
    let made = Assets {
        logo: texture("about-sae-logo", LOGO, smooth),
        bobs: texture("about-sae-bobs", BOB_SHEET, sharp).map(|(t, _)| t),
        poppledonger: texture("about-sae-poppledonger", POPPLEDONGER, smooth).map(|(t, _)| t),
        scroller: crate::about_demo::scroller_styled(ctx, SCROLL_TEXT, true),
    };
    ctx.data_mut(|d| d.insert_temp(id, made.clone()));
    made
}

/// The columns of the graphic equaliser.
pub const EQ_COLUMNS: usize = 16;

/// The equaliser's levels, 0 (nothing) to 1 (the top), with the peak marks that hang a moment and then fall.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Levels {
    pub bars: [f32; EQ_COLUMNS],
    pub peaks: [f32; EQ_COLUMNS],
    /// Seconds each peak has left to hang.
    hang: [f32; EQ_COLUMNS],
}

impl Levels {
    /// Takes the newest `bands` (0 to 1) after `dt` seconds: rising at once, falling smoothly, as LimAmp's analyser does.
    pub fn update(&mut self, bands: &[f32; EQ_COLUMNS], dt: f32) {
        for b in 0..EQ_COLUMNS {
            self.bars[b] = bands[b].max(self.bars[b] - 1.5 * dt).clamp(0.0, 1.0);
            if self.bars[b] >= self.peaks[b] {
                self.peaks[b] = self.bars[b];
                self.hang[b] = 0.4;
            } else if self.hang[b] > 0.0 {
                self.hang[b] -= dt;
            } else {
                self.peaks[b] = (self.peaks[b] - 0.8 * dt).max(self.bars[b]);
            }
        }
    }
}

/// The 16 bands of the sound, 0 to 1, on a log scale from 50 Hz to 16 kHz, from the latest samples at `rate`.
pub fn bands(samples: &[f32], rate: u32) -> [f32; EQ_COLUMNS] {
    let spec = crate::limamp_vis::spectrum(samples);
    let size = spec.len() * 2;
    let bin_hz = rate.max(8000) as f32 / size as f32;
    let (lo, hi) = (50.0f32, 16000.0f32.min(rate as f32 * 0.45));
    let mut out = [0.0; EQ_COLUMNS];
    for (b, level) in out.iter_mut().enumerate() {
        let from = lo * (hi / lo).powf(b as f32 / EQ_COLUMNS as f32);
        let to = lo * (hi / lo).powf((b + 1) as f32 / EQ_COLUMNS as f32);
        let (i0, i1) = (((from / bin_hz) as usize).min(spec.len() - 1), ((to / bin_hz).ceil() as usize).clamp(1, spec.len()));
        let top = spec[i0..i1.max(i0 + 1).min(spec.len())].iter().copied().fold(0.0f32, f32::max);
        // Decibels from -54 up to 0 across the height, with a little tilt so the highs aren't always low.
        let db = 20.0 * top.max(1e-6).log10() + 9.0 * b as f32 / EQ_COLUMNS as f32;
        *level = ((db + 54.0) / 54.0).clamp(0.0, 1.0);
    }
    out
}

/// Levels made up from where the music is, for when there is no sound to listen to: the same for the same time, and
/// they move with the bars and beats.
pub fn made_up_levels(total: f64) -> Levels {
    let place = in_songs(in_round(total));
    let song = &SONGS[place.song];
    let (beat, bar) = (song.pulse(place.t), song.bar_position(place.t) as f32);
    let mut levels = Levels::default();
    for c in 0..EQ_COLUMNS {
        let x = c as f32;
        let body = 0.55 - 0.025 * x;
        let sway = 0.5 + 0.5 * (bar * 1.7 + x * 0.9).sin();
        let level = (body * (0.45 + 0.55 * beat * (0.5 + 0.5 * (x * 1.3 + bar * 4.0).cos())) + 0.3 * sway * (0.5 + 0.5 * (bar * 0.9 - x * 0.5).sin())).clamp(0.02, 1.0);
        levels.bars[c] = level;
        levels.peaks[c] = (level + 0.1 + 0.1 * sway).min(1.0);
    }
    levels
}

/// Seconds into the second song at a time in a round (past its end, in the gap, the time goes on), or None through the
/// first song.
fn second_song_time(total: f64) -> Option<f64> {
    let place = in_songs(total);
    (place.song == 1).then_some(place.t)
}

/// How strongly everything but the poppledonger shows, 0 to 1: full until the second song's music dies away at
/// `OUTRO_AT`, then fading to black over `OUTRO_FADE_SECONDS`, and nothing in the black that follows.
fn main_strength(total: f64) -> f32 {
    second_song_time(total).map_or(1.0, |t| (1.0 - (t - OUTRO_AT) / OUTRO_FADE_SECONDS).clamp(0.0, 1.0) as f32)
}

/// How strongly the poppledonger shows, 0 to 1: full until everything else has faded, then fading over
/// `POPPLEDONGER_FADE_SECONDS`.
fn poppledonger_strength(total: f64) -> f32 {
    second_song_time(total).map_or(0.0, |t| (1.0 - (t - OUTRO_AT - OUTRO_FADE_SECONDS) / POPPLEDONGER_FADE_SECONDS).clamp(0.0, 1.0) as f32)
}

/// How strongly the equaliser shows, 0 to 1: none through the first song, up over the second song's first bar, then
/// fading out with everything else.
fn equaliser_strength(total: f64) -> f32 {
    second_song_time(total).map_or(0.0, |t| (SONGS[1].bar_position(t) as f32).clamp(0.0, 1.0)) * main_strength(total)
}

/// The equaliser's colour at a height (0 at the bottom, 1 at the top): green, orange, red.
fn equaliser_colour(height: f32) -> (f32, f32, f32) {
    let stops = [(0.0, (40.0, 220.0, 60.0)), (0.6, (255.0, 150.0, 20.0)), (1.0, (255.0, 40.0, 40.0))];
    let k = usize::from(height > stops[1].0);
    let ((a, from), (b, to)) = (stops[k], stops[k + 1]);
    let f = ((height - a) / (b - a)).clamp(0.0, 1.0);
    (from.0 + (to.0 - from.0) * f, from.1 + (to.1 - from.1) * f, from.2 + (to.2 - from.2) * f)
}

/// The equaliser: 16 columns of dashes across the whole screen, the lit ones from the bottom up to the level, and the
/// peak dash. `strength` is how much of it shows (0 to 1).
fn equaliser_shapes(rect: Rect, levels: &Levels, strength: f32) -> Vec<Shape> {
    const DASH: f32 = 6.0;
    const GAP: f32 = 2.0;
    const SIDE: f32 = 4.0;
    // Dimmed so that the scroller reads over it.
    const DIM: f32 = 0.65;
    let rows = (rect.height() / (DASH + GAP)).floor() as usize;
    let column = rect.width() / EQ_COLUMNS as f32;
    let colour = |row: usize, boost: f32| {
        let (r, g, b) = equaliser_colour((row as f32 + 0.5) / rows as f32);
        let k = DIM * strength * boost;
        Color32::from_rgb((r * k).min(255.0) as u8, (g * k).min(255.0) as u8, (b * k).min(255.0) as u8)
    };
    let mut shapes = Vec::new();
    for c in 0..EQ_COLUMNS {
        let left = rect.left() + c as f32 * column + SIDE / 2.0;
        let dash = |row: usize, colour: Color32| {
            let bottom = rect.bottom() - row as f32 * (DASH + GAP) - GAP;
            Shape::rect_filled(Rect::from_min_max(Pos2::new(left, bottom - DASH), Pos2::new(left + column - SIDE, bottom)), 0.0, colour)
        };
        let lit = (levels.bars[c].clamp(0.0, 1.0) * rows as f32).round() as usize;
        for row in 0..lit {
            shapes.push(dash(row, colour(row, 1.0)));
        }
        let peak = (levels.peaks[c].clamp(0.0, 1.0) * rows as f32).round() as usize;
        if peak > lit && peak >= 1 {
            shapes.push(dash(peak - 1, colour(peak - 1, 1.6)));
        }
    }
    shapes
}

/// The poppledonger: the top of his picture's place `total` seconds in (None before his mark or when he's gone), as
/// a trampoline bounce a bar at a time. `height` is his picture's height on screen.
fn poppledonger_lift(total: f64, height: f32) -> Option<f32> {
    // After the song's end the bars carry on at the last bar's length while he fades out.
    let t = second_song_time(total)?;
    let into = SONGS[1].bar_position(t) - SONGS[1].bar_position(POPPLEDONGER_IN);
    if into < 0.0 {
        return None;
    }
    let (bounce, phase) = (into.floor(), into.fract() as f32);
    let stalks = height * STALKS_ROW / POPPLEDONGER_SIZE.1;
    // The first bounce comes up from fully below the edge and comes down to the stalks; after it, he only drops to them.
    let low = if bounce < 1.0 { stalks * phase } else { stalks };
    Some(low + (height - low) * (std::f32::consts::PI * phase).sin().abs())
}

impl Song {
    /// How far into the beat the song is at `t` seconds, from 0 (on it) to just under 1.
    pub fn beat_phase(&self, t: f64) -> f32 {
        let starts = self.bar_starts;
        let i = starts.partition_point(|b| *b <= t).saturating_sub(1).min(starts.len() - 2);
        let bar = starts[i + 1] - starts[i];
        ((t - starts[i]) / bar * 4.0).rem_euclid(1.0) as f32
    }

    /// A short flash that peaks on each beat and dies away.
    pub fn pulse(&self, t: f64) -> f32 {
        (1.0 - self.beat_phase(t)).powi(3)
    }

    /// Where the song is in bars, as a fraction (bar 0 starts at `bar_starts[0]`; before and after the table the
    /// nearest bar's length goes on).
    pub fn bar_position(&self, t: f64) -> f64 {
        let starts = self.bar_starts;
        let last = starts.len() - 2;
        let i = starts.partition_point(|b| *b <= t).saturating_sub(1).min(last);
        i as f64 + (t - starts[i]) / (starts[i + 1] - starts[i])
    }
}

/// Where a time of the intro is among the songs and the gap after them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    /// Which of `SONGS` is playing, or `SONGS.len()` for the gap of silence after the last.
    pub song: usize,
    /// Seconds into it.
    pub t: f64,
    /// How many songs (and gaps) have finished before it, counting every time round: what the music's queue counts.
    pub finished: u64,
}

/// The length of the song or gap `i` (the gap is the one after the last song).
fn slot_seconds(i: usize) -> f64 {
    SONGS.get(i).map_or(GAP_SECONDS, |s| s.seconds)
}

/// How long a whole round takes: the songs and the silence after them. The picture repeats exactly with this period.
pub fn cycle_seconds() -> f64 {
    (0..=SONGS.len()).map(slot_seconds).sum()
}

/// The time taken by this many finished songs and gaps, counting round and round: what the host adds to the position
/// in the one playing to get the time of the intro.
pub fn seconds_before(finished: u64) -> f64 {
    let n = SONGS.len() as u64 + 1;
    (finished / n) as f64 * cycle_seconds() + (0..(finished % n) as usize).map(slot_seconds).sum::<f64>()
}

/// Which song (or the gap) `total` seconds of the intro are in, and where in it.
pub fn locate(total: f64) -> Place {
    let n = SONGS.len() + 1;
    let rounds = (total / cycle_seconds()).floor().max(0.0);
    let mut left = (total - rounds * cycle_seconds()).max(0.0);
    for i in 0..n {
        if left < slot_seconds(i) || i == n - 1 {
            return Place { song: i, t: left, finished: rounds as u64 * n as u64 + i as u64 };
        }
        left -= slot_seconds(i);
    }
    unreachable!("the last slot always answers")
}

/// A time of the intro as a time in a round: modulo `cycle_seconds()`, taken to the microsecond so that the sum of a
/// few rounds' lengths leaves no stray rounding error and every round draws exactly the same.
fn in_round(total: f64) -> f64 {
    let rounded = (total.rem_euclid(cycle_seconds()) * 1e6).round() / 1e6;
    if rounded >= cycle_seconds() { 0.0 } else { rounded }
}

/// Where the picture is in a round, in the song playing (the gap counts as the last song going on past its end).
fn in_songs(total: f64) -> Place {
    let place = locate(total);
    if place.song < SONGS.len() {
        return place;
    }
    let last = SONGS.len() - 1;
    Place { song: last, t: SONGS[last].seconds + place.t, finished: last as u64 }
}

/// The bars counted before song `i` starts in a round, so that the count carries on without a jump at the join:
/// song `i` ends at bar `bars_before(i) + bar_position(its seconds)`, where the next begins at the same bar.
fn bars_before(i: usize) -> f64 {
    let n = SONGS.len();
    (0..i).fold(0.0, |total, k| total + SONGS[k].bar_position(SONGS[k].seconds) - SONGS[(k + 1) % n].bar_position(0.0))
}

/// Where the music is in bars, as a fraction, through a round (the same in every round; see `cycle_seconds`),
/// continuous across the change of song. In the first song it is that song's own bar number.
pub fn bar_position(total: f64) -> f64 {
    let place = in_songs(total);
    bars_before(place.song) + SONGS[place.song].bar_position(place.t)
}

/// How far the logo's wave swings sideways `total` seconds in, in points (see `RIPPLE_CYCLE`): none until the
/// cycle starts, then up and down through its stages, eased, and round again.
pub fn ripple_amplitude(total: f64) -> f32 {
    let into = bar_position(total) - RIPPLE_START_BAR;
    if into < 0.0 {
        return 0.0;
    }
    let at = into.rem_euclid(RIPPLE_CYCLE_BARS);
    let k = RIPPLE_CYCLE.iter().rposition(|(bar, _)| *bar <= at).unwrap_or(0).min(RIPPLE_CYCLE.len() - 2);
    let ((from_bar, from), (to_bar, to)) = (RIPPLE_CYCLE[k], RIPPLE_CYCLE[k + 1]);
    from + (to - from) * smooth(((at - from_bar) / (to_bar - from_bar)) as f32)
}

/// The logo's fall and bounce: 0 above the screen at the start, falling faster, landing at 1 a third of the way
/// through, then bouncing up and landing again with each bounce lower and quicker, settling at 1.
fn fall_and_bounce(u: f32) -> f32 {
    const FALL: f32 = 0.3;
    if u <= 0.0 {
        0.0
    } else if u < FALL {
        (u / FALL).powi(2)
    } else if u >= 1.0 {
        1.0
    } else {
        let v = (u - FALL) / (1.0 - FALL);
        1.0 - 0.3 * (-3.2 * v).exp() * (v * 3.0 * std::f32::consts::PI).sin().abs()
    }
}

/// Smooth from 0 at `x` = 0 to 1 at `x` = 1.
fn smooth(x: f32) -> f32 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}

/// How far the wave has travelled, in cycles: it goes up the picture slowly.
pub fn ripple_phase(t: f64) -> f32 {
    (t * RIPPLE_CYCLES_PER_SECOND).rem_euclid(1.0) as f32
}

/// Everything drawn `total` seconds into the SAE intro, on a screen at `rect`. The picture is the same in every round:
/// it depends on `total` modulo `cycle_seconds()` (the songs and the silent gap after them), so each round draws
/// exactly what the first did at the same point. What moves with the music follows its position in the track; what
/// comes in once (the bars, the logo's drop, the bobs, the scroller) stays once it's in, until the round's end fades
/// it all out; the scroller starts again from its first letter if its text runs out before the round does.
pub fn scene(total: f64, rect: Rect, assets: &Assets, levels: &Levels) -> Scene {
    let mut scene = Scene::default();
    let total = in_round(total);
    let main = main_strength(total);
    let strength = equaliser_strength(total);
    if strength > 0.0 {
        scene.equaliser = equaliser_shapes(rect, levels, strength);
    }
    let place = in_songs(total);
    // The bars swing on the time since the start, so they carry on smoothly when the music goes on to another song.
    let tf = total as f32;
    let beat = SONGS[place.song].pulse(place.t);

    // The copper bars, the last drawn over the others, swinging through the height of the logo.
    if total >= BARS_IN && main > 0.0 {
        let swing_top = rect.top() + 24.0;
        let swing = 130.0 - BAR_LINES as f32 * LINE;
        let fade_in = (((total - BARS_IN) / FADE_IN_SECONDS) as f32).clamp(0.0, 1.0) * main;
        for (index, (red, green, blue)) in BARS.iter().enumerate() {
            let phase = tf * 1.7 - index as f32 * 0.42;
            let top = swing_top + swing * (0.5 + 0.5 * phase.sin());
            let middle = (BAR_LINES - 1) as f32 / 2.0;
            for line in 0..BAR_LINES {
                let light = 1.0 - (line as f32 - middle).abs() / (middle + 1.0);
                // Shaded towards black at the edges and white in the middle, as copper bars are; brighter on the beat.
                let white = if (line as f32 - middle).abs() < 0.5 { 0.55 } else { 0.0 };
                let shade = |c: u8| ((f32::from(c) * (0.18 + 0.82 * light) * (1.0 - white) + 255.0 * white) * (1.0 + 0.3 * beat) * fade_in).min(255.0) as u8;
                let y = top + line as f32 * LINE;
                scene.bars.push(Shape::rect_filled(Rect::from_min_max(Pos2::new(rect.left(), y), Pos2::new(rect.right(), y + LINE)), 0.0, Color32::from_rgb(shade(*red), shade(*green), shade(*blue))));
            }
        }
    }

    // Where the logo sits once it has dropped in: sized by its width, the height from the picture's own proportions.
    let logo_width = (rect.width() - 40.0).min(500.0);
    let logo_height = assets.logo.as_ref().map_or(115.0, |(_, size)| logo_width * size.y / size.x);
    let logo_at = Rect::from_center_size(Pos2::new(rect.center().x, rect.top() + LOGO_MIDDLE), Vec2::new(logo_width, logo_height));

    // The bobs, in the rotating shape the music has reached, turning into the next at its mark.
    if total >= BOBS_IN
        && main > 0.0
        && let Some(sheet) = &assets.bobs
    {
        scene.bobs = bob_shapes(total, logo_at, sheet.id(), main);
    }

    // The logo, dropping in with a bounce, then rippling line by line.
    if total >= LOGO_DROPS
        && main > 0.0
        && let Some((texture, size)) = &assets.logo
    {
        let shown = Vec2::new(logo_width, logo_width * size.y / size.x);
        let u = ((total - LOGO_DROPS) / DROP_SECONDS) as f32;
        let drop = (fall_and_bounce(u) - 1.0) * FALL_FROM;
        let ripple = ripple_amplitude(total);
        let top = rect.top() + LOGO_MIDDLE - shown.y / 2.0 + drop;
        let left = rect.center().x - shown.x / 2.0;
        let mut mesh = Mesh::with_texture(texture.id());
        let strip = 1.0;
        let strips = (shown.y / strip).ceil() as usize;
        for i in 0..strips {
            let y = i as f32 * strip;
            let h = strip.min(shown.y - y);
            let x = left + ripple * (std::f32::consts::TAU * (y / RIPPLE_WAVELENGTH + ripple_phase(total))).sin();
            let uv = Rect::from_min_max(Pos2::new(0.0, y / shown.y), Pos2::new(1.0, (y + h) / shown.y));
            mesh.add_rect_with_uv(Rect::from_min_size(Pos2::new(x, top + y), Vec2::new(shown.x, h)), uv, Color32::WHITE.gamma_multiply(main));
        }
        scene.logo.push(Shape::mesh(mesh));
    }

    // The poppledonger, bouncing up from below the bottom edge.
    let alone = poppledonger_strength(total);
    if alone > 0.0
        && let Some(texture) = &assets.poppledonger
    {
        let height = rect.height() - POPPLEDONGER_MARGIN;
        if let Some(lift) = poppledonger_lift(total, height) {
            let width = height * POPPLEDONGER_SIZE.0 / POPPLEDONGER_SIZE.1;
            // At the peak (lift = height) his feet are at the bottom edge.
            let top = rect.bottom() - lift;
            let mut mesh = Mesh::with_texture(texture.id());
            mesh.add_rect_with_uv(Rect::from_min_size(Pos2::new(rect.center().x - width / 2.0, top), Vec2::new(width, height)), Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)), Color32::WHITE.gamma_multiply(alone));
            scene.poppledonger.push(Shape::mesh(mesh));
        }
    }

    // The scroller: each narrow vertical strip of the message put where the sine wave is at that point.
    let scroll_fade = scroller_strength(total);
    if total >= SCROLLER_IN
        && scroll_fade > 0.0
        && let Some((pieces, width)) = &assets.scroller
    {
        scene.scroller = scroller_shapes(total, rect, pieces, *width, scroll_fade);
    }
    scene
}

/// How far the text has moved in from the right edge at a time: the one small place that says where the scroller is,
/// from the time alone. It makes one pass between `SCROLLER_IN` and the end fade (see `SCROLL_SPEED`), then stays gone
/// past the left edge for the rest of the round, so the start doesn't peep in again during the fade. (To have it loop
/// on its own instead, make this `rem_euclid` of the pass on a clock that runs across rounds.)
fn scroller_travelled(t: f64, shown_width: f32, view_width: f32) -> f32 {
    ((t - SCROLLER_IN) * SCROLL_SPEED).clamp(0.0, f64::from(shown_width + view_width)) as f32
}

/// How strongly the scroller shows, 0 to 1: with everything else for now (kept apart so it can differ).
fn scroller_strength(total: f64) -> f32 {
    main_strength(total)
}

fn scroller_shapes(t: f64, rect: Rect, pieces: &[egui::TextureHandle], width: usize, fade: f32) -> Vec<Shape> {
    use crate::about_demo::{FONT_CELL, PIECE, STRIP};
    if pieces.is_empty() {
        return Vec::new();
    }
    let shown_width = width as f32 * SCROLL_SCALE;
    // At the usual intro's speed, round again when it's all gone by, whatever the music is doing.
    let travelled = scroller_travelled(t, shown_width, rect.width());
    let start = rect.right() - travelled;
    let height = FONT_CELL as f32 * SCROLL_SCALE;
    let top = rect.bottom() - height - 20.0;
    let piece_width = PIECE as f32 * SCROLL_SCALE;
    let mut shadows: Vec<Mesh> = pieces.iter().map(|p| Mesh::with_texture(p.id())).collect();
    let mut letters: Vec<Mesh> = pieces.iter().map(|p| Mesh::with_texture(p.id())).collect();
    let mut x = rect.left().max(start);
    while x < rect.right().min(start + shown_width) {
        let y = top + 9.0 * (x * 0.021 + t as f32 * 3.2).sin();
        let end = (x + STRIP).min(start + shown_width);
        // A strip that crosses from one piece to the next is drawn in two parts.
        let mut from = x;
        while from < end {
            let index = (((from - start) / piece_width) as usize).min(pieces.len() - 1);
            let piece_left = start + index as f32 * piece_width;
            let piece_shown = (shown_width - index as f32 * piece_width).min(piece_width);
            let to = end.min(piece_left + piece_shown);
            let uv = Rect::from_min_max(Pos2::new((from - piece_left) / piece_shown, 0.0), Pos2::new(((to - piece_left) / piece_shown).min(1.0), 1.0));
            let strip = Rect::from_min_max(Pos2::new(from, y), Pos2::new(to, y + height));
            shadows[index].add_rect_with_uv(strip.translate(Vec2::new(3.0, 3.0)), uv, Color32::from_black_alpha((170.0 * fade) as u8));
            letters[index].add_rect_with_uv(strip, uv, Color32::WHITE.gamma_multiply(fade));
            if to <= from {
                break;
            }
            from = to;
        }
        x += STRIP;
    }
    shadows.into_iter().chain(letters).map(Shape::mesh).collect()
}

/// The balls as textured quads, furthest first, all drawn over the logo.
fn bob_shapes(total: f64, logo: Rect, sheet: TextureId, fade: f32) -> Vec<Shape> {
    let centre = logo.center();
    let place = in_songs(total);
    let shapes = SONGS[place.song].shapes;
    let t = place.t;
    let k = shapes.iter().rposition(|(at, _)| *at <= t).unwrap_or(0);
    let (now, mark) = (shapes[k].1, shapes[k].0);
    // The first shape of a song, after another song: the bobs turn into it from the last shape of the song before,
    // from the moment it starts. (Only the very start of the intro has nothing before it.)
    let before_song = SONGS[(place.song + SONGS.len() - 1) % SONGS.len()].shapes.last().map_or(now, |s| s.1);
    let first_time = place.finished == 0;
    let (before, to_now) = if k == 0 {
        if first_time { (now, 1.0) } else { (before_song, (t / MORPH_SECONDS).clamp(0.0, 1.0) as f32) }
    } else {
        (shapes[k - 1].1, ((t - mark) / MORPH_SECONDS).clamp(0.0, 1.0) as f32)
    };
    let balls = bobs::morph(&bobs::shape(before), &bobs::shape(now), to_now);
    // Turning freely, except where the letters are (or are coming): then swaying about facing us, so they read. On the
    // time since the start, so they turn on smoothly.
    let tf = total as f32;
    let calm = match (before == Form::Letters, now == Form::Letters) {
        (_, true) => bobs::ease(to_now),
        (true, false) => 1.0 - bobs::ease(to_now),
        _ => 0.0,
    };
    let lerp = |a: f32, b: f32| a + (b - a) * calm;
    let turned = bobs::turn(&balls, lerp(tf * 0.45, 0.12 * (tf * 0.9).sin()), lerp(tf * 0.62, 0.5 * (tf * 0.8).sin()), lerp(tf * 0.21, 0.0));
    // The shape grows in from nothing when the bobs come in, then keeps its size: smooth, not moving with the beat.
    let grow = bobs::ease(((total - BOBS_IN) / 1.2).clamp(0.0, 1.0) as f32);
    let view = bobs::View { centre_x: centre.x, centre_y: centre.y, scale: 64.0 * grow, distance: 4.6, ball: 16.0 };
    let placed = bobs::place(&turned, view, bobs::v(-0.55, 0.5, 0.67));
    let mut mesh = Mesh::with_texture(sheet);
    for p in &placed {
        // The shapes are stretched across the screen so the ring goes round the letters, not over them.
        let (px, py) = (centre.x + (p.x - centre.x) * STRETCH_X, centre.y + (p.y - centre.y) * STRETCH_Y);
        let (cx, cy, size) = bobs::sheet_cell(p.size, p.frame);
        let uv = Rect::from_min_max(Pos2::new(cx as f32 / bobs::SHEET.0 as f32, cy as f32 / bobs::SHEET.1 as f32), Pos2::new((cx + size) as f32 / bobs::SHEET.0 as f32, (cy + size) as f32 / bobs::SHEET.1 as f32));
        let half = size as f32 / 2.0;
        let at = Pos2::new((px - half).round(), (py - half).round());
        mesh.add_rect_with_uv(Rect::from_min_size(at, Vec2::splat(size as f32)), uv, Color32::from_gray((255.0 * p.brightness) as u8).gamma_multiply(fade));
    }
    vec![Shape::mesh(mesh)]
}

/// Draws the screen for music position `t`, and asks for the next frame.
pub fn show(ui: &mut Ui, t: f64, levels: &Levels) {
    let (rect, _) = ui.allocate_exact_size(Vec2::new(ui.available_width(), HEIGHT), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 6.0, Color32::BLACK);
    let scene = scene(t, rect, &assets(ui.ctx()), levels);
    for layer in [scene.equaliser, scene.bars, scene.logo, scene.poppledonger, scene.scroller, scene.bobs] {
        painter.extend(layer);
    }
    painter.rect_stroke(rect, 6.0, Stroke::new(1.0, Color32::from_gray(40)), egui::StrokeKind::Inside);
    ui.ctx().request_repaint();
}

/// A word typed in the About box that does something.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    /// S A E: the SAE intro on, or off again.
    Sae,
    /// S U N O: the two songs opened as tabs.
    Suno,
}

/// The words watched for, with their keys. They may share letters (both start with S), so each is followed apart.
const WORDS: [(Word, &[Key]); 2] = [(Word::Sae, &[Key::S, Key::A, Key::E]), (Word::Suno, &[Key::S, Key::U, Key::N, Key::O])];

/// Watches for the words typed in order (either case) while no text field has the keyboard.
#[derive(Default)]
pub struct Trigger {
    progress: [usize; WORDS.len()],
    /// The frame it last looked in: egui can replay a frame's keys in another pass, which mustn't count twice.
    frame: Option<u64>,
}

impl Trigger {
    /// Looks at this frame's keys; the word just completed, if one was. With `typing` (a text field has the keyboard:
    /// the keys are someone's typing) nothing is looked at or taken. The About box has no text field of its own, and
    /// the editor behind it takes no keys while the box is open, so the window passes false. The words' keys are
    /// taken, so they reach nothing else.
    pub fn feed(&mut self, ctx: &Context, typing: bool) -> Option<Word> {
        let frame = ctx.cumulative_frame_nr();
        // A pass with no keys in it (egui can make a first pass to lay things out) leaves the frame to be looked at.
        if self.frame == Some(frame) || !ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { .. } | Event::Text(_)))) {
            return None;
        }
        self.frame = Some(frame);
        if typing {
            self.progress = [0; WORDS.len()];
            return None;
        }
        let mut done = None;
        ctx.input_mut(|input| {
            input.events.retain(|event| match event {
                Event::Key { key, pressed: true, repeat: false, modifiers, .. } => {
                    if modifiers.ctrl || modifiers.alt || modifiers.command || modifiers.mac_cmd {
                        self.progress = [0; WORDS.len()];
                        return true;
                    }
                    for ((word, keys), progress) in WORDS.iter().zip(self.progress.iter_mut()) {
                        if *key == keys[*progress] {
                            *progress += 1;
                            if *progress == keys.len() {
                                *progress = 0;
                                done = Some(*word);
                            }
                        } else {
                            *progress = usize::from(*key == keys[0]);
                        }
                    }
                    !WORDS.iter().any(|(_, keys)| keys.contains(key))
                }
                Event::Text(text) => !text.chars().all(|c| "sSaAeEuUnNoO".contains(c)),
                _ => true,
            });
        });
        done
    }
}

#[cfg(test)]
#[path = "about_sae_tests.rs"]
mod tests;
