use super::*;
use crate::catalogue::Source;
/// A folder of the test's own (named apart from ZXDB's tests', which share the process).
fn temp(name: &str) -> PathBuf {
    crate::zxdb::tests::temp(&format!("al-{name}"))
}

pub(crate) const DISK: &[u8] = b"A pretend ST disk image: Turrican II, the first disk";
const DISK_B: &[u8] = b"Another pretend ST disk image, an MSA this time";

fn sha512(bytes: &[u8]) -> String {
    use sha2::Digest;
    crate::dev_hash::hex(&sha2::Sha512::digest(bytes))
}

/// A dump in Atari Legend's own style (mysqldump's: `DROP TABLE`, `LOCK TABLES`, conditional comments, `INSERT INTO t
/// VALUES` with no column names, rows many to an INSERT), around a few real games, with tables the converter leaves
/// out (password tokens, comments) and an e-mail address it must drop.
fn dump() -> String {
    format!(
        r#"/*M!999999\- enable the sandbox mode */
-- MariaDB dump 10.19-11.8.6-MariaDB, for debian-linux-gnu (x86_64)
--
-- Host: db.example.com    Database: dbs1
-- ------------------------------------------------------
/*!40101 SET NAMES utf8mb4 */;
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;

DROP TABLE IF EXISTS `games`;
CREATE TABLE `games` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `name` varchar(255) DEFAULT NULL COMMENT 'Main name of a game',
  `game_series_id` int(11) DEFAULT NULL,
  `players_same_machine` int(11) DEFAULT NULL,
  `players_multiple_machines` int(11) DEFAULT NULL,
  `made_with_ai` tinyint(1) NOT NULL DEFAULT 0,
  `slug` varchar(255) NOT NULL,
  PRIMARY KEY (`id`),
  KEY `series` (`game_series_id`)
) ENGINE=InnoDB AUTO_INCREMENT=7750 DEFAULT CHARSET=utf8mb4 COLLATE=utf8mb4_unicode_ci;
LOCK TABLES `games` WRITE;
/*!40000 ALTER TABLE `games` DISABLE KEYS */;
INSERT INTO `games` VALUES
(1,'Turrican II: The Final Fight',1,1,NULL,0,'turrican-2-the-final-fight'),
(2,'Wings of Death',NULL,2,NULL,0,'wings-of-death'),
(3,'Lethal Xcess \'Wings of Death II\'',NULL,NULL,NULL,1,'lethal-xcess');
/*!40000 ALTER TABLE `games` ENABLE KEYS */;
UNLOCK TABLES;

CREATE TABLE `game_akas` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `game_id` int(11) NOT NULL DEFAULT 0,
  `name` varchar(255) DEFAULT NULL,
  `language_id` char(2) DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8mb4;
INSERT INTO `game_akas` VALUES (1,1,'Turrican 2','en'),(2,2,'Wings of Death - Ödland',NULL);

CREATE TABLE `game_series` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) NOT NULL, PRIMARY KEY (`id`));
INSERT INTO `game_series` VALUES (1,'Turrican');

CREATE TABLE `genres` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `genres` VALUES (1,'Platform'),(2,'Shoot em up');
CREATE TABLE `game_genre` (`game_id` int(11) DEFAULT NULL, `genre_id` int(11) DEFAULT NULL);
INSERT INTO `game_genre` VALUES (1,1),(2,2),(3,2);

CREATE TABLE `companies` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) DEFAULT NULL, `profile` mediumtext DEFAULT NULL, `imgext` enum('png','jpg') DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `companies` VALUES (1,'Rainbow Arts','Founded in Germany.\r\nWell known.','png'),(2,'Software Horizons',NULL,NULL),(3,'Thalion Software',NULL,NULL);

CREATE TABLE `game_releases` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `game_id` int(11) NOT NULL,
  `name` varchar(255) DEFAULT NULL,
  `date` date DEFAULT NULL,
  `license` enum('Commercial','Non-Commercial') DEFAULT NULL,
  `type` enum('Re-release','Budget','Budget re-release') DEFAULT NULL,
  `company_id` int(11) DEFAULT NULL,
  `hd_installable` tinyint(1) DEFAULT NULL,
  `status` enum('Unfinished','Development','Unreleased') DEFAULT NULL,
  `notes` mediumtext DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB;
INSERT INTO `game_releases` VALUES
(1,1,'','1991-12-01','Commercial',NULL,1,NULL,NULL,NULL),
(2,1,'Turrican II (Budget)','1992-06-00',NULL,'Budget re-release',2,NULL,NULL,'It\'s cheaper'),
(3,2,NULL,'1990-01-01','Commercial',NULL,3,NULL,NULL,NULL),
(4,3,NULL,NULL,NULL,NULL,NULL,NULL,'Unreleased',NULL);
CREATE TABLE `game_release_distributor` (`game_release_id` int(11) NOT NULL, `company_id` int(11) NOT NULL);
INSERT INTO `game_release_distributor` VALUES (1,2);
CREATE TABLE `languages` (`id` char(2) NOT NULL, `name` varchar(255) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `languages` VALUES ('en','English'),('de','German');
CREATE TABLE `game_release_language` (`id` int(11) NOT NULL AUTO_INCREMENT, `game_release_id` int(11) NOT NULL, `language_id` char(2) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `game_release_language` VALUES (1,1,'en'),(2,1,'de');

CREATE TABLE `developer_roles` (`id` int(11) NOT NULL DEFAULT 0, `name` varchar(255) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `developer_roles` VALUES (1,'Developer');
CREATE TABLE `game_developer` (`company_id` int(11) DEFAULT NULL, `game_id` int(11) DEFAULT NULL, `developer_role_id` int(11) DEFAULT NULL);
INSERT INTO `game_developer` VALUES (3,2,1);

CREATE TABLE `individuals` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) DEFAULT NULL, `profile` mediumtext DEFAULT NULL, `imgext` enum('png') DEFAULT NULL, `email` varchar(50) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `individuals` VALUES (1,'Chris Hülsbeck','Composer.',NULL,'chris@example.com'),(2,'Manfred Trenz',NULL,NULL,'manfred@example.com');
CREATE TABLE `individual_roles` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `individual_roles` VALUES (1,'Programming'),(2,'Music'),(3,'Graphics');
CREATE TABLE `game_individual` (`id` int(11) NOT NULL AUTO_INCREMENT, `game_id` int(11) DEFAULT NULL, `individual_id` int(11) DEFAULT NULL, `individual_role_id` int(11) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `game_individual` VALUES (1,1,2,1),(2,1,1,2),(3,1,2,3);

CREATE TABLE `media_types` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) NOT NULL, PRIMARY KEY (`id`));
INSERT INTO `media_types` VALUES (2,'Floppy Disk');
CREATE TABLE `media` (`id` int(11) NOT NULL AUTO_INCREMENT, `game_release_id` int(11) NOT NULL, `media_type_id` int(11) DEFAULT NULL, `label` varchar(255) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `media` VALUES (1,1,2,'Disk 1'),(2,1,2,NULL);
CREATE TABLE `dumps` (`id` int(11) NOT NULL AUTO_INCREMENT, `media_id` int(11) NOT NULL, `format` enum('stx','msa','raw','scp','st') DEFAULT NULL, `sha512` char(128) DEFAULT NULL, `size` int(10) unsigned DEFAULT NULL, `notes` mediumtext DEFAULT NULL, `user_id` int(11) NOT NULL, `track_picture` tinyint(1) NOT NULL DEFAULT 0, `created_at` datetime DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `dumps` VALUES (1,1,'st','{sha_a}',{size_a},'',4,1,'2018-12-16 19:50:27'),(2,2,'msa','{sha_b}',{size_b},'Cracked',34,1,'2018-12-26 11:53:41');

CREATE TABLE `screenshots` (`id` int(11) NOT NULL AUTO_INCREMENT, `imgext` enum('png','gif') DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `screenshots` VALUES (2,'png'),(3,'gif');
CREATE TABLE `game_screenshot` (`id` int(11) NOT NULL AUTO_INCREMENT, `game_id` int(11) DEFAULT NULL, `screenshot_id` int(11) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `game_screenshot` VALUES (1,1,3),(2,1,2);

CREATE TABLE `locations` (`id` int(11) NOT NULL AUTO_INCREMENT, `continent_code` char(2) DEFAULT NULL, `name` varchar(255) NOT NULL, `iso2` char(2) DEFAULT NULL, `iso3` char(3) DEFAULT NULL, `type` enum('Continent','Country') NOT NULL, PRIMARY KEY (`id`));
INSERT INTO `locations` VALUES (1,'EU','United Kingdom','GB','GBR','Country'),(2,'EU','Germany','DE','DEU','Country');
CREATE TABLE `magazines` (`id` int(11) NOT NULL AUTO_INCREMENT, `name` varchar(255) DEFAULT NULL, `created_at` timestamp NULL DEFAULT NULL, `updated_at` timestamp NULL DEFAULT NULL, `location_id` int(11) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `magazines` VALUES (1,'ST Format',NULL,NULL,1),(2,'The One',NULL,NULL,1),(3,'ST Aktuell',NULL,NULL,2);
CREATE TABLE `magazine_issues` (`id` int(11) NOT NULL AUTO_INCREMENT, `issue` int(11) DEFAULT NULL, `imgext` enum('png','jpg','jpeg') DEFAULT NULL, `magazine_id` int(11) NOT NULL DEFAULT 0, `published` date DEFAULT NULL, `archiveorg_url` varchar(255) DEFAULT NULL, `created_at` timestamp NULL DEFAULT NULL, `updated_at` timestamp NULL DEFAULT NULL, `alternate_url` varchar(255) DEFAULT NULL, `page_count` int(11) DEFAULT NULL, `circulation` int(11) DEFAULT NULL, `label` varchar(255) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `magazine_issues` VALUES
(1,5,'jpeg',1,'1990-05-01','https://archive.org/details/st-format-05/',NULL,NULL,NULL,NULL,NULL,NULL),
(2,6,'jpeg',1,'1990-06-01',NULL,NULL,NULL,'https://example.com/stformat6.pdf',NULL,NULL,NULL),
(3,36,'jpeg',2,'1991-09-01','https://archive.org/details/theone-magazine-36/',NULL,NULL,NULL,NULL,NULL,'Christmas Special');
CREATE TABLE `magazine_index_types` (`id` bigint(20) unsigned NOT NULL AUTO_INCREMENT, `name` varchar(255) NOT NULL, PRIMARY KEY (`id`));
INSERT INTO `magazine_index_types` VALUES (1,'Review'),(2,'Type-in listing'),(3,'News');
CREATE TABLE `magazine_indices` (`id` int(11) NOT NULL AUTO_INCREMENT, `magazine_issue_id` int(11) NOT NULL DEFAULT 0, `game_id` int(11) DEFAULT 0, `score` varchar(11) DEFAULT NULL, `page` int(11) DEFAULT NULL, `title` varchar(1024) DEFAULT NULL, `created_at` timestamp NULL DEFAULT NULL, `updated_at` timestamp NULL DEFAULT NULL, `menu_software_id` bigint(20) unsigned DEFAULT NULL, `magazine_index_type_id` bigint(20) unsigned DEFAULT NULL, `individual_id` int(11) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `magazine_indices` VALUES
(1,1,2,'94%',41,NULL,NULL,NULL,NULL,1,NULL),
(2,1,1,'90%',12,NULL,NULL,NULL,NULL,1,NULL),
(3,1,3,NULL,NULL,NULL,NULL,NULL,NULL,3,NULL),
(4,1,3,NULL,70,NULL,NULL,NULL,NULL,2,NULL),
(5,2,1,NULL,8,NULL,NULL,NULL,NULL,1,NULL),
(6,3,0,NULL,3,'Editorial',NULL,NULL,NULL,3,NULL);

CREATE TABLE `password_resets` (`email` varchar(255) NOT NULL, `token` varchar(255) NOT NULL, `created_at` timestamp NULL DEFAULT NULL);
INSERT INTO `password_resets` VALUES ('someone@example.com','secrettoken123','2020-01-01 00:00:00');
CREATE TABLE `game_comments` (`id` int(11) NOT NULL AUTO_INCREMENT, `game_id` int(11) DEFAULT NULL, `comment` mediumtext, `user_id` int(11) DEFAULT NULL, PRIMARY KEY (`id`));
INSERT INTO `game_comments` VALUES (1,1,'Great game; \'really\' great; (honest), "truly"',7);
/*!40014 SET FOREIGN_KEY_CHECKS=@OLD_FOREIGN_KEY_CHECKS */;
-- Dump completed on 2026-12-06 3:00:00
"#,
        sha_a = sha512(DISK),
        size_a = DISK.len(),
        sha_b = sha512(DISK_B),
        size_b = DISK_B.len(),
    )
}

/// A folder holding the sample dump converted.
pub(crate) fn sample(name: &str) -> (PathBuf, AtariLegend) {
    let folder = temp(name);
    let converted = convert_stream(dump().as_bytes(), &database_path(&folder), Some("2026-12-06"), &Progress::default()).unwrap();
    assert!(converted.fts, "the SQLite built in has FTS5");
    (folder.clone(), AtariLegend::new(folder))
}

fn query(text: &str) -> Query {
    Query { text: text.to_string(), ..Default::default() }
}

/// A gzip file, as the site's dumps are: a header (here with the name field set, which `gunzip` has to skip), the
/// deflated bytes and the trailer.
fn gzip(bytes: &[u8]) -> Vec<u8> {
    let mut out = vec![0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3];
    out.extend_from_slice(b"2026-12-06.sql\0");
    out.extend(miniz_oxide::deflate::compress_to_vec(bytes, 6));
    out.extend(crate::dev_hash::crc32(bytes).to_le_bytes());
    out.extend((bytes.len() as u32).to_le_bytes());
    out
}

fn ids(hits: &[Hit]) -> Vec<i64> {
    hits.iter().map(|h| h.id).collect()
}

#[test]
fn gzip_is_unpacked_as_it_is_read_and_other_files_are_refused() {
    use std::io::Read;
    let text = "Some text, repeated. ".repeat(5000);
    let mut out = String::new();
    crate::zxdb_import::gunzip(&gzip(text.as_bytes())[..]).unwrap().read_to_string(&mut out).unwrap();
    assert_eq!(out, text);
    // Without the optional fields too, and with the extra, comment and header-checksum fields.
    let mut plain = vec![0x1f, 0x8b, 8, 0, 0, 0, 0, 0, 0, 3];
    plain.extend(miniz_oxide::deflate::compress_to_vec(b"hello", 6));
    let mut hello = String::new();
    crate::zxdb_import::gunzip(&plain[..]).unwrap().read_to_string(&mut hello).unwrap();
    assert_eq!(hello, "hello");
    let mut fancy = vec![0x1f, 0x8b, 8, 4 | 16 | 2, 0, 0, 0, 0, 0, 3, 3, 0, 1, 2, 3];
    fancy.extend_from_slice(b"a comment\0");
    fancy.extend_from_slice(&[0, 0]);
    fancy.extend(miniz_oxide::deflate::compress_to_vec(b"hello", 6));
    let mut hello = String::new();
    crate::zxdb_import::gunzip(&fancy[..]).unwrap().read_to_string(&mut hello).unwrap();
    assert_eq!(hello, "hello");
    assert!(crate::zxdb_import::gunzip(&b"PK\x03\x04 a zip"[..]).is_err());
    assert!(crate::zxdb_import::gunzip(&b"short"[..]).is_err());
    let mut damaged = gzip(b"hello hello hello hello");
    damaged.truncate(30);
    let mut sink = String::new();
    assert!(crate::zxdb_import::gunzip(&damaged[..]).unwrap().read_to_string(&mut sink).is_err());
}

#[test]
fn the_dump_is_converted_leaving_out_what_isnt_about_games() {
    let (folder, _) = sample("convert");
    let db = Connection::open(database_path(&folder)).unwrap();
    let tables: Vec<String> = db.prepare("SELECT name FROM sqlite_master WHERE type = 'table' AND name NOT LIKE 'lim_search%' AND name NOT LIKE 'sqlite_%' ORDER BY name").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    assert!(tables.contains(&"games".to_string()) && tables.contains(&"dumps".to_string()) && tables.contains(&"magazine_indices".to_string()) && tables.contains(&"lim_meta".to_string()));
    // Passwords' tokens and comments are never stored.
    assert!(!tables.contains(&"password_resets".to_string()) && !tables.contains(&"game_comments".to_string()), "{tables:?}");
    assert_eq!(db.query_row("SELECT COUNT(*) FROM games", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
    // MySQL's escapes are undone, and the e-mail addresses are gone while the rest of the person stays.
    assert_eq!(db.query_row("SELECT name FROM games WHERE id = 3", [], |r| r.get::<_, String>(0)).unwrap(), "Lethal Xcess 'Wings of Death II'");
    let columns: Vec<String> = db.prepare("PRAGMA table_info(individuals)").unwrap().query_map([], |r| r.get(1)).unwrap().map(Result::unwrap).collect();
    assert!(!columns.contains(&"email".to_string()) && columns.contains(&"profile".to_string()), "{columns:?}");
    let everything: String = db.query_row("SELECT group_concat(name || coalesce(profile, ''), ' ') FROM individuals", [], |r| r.get(0)).unwrap();
    assert!(!everything.contains("example.com"));
    assert_eq!(meta(&db, "format").as_deref(), Some(FORMAT));
    assert_eq!(meta(&db, "version").as_deref(), Some("2026-12-06"));
    // The disks are indexed by their checksum.
    assert_eq!(db.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = 'lim_dumps_sha512'", [], |r| r.get::<_, i64>(0)).unwrap(), 1);
    // A dump with no games isn't Atari Legend's.
    assert!(convert_stream(&b"CREATE TABLE `other` (`id` int(11));"[..], &folder.join("x.sqlite"), None, &Progress::default()).is_err());
    assert!(!folder.join("x.sqlite").exists());
}

#[test]
fn the_dump_converted_a_few_bytes_at_a_time_is_the_same() {
    struct Trickle<'a>(&'a [u8], usize);
    impl std::io::Read for Trickle<'_> {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            self.1 = self.1 % 7 + 1;
            let n = self.1.min(out.len()).min(self.0.len());
            out[..n].copy_from_slice(&self.0[..n]);
            self.0 = &self.0[n..];
            Ok(n)
        }
    }
    let folder = temp("trickle");
    let text = dump();
    let converted = convert_stream(Trickle(text.as_bytes(), 0), &database_path(&folder), None, &Progress::default()).unwrap();
    let (_, whole) = sample("trickle-whole");
    let whole_rows = whole.with(|db| Ok(meta(db, "rows"))).unwrap().unwrap();
    assert_eq!(converted.rows.to_string(), whole_rows);
}

#[test]
fn games_are_found_by_title_other_title_company_and_person() {
    let (_, source) = sample("search");
    assert!(source.installed());
    let hits = source.search(&query("turrican")).unwrap();
    assert_eq!(hits[0].title, "Turrican II: The Final Fight");
    assert_eq!((hits[0].year, hits[0].publisher.as_deref(), hits[0].genre.as_deref()), (Some(1991), Some("Rainbow Arts"), Some("Platform")));
    assert_eq!(hits[0].why, Why::Title);
    assert_eq!(hits[0].machines, vec!["atarist"]);
    assert_eq!(hits[0].availability.status, Status::Elsewhere);
    assert_eq!(hits[0].source, SOURCE_ID);
    // Another title, with accents folded.
    let aka = source.search(&query("odland")).unwrap();
    assert_eq!((aka[0].title.as_str(), aka[0].why.clone()), ("Wings of Death", Why::Alias("Wings of Death - Ödland".to_string())));
    assert_eq!(source.search(&query("turrican 2")).unwrap()[0].id, 1);
    // A company's and a person's names find their games (the publisher, the distributor, the developer, the author).
    assert_eq!(source.search(&query("rainbow")).unwrap()[0].why, Why::Publisher("Rainbow Arts".to_string()));
    assert_eq!(source.search(&query("horizons")).unwrap()[0].id, 1);
    assert_eq!(source.search(&query("thalion")).unwrap()[0].id, 2);
    let person = source.search(&query("hulsbeck")).unwrap();
    assert_eq!((person[0].id, person[0].why.clone()), (1, Why::Author("Chris Hülsbeck".to_string())));
    // The best first: "Wings of Death" itself before the game whose title only has it inside.
    let wings = source.search(&query("wings of death")).unwrap();
    assert_eq!(ids(&wings), vec![2, 3]);
    // Filters.
    let mut q = query("");
    q.years = Some((1990, 1990));
    assert_eq!(ids(&source.search(&q).unwrap()), vec![2]);
    q.years = None;
    q.genre = Some("shoot".to_string());
    assert_eq!(ids(&source.search(&q).unwrap()), vec![3, 2]);
    q.genre = None;
    q.status = vec![Status::Unknown];
    assert_eq!(ids(&source.search(&q).unwrap()), vec![3, 2]);
    q.status = vec![Status::Elsewhere];
    assert_eq!(ids(&source.search(&q).unwrap()), vec![1], "only Turrican II has a disk image");
    q.status = vec![];
    // Other machines have nothing here; and no type-ins.
    q.machine = Some("c64".to_string());
    assert!(source.search(&q).unwrap().is_empty());
    let mut tins = query("turrican");
    tins.type_ins_only = true;
    assert!(source.search(&tins).unwrap().is_empty());
    let mut few = query("o");
    few.most = 2;
    assert_eq!(source.search(&few).unwrap().len(), 2);
    assert_eq!(source.genres().unwrap(), vec!["Platform", "Shoot em up"]);
    assert_eq!(source.credit(), "Atari Legend (CC BY-NC-SA 4.0)");
    assert_eq!(source.about().as_deref(), Some("2026-12-06"));
    // The catalogue's own search, which asks only for the machines a source has.
    let all: Vec<std::sync::Arc<dyn Source>> = vec![std::sync::Arc::new(AtariLegend::new(source.folder().to_path_buf()))];
    let mut st = query("turrican");
    st.machine = Some("atarist".to_string());
    assert_eq!(crate::catalogue::search(&all, &st).unwrap()[0].id, 1);
    st.machine = Some("amiga".to_string());
    assert!(crate::catalogue::search(&all, &st).unwrap().is_empty());
}

#[test]
fn searching_works_without_fts5_too() {
    let folder = temp("plain");
    crate::zxdb_import::NO_FTS.with(|f| f.set(true));
    let converted = convert_stream(dump().as_bytes(), &database_path(&folder), None, &Progress::default());
    crate::zxdb_import::NO_FTS.with(|f| f.set(false));
    assert!(!converted.unwrap().fts);
    let source = AtariLegend::new(folder);
    assert_eq!(source.search(&query("turrican fin")).unwrap()[0].id, 1);
    assert_eq!(source.search(&query("hulsbeck")).unwrap()[0].id, 1);
}

#[test]
fn an_entry_has_its_releases_makers_pictures_disks_and_magazine_mentions() {
    let (_, source) = sample("entry");
    let entry = source.entry(1).unwrap().unwrap();
    assert_eq!(entry.title, "Turrican II: The Final Fight");
    assert_eq!(entry.year, Some(1991));
    assert_eq!(entry.genre.as_deref(), Some("Platform"));
    assert_eq!(entry.players, Some(1));
    assert_eq!(entry.aliases, vec!["Turrican 2"]);
    assert_eq!(entry.language.as_deref(), Some("English, German"));
    // Releases: the original first, the publisher then the distributor; a month's 00 isn't a month.
    assert_eq!(entry.releases.len(), 2);
    assert_eq!((entry.releases[0].year, entry.releases[0].month, entry.releases[0].day), (Some(1991), Some(12), Some(1)));
    assert_eq!(entry.releases[0].publishers.iter().map(|p| p.name.as_str()).collect::<Vec<_>>(), vec!["Rainbow Arts", "Software Horizons"]);
    assert_eq!((entry.releases[1].year, entry.releases[1].month), (Some(1992), Some(6)));
    assert!(entry.notes.iter().any(|n| n.kind == "Series" && n.text == "Turrican"));
    assert!(entry.notes.iter().any(|n| n.kind == "Release 2" && n.text.contains("Turrican II (Budget)") && n.text.contains("Budget re-release") && n.text.contains("It's cheaper")));
    // People, each once with all their roles; a company's number is positive and a person's negative.
    let manfred = entry.authors.iter().find(|a| a.label.name == "Manfred Trenz").unwrap();
    assert_eq!((manfred.label.id, manfred.roles.clone()), (-2, vec!["Programming".to_string(), "Graphics".to_string()]));
    assert_eq!(entry.authors.iter().find(|a| a.label.name == "Chris Hülsbeck").unwrap().roles, vec!["Music"]);
    let wings = source.entry(2).unwrap().unwrap();
    assert_eq!((wings.authors[0].label.id, wings.authors[0].roles.clone()), (3, vec!["Developer".to_string()]));
    // Screenshots at the site's own addresses; disk images recorded but not fetchable, with their checksums.
    let shots: Vec<&Download> = entry.downloads.iter().filter(|d| d.kind == FileKind::RunningScreen).collect();
    assert_eq!(shots.len(), 2);
    assert_eq!(shots[0].url.as_deref(), Some("https://www.atarilegend.com/games/turrican-2-the-final-fight/screenshot-2.png"));
    assert_eq!(shots[1].url.as_deref(), Some("https://www.atarilegend.com/games/turrican-2-the-final-fight/screenshot-3.gif"));
    assert!(shots.iter().all(|s| s.fetchable));
    let disks: Vec<&Download> = entry.downloads.iter().filter(|d| d.kind == FileKind::Disk).collect();
    assert_eq!(disks.len(), 2);
    assert_eq!((disks[0].name.as_str(), disks[0].size, disks[0].fetchable), ("Disk 1.st", Some(DISK.len() as u64), false));
    assert!(disks[0].comments.as_deref().unwrap().contains(&sha512(DISK)));
    assert!(disks[1].comments.as_deref().unwrap().contains("Cracked"));
    assert!(disks[0].refused.is_some());
    assert!(entry.pictures().len() == 2 && entry.programs().is_empty());
    // Where magazines wrote about it, oldest first.
    assert_eq!(entry.references.len(), 2);
    let first = &entry.references[0];
    assert_eq!((first.magazine.as_str(), first.issue.as_str(), first.year, first.month, first.page, first.kind.as_str()), ("ST Format", "5", Some(1990), Some(5), 12, "Review"));
    assert_eq!(entry.references[1].issue, "6");
    // A game with no release has no year, and its AI note; one that doesn't exist is none.
    let lethal = source.entry(3).unwrap().unwrap();
    assert_eq!(lethal.year, None);
    assert!(lethal.notes.iter().any(|n| n.text.contains("AI")));
    assert_eq!(lethal.availability.status, Status::Unknown);
    assert!(source.entry(99).unwrap().is_none());
}

#[test]
fn companies_and_people_have_their_works() {
    let (_, source) = sample("label");
    let company = source.label(1).unwrap().unwrap();
    assert_eq!((company.name.as_str(), company.kind.as_deref()), ("Rainbow Arts", Some("Company")));
    assert_eq!(company.works.len(), 1);
    assert_eq!(company.works[0].why, Why::Publisher("Rainbow Arts".to_string()));
    // The distributor and the developer count too.
    assert_eq!(source.label(2).unwrap().unwrap().works[0].id, 1);
    assert_eq!(source.label(3).unwrap().unwrap().works[0].id, 2);
    let person = source.label(-2).unwrap().unwrap();
    assert_eq!((person.name.as_str(), person.kind.as_deref(), person.works.len()), ("Manfred Trenz", Some("Person"), 1));
    assert!(source.label(-99).unwrap().is_none() && source.label(99).unwrap().is_none());
}

#[test]
fn a_disk_is_recognised_by_its_sha512_and_size() {
    let (_, source) = sample("recognise");
    let hits = source.recognise(DISK, "anything.st").unwrap();
    assert_eq!(hits.len(), 1);
    assert_eq!((hits[0].id, hits[0].why.clone()), (1, Why::Checksum));
    assert_eq!(source.recognise(DISK_B, "x.msa").unwrap()[0].id, 1);
    let mut changed = DISK.to_vec();
    changed[3] ^= 0xFF;
    assert!(source.recognise(&changed, "x.st").unwrap().is_empty());
    assert!(source.recognise(b"", "x").unwrap().is_empty());
    let all: Vec<std::sync::Arc<dyn Source>> = vec![std::sync::Arc::new(AtariLegend::new(source.folder().to_path_buf()))];
    assert_eq!(crate::catalogue::recognise(&all, DISK, "d")[0].title, "Turrican II: The Final Fight");
}

#[test]
fn magazines_issues_and_an_issues_index_in_page_order() {
    let (folder, source) = sample("magazines");
    let magazines = source.magazines().unwrap();
    assert_eq!(magazines.iter().map(|m| (m.name.as_str(), m.issues)).collect::<Vec<_>>(), vec![("ST Aktuell", 0), ("ST Format", 2), ("The One", 1)]);
    assert_eq!(magazines[1].country.as_deref(), Some("GB"));
    assert_eq!(magazines[0].country.as_deref(), Some("DE"));
    let issues = source.issues(1).unwrap();
    assert_eq!(issues.iter().map(|i| (i.number, i.year, i.month)).collect::<Vec<_>>(), vec![(Some(5), Some(1990), Some(5)), (Some(6), Some(1990), Some(6))]);
    assert_eq!(issues[0].name(), "5");
    assert_eq!(issues[0].date(), "1 May 1990");
    // The scan Atari Legend links to is kept as a link, not taken for a PDF.
    assert_eq!(issues[0].files[0].url.as_deref(), Some("https://archive.org/details/st-format-05/"));
    assert_eq!(issues[0].files[0].kind, FileKind::Link);
    assert!(issues[0].pdf.is_none());
    assert_eq!(issues[1].files[0].url.as_deref(), Some("https://example.com/stformat6.pdf"));
    let special = source.issue(3).unwrap().unwrap();
    assert_eq!((special.magazine.as_str(), special.special.as_deref(), special.name().as_str()), ("The One", Some("Christmas Special"), "36, Christmas Special"));
    assert!(source.issue(99).unwrap().is_none());
    // An issue found from what its cover says: a misspelt name, the number, the year.
    let found = source.find_issue("ST FORMAT!", Some(6), Some(1990), None).unwrap();
    assert_eq!(found[0].id, 2);
    assert_eq!(source.find_issue("ST Fomat", Some(5), None, Some(5)).unwrap()[0].id, 1);
    assert!(source.find_issue("", None, None, None).unwrap().is_empty());
    assert!(source.find_issue("Amiga Power", None, None, None).unwrap().is_empty());
    // The index of an issue, in page order, with the unpaged last (page 0: not known).
    let index = index_of(&folder, 1).unwrap();
    assert_eq!(index.iter().map(|(page, kind, game, _)| (*page, kind.as_str(), *game)).collect::<Vec<_>>(), vec![(12, "Review", 1), (41, "Review", 2), (70, "Type-in listing", 3), (0, "News", 3)]);
    // Type-ins: only the kinds that say so.
    let type_ins = source.type_ins(1).unwrap();
    assert_eq!(type_ins.len(), 1);
    assert_eq!((type_ins[0].page, type_ins[0].kind.as_str(), type_ins[0].entry.id), (70, "Type-in listing", 3));
    assert!(source.type_ins(2).unwrap().is_empty());
    // A magazine's PDF the person said was an issue is known by its checksum, kept apart from the dump.
    assert!(source.recognise_issue(b"%PDF a magazine").unwrap().is_none());
    source.remember_issue(b"%PDF a magazine", 2).unwrap();
    assert_eq!(source.recognise_issue(b"%PDF a magazine").unwrap().unwrap().id, 2);
    assert!(source.recognise_issue(b"%PDF another").unwrap().is_none());
}

#[test]
fn a_screenshot_is_fetched_once_into_the_cache_and_only_from_the_site() {
    let (folder, source) = sample("screens");
    let entry = source.entry(1).unwrap().unwrap();
    let shot = entry.downloads.iter().find(|d| d.kind == FileKind::RunningScreen).unwrap().clone();
    // The real address is the site's own, which the tests never reach.
    assert!(source.fetch_file(&shot, &Progress::default()).is_err());
    let picture = folder.join("elsewhere.png");
    std::fs::write(&picture, b"\x89PNG pretend picture").unwrap();
    let mut local = shot.clone();
    local.url = Some(format!("file://{}", picture.display()));
    let path = source.fetch_file(&local, &Progress::default()).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"\x89PNG pretend picture");
    assert!(path.starts_with(folder.join("screens")));
    // Fetched once: the file is there, so it isn't asked for again.
    std::fs::remove_file(&picture).unwrap();
    assert_eq!(source.fetch_file(&local, &Progress::default()).unwrap(), path);
    // Anything but a screenshot at the site's own address is refused: other sites, the pictures' archive, a path out.
    let mut other = shot.clone();
    other.url = Some("https://example.com/screenshot-2.png".to_string());
    assert!(source.fetch_file(&other, &Progress::default()).is_err());
    other.url = Some("https://www.atarilegend.com/data/database-dumps/2026-07-26-images.zip".to_string());
    assert!(source.fetch_file(&other, &Progress::default()).is_err());
    other.url = Some("https://www.atarilegend.com/games/../data/x".to_string());
    assert!(source.fetch_file(&other, &Progress::default()).is_err());
    let mut disk = entry.downloads.iter().find(|d| d.kind == FileKind::Disk).unwrap().clone();
    assert!(source.fetch_file(&disk, &Progress::default()).is_err());
    disk.url = Some("https://www.atarilegend.com/games/x".to_string());
    assert!(source.fetch_file(&disk, &Progress::default()).is_err());
}

// ---------- Fetching ----------

const LISTING: &str = r#"<html><pre>
<a href="2026-07-26-images.zip">2026-07-26-images.zip</a>
<a href="2026-07-26-users-ddl.sql.gz">2026-07-26-users-ddl.sql.gz</a>
<a href="2026-07-26.sql.gz">2026-07-26.sql.gz</a>
<a href="2026-12-13-images.zip">2026-12-13-images.zip</a>
<a href="2026-12-13-users-ddl.sql.gz">2026-12-13-users-ddl.sql.gz</a>
<a href="2026-12-06.sql.gz">2026-12-06.sql.gz</a>
<a href="2026-08-02.sql.gz">2026-08-02.sql.gz</a>
</pre></html>"#;

/// A site's listing page with a dump in it (the newest by date, not by place), and its pictures' archive and users'
/// file, which must never be touched.
fn site(name: &str) -> (PathBuf, String) {
    let site = temp(name);
    std::fs::write(site.join("index.html"), LISTING).unwrap();
    std::fs::write(site.join("2026-12-06.sql.gz"), gzip(dump().as_bytes())).unwrap();
    std::fs::write(site.join("2026-12-13-images.zip"), b"not for Limoniter").unwrap();
    std::fs::write(site.join("2026-12-13-users-ddl.sql.gz"), b"not a dump").unwrap();
    let address = format!("file://{}", site.join("index.html").display());
    (site, address)
}

#[test]
fn only_a_dated_dump_is_taken_never_the_users_file_or_the_pictures() {
    let (site, listing) = site("newest");
    let (date, address) = newest_dump(&listing).unwrap();
    assert_eq!(date, "2026-12-06");
    assert_eq!(address, format!("file://{}/2026-12-06.sql.gz", site.display()));
    // A listing with nothing but those two kinds has no dump.
    std::fs::write(site.join("only.html"), r#"<a href="2026-12-13-images.zip">x</a><a href="2026-12-13-users-ddl.sql.gz">y</a>"#).unwrap();
    assert!(newest_dump(&format!("file://{}", site.join("only.html").display())).is_err());
    assert!(newest_dump("https://www.atarilegend.com/data/database-dumps/").is_err(), "tests never reach the web");
}

#[test]
fn the_dump_is_fetched_converted_and_put_in_place() {
    let (site, listing) = site("fetch");
    let folder = site.join("kept");
    let source = AtariLegend::with_address(folder.clone(), &listing);
    assert!(!source.installed());
    assert!(source.search(&query("turrican")).is_err());
    let progress = Progress::default();
    source.fetch_or_update(&progress).unwrap();
    assert!(source.installed());
    assert!(!folder.join("dump.sql.gz").exists(), "the dump is removed once it's converted");
    assert!(!folder.join("atarilegend.sqlite.new").exists());
    assert_eq!(source.search(&query("turrican")).unwrap()[0].id, 1);
    assert_eq!(kept(&folder).version.as_deref(), Some("2026-12-06"));
    assert_eq!(source.about().as_deref(), Some("2026-12-06"));

    // The weekly check: not due just after fetching; due a week later; the same dump isn't news, a newer one is.
    assert_eq!(source.check_for_update().unwrap(), None);
    let later = now() + CHECK_EVERY + 5;
    assert_eq!(check_for_update(&folder, &listing, later).unwrap(), None);
    let newer = LISTING.replace("</pre>", "<a href=\"2027-01-03.sql.gz\">2027-01-03.sql.gz</a></pre>");
    std::fs::write(site.join("index.html"), newer).unwrap();
    assert_eq!(check_for_update(&folder, &listing, later + 1).unwrap(), None, "asked at most once a week");
    assert_eq!(check_for_update(&folder, &listing, later + CHECK_EVERY + 5).unwrap().as_deref(), Some("2027-01-03"));
    // Fetched again, the database is replaced while the old one is closed.
    std::fs::write(site.join("2027-01-03.sql.gz"), gzip(dump().replace("Wings of Death", "Wings of Doom").as_bytes())).unwrap();
    source.fetch_or_update(&Progress::default()).unwrap();
    assert_eq!(source.search(&query("wings of doom")).unwrap()[0].id, 2);
    assert_eq!(kept(&folder).version.as_deref(), Some("2027-01-03"));
}

#[test]
fn a_broken_dump_leaves_the_old_database_working() {
    let (site, listing) = site("broken");
    let folder = site.join("kept");
    let source = AtariLegend::with_address(folder.clone(), &listing);
    source.fetch_or_update(&Progress::default()).unwrap();
    std::fs::write(site.join("2026-12-20.sql.gz"), gzip(b"INSERT INTO `nothing` VALUES (1);")).unwrap();
    std::fs::write(site.join("index.html"), LISTING.replace("</pre>", "<a href=\"2026-12-20.sql.gz\">x</a></pre>")).unwrap();
    assert!(source.fetch_or_update(&Progress::default()).is_err());
    assert!(!folder.join("atarilegend.sqlite.new").exists() && !folder.join("dump.sql.gz").exists());
    assert_eq!(source.search(&query("turrican")).unwrap()[0].id, 1);
    // And a dump that isn't gzip at all.
    std::fs::write(site.join("2026-12-20.sql.gz"), b"plain text").unwrap();
    assert!(source.fetch_or_update(&Progress::default()).is_err());
    assert_eq!(source.search(&query("turrican")).unwrap()[0].id, 1);
}

#[test]
fn a_stopped_fetch_leaves_nothing() {
    let (site, listing) = site("stopped");
    let folder = site.join("kept");
    let source = AtariLegend::with_address(folder.clone(), &listing);
    let progress = Progress::default();
    progress.stop();
    assert!(source.fetch_or_update(&progress).is_err());
    assert!(!source.installed());
    assert!(!folder.join("dump.sql.gz").exists() && !folder.join("dump.part").exists() && !folder.join("atarilegend.sqlite.new").exists());
}

#[test]
fn a_dump_converted_differently_is_not_opened() {
    let (folder, source) = sample("format");
    Connection::open(database_path(&folder)).unwrap().execute("UPDATE lim_meta SET value = '0' WHERE key = 'format'", []).unwrap();
    assert!(source.search(&query("turrican")).is_err());
}

#[test]
fn dates_are_read_as_far_as_they_are_known() {
    assert_eq!(ymd(Some("1991-12-01")), (Some(1991), Some(12), Some(1)));
    assert_eq!(ymd(Some("1992-06-00")), (Some(1992), Some(6), None));
    assert_eq!(ymd(Some("1992-00-00")), (Some(1992), None, None));
    assert_eq!(ymd(Some("0000-00-00")), (None, None, None));
    assert_eq!(ymd(None), (None, None, None));
}

// ---------- The real dump ----------

/// Run with `--ignored --nocapture` and `LIMONITER_AL_DUMP` set to a real `YYYY-MM-DD.sql.gz`.
#[test]
#[ignore]
fn the_real_dump_converts_and_answers() {
    let Ok(dump) = std::env::var("LIMONITER_AL_DUMP") else {
        eprintln!("LIMONITER_AL_DUMP isn't set: nothing to do.");
        return;
    };
    let folder = temp("real");
    let started = std::time::Instant::now();
    let converted = convert_gz(Path::new(&dump), &database_path(&folder), Some("real"), &Progress::default()).unwrap();
    let size = std::fs::metadata(database_path(&folder)).unwrap().len();
    eprintln!("Converted {} tables, {} rows ({} skipped) in {:.1} s; {:.1} MB; FTS5: {}", converted.tables, converted.rows, converted.skipped, started.elapsed().as_secs_f64(), size as f64 / 1e6, converted.fts);
    assert!(converted.rows > 100_000 && converted.fts);
    let source = AtariLegend::new(folder.clone());
    let db = Connection::open(database_path(&folder)).unwrap();
    for table in ["password_resets", "game_comments", "game_votes", "users"] {
        assert_eq!(db.query_row("SELECT COUNT(*) FROM sqlite_master WHERE name = ?1", [table], |r| r.get::<_, i64>(0)).unwrap(), 0, "{table} was kept");
    }
    let columns: Vec<String> = db.prepare("PRAGMA table_info(individuals)").unwrap().query_map([], |r| r.get(1)).unwrap().map(Result::unwrap).collect();
    assert!(!columns.contains(&"email".to_string()));
    let count = |sql: &str| db.query_row(sql, [], |r| r.get::<_, i64>(0)).unwrap();
    eprintln!(
        "{} games, {} disk images with a SHA-512, {} issues, {} index lines",
        count("SELECT COUNT(*) FROM games"),
        count("SELECT COUNT(*) FROM dumps WHERE sha512 IS NOT NULL"),
        count("SELECT COUNT(*) FROM magazine_issues"),
        count("SELECT COUNT(*) FROM magazine_indices")
    );
    let timed = std::time::Instant::now();
    let hits = source.search(&query("turrican")).unwrap();
    eprintln!("Turrican: {} hits in {:.0} ms; first {:?} ({:?}, {:?})", hits.len(), timed.elapsed().as_secs_f64() * 1000.0, hits[0].title, hits[0].year, hits[0].publisher);
    assert!(hits.iter().any(|h| h.title.starts_with("Turrican")));
    let entry = source.entry(hits[0].id).unwrap().unwrap();
    eprintln!("{}: {} releases, {} authors, {} downloads, {} references", entry.title, entry.releases.len(), entry.authors.len(), entry.downloads.len(), entry.references.len());
    // A disk image's own checksum, from the dump, is found again by the same lookup a file's takes.
    let (sha, size, game): (String, i64, i64) = db.query_row("SELECT d.sha512, d.size, r.game_id FROM dumps d JOIN media m ON m.id = d.media_id JOIN game_releases r ON r.id = m.game_release_id WHERE d.sha512 IS NOT NULL LIMIT 1", [], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?))).unwrap();
    let plan: String = db.prepare("EXPLAIN QUERY PLAN SELECT d.id FROM dumps d WHERE d.sha512 = ?1").unwrap().query_map([&sha], |r| r.get::<_, String>(3)).unwrap().filter_map(Result::ok).collect::<Vec<_>>().join("; ");
    eprintln!("a disk of game {game} ({size} bytes): {plan}");
    assert!(plan.contains("lim_dumps_sha512"));
    let magazines = source.magazines().unwrap();
    eprintln!("{} magazines: {}", magazines.len(), magazines.iter().map(|m| format!("{} ({})", m.name, m.issues)).collect::<Vec<_>>().join(", "));
    let busiest = magazines.iter().max_by_key(|m| m.issues).unwrap();
    let issue = &source.issues(busiest.id).unwrap()[0];
    let index = index_of(&folder, issue.id).unwrap();
    eprintln!("{} issue {:?}: {} index lines, first {:?}; scan {:?}", issue.magazine, issue.number, index.len(), index.first(), issue.files.first().and_then(|f| f.url.clone()));
    let kinds: Vec<String> = db.prepare("SELECT name FROM magazine_index_types").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
    eprintln!("index kinds: {kinds:?}");
}

#[test]
fn a_dump_that_arrived_unpacked_converts_as_a_gzipped_one_does() {
    // Offered gzip, the site's server sends its .sql.gz with Content-Encoding: gzip and the web library unpacks it on
    // the way (0.23's first "Get Atari Legend" said "That isn't a gzip file"): both forms convert.
    let folder = temp("unpacked");
    let (packed, plain) = (folder.join("dump.sql.gz"), folder.join("plain.sql.gz"));
    std::fs::write(&packed, gzip(dump().as_bytes())).unwrap();
    std::fs::write(&plain, dump()).unwrap();
    for (from, to) in [(&packed, "a.sqlite"), (&plain, "b.sqlite")] {
        let converted = convert_gz(from, &folder.join(to), Some("2026-12-13"), &Progress::default()).unwrap();
        assert!(converted.rows > 0);
        let db = Connection::open(folder.join(to)).unwrap();
        assert_eq!(db.query_row("SELECT COUNT(*) FROM games", [], |r| r.get::<_, i64>(0)).unwrap(), 3);
    }
}
