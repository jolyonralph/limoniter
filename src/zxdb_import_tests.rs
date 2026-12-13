use super::*;
use crate::zxdb::tests::{sample_dump, temp};

/// Gives what it reads a few bytes at a time, so that every value, escape and keyword is split between reads
/// somewhere.
struct Trickle<'a> {
    bytes: &'a [u8],
    at: usize,
    step: usize,
}

impl Read for Trickle<'_> {
    fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
        self.step = self.step % 7 + 1;
        let n = self.step.min(out.len()).min(self.bytes.len() - self.at);
        out[..n].copy_from_slice(&self.bytes[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}

fn open(path: &Path) -> rusqlite::Connection {
    rusqlite::Connection::open(path).unwrap()
}

fn one<T: rusqlite::types::FromSql>(db: &rusqlite::Connection, sql: &str) -> T {
    db.query_row(sql, [], |r| r.get(0)).unwrap()
}

#[test]
fn the_dump_converts_however_its_bytes_arrive() {
    let folder = temp("import-trickle");
    let target = folder.join("zxdb.sqlite");
    let dump = sample_dump();
    let kept = Kept { version: Some("Version 1.0.248".into()), committed: Some("2026-12-12T04:48:21Z".into()), made: Some("2026-12-12 01:37".into()), checked: 5 };
    let converted = convert(Trickle { bytes: dump.as_bytes(), at: 0, step: 0 }, &target, &kept, &Progress::default()).unwrap();
    assert_eq!((converted.tables, converted.skipped, converted.fts), (29, 0, true));
    let db = open(&target);
    // Every row read is kept.
    let tables: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'lim_%' AND name NOT LIKE 'sqlite_%'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(tables.len(), 29);
    let stored: i64 = tables.iter().map(|t| one::<i64>(&db, &format!("SELECT COUNT(*) FROM \"{t}\""))).sum();
    assert_eq!(converted.rows, stored as u64);
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM entries"), 10, "two INSERTs into one table");
    assert_eq!(one::<String>(&db, "SELECT title FROM entries WHERE id = 90001"), r#"Dave's "Big" Adventure \ Part 1"#);
    assert_eq!(one::<String>(&db, "SELECT text FROM notes WHERE id = 1"), "In-game music while you play.\nA first for the Spectrum.");
    assert_eq!(one::<String>(&db, "SELECT title FROM entries WHERE id = 90005"), "Willy's Mod");
    assert_eq!(one::<String>(&db, "SELECT name FROM labels WHERE id = 106"), "José Ángel Pérez");
    assert_eq!(one::<Option<i64>>(&db, "SELECT genretype_id FROM entries WHERE id = 90002"), None);
    assert_eq!(one::<f64>(&db, "SELECT release_price FROM releases WHERE entry_id = 2617"), 5.5);
    assert_eq!(one::<String>(&db, "SELECT typeof(machinetype_id) FROM entries WHERE id = 3012"), "integer");
    assert_eq!(one::<String>(&db, "SELECT link_mask FROM issues WHERE id = 979"), "/pub/sinclair/magazines/Crash/Issue{i2}/Pages/Crash{i2}{p5}.jpg");
    // What's known about it.
    assert_eq!(one::<String>(&db, "SELECT value FROM lim_meta WHERE key = 'version'"), "Version 1.0.248");
    assert_eq!(one::<String>(&db, "SELECT value FROM lim_meta WHERE key = 'format'"), FORMAT);
    assert_eq!(one::<String>(&db, "SELECT value FROM lim_meta WHERE key = 'search'"), "fts5");
}

#[test]
fn keys_and_indexes_are_made_for_joins() {
    let folder = temp("import-indexes");
    let target = folder.join("zxdb.sqlite");
    convert(sample_dump().as_bytes(), &target, &Kept::default(), &Progress::default()).unwrap();
    let db = open(&target);
    let indexes: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type = 'index' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    for wanted in ["ix_downloads_entry_id", "ix_magrefs_issue_id", "ix_magrefs_entry_id", "ix_magrefs_label_id", "ix_issues_magazine_id", "ix_authors_team_id", "ix_authors_label_id", "ix_publishers_label_id", "lim_titles_key", "lim_names_name", "lim_downloads_md5"] {
        assert!(indexes.contains(&wanted.to_string()), "{wanted}");
    }
    // Not where the primary key starts with the column already, nor on a column pointing at a short list of kinds.
    for unwanted in ["ix_aliases_entry_id", "ix_authors_entry_id", "ix_downloads_filetype_id", "ix_entries_machinetype_id", "ix_downloads_language_id", "ix_releases_currency_id"] {
        assert!(!indexes.contains(&unwanted.to_string()), "{unwanted}");
    }
    // A single whole-number key is the row's own number; others are kept as keys.
    let sql: String = one(&db, "SELECT sql FROM sqlite_master WHERE name = 'entries'");
    assert!(sql.contains("\"id\" INTEGER PRIMARY KEY"), "{sql}");
    let sql: String = one(&db, "SELECT sql FROM sqlite_master WHERE name = 'aliases'");
    assert!(sql.contains("PRIMARY KEY (\"entry_id\", \"release_seq\", \"language_id\", \"title\")"), "{sql}");
    // The names files are recognised by: a zip's by what's in it.
    let names: Vec<String> = db.prepare("SELECT name FROM lim_names WHERE download_id IN (18838, 160781, 18846) ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert_eq!(names, ["manic.zip", "manicminer.scr", "manicminer.tzx"]);
    assert_eq!(one::<i64>(&db, "SELECT COUNT(*) FROM lim_titles WHERE key = 'manicminer'"), 3, "two entries and an alias");
}

#[test]
fn create_statements_are_read_for_their_columns_and_key() {
    let table = parse_create("TABLE IF NOT EXISTS `t` (\n  `id` int(11) NOT NULL,\n  `price` decimal(9,2) DEFAULT NULL,\n  `name` varchar(10) COLLATE utf8_bin NOT NULL DEFAULT 'a,b',\n  `pic` mediumblob,\n  PRIMARY KEY (`id`),\n  KEY `k` (`name`),\n  CONSTRAINT `c` CHECK (`name` not like '%,(%')\n) ENGINE=InnoDB").unwrap();
    assert_eq!(table.name, "t");
    assert_eq!(table.columns, [("id".to_string(), "INTEGER"), ("price".to_string(), "REAL"), ("name".to_string(), "TEXT"), ("pic".to_string(), "BLOB")]);
    assert_eq!(table.key, ["id"]);
    assert_eq!(table.integer_key(), Some("id"));
    assert!(parse_create("DATABASE IF NOT EXISTS `zxdb`").is_none());
    assert_eq!(split_items("a, b (c, d), 'e,\\'f', g"), ["a", "b (c, d)", "'e,\\'f'", "g"]);
}

#[test]
fn a_zipped_dump_is_unpacked_as_its_read() {
    let folder = temp("import-zip");
    let dump = sample_dump();
    let deflated = crate::geo_shp::zip_write(&[("ZXDB_mysql.sql".to_string(), dump.clone().into_bytes())]);
    // Read back a few bytes at a time.
    let mut unpacked = String::new();
    first_file_in_zip(Trickle { bytes: &deflated, at: 0, step: 0 }).unwrap().read_to_string(&mut unpacked).unwrap();
    assert_eq!(unpacked, dump);
    // From a file, with progress through the zip.
    let zip = folder.join("ZXDB_mysql.sql.zip");
    std::fs::write(&zip, &deflated).unwrap();
    let progress = Progress::default();
    let converted = convert_zip(&zip, &folder.join("zxdb.sqlite"), &Kept::default(), &progress).unwrap();
    assert!(converted.rows > 100);
    assert_eq!(progress.stage(), crate::catalogue::Stage::Indexing, "the last stage it reported");
    assert_eq!(zip_date(&zip).map(|d| d.len()), Some(16));
    // Stored rather than deflated.
    let mut stored = b"PK\x03\x04".to_vec();
    stored.extend([20, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
    stored.extend(3u32.to_le_bytes());
    stored.extend(1u16.to_le_bytes());
    stored.extend(0u16.to_le_bytes());
    stored.extend(b"xabcdef");
    let mut text = String::new();
    first_file_in_zip(&stored[..]).unwrap().read_to_string(&mut text).unwrap();
    assert_eq!(text, "abc");
    assert!(first_file_in_zip(&b"not a zip at all, not at all, no"[..]).is_err());
    // A damaged stream is an error, not an endless read.
    let mut damaged = deflated.clone();
    damaged.truncate(deflated.len() / 2);
    let mut text = String::new();
    assert!(first_file_in_zip(&damaged[..]).unwrap().read_to_string(&mut text).is_err());
}

#[test]
fn a_bad_or_stopped_conversion_leaves_nothing_behind() {
    let folder = temp("import-bad");
    let target = folder.join("zxdb.sqlite");
    for bad in ["INSERT INTO `nowhere` (`a`) VALUES (1);", "CREATE TABLE `entries` (`id` int(11)) ENGINE=InnoDB; INSERT INTO `entries` (`id`) VALUES (1, 2);", "CREATE TABLE `entries` (`id` int(11)); INSERT INTO `entries` (`id`) VALUES ('unclosed", "-- nothing but a comment\n"] {
        assert!(convert(bad.as_bytes(), &target, &Kept::default(), &Progress::default()).is_err(), "{bad}");
        assert!(!target.exists(), "{bad}");
    }
    let progress = Progress::default();
    progress.stop();
    let many: String = format!("CREATE TABLE `entries` (`id` int(11)); INSERT INTO `entries` (`id`) VALUES {};", (0..10_000).map(|n| format!("({n})")).collect::<Vec<_>>().join(","));
    assert_eq!(convert(many.as_bytes(), &target, &Kept::default(), &progress).unwrap_err(), "Stopped.");
    assert!(!target.exists());
}

#[test]
fn a_fetched_dump_takes_the_old_ones_place_only_when_whole() {
    let folder = temp("import-fetch");
    let source = temp("import-fetch-source");
    let zip = source.join("dump.zip");
    std::fs::write(&zip, crate::geo_shp::zip_write(&[("ZXDB_mysql.sql".to_string(), sample_dump().into_bytes())])).unwrap();
    let commits = source.join("commits.json");
    std::fs::write(&commits, r#"[{"sha": "6987b5", "commit": {"committer": {"date": "2026-12-12T04:48:21Z"}, "message": "Version 1.0.248\n\nMore entries."}}]"#).unwrap();
    let address = |path: &Path| format!("file://{}", path.display());
    let progress = Progress::default();
    let (temp_db, kept) = fetch_and_convert(&folder, &address(&zip), Some(&address(&commits)), &progress).unwrap();
    assert_eq!((kept.version.as_deref(), kept.committed.as_deref()), (Some("Version 1.0.248"), Some("2026-12-12T04:48:21Z")));
    assert!(kept.made.is_some());
    assert!(!folder.join("ZXDB_mysql.sql.zip").exists(), "the zip goes once it's converted");
    install(&temp_db, &folder, &kept).unwrap();
    assert!(!temp_db.exists());
    let db = crate::zxdb::Db::open(&folder).unwrap();
    assert_eq!(db.about().version.as_deref(), Some("Version 1.0.248"));
    assert_eq!(db.about().entries, 10);
    drop(db);
    assert_eq!(self::kept(&folder), kept);
    // A dump that isn't one leaves the old database as it was.
    let broken = source.join("broken.zip");
    std::fs::write(&broken, b"PK\x03\x04 and then nothing much").unwrap();
    assert!(fetch_and_convert(&folder, &address(&broken), None, &Progress::default()).is_err());
    assert!(!folder.join("zxdb.sqlite.new").exists());
    assert_eq!(crate::zxdb::Db::open(&folder).unwrap().about().entries, 10);
    // Nor does one that can't be reached.
    assert!(fetch_and_convert(&folder, &address(&source.join("missing.zip")), None, &Progress::default()).is_err());
    assert!(fetch_and_convert(&folder, "https://example.com/never.zip", None, &Progress::default()).unwrap_err().contains("never go to the web"));
    assert!(crate::zxdb::Db::open(&folder).is_ok());
}

#[test]
fn a_newer_dump_is_looked_for_at_most_once_a_month() {
    let folder = temp("import-update");
    let source = temp("import-update-source");
    let commits = source.join("commits.json");
    let answer = |date: &str| format!(r#"[{{"commit": {{"committer": {{"date": "{date}"}}, "message": "Version 1.0.249"}}}}]"#);
    std::fs::write(&commits, answer("2027-01-20T10:00:00Z")).unwrap();
    let address = format!("file://{}", commits.display());
    let now = 2_000_000_000;
    // Nothing here yet: nothing to update.
    assert!(!check_due(&folder, now));
    assert_eq!(check_for_update(&folder, &address, now).unwrap(), None);
    std::fs::write(crate::zxdb::database_path(&folder), b"a database").unwrap();
    keep(&folder, &Kept { committed: Some("2026-12-12T04:48:21Z".into()), checked: now - 3600, ..Kept::default() }).unwrap();
    // Asked an hour ago: not again (the address isn't even read).
    assert!(!check_due(&folder, now));
    assert_eq!(check_for_update(&folder, "file:///nowhere/at/all.json", now).unwrap(), None);
    // A month on: asked, and a newer one found; then not again for a month.
    let later = now + CHECK_EVERY;
    assert!(check_due(&folder, later));
    assert_eq!(check_for_update(&folder, &address, later).unwrap(), Some(Version { committed: "2027-01-20T10:00:00Z".into(), name: "Version 1.0.249".into() }));
    assert_eq!(kept(&folder).checked, later);
    assert_eq!(check_for_update(&folder, &address, later + 60).unwrap(), None);
    // The same as the one here: nothing newer.
    std::fs::write(&commits, answer("2026-12-12T04:48:21Z")).unwrap();
    assert_eq!(check_for_update(&folder, &address, later + 2 * CHECK_EVERY).unwrap(), None);
    // An answer that isn't GitHub's is an error, still remembered as asked.
    std::fs::write(&commits, "{\"message\": \"API rate limit exceeded\"}").unwrap();
    assert!(check_for_update(&folder, &address, later + 4 * CHECK_EVERY).is_err());
    assert_eq!(kept(&folder).checked, later + 4 * CHECK_EVERY);
}
