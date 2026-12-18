//! The engine end to end through Git, with no network: a bare repository in a temporary folder stands in for GitHub,
//! and each pretend person has a clone, a data folder and a secret store of their own. Nothing here prints a key or an
//! invite code: assertions about them say only whether they hold.

use super::*;
use crate::team::{CodeLink, ParcelKind};
use crate::team_direct::tests::IrohRelay;
use crate::team_keys::FolderSecrets;
use crate::team_relay::tests::{FakeRelay, test_cert};
use std::sync::atomic::AtomicBool;

fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-team-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn git_ok(dir: &Path, args: &[&str]) -> String {
    git::run(dir, args).unwrap_or_else(|e| panic!("git {args:?} failed: {e}"))
}

fn configure(repo: &Path) {
    for (key, value) in [("user.name", "Test Person"), ("user.email", "test@example.com"), ("commit.gpgsign", "false"), ("core.autocrlf", "false")] {
        git_ok(repo, &["config", key, value]);
    }
}

struct Person {
    home: Home,
    repo: PathBuf,
}

/// A bare repository with one commit in it, and a clone for each name, each with a home of its own.
fn world(tag: &str, names: &[&str]) -> (PathBuf, Vec<Person>) {
    let dir = scratch(tag);
    git_ok(&dir, &["init", "--bare", "-q", "remote.git"]);
    git_ok(&dir, &["clone", "-q", "remote.git", "seed"]);
    let seed = dir.join("seed");
    configure(&seed);
    std::fs::write(seed.join("README.md"), "hello\n").unwrap();
    git_ok(&seed, &["add", "README.md"]);
    git_ok(&seed, &["commit", "-q", "-m", "First"]);
    git_ok(&seed, &["push", "-q", "origin", "HEAD"]);
    let people = names
        .iter()
        .map(|name| {
            git_ok(&dir, &["clone", "-q", "remote.git", name]);
            let repo = dir.join(name);
            configure(&repo);
            Person { home: Home { data: dir.join(format!("{name}-data")), secrets: Arc::new(FolderSecrets(dir.join(format!("{name}-secrets")))) }, repo }
        })
        .collect();
    (dir.join("remote.git"), people)
}

fn who(name: &str) -> NewMember {
    NewMember { name: name.into(), colour: 0x3366cc, utc_offset: 60 }
}

fn engine(person: &Person, prepared: Prepared) -> (Engine, Option<Entry>) {
    let (engine, _, join) = Engine::of(&person.home, prepared).unwrap();
    (engine, join)
}

fn post(engine: &mut Engine, action: Action) -> Vec<Event> {
    let seq = engine.shared().next_seq();
    engine.post(seq, now_ms(), action)
}

/// What a person's copy looks like to them: status, branches and other refs (all but the team's own), HEAD, the
/// index, stashes, FETCH_HEAD and a file's contents.
fn snapshot(repo: &Path) -> Vec<String> {
    let refs = git_ok(repo, &["for-each-ref", "--format=%(refname) %(objectname)"]);
    let refs: Vec<&str> = refs.lines().filter(|line| !line.starts_with("refs/limoniter/")).collect();
    vec![
        git_ok(repo, &["status", "--porcelain=v2", "--branch", "--untracked-files=all"]),
        refs.join("\n"),
        git_ok(repo, &["rev-parse", "HEAD"]),
        git_ok(repo, &["symbolic-ref", "HEAD"]),
        git_ok(repo, &["ls-files", "--stage"]),
        git_ok(repo, &["stash", "list"]),
        repo.join(".git").join("FETCH_HEAD").exists().to_string(),
        std::fs::read_to_string(repo.join("README.md")).unwrap(),
    ]
}

/// Things that arrived from `from`, other than presence.
fn arrived(events: Vec<Event>, from: &str) -> Vec<(Action, Option<PathBuf>)> {
    events
        .into_iter()
        .filter_map(|event| match event {
            Event::Arrived { from: who, action, saved, .. } if who == from && !matches!(action, Action::Presence(_)) => Some((action, saved)),
            _ => None,
        })
        .collect()
}

#[test]
fn envelopes_travel_through_git_and_bad_ones_are_dropped_and_counted() {
    let (bare, people) = world("sync", &["a", "b", "c", "d", "x"]);
    let [a, b, c, d, x] = &people[..] else { unreachable!() };
    // Work in progress in Pavel's copy, which the team must leave exactly as it is.
    std::fs::write(b.repo.join("README.md"), "hello, changed\n").unwrap();
    std::fs::write(b.repo.join("untracked.txt"), "new\n").unwrap();
    std::fs::write(b.repo.join("staged.txt"), "staged\n").unwrap();
    git_ok(&b.repo, &["add", "staged.txt"]);
    let (before_a, before_b) = (snapshot(&a.repo), snapshot(&b.repo));

    // Jolyon makes the team; Pavel joins with the invite; each roster has both.
    let (mut ea, _) = engine(a, prepare_create(&a.home, &a.repo, "Limoniter", who("Jolyon")).unwrap());
    ea.begin(None);
    assert!(ea.publish().iter().any(|e| matches!(e, Event::Link(LinkKind::Git, LinkState::Up { .. }))));
    let code = ea.shared().invite("Pavel").unwrap();
    assert!(code.starts_with(team_invite::PREFIX));
    let (mut eb, join) = engine(b, prepare_join(&b.home, &b.repo, &code, who("Pavel")).unwrap());
    assert!(join.is_some());
    eb.begin(join);
    eb.publish();
    let events = ea.poll();
    assert!(events.iter().any(|e| matches!(e, Event::Member(m) if m.name == "Pavel")), "Jolyon's copy takes Pavel's join");
    assert_eq!((ea.shared().roster().len(), eb.shared().roster().len()), (2, 2));
    let (team, a_id, b_id) = (ea.shared().team.clone(), ea.shared().me.clone(), eb.shared().me.clone());
    assert_eq!(team, eb.shared().team);

    // A flag, a message, a task, a memory and a small parcel, end to end.
    let actions = vec![
        Action::Flag { path: "src/app.rs".into(), note: "refactoring".into(), until: None },
        Action::Message { to: None, text: "Look at line 12".into(), links: vec![CodeLink { path: "src/app.rs".into(), lines: Some((12, 14)), commit: None }], agent: None },
        Action::Task { to: b_id.clone(), title: "Fix the build".into(), details: "It fails on Windows".into(), by_agent: Some("Claude".into()) },
        Action::Memory { file: "build.md".into(), text: "Build with --release.".into() },
        Action::Send { to: Some(b_id.clone()), kind: ParcelKind::File, name: "notes.txt".into(), path: Some("docs/notes.txt".into()), bytes: b"some notes".to_vec() },
    ];
    for action in actions.clone() {
        assert!(post(&mut ea, action).is_empty());
    }
    ea.publish();
    let got = arrived(eb.poll(), &a_id);
    assert_eq!(got.len(), 5);
    for (index, expected) in actions[..4].iter().enumerate() {
        assert_eq!(&got[index].0, expected);
    }
    let (Action::Send { name, bytes, .. }, Some(saved)) = &got[4] else { panic!("the parcel came without being saved") };
    assert_eq!((name.as_str(), bytes.len()), ("notes.txt", 0), "the bytes go to the inbox, not the state");
    assert!(saved.starts_with(b.home.inbox(&team)));
    assert_eq!(std::fs::read(saved).unwrap(), b"some notes");
    // And back the other way.
    post(&mut eb, Action::Message { to: Some(a_id.clone()), text: "On it".into(), links: Vec::new(), agent: None });
    eb.publish();
    assert_eq!(arrived(ea.poll(), &b_id).len(), 1);
    assert_eq!(eb.dropped(), 0);

    // The message put back, as another link would bring it: taken once only, without a word.
    let message = ea.recent[1].text.clone();
    let events = eb.take(vec![Received { place: a_id.clone(), text: message.clone().into_bytes() }], Mode::Live);
    assert!(arrived(events, &a_id).is_empty());
    assert_eq!(eb.dropped(), 0);
    // One of Jolyon's from well before the newest he's sent, never taken: a replay.
    let old = ea.shared().seal(now_ms() - LATE_MS - 60_000, now_ms(), &Body::Act(Action::Unflag { path: "x".into() })).unwrap();
    let events = eb.take(vec![Received { place: a_id.clone(), text: old.text.into_bytes() }], Mode::Live);
    assert!(arrived(events, &a_id).is_empty());
    assert_eq!((eb.dropped(), eb.refusals().last()), (1, Some(&Refusal::Replayed)));
    // A later number written into it, to get past that: the signature no longer matches.
    let mut tampered: team_envelope::Envelope = serde_json::from_str(&message).unwrap();
    tampered.seq += 1_000_000;
    eb.take(vec![Received { place: a_id.clone(), text: serde_json::to_vec(&tampered).unwrap() }], Mode::Live);
    assert_eq!((eb.dropped(), eb.refusals().last()), (2, Some(&Refusal::BadSignature)));
    // A good envelope of Jolyon's, found in Pavel's place.
    let moved = ea.shared().seal(ea.shared().next_seq(), now_ms(), &Body::Act(Action::Unflag { path: "x".into() })).unwrap();
    let events = eb.take(vec![Received { place: b_id.clone(), text: moved.text.into_bytes() }], Mode::Live);
    assert!(events.iter().any(|e| matches!(e, Event::Dropped(3))));
    assert_eq!(eb.refusals().last(), Some(&Refusal::WrongPlace));

    // Someone outside the team, with push access, writes a ref in the team's place: dropped.
    let outsider = Identity::generate().unwrap();
    let text = team_envelope::seal(&team, &outsider, &ContentKey::generate().unwrap(), now_ms(), now_ms(), &Body::Act(Action::Message { to: None, text: "hi".into(), links: Vec::new(), agent: None })).unwrap();
    let mut link = GitLink::new(&x.repo, "origin", &team, &outsider.id(), false);
    link.publish(&Outbox { presence: None, join: None, recent: &[Posted { seq: 1, time: now_ms(), text }] }).unwrap();
    assert!(arrived(eb.poll(), &outsider.id()).is_empty());
    assert_eq!((eb.dropped(), eb.refusals().last()), (4, Some(&Refusal::Undecryptable)));

    // The invite Pavel used, used again: refused by both, and the latecomer is told.
    let (mut ec, join) = engine(c, prepare_join(&c.home, &c.repo, &code, who("Sneak")).unwrap());
    ec.begin(join);
    ec.publish();
    let events = ea.poll();
    assert!(!events.iter().any(|e| matches!(e, Event::Member(_))));
    assert!(ea.refusals().contains(&Refusal::Join(Refused::TokenUsed)));
    assert_eq!(ea.shared().roster().len(), 2);
    eb.poll();
    assert_eq!(eb.shared().roster().len(), 2);
    let events = ec.poll();
    assert!(events.iter().any(|e| matches!(e, Event::Problem(p) if p.contains("invite"))), "the latecomer heard: {events:?}; it refused {:?}; the clock says {}", ec.refusals(), now_ms());

    // Someone Pavel invites is taken by Jolyon's copy too: the roster grows on every copy.
    let from_pavel = eb.shared().invite("Dana").unwrap();
    let (mut ed, join) = engine(d, prepare_join(&d.home, &d.repo, &from_pavel, who("Dana")).unwrap());
    ed.begin(join);
    ed.publish();
    assert!(ea.poll().iter().any(|e| matches!(e, Event::Member(m) if m.name == "Dana")));
    assert!(eb.poll().iter().any(|e| matches!(e, Event::Member(m) if m.name == "Dana")));
    assert_eq!(arrived(ed.poll(), &a_id).len(), 5, "a newcomer has the last days' news");

    // Too big for Git: refused in words, nothing queued.
    let queued = ea.recent.len();
    let events = post(&mut ea, Action::Send { to: None, kind: ParcelKind::File, name: "big.bin".into(), path: None, bytes: vec![0; PARCEL_LIMIT + 1] });
    assert!(events.iter().any(|e| matches!(e, Event::Problem(p) if p.contains("relay"))));
    assert_eq!(ea.recent.len(), queued);

    // After all that, the people's own copies are as they were, and the remote holds only the team's refs besides.
    ea.publish();
    eb.publish();
    ea.poll();
    eb.poll();
    assert_eq!(snapshot(&a.repo), before_a);
    assert_eq!(snapshot(&b.repo), before_b);
    let remote_refs = git_ok(&bare, &["for-each-ref", "--format=%(refname)"]);
    for name in remote_refs.lines() {
        assert!(name.starts_with(&format!("refs/limoniter/team/{team}/")) || (name.starts_with("refs/heads/") && !name.contains("limoniter")), "unexpected ref {name}");
    }

    // Opened again, Pavel's copy has its history back from its own refs, without saving the parcel twice.
    let inbox_files = || std::fs::read_dir(b.home.inbox(&team).join("Jolyon")).unwrap().count();
    assert_eq!(inbox_files(), 1);
    let (mut again, _) = engine(b, prepare_open(&b.home, &b.repo).unwrap().unwrap());
    let history = arrived(again.begin(None), &a_id);
    assert_eq!(history.len(), 5);
    assert_eq!(history[4].1.as_deref(), Some(saved.as_path()), "the parcel is found where it was saved");
    assert!(arrived(again.poll(), &a_id).is_empty(), "nothing is news twice");
    assert_eq!(inbox_files(), 1);
    let _ = std::fs::remove_dir_all(bare.parent().unwrap());
}

#[cfg(unix)]
#[test]
fn a_host_that_refuses_hidden_refs_gets_branches_instead() {
    use std::os::unix::fs::PermissionsExt;
    let (bare, people) = world("branch", &["a", "b"]);
    let [a, b] = &people[..] else { unreachable!() };
    let hooks = bare.join("hooks");
    std::fs::create_dir_all(&hooks).unwrap();
    let hook = hooks.join("pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nwhile read old new ref; do\n  case \"$ref\" in refs/limoniter/*) echo \"Custom refs aren't allowed here.\" >&2; exit 1;; esac\ndone\nexit 0\n").unwrap();
    std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    git_ok(&bare, &["config", "core.hooksPath", hooks.to_str().unwrap()]);

    let (mut ea, _) = engine(a, prepare_create(&a.home, &a.repo, "Limoniter", who("Jolyon")).unwrap());
    ea.begin(None);
    assert!(ea.publish().iter().any(|e| matches!(e, Event::Link(LinkKind::Git, LinkState::Branch { .. }))), "it says it's using a branch");
    let (team, a_id) = (ea.shared().team.clone(), ea.shared().me.clone());
    assert!(team_store::load_saved(&a.home, &team).unwrap().branch, "and remembers it for the next run");

    let code = ea.shared().invite("Pavel").unwrap();
    let (mut eb, join) = engine(b, prepare_join(&b.home, &b.repo, &code, who("Pavel")).unwrap());
    eb.begin(join);
    eb.publish();
    assert!(ea.poll().iter().any(|e| matches!(e, Event::Member(m) if m.name == "Pavel")));
    post(&mut ea, Action::Message { to: None, text: "Through a branch".into(), links: Vec::new(), agent: None });
    ea.publish();
    assert_eq!(arrived(eb.poll(), &a_id).len(), 1);

    let remote_refs = git_ok(&bare, &["for-each-ref", "--format=%(refname)"]);
    assert!(remote_refs.contains(&format!("refs/heads/limoniter-team/{team}/{a_id}")));
    assert!(!remote_refs.contains("refs/limoniter/"));
    let _ = std::fs::remove_dir_all(bare.parent().unwrap());
}

fn fast() -> Timing {
    Timing { poll: Duration::from_millis(100), debounce: Duration::from_millis(20), heartbeat: Duration::from_secs(60), offline_after: Duration::from_secs(600) }
}

fn wait_for(teams: &mut [&mut Team], what: &str, done: impl Fn(&[&mut Team]) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(30) {
        for team in teams.iter_mut() {
            team.tick();
        }
        if done(teams) {
            return;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    panic!("timed out waiting for {what}");
}

#[test]
fn teams_on_their_threads_hear_each_other_and_stop_cleanly() {
    let (bare, people) = world("threads", &["a", "b"]);
    let [a, b] = &people[..] else { unreachable!() };
    let (mut ta, code) = create(&a.home, &a.repo, "Limoniter", who("Jolyon"), Some(fast())).unwrap();
    let mut tb = join(&b.home, &b.repo, &code, who("Pavel"), Some(fast())).unwrap();
    let (a_id, b_id) = (ta.state.me.clone(), tb.state.me.clone());
    assert_eq!(tb.state.name, "Limoniter");
    wait_for(&mut [&mut ta, &mut tb], "the roster on both sides", |t| t.iter().all(|t| t.state.members.len() == 2));

    ta.act(Action::Message { to: None, text: "Hello, Pavel".into(), links: Vec::new(), agent: None });
    assert_eq!(ta.state.messages.len(), 1, "what I send shows at once");
    tb.act(Action::Flag { path: "src/app.rs".into(), note: "mine for today".into(), until: None });
    tb.act(Action::Send { to: Some(a_id.clone()), kind: ParcelKind::Selection, name: "bit.rs".into(), path: Some("src/bit.rs".into()), bytes: b"fn main() {}".to_vec() });
    wait_for(&mut [&mut ta, &mut tb], "a message, a flag and a parcel", |t| {
        t[1].state.messages.len() == 1 && !t[0].state.flags_on("src/app.rs").is_empty() && t[0].state.parcels.iter().any(|p| p.saved.is_some())
    });
    assert_eq!(ta.state.messages[0].id, tb.state.messages[0].id, "both copies know a message by the same id");
    assert_eq!(tb.state.messages[0].from, a_id);
    assert!(tb.state.presence[&a_id].online && ta.state.presence[&b_id].online);
    assert!(ta.state.links.git.is_up() && tb.state.links.git.is_up());
    wait_for(&mut [&mut ta, &mut tb], "both caught up", |t| t.iter().all(|t| t.state.caught_up));
    let parcel = ta.state.parcels.iter().find_map(|p| p.saved.clone()).unwrap();
    assert_eq!(std::fs::read(parcel).unwrap(), b"fn main() {}");

    tb.act(Action::Send { to: None, kind: ParcelKind::File, name: "huge.iso".into(), path: None, bytes: vec![1; PARCEL_LIMIT + 1] });
    assert!(tb.state.problem.as_deref().is_some_and(|p| p.contains("relay")));
    assert_eq!(tb.state.parcels.len(), 1, "the big one isn't listed as sent");
    tb.act(Action::AcceptAgentTasks(true));
    tb.set_poll_seconds(5);
    assert_eq!(tb.poll_seconds(), 15, "no more often than every 15 seconds");

    // Dropping the team stops its thread, which tells the others first.
    drop(tb);
    wait_for(&mut [&mut ta], "Pavel shown offline", |t| !t[0].state.presence[&b_id].online);

    // Opened again: the choices kept, the history back, and nothing refused.
    let mut tb = open(&b.home, &b.repo, Some(fast())).unwrap().unwrap();
    assert!(tb.state.accept_agent_tasks);
    assert_eq!(tb.poll_seconds(), 15);
    wait_for(&mut [&mut tb], "the history", |t| t[0].state.caught_up && t[0].state.messages.len() == 1 && t[0].state.flags.len() == 1 && t[0].state.parcels.len() == 1);
    assert_eq!(tb.state.dropped, 0);
    assert!(ta.invite("Dana").unwrap() != code, "each invite has its own token");

    tb.leave().unwrap();
    assert!(open(&b.home, &b.repo, None).unwrap().is_none(), "left: this copy isn't in a team any more");
    drop(ta);
    let _ = std::fs::remove_dir_all(bare.parent().unwrap());
}

#[test]
fn copies_that_cant_share_say_why() {
    let dir = scratch("refusals");
    let home = Home { data: dir.join("data"), secrets: Arc::new(FolderSecrets(dir.join("secrets"))) };
    let plain = dir.join("plain");
    std::fs::create_dir_all(&plain).unwrap();
    assert!(prepare_create(&home, &plain, "Team", who("Jolyon")).err().is_some_and(|e| e.contains("isn't a Git repository")));
    git_ok(&dir, &["init", "-q", "lonely"]);
    let lonely = dir.join("lonely");
    assert!(prepare_create(&home, &lonely, "Team", who("Jolyon")).err().is_some_and(|e| e.contains("no remote")));
    assert!(prepare_create(&home, &lonely, "  ", who("Jolyon")).err().is_some_and(|e| e.contains("needs a name")));

    // An invite for another repository than this copy's.
    let (elsewhere, people) = world("elsewhere", &["a"]);
    let (made, _) = engine(&people[0], prepare_create(&people[0].home, &people[0].repo, "Team", who("Jolyon")).unwrap());
    let code = made.shared().invite("Pavel").unwrap();
    git_ok(&lonely, &["remote", "add", "origin", "https://example.com/other.git"]);
    assert!(prepare_join(&home, &lonely, &code, who("Pavel")).err().is_some_and(|e| e.contains("None of this copy's remotes")));
    assert!(team_store::copies(&home).is_empty(), "nothing is kept from a refused join");
    assert!(prepare_join(&home, &lonely, "limoniter-team:nonsense", who("Pavel")).is_err());
    let _ = std::fs::remove_dir_all(&dir);
    let _ = std::fs::remove_dir_all(elsewhere.parent().unwrap());
}

/// A link of the tests' own, in memory: what one side publishes lands in the other's inbox, unless it's told to lose
/// the next lot (as a link that's down would).
struct MemLink {
    me: String,
    sent: u64,
    presence: Option<u64>,
    out: Arc<Mutex<Vec<Received>>>,
    inbox: Arc<Mutex<Vec<Received>>>,
    lose: Arc<AtomicBool>,
}

impl Link for MemLink {
    fn kind(&self) -> LinkKind {
        LinkKind::Relay
    }

    fn publish(&mut self, outbox: &Outbox<'_>) -> Result<(), String> {
        let lose = self.lose.swap(false, Ordering::SeqCst);
        let mut out = self.out.lock().unwrap();
        if let Some(p) = outbox.presence.filter(|p| self.presence != Some(p.seq)) {
            self.presence = Some(p.seq);
            if !lose {
                out.push(Received { place: self.me.clone(), text: p.text.clone().into_bytes() });
            }
        }
        let before = self.sent;
        for p in outbox.recent.iter().filter(|p| p.seq > before) {
            self.sent = p.seq;
            if !lose {
                out.push(Received { place: self.me.clone(), text: p.text.clone().into_bytes() });
            }
        }
        Ok(())
    }

    fn collect(&mut self) -> Result<Vec<Received>, String> {
        Ok(std::mem::take(&mut *self.inbox.lock().unwrap()))
    }

    fn local(&mut self) -> Vec<Received> {
        Vec::new()
    }

    fn state(&self) -> LinkState {
        LinkState::Up { last: None }
    }
}

/// Two in-memory links joined to each other, for `a` and `b`, and the switch that makes `a`'s lose its next lot.
fn mem_pair(a: &str, b: &str, start: u64) -> (MemLink, MemLink, Arc<AtomicBool>, Arc<Mutex<Vec<Received>>>) {
    let (to_b, to_a) = (Arc::new(Mutex::new(Vec::new())), Arc::new(Mutex::new(Vec::new())));
    let lose = Arc::new(AtomicBool::new(false));
    let la = MemLink { me: a.into(), sent: start, presence: None, out: to_b.clone(), inbox: to_a.clone(), lose: lose.clone() };
    let lb = MemLink { me: b.into(), sent: start, presence: None, out: to_a, inbox: to_b.clone(), lose: Arc::new(AtomicBool::new(false)) };
    (la, lb, lose, to_b)
}

/// Two people in a team through Git, each with an engine.
fn pair_of_engines(tag: &str) -> (PathBuf, Vec<Person>, Engine, Engine) {
    let (bare, people) = world(tag, &["a", "b"]);
    let (mut ea, _) = engine(&people[0], prepare_create(&people[0].home, &people[0].repo, "Limoniter", who("Jolyon")).unwrap());
    ea.begin(None);
    ea.publish();
    let code = ea.shared().invite("Pavel").unwrap();
    let (mut eb, join) = engine(&people[1], prepare_join(&people[1].home, &people[1].repo, &code, who("Pavel")).unwrap());
    eb.begin(join);
    eb.publish();
    ea.poll();
    eb.poll();
    (bare, people, ea, eb)
}

fn texts(got: &[(Action, Option<PathBuf>)]) -> Vec<String> {
    got.iter().filter_map(|(a, _)| if let Action::Message { text, .. } = a { Some(text.clone()) } else { None }).collect()
}

fn say(engine: &mut Engine, text: &str) {
    post(engine, Action::Message { to: None, text: text.into(), links: Vec::new(), agent: None });
}

#[test]
fn each_envelope_is_taken_once_whichever_links_carry_it() {
    let (bare, people, mut ea, mut eb) = pair_of_engines("once");
    let (a_id, b_id) = (ea.shared().me.clone(), eb.shared().me.clone());
    let start = ea.shared().seq.load(Ordering::SeqCst);
    let (la, lb, lose, to_b) = mem_pair(&a_id, &b_id, start);
    ea.add_link(Box::new(la));
    eb.add_link(Box::new(lb));
    eb.collect_quick();

    // By the quick link first, then by Git: taken once, and nothing counted as refused.
    say(&mut ea, "One");
    ea.publish();
    assert_eq!(texts(&arrived(eb.collect_quick(), &a_id)), ["One"]);
    assert!(texts(&arrived(eb.poll(), &a_id)).is_empty(), "Git brings it again, and it's passed over");
    assert_eq!(eb.dropped(), 0);

    // Two lost by the quick link while it was down, then a third by it: the two come late by Git, and are taken.
    lose.store(true, Ordering::SeqCst);
    say(&mut ea, "Two");
    say(&mut ea, "Three");
    ea.publish();
    say(&mut ea, "Four");
    ea.publish();
    assert_eq!(texts(&arrived(eb.collect_quick(), &a_id)), ["Four"]);
    assert_eq!(texts(&arrived(eb.poll(), &a_id)), ["Two", "Three"], "late, by another way, but taken");
    assert_eq!(eb.dropped(), 0);

    // Taken by the quick link only (Git not yet fetched); after a restart, the same again is passed over quietly.
    say(&mut ea, "Five");
    ea.publish();
    let five = to_b.lock().unwrap().clone();
    assert_eq!(texts(&arrived(eb.collect_quick(), &a_id)), ["Five"]);
    drop(eb);
    let (mut again, _) = engine(&people[1], prepare_open(&people[1].home, &people[1].repo).unwrap().unwrap());
    let (_, lb, _, to_again) = mem_pair(&a_id, &b_id, u64::MAX);
    again.add_link(Box::new(lb));
    again.begin(None);
    again.collect_quick();
    to_again.lock().unwrap().extend(five);
    assert!(texts(&arrived(again.collect_quick(), &a_id)).is_empty(), "taken in the last run");
    assert_eq!(again.dropped(), 0, "and not counted as refused");
    let saved = team_store::load_saved(&people[1].home, &again.shared().team).unwrap();
    assert!(saved.lately.get(&a_id).is_some_and(|l| !l.is_empty()), "what was taken lately is kept between runs");
    let _ = std::fs::remove_dir_all(bare.parent().unwrap());
}

/// Gives each engine's links a moment, and gathers what they brought.
fn pump(engines: &mut [&mut Engine], events: &mut [Vec<Event>]) {
    for (engine, seen) in engines.iter_mut().zip(events.iter_mut()) {
        seen.extend(engine.publish());
        seen.extend(engine.collect_quick());
    }
    std::thread::sleep(Duration::from_millis(50));
}

fn pump_until(engines: &mut [&mut Engine], events: &mut [Vec<Event>], what: &str, done: impl Fn(&[&mut Engine], &[Vec<Event>]) -> bool) {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(40) {
        pump(engines, events);
        if done(engines, events) {
            return;
        }
    }
    panic!("timed out waiting for {what}");
}

fn link_state(events: &[Event], kind: LinkKind) -> Option<&LinkState> {
    events.iter().rev().find_map(|e| if let Event::Link(k, state) = e && *k == kind { Some(state) } else { None })
}

/// The messages from `from` among the events, in order.
fn heard(events: &[Event], from: &str) -> Vec<String> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Arrived { from: who, action: Action::Message { text, .. }, .. } if who == from => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Where the parcels among the events were saved.
fn saved_parcels(events: &[Event]) -> Vec<PathBuf> {
    events
        .iter()
        .filter_map(|e| match e {
            Event::Arrived { action: Action::Send { .. }, saved: Some(path), .. } => Some(path.clone()),
            _ => None,
        })
        .collect()
}

#[test]
fn the_relay_and_direct_links_carry_the_team_and_git_carries_on_when_the_relay_goes() {
    let (bare, people, mut ea, mut eb) = pair_of_engines("relay");
    let (a_id, b_id, team) = (ea.shared().me.clone(), eb.shared().me.clone(), ea.shared().team.clone());
    // One server, as the team's relay is: the mailbox and the iroh relay, with the same self-signed certificate.
    let (cert, key, fp) = test_cert();
    let mailbox = FakeRelay::start_with(&["pass-a", "pass-b"], &cert, &key, fp);
    let mut iroh = IrohRelay::start(&cert, &key, &["pass-a", "pass-b"]);
    mailbox.set_iroh_relay(&iroh.url);
    for engine in [&mut ea, &mut eb] {
        // Direct links only through the relay, so that when it goes, they go too.
        engine.direct_options = DirectOptions { loopback: true, relay_only: true };
    }
    let mut events = vec![Vec::new(), Vec::new()];
    events[0].extend(ea.use_relay(Some(RelayPass::parse(&mailbox.pass("pass-a")).unwrap())));
    events[1].extend(eb.use_relay(Some(RelayPass::parse(&mailbox.pass("pass-b")).unwrap())));

    // Invites carry the team's relay, never anyone's pass.
    let invite = team_invite::read(&ea.shared().invite("Dana").unwrap()).unwrap();
    assert_eq!(invite.relay, Some(format!("limoniter-relay://127.0.0.1:{}/?fp={}", mailbox.addr.port(), hex(&fp))));

    // Each hears the other's presence through the relay, with the endpoint id their direct link is reached at.
    pump_until(&mut [&mut ea, &mut eb], &mut events, "both links up and both presences in", |e, ev| {
        e[0].presences.get(&b_id).is_some_and(|p| p.3.is_some())
            && e[1].presences.get(&a_id).is_some_and(|p| p.3.is_some())
            && ev.iter().all(|ev| link_state(ev, LinkKind::Relay).is_some_and(LinkState::is_up) && link_state(ev, LinkKind::Direct).is_some_and(LinkState::is_up))
    });

    // A message, there at once with no Git fetch; when Git brings it too, it's passed over.
    events.iter_mut().for_each(Vec::clear);
    say(&mut ea, "Quickly");
    pump_until(&mut [&mut ea, &mut eb], &mut events, "the message", |_, ev| heard(&ev[1], &a_id) == ["Quickly"]);
    assert!(heard(&eb.poll(), &a_id).is_empty(), "Git's copy is passed over");

    // With the mailbox refusing posts, a 5 MB parcel and a message can only go directly.
    mailbox.refuse_posts(true);
    events.iter_mut().for_each(Vec::clear);
    let big: Vec<u8> = (0..5 * 1024 * 1024u32).map(|i| (i % 251) as u8).collect();
    let said = post(&mut ea, Action::Send { to: Some(b_id.clone()), kind: ParcelKind::File, name: "big.bin".into(), path: None, bytes: big.clone() });
    assert!(said.is_empty(), "5 MB may go while the relay or a direct link works: {said:?}");
    pump_until(&mut [&mut ea, &mut eb], &mut events, "the parcel, directly", |_, ev| !saved_parcels(&ev[1]).is_empty());
    assert!(std::fs::read(&saved_parcels(&events[1])[0]).unwrap() == big, "the parcel arrives whole");
    say(&mut ea, "Directly");
    pump_until(&mut [&mut ea, &mut eb], &mut events, "the message, directly", |_, ev| heard(&ev[1], &a_id) == ["Directly"]);
    assert!(heard(&eb.poll(), &a_id).is_empty());
    assert_eq!((ea.dropped(), eb.dropped()), (0, 0), "nothing that came twice was counted as refused");
    mailbox.refuse_posts(false);

    // The relay goes away, the mailbox and the iroh relay both. Git carries on alone.
    mailbox.stop();
    iroh.stop();
    events.iter_mut().for_each(Vec::clear);
    pump_until(&mut [&mut ea, &mut eb], &mut events, "the relay and direct links down", |_, ev| {
        ev.iter().all(|ev| link_state(ev, LinkKind::Relay).is_some_and(|s| !s.is_up()) && link_state(ev, LinkKind::Direct).is_some_and(|s| !s.is_up()))
    });
    say(&mut ea, "Through Git");
    ea.publish();
    assert_eq!(heard(&eb.poll(), &a_id), ["Through Git"]);
    let said = post(&mut ea, Action::Send { to: None, kind: ParcelKind::File, name: "big.bin".into(), path: None, bytes: vec![0; 3 * 1024 * 1024] });
    assert!(said.iter().any(|e| matches!(e, Event::Problem(p) if p.contains("Git alone"))), "big parcels wait for the relay again: {said:?}");

    // The passes are only ever in the secret store: never in teams.json, the team's state, or anything said.
    for person in &people {
        for file in [person.home.data.join("teams.json"), person.home.team_folder(&team).join("state.json"), person.home.team_folder(&team).join("relay.json")] {
            let text = std::fs::read_to_string(&file).unwrap_or_default();
            assert!(!text.contains("pass-a") && !text.contains("pass-b"), "{} holds a pass", file.display());
        }
    }
    assert!(person_secrets_hold(&people[0], "pass-a"));
    assert!(!format!("{events:?}").contains("pass-"), "no event mentions a pass");

    // Stopping: the links go, and so does the pass.
    let said = ea.use_relay(None);
    assert!(said.iter().any(|e| matches!(e, Event::Link(LinkKind::Relay, LinkState::Off))));
    assert!(crate::team_relay::load_pass(&*people[0].home.secrets, &team).is_none());
    assert!(!person_secrets_hold(&people[0], "pass-a"));
    let _ = std::fs::remove_dir_all(bare.parent().unwrap());
}

/// Whether anything in a person's secret store holds these words.
fn person_secrets_hold(person: &Person, words: &str) -> bool {
    let folder = person.home.data.parent().unwrap().join(format!("{}-secrets", person.repo.file_name().unwrap().to_string_lossy()));
    std::fs::read_dir(folder).map(|d| d.flatten().any(|f| std::fs::read_to_string(f.path()).is_ok_and(|t| t.contains(words)))).unwrap_or(false)
}
