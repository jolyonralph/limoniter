//! Auto DJ's analysers run over a folder of real music, for tuning them: set `LIMONITER_AUTODJ_TUNE` to the folder and
//! run `cargo test --release -- --ignored autodj_made::tune --nocapture`. One line for each track and a count of the
//! pairs each mode would beatmatch. The music is only read; the analyses are kept in memory and nothing is written.

use super::analysed_file;
use crate::autodj::{plan, Choice, Mode, Track};
use crate::autodj_store::Analysis;

fn tagged(path: &std::path::Path) -> (String, String) {
    let Ok(bytes) = std::fs::read(path) else { return Default::default() };
    let Ok(tags) = crate::sound_tags::read(&bytes) else { return Default::default() };
    let field = |ids: &[&str]| tags.fields.iter().find(|f| ids.iter().any(|id| f.id.eq_ignore_ascii_case(id))).map(|f| f.value.trim().to_string()).unwrap_or_default();
    (field(&["TBPM", "BPM"]), field(&["TKEY", "KEY", "INITIALKEY"]))
}

#[test]
#[ignore]
fn tune_on_a_folder_of_music() {
    let Some(dir) = std::env::var_os("LIMONITER_AUTODJ_TUNE") else { return };
    let mut files: Vec<std::path::PathBuf> = std::fs::read_dir(&dir).expect("the folder").filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| crate::theme_music::is_music_file(p)).collect();
    files.sort();
    let mut done: Vec<Analysis> = Vec::new();
    for (i, path) in files.iter().enumerate() {
        let began = std::time::Instant::now();
        let a = analysed_file(&path.to_string_lossy());
        let (tag_bpm, tag_key) = tagged(path);
        let grid = crate::autodj_beats::Grid::of(&a);
        let g = grid.as_ref().map_or("no grid".to_string(), |g| format!("bpm {:.1} conf {} bpmconf {} bars {} doubt {:?} beats {}", g.bpm, g.confidence, g.bpm_confidence, g.bars_confidence, g.doubt.map(|d| (d.value, d.confidence)), g.beats.len()));
        let key = a.key_overall().map(|(k, c)| format!("{} {c}", k.name())).unwrap_or_else(|| "-".into());
        let phrases = crate::autodj_phrase::phrases_of(&a);
        let ph = phrases.first().map_or("-".to_string(), |p| format!("{} bars x{} conf {}", p.bars, phrases.len(), p.confidence));
        println!(
            "TUNE {i:2} {:>5.0}s | {g} | tag bpm '{tag_bpm}' key '{tag_key}' | key {key} | phrases {ph} | vocals conf {} | ending {:?} at {:.0} ({}) | lufs {:.1} | {:.1}s",
            a.silence.length,
            a.later.vocal_confidence,
            a.shape.ending,
            a.shape.ending_at.value,
            a.shape.ending_at.confidence,
            a.loudness.integrated.value,
            began.elapsed().as_secs_f64()
        );
        if let Some(out) = std::env::var_os("LIMONITER_AUTODJ_DUMP") {
            // For prototyping outside the program: the beats and bars found, written to a folder of the tuner's own.
            let line = |v: &[f64]| v.iter().map(|t| format!("{t:.3}")).collect::<Vec<_>>().join(" ");
            let marks = |m: &[crate::autodj_store::Mark]| m.iter().map(|m| format!("{:.3}:{}:{}", m.at, m.what.trim(), m.confidence)).collect::<Vec<_>>().join(" ");
            let text = format!("{}\n{}\n{}\n{}\n", line(&a.later.beats.at), line(&a.later.bars.at), marks(&a.later.phrases.marks), marks(&a.later.sections.marks));
            let _ = std::fs::write(std::path::Path::new(&out).join(format!("beats-{i:02}.txt")), text);
        }
        done.push(a);
    }
    let n = done.len();
    for mode in [Mode::Smooth, Mode::Dj, Mode::Club] {
        let choice = Choice { mode, ..Choice::default() };
        let (mut matched, mut all, mut kinds) = (0, 0, std::collections::BTreeMap::<String, usize>::new());
        for i in 0..n {
            for j in 0..n {
                if i == j {
                    continue;
                }
                all += 1;
                if let Some(p) = plan(&choice, Track { analysis: Some(&done[i]), seconds: None }, Track { analysis: Some(&done[j]), seconds: None }, false) {
                    matched += usize::from(p.beat.is_some());
                    let why = p.why.map(|w| format!("{:?} held {:?}", w.pick, w.held)).unwrap_or_default();
                    *kinds.entry(format!("{:?} {why}", p.kind)).or_default() += 1;
                }
            }
        }
        println!("TUNEPAIRS {mode:?}: {matched} of {all} ordered pairs beatmatched; {kinds:?}");
    }
}
