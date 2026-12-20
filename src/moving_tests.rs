use super::*;

/// Frames of one pixel, each its own number.
struct Counting(Vec<u32>, Option<u32>, Vec<u8>);

impl Moving for Counting {
    fn size(&self) -> (usize, usize) {
        (1, 1)
    }
    fn times(&self) -> Vec<u32> {
        self.0.clone()
    }
    fn rounds(&self) -> Option<u32> {
        self.1
    }
    fn draw(&mut self, frame: usize) -> &[u8] {
        self.2 = vec![frame as u8, 0, 0, 255];
        &self.2
    }
    fn trouble(&self) -> Option<String> {
        None
    }
}

fn player(times: &[u32], rounds: Option<u32>) -> Player {
    let ctx = egui::Context::default();
    Player::new(&ctx, Box::new(Counting(times.to_vec(), rounds, Vec::new())))
}

/// What's on the screen at each time given, with the thread waited for.
fn at(p: &mut Player, times: &[f64]) -> Vec<usize> {
    times
        .iter()
        .map(|&t| {
            p.settle(t);
            let (frame, pixels) = p.pixels().unwrap();
            assert_eq!(usize::from(pixels[0]), frame);
            frame
        })
        .collect()
}

#[test]
fn it_plays_at_its_own_speed_and_stops_after_its_rounds() {
    let mut p = player(&[100, 200, 50], Some(2));
    assert_eq!(at(&mut p, &[0.0, 0.09, 0.11, 0.29, 0.31, 0.36, 0.44, 0.46]), [0, 0, 1, 1, 2, 0, 0, 1]);
    assert_eq!(at(&mut p, &[0.66, 0.71, 5.0]), [2, 2, 2]);
    assert!(p.finished() && p.tick(6.0).is_none(), "it asks for nothing more once it has stopped");
    p.play();
    assert_eq!(at(&mut p, &[7.0, 7.11]), [0, 1], "round again from the start");
}

#[test]
fn paused_or_still_it_never_asks_for_the_window() {
    let mut still = player(&[100], None);
    still.settle(0.0);
    assert!(!still.playing && still.tick(1.0).is_none());
    let mut p = player(&[100, 100, 100], None);
    p.settle(0.0);
    assert!(p.tick(0.01).is_some_and(|wait| wait > 0.0 && wait < 0.1));
    p.go_to(2);
    p.settle(0.5);
    assert!(p.tick(9.0).is_none());
    assert_eq!(p.pixels().unwrap().0, 2);
    // For ever is for ever, and back after a time out of sight it goes on from where it was.
    p.play();
    assert_eq!(at(&mut p, &[10.0, 10.11, 60.0, 60.05, 60.11]), [2, 0, 1, 1, 2]);
}

#[test]
fn the_speed_changes_how_long_frames_last() {
    let mut p = player(&[100, 100], None);
    p.speed = 0.5;
    assert_eq!(at(&mut p, &[0.0, 0.15, 0.21]), [0, 0, 1]);
}

#[test]
fn a_clip_plays_only_its_own_frames_its_rounds_and_no_more() {
    let mut p = player(&[100, 100, 100, 100], Some(2));
    p.clip = Some((1, 2));
    p.play();
    assert_eq!(at(&mut p, &[0.0, 0.11, 0.21, 0.31, 0.45, 9.0]), [1, 2, 1, 2, 2, 2]);
    assert!(p.finished());
    p.play();
    assert_eq!(at(&mut p, &[10.0, 10.11]), [1, 2]);
    // Any frame can be looked at, and playing goes back into the clip.
    p.go_to(3);
    assert_eq!(at(&mut p, &[11.0]), [3]);
    p.play();
    assert_eq!(at(&mut p, &[12.0]), [1]);
    // Made shorter as it plays, it goes on inside what's left.
    p.clip = Some((2, 2));
    assert_eq!(at(&mut p, &[12.11, 12.15]), [2, 2]);
}
