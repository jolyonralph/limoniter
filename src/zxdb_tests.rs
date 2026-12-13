use super::*;
use crate::catalogue::Source;

/// A small dump in ZXDB's own style (HeidiSQL's header, `CREATE TABLE IF NOT EXISTS` with MySQL's keys and checks,
/// rows many to an INSERT, MySQL's escapes, NULLs and UTF-8), with the tables the questions use. The data is made up
/// around a few well-known games. `@JSW_MD5@` and `@JSW_SIZE@` are the checksum and size of `jsw_zip()`.
const DUMP: &str = r#"-- --------------------------------------------------------
-- Host:                         127.0.0.1
-- Server version:               10.3.10-MariaDB - mariadb.org binary distribution
-- Server OS:                    Win64
-- HeidiSQL Version:             9.4.0.5125
-- --------------------------------------------------------

/*!40101 SET @OLD_CHARACTER_SET_CLIENT=@@CHARACTER_SET_CLIENT */;
/*!40101 SET NAMES utf8 */;
/*!50503 SET NAMES utf8mb4 */;
/*!40014 SET @OLD_FOREIGN_KEY_CHECKS=@@FOREIGN_KEY_CHECKS, FOREIGN_KEY_CHECKS=0 */;
/*!40101 SET @OLD_SQL_MODE=@@SQL_MODE, SQL_MODE='NO_AUTO_VALUE_ON_ZERO' */;


-- Dumping database structure for zxdb
CREATE DATABASE IF NOT EXISTS `zxdb` /*!40100 DEFAULT CHARACTER SET utf8 COLLATE utf8_bin */;
USE `zxdb`;

-- Dumping structure for table zxdb.aliases
CREATE TABLE IF NOT EXISTS `aliases` (
  `entry_id` int(11) NOT NULL,
  `release_seq` smallint(6) NOT NULL DEFAULT 0,
  `language_id` char(2) COLLATE utf8_bin NOT NULL,
  `title` varchar(250) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`entry_id`,`release_seq`,`language_id`,`title`),
  KEY `fk_alias_language` (`language_id`),
  CONSTRAINT `fk_alias_entry` FOREIGN KEY (`entry_id`) REFERENCES `entries` (`id`),
  CONSTRAINT `ck_alias_title` CHECK (`title`  not like '% %' and `title`  not like '%\n%' and `title`  not like '%&amp;%' and `title`  not like '[%' and `title`  not like '% ' and `title`  not like ' %')
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;

-- Dumping data for table zxdb.aliases: ~4 rows (approximately)
/*!40000 ALTER TABLE `aliases` DISABLE KEYS */;
INSERT INTO `aliases` (`entry_id`, `release_seq`, `language_id`, `title`) VALUES
	(2617, 0, 'en', 'Jet-Pac'),
	(3012, 0, 'en', 'Manic Miner'),
	(3012, 1, 'es', 'Minero Maníaco'),
	(90001, 0, 'en', 'Big Adventure');
/*!40000 ALTER TABLE `aliases` ENABLE KEYS */;

CREATE TABLE IF NOT EXISTS `authors` (
  `entry_id` int(11) NOT NULL,
  `label_id` int(11) NOT NULL,
  `team_id` int(11) DEFAULT NULL,
  `author_seq` smallint(6) NOT NULL DEFAULT 1,
  PRIMARY KEY (`entry_id`,`label_id`),
  UNIQUE KEY `uk_author` (`entry_id`,`author_seq`),
  KEY `fk_author_label` (`label_id`),
  KEY `fk_author_team` (`team_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `authors` (`entry_id`, `label_id`, `team_id`, `author_seq`) VALUES
	(2590, 100, NULL, 1),
	(2617, 104, 107, 1),
	(2617, 105, 107, 2),
	(2690, 104, 107, 1),
	(2690, 105, 107, 2),
	(3012, 100, NULL, 1),
	(90002, 109, NULL, 1),
	(90003, 109, NULL, 1),
	(90004, 106, NULL, 1),
	(90005, 109, NULL, 1);

CREATE TABLE IF NOT EXISTS `availabletypes` (
  `id` char(1) COLLATE utf8_bin NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `text` (`text`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `availabletypes` (`id`, `text`) VALUES
	('*', '** DUPLICATED **'),
	('A', 'Available'),
	('D', 'Distribution denied'),
	('S', 'Distribution denied - still for sale'),
	('?', 'MIA'),
	('N', 'Never released'),
	('R', 'Never released - recovered'),
	('T', 'Not Typed In'),
	('X', 'Not archived (available elsewhere)');

CREATE TABLE IF NOT EXISTS `booktypeins` (
  `entry_id` int(11) NOT NULL,
  `book_id` int(11) NOT NULL,
  `installment` smallint(6) NOT NULL DEFAULT 0,
  `volume` smallint(6) NOT NULL DEFAULT 0,
  `page` smallint(6) NOT NULL DEFAULT 0,
  `is_original` tinyint(1) NOT NULL DEFAULT 0,
  PRIMARY KEY (`entry_id`,`book_id`,`installment`,`volume`,`page`),
  CONSTRAINT `ck_booktypein_book` CHECK (`book_id` between 2000000 and 2999999)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `booktypeins` (`entry_id`, `book_id`, `installment`, `volume`, `page`, `is_original`) VALUES
	(90001, 2000497, 0, 0, 27, 1);

CREATE TABLE IF NOT EXISTS `currencies` (
  `id` char(3) COLLATE utf8_bin NOT NULL,
  `name` varchar(50) COLLATE utf8_bin NOT NULL,
  `symbol` varchar(20) COLLATE utf8_bin DEFAULT NULL,
  `prefix` tinyint(1) NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `currencies` (`id`, `name`, `symbol`, `prefix`) VALUES
	('CSK', 'Czechoslovak koruna', 'Kčs', 0),
	('GBP', 'British pound', '£', 1);

CREATE TABLE IF NOT EXISTS `downloads` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `entry_id` int(11) NOT NULL,
  `release_seq` smallint(6) NOT NULL DEFAULT 0,
  `file_link` varchar(250) COLLATE utf8_bin NOT NULL,
  `file_date` varchar(50) COLLATE utf8_bin DEFAULT NULL,
  `file_size` int(11) DEFAULT NULL,
  `file_md5` varchar(32) COLLATE utf8_bin DEFAULT NULL,
  `filetype_id` tinyint(4) NOT NULL,
  `scr_border` tinyint(1) NOT NULL DEFAULT 7,
  `language_id` char(2) COLLATE utf8_bin DEFAULT NULL,
  `is_demo` tinyint(1) NOT NULL,
  `schemetype_id` char(2) COLLATE utf8_bin DEFAULT NULL,
  `machinetype_id` tinyint(4) DEFAULT NULL,
  `file_code` varchar(50) COLLATE utf8_bin DEFAULT NULL,
  `file_barcode` varchar(50) COLLATE utf8_bin DEFAULT NULL,
  `file_dl` varchar(150) COLLATE utf8_bin DEFAULT NULL,
  `casetype_id` char(1) COLLATE utf8_bin DEFAULT NULL,
  `sourcetype_id` char(1) COLLATE utf8_bin DEFAULT NULL,
  `release_year` smallint(6) DEFAULT NULL,
  `comments` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `uk_download` (`file_link`,`entry_id`),
  CONSTRAINT `ck_download_link` CHECK (`file_link` like '/%' or `file_link` like 'http%')
) ENGINE=InnoDB AUTO_INCREMENT=208081 DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `downloads` (`id`, `entry_id`, `release_seq`, `file_link`, `file_date`, `file_size`, `file_md5`, `filetype_id`, `scr_border`, `language_id`, `is_demo`, `schemetype_id`, `machinetype_id`, `file_code`, `file_barcode`, `file_dl`, `casetype_id`, `sourcetype_id`, `release_year`, `comments`) VALUES
	(18838, 3012, 0, '/pub/sinclair/games/m/ManicMiner.tzx.zip', 'Feb 02 2007', 14220, NULL, 8, 0, 'en', 0, '--', 3, 'BBS00105', NULL, NULL, NULL, 'O', 1983, NULL),
	(18846, 3012, 0, '/pub/sinclair/screens/load/m/scr/ManicMiner.scr', 'Jul 29 2006', 6912, NULL, 1, 0, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(18849, 3012, 0, '/pub/sinclair/screens/in-game/m/ManicMiner.gif', 'Feb 11 2006', 2956, NULL, 2, 1, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(108626, 3012, 0, '/zxdb/sinclair/pokes/m/Manic Miner (1983)(Bug-Byte Software).pok', NULL, 2094, '7DACDD7DBDE526887469D65D2DA074CA', 74, 0, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(160781, 3012, 0, 'https://archive.org/download/rzxarchive/manic.zip', NULL, NULL, NULL, 63, 7, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, 'Recorded by a player'),
	(167240, 3012, 0, '/denied/entries/0003012/ManicMiner(ULAplus).tap.zip', NULL, 14193, '3eff3da12ea79af0246a659718c6b393', 8, 0, 'en', 0, '--', 3, NULL, NULL, NULL, NULL, NULL, NULL, 'ULAplus version'),
	(200001, 2590, 0, '/pub/sinclair/games/j/JetSetWilly.tap.zip', 'Apr 23 1998', @JSW_SIZE@, '@JSW_MD5@', 8, 0, 'en', 0, '--', 3, NULL, NULL, NULL, NULL, NULL, 1984, NULL),
	(200010, 2690, 0, '/zxdb/sinclair/entries/0002690/KnightLore.tzx.zip', NULL, NULL, NULL, 8, 0, 'en', 0, '--', 3, NULL, NULL, NULL, NULL, NULL, 1984, NULL),
	(200011, 2690, 0, '/zxdb/sinclair/entries/0002690/KnightLore-run.scr', NULL, 6912, NULL, 2, 2, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(200020, 2617, 0, '/pub/sinclair/games/j/Jetpac.tap.zip', NULL, NULL, NULL, 8, 0, 'en', 0, '--', 1, NULL, NULL, NULL, NULL, NULL, 1983, NULL),
	(200021, 2617, 0, 'http://example.com/jetpac', NULL, NULL, NULL, 0, 0, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(200022, 2617, 0, '/pub/sinclair/games/j/Jetpac.exe', NULL, NULL, NULL, 20, 0, NULL, 0, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(200030, 90003, 0, '/zxdb/sinclair/entries/0090003/MazeRunner.tap.zip', NULL, NULL, NULL, 8, 0, 'en', 0, '--', 3, NULL, NULL, NULL, NULL, NULL, 1984, NULL),
	(200040, 90004, 0, '/zxdb/sinclair/entries/0090004/Café Quiz #1.tap', NULL, NULL, NULL, 8, 0, 'es', 0, '--', 5, NULL, NULL, NULL, NULL, NULL, 1987, NULL),
	(200050, 90001, 0, '/zxdb/sinclair/entries/0090001/..\\..\\evil.tap', NULL, NULL, NULL, 8, 0, 'en', 0, '--', 3, NULL, NULL, NULL, NULL, NULL, 1985, NULL);

CREATE TABLE IF NOT EXISTS `entries` (
  `id` int(11) NOT NULL,
  `title` varchar(250) COLLATE utf8_bin NOT NULL,
  `is_xrated` tinyint(1) NOT NULL,
  `machinetype_id` tinyint(4) DEFAULT NULL,
  `max_players` tinyint(4) NOT NULL DEFAULT 1,
  `genretype_id` tinyint(4) DEFAULT NULL,
  `spot_genretype_id` tinyint(4) DEFAULT NULL,
  `availabletype_id` char(1) COLLATE utf8_bin DEFAULT NULL,
  `without_load_screen` tinyint(1) NOT NULL,
  `without_inlay` tinyint(1) NOT NULL,
  `language_id` char(2) COLLATE utf8_bin DEFAULT NULL,
  `issue_id` int(11) DEFAULT NULL,
  PRIMARY KEY (`id`),
  KEY `fk_entry_machinetype` (`machinetype_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `entries` (`id`, `title`, `is_xrated`, `machinetype_id`, `max_players`, `genretype_id`, `spot_genretype_id`, `availabletype_id`, `without_load_screen`, `without_inlay`, `language_id`, `issue_id`) VALUES
	(2590, 'Jet Set Willy', 0, 3, 1, 13, NULL, 'A', 0, 0, 'en', NULL),
	(2617, 'Jetpac', 0, 1, 1, 15, NULL, 'A', 0, 0, 'en', NULL),
	(2690, 'Knight Lore', 0, 3, 1, 8, NULL, 'A', 0, 0, 'en', NULL),
	(3012, 'Manic Miner', 0, 3, 1, 13, NULL, 'S', 0, 0, 'en', NULL),
	(32032, 'Manic Miner', 0, 21, 1, 13, NULL, 'A', 1, 0, 'cs', NULL);
INSERT INTO `entries` (`id`, `title`, `is_xrated`, `machinetype_id`, `max_players`, `genretype_id`, `spot_genretype_id`, `availabletype_id`, `without_load_screen`, `without_inlay`, `language_id`, `issue_id`) VALUES
	(90001, 'Dave\'s "Big" Adventure \\ Part 1', 0, 3, 1, 5, NULL, 'A', 0, 0, 'en', NULL),
	(90002, 'Lunar Lander', 0, 3, 1, NULL, NULL, 'T', 0, 0, 'en', NULL),
	(90003, 'Maze Runner', 0, 3, 1, 15, NULL, 'A', 0, 0, 'en', NULL),
	(90004, 'Café Quiz', 0, 5, 2, 31, NULL, NULL, 0, 0, 'es', NULL),
	(90005, 'Willy''s Mod', 0, 3, 1, 13, NULL, 'A', 0, 0, 'en', NULL);

CREATE TABLE IF NOT EXISTS `files` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `label_id` int(11) DEFAULT NULL,
  `issue_id` int(11) DEFAULT NULL,
  `tool_id` int(11) DEFAULT NULL,
  `file_link` varchar(250) COLLATE utf8_bin NOT NULL,
  `file_date` varchar(50) COLLATE utf8_bin DEFAULT NULL,
  `file_size` int(11) DEFAULT NULL,
  `file_md5` varchar(32) COLLATE utf8_bin DEFAULT NULL,
  `filetype_id` tinyint(4) NOT NULL,
  `comments` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `files` (`id`, `label_id`, `issue_id`, `tool_id`, `file_link`, `file_date`, `file_size`, `file_md5`, `filetype_id`, `comments`) VALUES
	(4097, NULL, 2065, NULL, '/pub/sinclair/magazines/16-48Magazine/Issue01/16-48Magazine01_Front.jpg', 'Feb 08 2003', 319829, NULL, 55, '16/48 Magazine electronic magazine');

CREATE TABLE IF NOT EXISTS `filetypes` (
  `id` tinyint(4) NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `filetypes` (`id`, `text`) VALUES
	(0, 'Remote link'),
	(1, 'Loading screen'),
	(2, 'Running screen'),
	(8, 'Tape image'),
	(20, 'Archive file'),
	(55, 'Magazine cover'),
	(63, 'RZX playback file'),
	(74, 'POK pokes file');

CREATE TABLE IF NOT EXISTS `genretypes` (
  `id` tinyint(4) NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `genretypes` (`id`, `text`) VALUES
	(5, 'Adventure Game: Text-Only'),
	(8, 'Arcade Game: Adventure'),
	(13, 'Arcade Game: Platform'),
	(14, 'Arcade Game: Race \'n\' Chase'),
	(15, 'Arcade Game: Shoot-em-up'),
	(31, 'Casual Game: Quiz');

CREATE TABLE IF NOT EXISTS `issues` (
  `id` int(11) NOT NULL,
  `magazine_id` smallint(6) NOT NULL,
  `label_id` int(11) DEFAULT NULL,
  `label2_id` int(11) DEFAULT NULL,
  `date_year` smallint(6) DEFAULT NULL,
  `date_month` smallint(6) DEFAULT NULL,
  `date_day` smallint(6) DEFAULT NULL,
  `volume` smallint(6) DEFAULT NULL,
  `number` smallint(6) DEFAULT NULL,
  `special` varchar(100) COLLATE utf8_bin DEFAULT NULL,
  `supplement` varchar(100) COLLATE utf8_bin DEFAULT NULL,
  `cover_page` smallint(6) NOT NULL DEFAULT 1,
  `parent_id` int(11) DEFAULT NULL,
  `currency_id` char(3) COLLATE utf8_bin DEFAULT NULL,
  `price` decimal(9,2) DEFAULT NULL,
  `link_mask` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  `archive_mask` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  `translation_mask` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `issues` (`id`, `magazine_id`, `label_id`, `label2_id`, `date_year`, `date_month`, `date_day`, `volume`, `number`, `special`, `supplement`, `cover_page`, `parent_id`, `currency_id`, `price`, `link_mask`, `archive_mask`, `translation_mask`) VALUES
	(900, 51, 2840, NULL, 1984, 2, NULL, 1, 1, NULL, NULL, 1, NULL, 'GBP', 0.75, NULL, NULL, NULL),
	(979, 51, 2840, NULL, 1985, 1, NULL, 1, 12, 'Christmas Special 1984/85', NULL, 1, NULL, NULL, NULL, '/pub/sinclair/magazines/Crash/Issue{i2}/Pages/Crash{i2}{p5}.jpg', 'https://archive.org/download/crash-magazine-{i2}{u-}/Crash_{i2}_{M3}_{y4}.pdf', NULL),
	(1500, 187, NULL, NULL, 1984, 3, NULL, NULL, 17, NULL, NULL, 1, NULL, 'GBP', 0.75, NULL, NULL, NULL),
	(1786, 51, 2840, NULL, 1986, 4, NULL, 1, 27, NULL, 'Playing Tips Special', 1, 994, NULL, NULL, '/pub/sinclair/magazines/Crash/Issue{i2}/Supplement/Crash{i2}Supplement{p2}.jpg', 'https://archive.org/download/crash-magazine-27/Crash_27_Apr_1986.pdf', NULL),
	(2065, 1, NULL, NULL, 1987, NULL, NULL, NULL, 1, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL),
	(3001, 190, NULL, NULL, 1986, 9, NULL, NULL, 54, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL),
	(3002, 190, NULL, NULL, 1986, 10, NULL, NULL, 55, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL),
	(3003, 221, NULL, NULL, 1988, NULL, NULL, NULL, 7, NULL, NULL, 1, NULL, NULL, NULL, NULL, NULL, NULL);

CREATE TABLE IF NOT EXISTS `labels` (
  `id` int(11) NOT NULL,
  `name` varchar(100) COLLATE utf8_bin NOT NULL,
  `country_id` char(2) COLLATE utf8_bin DEFAULT NULL,
  `country2_id` char(2) COLLATE utf8_bin DEFAULT NULL,
  `from_id` int(11) DEFAULT NULL,
  `owner_id` int(11) DEFAULT NULL,
  `was_renamed` tinyint(1) NOT NULL DEFAULT 0,
  `deceased` varchar(200) COLLATE utf8_bin DEFAULT NULL,
  `link_wikipedia` varchar(200) COLLATE utf8_bin DEFAULT NULL,
  `link_site` varchar(200) COLLATE utf8_bin DEFAULT NULL,
  `labeltype_id` char(1) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`),
  UNIQUE KEY `name` (`name`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `labels` (`id`, `name`, `country_id`, `country2_id`, `from_id`, `owner_id`, `was_renamed`, `deceased`, `link_wikipedia`, `link_site`, `labeltype_id`) VALUES
	(100, 'Matthew Smith', 'GB', NULL, NULL, NULL, 0, NULL, 'https://en.wikipedia.org/wiki/Matthew_Smith_(games_programmer)', NULL, '+'),
	(101, 'Bug-Byte Software Ltd', 'GB', NULL, NULL, NULL, 0, NULL, NULL, NULL, 'Z'),
	(102, 'Software Projects Ltd', 'GB', NULL, NULL, NULL, 0, NULL, NULL, NULL, 'Z'),
	(103, 'Ultimate Play The Game', 'GB', NULL, NULL, NULL, 0, NULL, 'https://en.wikipedia.org/wiki/Ultimate_Play_the_Game', NULL, 'Z'),
	(104, 'Tim Stamper', 'GB', NULL, NULL, NULL, 0, NULL, NULL, NULL, '+'),
	(105, 'Chris Stamper', 'GB', NULL, NULL, NULL, 0, NULL, NULL, NULL, '+'),
	(106, 'José Ángel Pérez', 'ES', NULL, NULL, NULL, 0, NULL, NULL, NULL, '+'),
	(107, 'Ashby Computers & Graphics', 'GB', NULL, NULL, NULL, 0, NULL, NULL, NULL, 'Z'),
	(109, 'A. Reader', 'GB', NULL, NULL, NULL, 0, NULL, NULL, NULL, '+');

CREATE TABLE IF NOT EXISTS `labeltypes` (
  `id` char(1) COLLATE utf8_bin NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `labeltypes` (`id`, `text`) VALUES
	('Z', 'Company'),
	('-', 'Nickname'),
	('+', 'Person');

CREATE TABLE IF NOT EXISTS `languages` (
  `id` char(2) COLLATE utf8_bin NOT NULL,
  `text` varchar(100) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `languages` (`id`, `text`) VALUES
	('cs', 'Czech'),
	('en', 'English'),
	('es', 'Spanish');

CREATE TABLE IF NOT EXISTS `machinetypes` (
  `id` tinyint(4) NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `machinetypes` (`id`, `text`) VALUES
	(16, 'SAM Coupé'),
	(1, 'ZX-Spectrum 16K'),
	(3, 'ZX-Spectrum 48K'),
	(5, 'ZX-Spectrum 128K'),
	(21, 'ZX81 16K');

CREATE TABLE IF NOT EXISTS `magazines` (
  `id` smallint(6) NOT NULL,
  `name` varchar(100) COLLATE utf8_bin NOT NULL,
  `country_id` char(2) COLLATE utf8_bin NOT NULL,
  `language_id` char(2) COLLATE utf8_bin NOT NULL,
  `link_site` varchar(200) COLLATE utf8_bin DEFAULT NULL,
  `magtype_id` char(1) COLLATE utf8_bin NOT NULL,
  `topic_id` int(11) DEFAULT NULL,
  `link_mask` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  `archive_mask` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  `translation_mask` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`),
  CONSTRAINT `ck_magazine_link` CHECK (`link_mask` like '/nvg/%' or `link_mask` like '%.pdf' or `link_mask` like '%}.jpg' or `link_mask` like '%}.png')
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `magazines` (`id`, `name`, `country_id`, `language_id`, `link_site`, `magtype_id`, `topic_id`, `link_mask`, `archive_mask`, `translation_mask`) VALUES
	(1, '16/48 Magazine', 'GB', 'en', NULL, 'E', NULL, NULL, NULL, NULL),
	(51, 'Crash', 'GB', 'en', 'http://www.crashonline.org.uk/', 'P', 446, '/pub/sinclair/magazines/Crash/Issue{i2}{s}{u-}/Pages/Crash{i2}{p5}.jpg', 'https://archive.org/download/crash-magazine-{i2}{s}{u-}/Crash_{i2}_{M3}_{y4}.pdf', NULL),
	(187, 'Sinclair Programs', 'GB', 'en', NULL, 'P', 479, '/pub/sinclair/magazines/SinclairPrograms/Issue{y2}{m2}/Pages/SinclairPrograms{y2}{m2}{p5}.jpg', 'https://archive.org/download/sinclair-programs-{i2}/SinclairPrograms{i2}-{M3}{y2}.pdf', NULL),
	(190, 'Sinclair User', 'GB', 'en', NULL, 'P', NULL, '/pub/sinclair/magazines/SinclairUser/Issue{i3}/Pages/SinclairUser{i3}{p5}.jpg', NULL, NULL),
	(221, 'SUC-Session', 'DE', 'de', NULL, 'P', NULL, '/pub/sinclair/magazines/SUC-Session/SUC-Session{i5}.pdf', 'https://archive.org/download/suc_session/SUC_{i3}.pdf', 'https://archive.org/download/suc_session/SUC_{i3}_ENG.pdf');

CREATE TABLE IF NOT EXISTS `magrefs` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `referencetype_id` tinyint(4) NOT NULL,
  `entry_id` int(11) DEFAULT NULL,
  `label_id` int(11) DEFAULT NULL,
  `topic_id` int(11) DEFAULT NULL,
  `issue_id` int(11) NOT NULL,
  `page` smallint(6) NOT NULL DEFAULT 0,
  `is_original` tinyint(1) NOT NULL DEFAULT 0,
  `score_group` varchar(100) COLLATE utf8_bin NOT NULL DEFAULT '',
  `review_id` int(11) DEFAULT NULL,
  `award_id` tinyint(4) DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB AUTO_INCREMENT=350633 DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `magrefs` (`id`, `referencetype_id`, `entry_id`, `label_id`, `topic_id`, `issue_id`, `page`, `is_original`, `score_group`, `review_id`, `award_id`) VALUES
	(1, 0, 90003, NULL, NULL, 979, 120, 1, '', NULL, NULL),
	(2, 0, 90002, NULL, NULL, 979, 37, 1, '', NULL, NULL),
	(3, 0, 90005, NULL, NULL, 979, 88, 1, '', NULL, NULL),
	(4, 10, 3012, NULL, NULL, 900, 24, 0, '', NULL, NULL),
	(5, 1, 3012, NULL, NULL, 900, 2, 0, '', NULL, NULL),
	(6, 10, 2690, NULL, NULL, 979, 14, 0, 'Classic', NULL, NULL),
	(7, 23, NULL, NULL, 9, 979, 41, 0, '', NULL, NULL),
	(8, 10, 3012, NULL, NULL, 1786, 3, 0, '', NULL, NULL);

CREATE TABLE IF NOT EXISTS `magtypes` (
  `id` char(1) COLLATE utf8_bin NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `magtypes` (`id`, `text`) VALUES
	('E', 'Electronic Magazine'),
	('P', 'Paper Magazine');

CREATE TABLE IF NOT EXISTS `notes` (
  `id` int(11) NOT NULL AUTO_INCREMENT,
  `entry_id` int(11) DEFAULT NULL,
  `label_id` int(11) DEFAULT NULL,
  `notetype_id` char(1) COLLATE utf8_bin NOT NULL,
  `text` mediumtext COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `notes` (`id`, `entry_id`, `label_id`, `notetype_id`, `text`) VALUES
	(1, 3012, NULL, 'R', 'In-game music while you play.\nA first for the Spectrum.'),
	(2, 90001, NULL, 'R', 'Backslash \\ and quote \'s and ''doubled'' and tab\there, 100\% sure');

CREATE TABLE IF NOT EXISTS `notetypes` (
  `id` char(1) COLLATE utf8_bin NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `notetypes` (`id`, `text`) VALUES
	('A', 'Awards'),
	('R', 'Remarks');

CREATE TABLE IF NOT EXISTS `publishers` (
  `entry_id` int(11) NOT NULL,
  `release_seq` smallint(6) NOT NULL DEFAULT 0,
  `label_id` int(11) NOT NULL,
  `publisher_seq` smallint(6) NOT NULL DEFAULT 1,
  PRIMARY KEY (`entry_id`,`release_seq`,`label_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `publishers` (`entry_id`, `release_seq`, `label_id`, `publisher_seq`) VALUES
	(2590, 0, 102, 1),
	(2617, 0, 103, 1),
	(2690, 0, 103, 1),
	(3012, 0, 101, 1),
	(3012, 1, 102, 1);

CREATE TABLE IF NOT EXISTS `referencetypes` (
  `id` tinyint(4) NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `referencetypes` (`id`, `text`) VALUES
	(1, 'Advert'),
	(23, 'BASIC'),
	(10, 'Review'),
	(0, 'Type-in');

CREATE TABLE IF NOT EXISTS `relations` (
  `entry_id` int(11) NOT NULL,
  `original_id` int(11) NOT NULL,
  `relationtype_id` char(1) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`entry_id`,`original_id`,`relationtype_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `relations` (`entry_id`, `original_id`, `relationtype_id`) VALUES
	(2590, 3012, 'i'),
	(90005, 2590, 'm');

CREATE TABLE IF NOT EXISTS `relationtypes` (
  `id` char(1) COLLATE utf8_bin NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  `reciprocal` varchar(50) COLLATE utf8_bin NOT NULL,
  `comments` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `relationtypes` (`id`, `text`, `reciprocal`, `comments`) VALUES
	('i', 'Inspired by', 'Inspiration for', 'Programs based on another program'),
	('m', 'Mod from', 'Mod(s)', 'Unofficially modified variant of a program for the same platform (by unrelated third-party)');

CREATE TABLE IF NOT EXISTS `releases` (
  `entry_id` int(11) NOT NULL,
  `release_seq` smallint(6) NOT NULL DEFAULT 0,
  `release_year` smallint(6) DEFAULT NULL,
  `release_month` smallint(6) DEFAULT NULL,
  `release_day` smallint(6) DEFAULT NULL,
  `currency_id` char(3) COLLATE utf8_bin DEFAULT NULL,
  `release_price` decimal(9,2) DEFAULT NULL,
  `budget_price` decimal(9,2) DEFAULT NULL,
  `microdrive_price` decimal(9,2) DEFAULT NULL,
  `disk_price` decimal(9,2) DEFAULT NULL,
  `cartridge_price` decimal(9,2) DEFAULT NULL,
  `book_isbn` varchar(50) COLLATE utf8_bin DEFAULT NULL,
  `book_pages` smallint(6) DEFAULT NULL,
  PRIMARY KEY (`entry_id`,`release_seq`),
  CONSTRAINT `ck_release_year` CHECK (`release_year` is null or `release_year` between 1900 and 9999)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `releases` (`entry_id`, `release_seq`, `release_year`, `release_month`, `release_day`, `currency_id`, `release_price`, `budget_price`, `microdrive_price`, `disk_price`, `cartridge_price`, `book_isbn`, `book_pages`) VALUES
	(2590, 0, 1984, NULL, NULL, 'GBP', 5.95, NULL, NULL, NULL, NULL, NULL, NULL),
	(2617, 0, 1983, NULL, NULL, 'GBP', 5.50, NULL, NULL, NULL, NULL, NULL, NULL),
	(2690, 0, 1984, 11, NULL, 'GBP', 9.95, NULL, NULL, NULL, NULL, NULL, NULL),
	(3012, 0, 1983, 8, NULL, 'GBP', 5.95, NULL, NULL, NULL, NULL, NULL, NULL),
	(3012, 1, 1983, NULL, NULL, 'GBP', 5.95, NULL, NULL, NULL, NULL, NULL, NULL),
	(32032, 0, 2011, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(90001, 0, 1985, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(90002, 0, 1984, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(90003, 0, 1984, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL),
	(90004, 0, 1987, NULL, NULL, 'CSK', 120.00, NULL, NULL, NULL, NULL, NULL, NULL),
	(90005, 0, 1985, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL, NULL);

CREATE TABLE IF NOT EXISTS `remakes` (
  `id` int(11) NOT NULL,
  `entry_id` int(11) NOT NULL,
  `title` varchar(250) COLLATE utf8_bin NOT NULL,
  `file_link` varchar(250) COLLATE utf8_bin NOT NULL,
  `file_date` varchar(50) COLLATE utf8_bin DEFAULT NULL,
  `file_size` int(11) DEFAULT NULL,
  `authors` varchar(250) COLLATE utf8_bin DEFAULT NULL,
  `platforms` varchar(200) COLLATE utf8_bin DEFAULT NULL,
  `remake_years` varchar(100) COLLATE utf8_bin DEFAULT NULL,
  `remake_status` varchar(1000) COLLATE utf8_bin DEFAULT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `remakes` (`id`, `entry_id`, `title`, `file_link`, `file_date`, `file_size`, `authors`, `platforms`, `remake_years`, `remake_status`) VALUES
	(285, 3012, 'Manic Miner', '/pub/sinclair/remakes/pc/manic.zip', 'Dec 18 2009', 18498, 'Roman Rugalenko, Andrei Shlykov', 'PC/DOS', '1998', 'available');

CREATE TABLE IF NOT EXISTS `roles` (
  `entry_id` int(11) NOT NULL,
  `label_id` int(11) NOT NULL,
  `roletype_id` char(1) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`entry_id`,`label_id`,`roletype_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `roles` (`entry_id`, `label_id`, `roletype_id`) VALUES
	(2690, 104, 'G'),
	(2690, 105, 'C'),
	(3012, 100, 'C'),
	(3012, 100, 'G');

CREATE TABLE IF NOT EXISTS `roletypes` (
  `id` char(1) COLLATE utf8_bin NOT NULL,
  `text` varchar(50) COLLATE utf8_bin NOT NULL,
  PRIMARY KEY (`id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `roletypes` (`id`, `text`) VALUES
	('C', 'Code'),
	('G', 'In-game Graphics'),
	('M', 'Music');

CREATE TABLE IF NOT EXISTS `scores` (
  `website_id` tinyint(4) NOT NULL,
  `entry_id` int(11) NOT NULL,
  `score` decimal(5,2) NOT NULL,
  `votes` int(11) NOT NULL,
  PRIMARY KEY (`website_id`,`entry_id`)
) ENGINE=InnoDB DEFAULT CHARSET=utf8 COLLATE=utf8_bin;
INSERT INTO `scores` (`website_id`, `entry_id`, `score`, `votes`) VALUES
	(1, 2590, 8.40, 700),
	(1, 2617, 7.90, 300),
	(1, 2690, 8.90, 500),
	(1, 3012, 8.50, 900),
	(1, 32032, 5.00, 3);

/*!40101 SET SQL_MODE=IFNULL(@OLD_SQL_MODE, '') */;
/*!40014 SET FOREIGN_KEY_CHECKS=IF(@OLD_FOREIGN_KEY_CHECKS IS NULL, 1, @OLD_FOREIGN_KEY_CHECKS) */;
/*!40101 SET CHARACTER_SET_CLIENT=@OLD_CHARACTER_SET_CLIENT */;
"#;

/// A tape block: its length, the flag, the bytes and their checksum.
pub(crate) fn tap_block(flag: u8, data: &[u8]) -> Vec<u8> {
    let mut block = ((data.len() + 2) as u16).to_le_bytes().to_vec();
    block.push(flag);
    block.extend_from_slice(data);
    block.push(data.iter().fold(flag, |sum, b| sum ^ b));
    block
}

/// A tape with a header (and its data) for each name, as SAVE "name" CODE makes them.
pub(crate) fn tape_with(names: &[&str]) -> Vec<u8> {
    let mut tape = Vec::new();
    for name in names {
        let mut header = vec![3u8];
        let mut padded = name.as_bytes().to_vec();
        padded.resize(10, b' ');
        header.extend(padded);
        header.extend(4u16.to_le_bytes());
        header.extend(32768u16.to_le_bytes());
        header.extend(32768u16.to_le_bytes());
        tape.extend(tap_block(0, &header));
        tape.extend(tap_block(0xFF, &[1, 2, 3, 4]));
    }
    tape
}

/// Jet Set Willy's zip, as the sample dump records its checksum and size.
pub(crate) fn jsw_zip() -> Vec<u8> {
    crate::geo_shp::zip_write(&[("JetSetWilly.tap".to_string(), tape_with(&["JSW"]))])
}

/// The sample dump, its checksums filled in.
pub(crate) fn sample_dump() -> String {
    let zip = jsw_zip();
    DUMP.replace("@JSW_MD5@", &crate::dev_hash::hex(&crate::dev_hash::md5(&zip))).replace("@JSW_SIZE@", &zip.len().to_string())
}

/// A folder of its own for a test, empty.
pub(crate) fn temp(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("limoniter-zxdb-{}-{name}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// The sample dump converted into a ZXDB folder of the test's own, opened.
pub(crate) fn sample(name: &str) -> (PathBuf, Db) {
    let folder = temp(name);
    let converted = crate::zxdb_import::convert(sample_dump().as_bytes(), &database_path(&folder), &crate::zxdb_import::Kept::default(), &Progress::default()).unwrap();
    assert!(converted.fts, "the SQLite built in has FTS5");
    let db = Db::open(&folder).unwrap();
    (folder, db)
}

fn ids(hits: &[Hit]) -> Vec<i64> {
    hits.iter().map(|h| h.id).collect()
}

fn query(text: &str) -> Query {
    Query { text: text.into(), ..Query::default() }
}

// ---------- Searching ----------

#[test]
fn a_search_finds_titles_best_first_and_says_why() {
    let (_, db) = sample("search");
    let hits = db.search(&query("manic miner")).unwrap();
    assert_eq!(ids(&hits), [3012, 32032], "the better known Manic Miner first");
    assert_eq!(hits[0].why, Why::Title);
    assert_eq!((hits[0].year, hits[0].publisher.as_deref(), hits[0].machine.as_deref()), (Some(1983), Some("Bug-Byte Software Ltd"), Some("ZX-Spectrum 48K")));
    assert_eq!(hits[0].machines, ["spectrum48"]);
    assert_eq!(hits[1].machines, ["zx81"]);
    assert_eq!(hits[0].availability.status, Status::Denied);
    let screen = hits[0].screen.as_ref().expect("its running screen");
    assert_eq!((screen.id, screen.kind, screen.border), (18849, FileKind::RunningScreen, Some(1)));
    // Words' beginnings, any case, accents or none.
    assert_eq!(ids(&db.search(&query("JET")).unwrap())[..2], [2590, 2617]);
    assert_eq!(ids(&db.search(&query("cafe")).unwrap()), [90004]);
    assert_eq!(ids(&db.search(&query("Café quiz")).unwrap()), [90004]);
    assert!(db.search(&query("nothing like it")).unwrap().is_empty());
    assert!(db.search(&query("  ")).unwrap().is_empty(), "no words and no filter: nothing");
}

#[test]
fn a_search_finds_other_titles_authors_and_publishers() {
    let (_, db) = sample("search-names");
    let hits = db.search(&query("jet-pac")).unwrap();
    assert_eq!(hits[0].id, 2617);
    let hits = db.search(&query("minero")).unwrap();
    assert_eq!((hits[0].id, &hits[0].why), (3012, &Why::Alias("Minero Maníaco".into())));
    let hits = db.search(&query("matthew smith")).unwrap();
    assert_eq!(ids(&hits), [3012, 2590]);
    assert_eq!(hits[0].why, Why::Author("Matthew Smith".into()));
    let hits = db.search(&query("ultimate")).unwrap();
    assert_eq!(ids(&hits), [2690, 2617]);
    assert_eq!(hits[0].why, Why::Publisher("Ultimate Play The Game".into()));
    // Through the team the Stampers worked as.
    assert_eq!(ids(&db.search(&query("ashby")).unwrap()), [2690, 2617]);
    assert_eq!(ids(&db.search(&query("jose perez")).unwrap()), [90004], "UTF-8 names, found without their accents");
}

#[test]
fn filters_narrow_a_search_and_list_without_words() {
    let (_, db) = sample("filters");
    let only = |q: Query| ids(&db.search(&q).unwrap());
    assert_eq!(only(Query { machine: Some("zx81".into()), ..query("manic") }), [32032]);
    assert_eq!(only(Query { genre: Some("arcade game".into()), ..query("jet") }), [2590, 2617]);
    assert_eq!(only(Query { genre: Some("Arcade Game: Shoot".into()), ..query("jet") }), [2617]);
    assert_eq!(only(Query { years: Some((1984, 1984)), ..query("jet") }), [2590]);
    assert_eq!(only(Query { status: vec![Status::Available], ..query("manic") }), [32032]);
    assert_eq!(only(Query { most: 1, ..query("manic") }), [3012]);
    // No words: what the filters let through, best known first.
    assert_eq!(only(Query { machine: Some("spectrum128".into()), ..Query::default() }), [90004]);
    assert_eq!(only(Query { genre: Some("Arcade Game: Platform".into()), ..Query::default() }), [3012, 2590, 32032, 90005]);
    assert_eq!(only(Query { genre: Some("Arcade".into()), years: Some((1983, 1983)), ..Query::default() }), [3012, 2617]);
    assert_eq!(only(Query { status: vec![Status::Unknown, Status::NotTypedIn], ..Query::default() }), [90004, 90002]);
    let mut type_ins = only(Query { type_ins_only: true, ..Query::default() });
    type_ins.sort();
    assert_eq!(type_ins, [90001, 90002, 90003, 90005], "in a magazine, or (90001) in a book");
    assert_eq!(only(Query { type_ins_only: true, ..query("maze") }), [90003]);
    assert!(only(Query { type_ins_only: true, ..query("manic") }).is_empty());
}

#[test]
fn searching_works_without_fts5_too() {
    let folder = temp("plain");
    crate::zxdb_import::NO_FTS.with(|n| n.set(true));
    let converted = crate::zxdb_import::convert(sample_dump().as_bytes(), &database_path(&folder), &crate::zxdb_import::Kept::default(), &Progress::default());
    crate::zxdb_import::NO_FTS.with(|n| n.set(false));
    assert!(!converted.unwrap().fts);
    let db = Db::open(&folder).unwrap();
    assert!(!db.fts);
    assert_eq!(ids(&db.search(&query("manic miner")).unwrap()), [3012, 32032]);
    assert_eq!(ids(&db.search(&query("ultimate")).unwrap()), [2690, 2617]);
    assert_eq!(ids(&db.search(&query("cafe")).unwrap()), [90004]);
    assert!(db.search(&query("anic")).unwrap().is_empty(), "words are matched from their start, as FTS5 matches them");
}

// ---------- Entries and labels ----------

#[test]
fn an_entry_has_everything_about_it() {
    let (_, db) = sample("entry");
    let entry = db.entry(3012).unwrap().unwrap();
    assert_eq!((entry.title.as_str(), entry.year, entry.genre.as_deref(), entry.players, entry.language.as_deref()), ("Manic Miner", Some(1983), Some("Arcade Game: Platform"), Some(1), Some("English")));
    assert_eq!(entry.availability, Availability { status: Status::Denied, text: "Distribution denied - still for sale".into() });
    assert_eq!(entry.authors, [Credit { label: LabelRef { id: 100, name: "Matthew Smith".into() }, team: None, roles: vec!["Code".into(), "In-game Graphics".into()] }]);
    assert_eq!(entry.releases.len(), 2);
    assert_eq!((entry.releases[0].month, entry.releases[0].price.as_deref()), (Some(8), Some("£5.95")));
    assert_eq!(entry.releases[1].publishers, [LabelRef { id: 102, name: "Software Projects Ltd".into() }]);
    assert_eq!(entry.publishers()[0].name, "Bug-Byte Software Ltd");
    assert_eq!(entry.aliases, ["Minero Maníaco"], "its own title isn't repeated as another");
    assert_eq!(entry.downloads.len(), 6);
    assert_eq!(entry.notes, [Note { kind: "Remarks".into(), text: "In-game music while you play.\nA first for the Spectrum.".into() }]);
    assert_eq!(entry.relations, [Relation { kind: "Inspiration for".into(), entry: 2590, title: "Jet Set Willy".into() }]);
    assert_eq!(entry.remakes[0].url.as_deref(), Some(format!("{WOS_MIRROR}sinclair/remakes/pc/manic.zip").as_str()));
    assert!(db.entry(1).unwrap().is_none());
    // Teams, and roles for each author.
    let knight_lore = db.entry(2690).unwrap().unwrap();
    assert_eq!(knight_lore.authors.len(), 2);
    assert_eq!(knight_lore.authors[0].team, Some(LabelRef { id: 107, name: "Ashby Computers & Graphics".into() }));
    assert_eq!(knight_lore.authors[1].roles, ["Code"]);
    assert_eq!(knight_lore.screen().map(|d| d.border), Some(Some(2)));
    // Prices in a currency whose sign goes after.
    assert_eq!(db.entry(90004).unwrap().unwrap().releases[0].price.as_deref(), Some("120.00 Kčs"));
    // Relations from both sides.
    let mod_of = db.entry(90005).unwrap().unwrap();
    assert_eq!((mod_of.title.as_str(), mod_of.relations[0].kind.as_str()), ("Willy's Mod", "Mod from"));
    assert_eq!(db.entry(2590).unwrap().unwrap().relations.iter().map(|r| r.kind.as_str()).collect::<Vec<_>>(), ["Inspired by", "Mod(s)"]);
}

#[test]
fn the_dumps_escapes_and_nulls_come_through() {
    let (_, db) = sample("escapes");
    let entry = db.entry(90001).unwrap().unwrap();
    assert_eq!(entry.title, r#"Dave's "Big" Adventure \ Part 1"#);
    assert_eq!(entry.notes[0].text, "Backslash \\ and quote 's and 'doubled' and tab\there, 100\\% sure");
    assert_eq!(db.entry(90002).unwrap().unwrap().genre, None, "NULL is no genre");
    let unknown = db.entry(90004).unwrap().unwrap();
    assert_eq!(unknown.availability.status, Status::Unknown);
    assert_eq!(unknown.authors[0].label.name, "José Ángel Pérez");
    assert_eq!(db.genres().unwrap()[3], "Arcade Game: Race 'n' Chase");
}

#[test]
fn downloads_have_addresses_and_say_whether_they_may_be_fetched() {
    let (_, db) = sample("downloads");
    let entry = db.entry(3012).unwrap().unwrap();
    let by_id = |id: i64| entry.downloads.iter().find(|d| d.id == id).unwrap();
    let tape = by_id(18838);
    assert_eq!((tape.kind, tape.kind_text.as_str(), tape.machine.as_deref(), tape.size, tape.year), (FileKind::Tape, "Tape image", Some("ZX-Spectrum 48K"), Some(14220), Some(1983)));
    assert_eq!(tape.url.as_deref(), Some(format!("{WOS_MIRROR}sinclair/games/m/ManicMiner.tzx.zip").as_str()));
    assert!(!tape.fetchable, "its owner doesn't allow it");
    assert_eq!(tape.refused.as_deref(), Some("Its owner doesn't allow it to be given away (Distribution denied - still for sale)."));
    let screen = by_id(18846);
    assert!(screen.fetchable && screen.refused.is_none(), "the pictures ZXDB's own sites show for it are fine");
    let pokes = by_id(108626);
    assert_eq!(pokes.url.as_deref(), Some(format!("{ZXDB_FILES}sinclair/pokes/m/Manic%20Miner%20(1983)(Bug-Byte%20Software).pok").as_str()));
    assert_eq!(pokes.md5.as_deref(), Some("7dacdd7dbde526887469d65d2da074ca"), "kept in lower case");
    assert!(pokes.fetchable);
    let denied = by_id(167240);
    assert!(denied.url.is_none() && !denied.fetchable);
    let remote = by_id(160781);
    assert_eq!((remote.url.as_deref(), remote.fetchable), (Some("https://archive.org/download/rzxarchive/manic.zip"), true));
    assert_eq!(entry.programs().len(), 0, "none of its programs may be fetched");
    let jetpac = db.entry(2617).unwrap().unwrap();
    let link = jetpac.downloads.iter().find(|d| d.kind == FileKind::Link).unwrap();
    assert_eq!(link.refused.as_deref(), Some("This is a web page about it rather than a file."));
    let exe = jetpac.downloads.iter().find(|d| d.name == "Jetpac.exe").unwrap();
    assert_eq!(exe.refused.as_deref(), Some("Limoniter doesn't open this kind of file."));
    assert_eq!(jetpac.programs().len(), 1);
    let quiz = db.entry(90004).unwrap().unwrap();
    assert_eq!(quiz.downloads[0].url.as_deref(), Some(format!("{ZXDB_FILES}sinclair/entries/0090004/Caf%C3%A9%20Quiz%20%231.tap").as_str()));
}

#[test]
fn a_label_has_its_works_by_year() {
    let (_, db) = sample("label");
    let smith = db.label(100).unwrap().unwrap();
    assert_eq!((smith.name.as_str(), smith.kind.as_deref(), smith.country.as_deref()), ("Matthew Smith", Some("Person"), Some("GB")));
    assert_eq!(ids(&smith.works), [3012, 2590]);
    assert!(smith.works.iter().all(|w| w.why == Why::Author("Matthew Smith".into())));
    let projects = db.label(102).unwrap().unwrap();
    assert_eq!(ids(&projects.works), [3012, 2590], "a re-release counts");
    assert_eq!(projects.works[0].why, Why::Publisher("Software Projects Ltd".into()));
    let team = db.label(107).unwrap().unwrap();
    assert_eq!(ids(&team.works), [2617, 2690]);
    assert!(db.label(999).unwrap().is_none());
}

// ---------- Magazines ----------

#[test]
fn masks_fill_in_every_placeholder() {
    let issue = Issue {
        source: SOURCE_ID,
        id: 1,
        magazine_id: 1,
        magazine: "Test".into(),
        number: Some(7),
        volume: Some(2),
        year: Some(1984),
        month: Some(3),
        day: Some(5),
        special: Some("Xmas Special".into()),
        supplement: None,
        cover_page: 1,
        pdf: None,
        translation: None,
        page_pattern: None,
        files: Vec::new(),
    };
    let fill = |mask: &str, page| expand_mask(mask, &issue, page).unwrap();
    assert_eq!(fill("{i1}|{i2}|{i3}|{v1}|{v2}", None), "7|07|007|2|02");
    assert_eq!(fill("{y2}|{y4}|{m1}|{m2}|{d1}|{d2}", None), "84|1984|3|03|5|05");
    assert_eq!(fill("{M3}|{M4}|{M}", None), "Mar|Marc|March");
    assert_eq!(fill("{p5}|{p2}|{p1}", Some(12)), "00012|12|12");
    assert_eq!(fill("x{p5}y", None), "x{p5}y", "no page: left for one");
    assert_eq!(fill("{s}|{s-}|{s_}|{u}|{u-}", None), "Xmas Special|-Xmas Special|_Xmas Special||");
    assert_eq!(fill("{e7}{nothing", None), "{e7}{nothing", "not an issue's placeholder, and one never closed");
    assert_eq!(fill("{i2}{i5}", None), "0700007");
    let bigger = Issue { number: Some(123), ..issue.clone() };
    assert_eq!(expand_mask("{i2}", &bigger, None).unwrap(), "123", "at least, not at most");
    let numberless = Issue { number: None, ..issue.clone() };
    assert_eq!(expand_mask("Mag{i2}.pdf", &numberless, None), None);
    assert_eq!(expand_mask("Mag{y4}.pdf", &numberless, None).as_deref(), Some("Mag1984.pdf"));
    // Then made web addresses: a special issue's name escaped in a path.
    assert_eq!(mask_address("/pub/mags/Issue{i2}{s}/{p3}.jpg", &issue, None).unwrap(), format!("{WOS_MIRROR}mags/Issue07Xmas%20Special/{{p3}}.jpg"));
    assert_eq!(mask_address("/nvg/mags/{y4}.txt", &issue, None).unwrap(), format!("{NVG_MIRROR}mags/1984.txt"));
    assert_eq!(mask_address("https://archive.org/download/a%20b/{i2}.pdf", &issue, None).unwrap(), "https://archive.org/download/a%20b/07.pdf", "an address keeps its escapes");
    assert_eq!(web_address("/denied/x.tap"), None);
    assert_eq!(web_address("file:///etc/passwd"), None);
}

#[test]
fn issues_have_their_pdf_and_page_scans() {
    let (_, db) = sample("issues");
    let programs = db.issue(1500).unwrap().unwrap();
    assert_eq!((programs.magazine.as_str(), programs.number, programs.date()), ("Sinclair Programs", Some(17), "March 1984".to_string()));
    assert_eq!(programs.pdf.as_deref(), Some("https://archive.org/download/sinclair-programs-17/SinclairPrograms17-Mar84.pdf"));
    assert_eq!(programs.page_scan(3).as_deref(), Some(format!("{WOS_MIRROR}sinclair/magazines/SinclairPrograms/Issue8403/Pages/SinclairPrograms840300003.jpg").as_str()));
    // An issue's own masks over its magazine's; a special issue's name.
    let christmas = db.issue(979).unwrap().unwrap();
    assert_eq!(christmas.name(), "volume 1, number 12, Christmas Special 1984/85");
    assert_eq!(christmas.pdf.as_deref(), Some("https://archive.org/download/crash-magazine-12/Crash_12_Jan_1985.pdf"));
    assert_eq!(christmas.page_scan(120).as_deref(), Some(format!("{WOS_MIRROR}sinclair/magazines/Crash/Issue12/Pages/Crash1200120.jpg").as_str()));
    let tips = db.issue(1786).unwrap().unwrap();
    assert_eq!(tips.supplement.as_deref(), Some("Playing Tips Special"));
    assert_eq!(tips.page_scan(3).as_deref(), Some(format!("{WOS_MIRROR}sinclair/magazines/Crash/Issue27/Supplement/Crash27Supplement03.jpg").as_str()));
    // One PDF for the whole issue on World of Spectrum, the archive's preferred; and a translation.
    let session = db.issue(3003).unwrap().unwrap();
    assert_eq!(session.pdf.as_deref(), Some("https://archive.org/download/suc_session/SUC_007.pdf"));
    assert_eq!(session.translation.as_deref(), Some("https://archive.org/download/suc_session/SUC_007_ENG.pdf"));
    assert_eq!(session.page_pattern, None);
    // An electronic magazine's files.
    let electronic = db.issue(2065).unwrap().unwrap();
    assert_eq!((electronic.pdf.as_ref(), electronic.files.len()), (None, 1));
    assert_eq!((electronic.files[0].kind, electronic.files[0].fetchable), (FileKind::Inlay, true));
    assert!(db.issue(4).unwrap().is_none());
}

#[test]
fn magazines_and_their_issues_in_order() {
    let (_, db) = sample("magazines");
    let magazines = db.magazines().unwrap();
    assert_eq!(magazines.iter().map(|m| m.name.as_str()).collect::<Vec<_>>(), ["16/48 Magazine", "Crash", "Sinclair Programs", "Sinclair User", "SUC-Session"]);
    let crash = &magazines[1];
    assert_eq!((crash.issues, crash.kind.as_deref(), crash.country.as_deref()), (3, Some("Paper Magazine"), Some("GB")));
    let issues = db.issues(51).unwrap();
    assert_eq!(issues.iter().map(|i| i.id).collect::<Vec<_>>(), [900, 979, 1786]);
    assert_eq!(issues[0].pdf.as_deref(), Some("https://archive.org/download/crash-magazine-01/Crash_01_Feb_1984.pdf"));
}

#[test]
fn type_ins_come_in_page_order() {
    let (_, db) = sample("type-ins");
    let printed = db.type_ins(979).unwrap();
    assert_eq!(printed.iter().map(|t| (t.page, t.entry.title.as_str())).collect::<Vec<_>>(), [(37, "Lunar Lander"), (88, "Willy's Mod"), (120, "Maze Runner")]);
    assert_eq!(printed[0].entry.availability.status, Status::NotTypedIn, "one nobody has typed in yet");
    assert_eq!(printed[2].entry.programs().len(), 1, "one typed in, ready to fetch");
    assert!(db.type_ins(900).unwrap().is_empty(), "a review and an advert aren't type-ins");
    // Each entry's references say where.
    let reference = &db.entry(90003).unwrap().unwrap().references[0];
    assert!(reference.type_in && reference.original);
    assert_eq!((reference.magazine.as_str(), reference.issue.as_str(), reference.page), ("Crash", "volume 1, number 12, Christmas Special 1984/85", 120));
    assert_eq!(reference.page_url.as_deref(), Some(format!("{WOS_MIRROR}sinclair/magazines/Crash/Issue12/Pages/Crash1200120.jpg").as_str()));
    let manic = db.entry(3012).unwrap().unwrap().references;
    assert_eq!(manic.iter().map(|r| (r.kind.as_str(), r.issue_id, r.page)).collect::<Vec<_>>(), [("Advert", 900, 2), ("Review", 900, 24), ("Review", 1786, 3)]);
}

#[test]
fn an_issue_is_found_from_what_a_cover_says() {
    let (_, db) = sample("find-issue");
    let first = |name: &str, number, year, month| db.find_issue(name, number, year, month).unwrap().first().map(|i| i.id);
    assert_eq!(first("Sinclair Programs", Some(17), Some(1984), Some(3)), Some(1500));
    assert_eq!(first("SINCLAIR PROGRAMMES", Some(17), None, None), Some(1500), "a name read a little wrong");
    assert_eq!(first("The Sinclair User", None, Some(1986), Some(10)), Some(3002));
    assert_eq!(first("Sinclair User", Some(54), None, None), Some(3001));
    assert_eq!(first("CRASH!", Some(12), None, None), Some(979));
    assert_eq!(first("Crash", None, Some(1986), Some(4)), Some(1786));
    assert_eq!(first("Crash", Some(13), Some(1985), Some(1)), Some(979), "the date wins over a number read wrong");
    assert_eq!(first("Popular Gardening", None, None, None), None);
    assert_eq!(first("", None, None, None), None);
}

// ---------- Recognising and fetching files ----------

#[test]
fn a_file_is_recognised_by_zxdbs_checksum_then_its_name_then_its_tape_headers() {
    let (_, db) = sample("recognise");
    let hits = db.recognise_file(&jsw_zip(), "anything.zip").unwrap();
    assert_eq!((ids(&hits), &hits[0].why), (vec![2590], &Why::Checksum));
    // By the zip's own name too.
    assert_eq!(ids(&db.recognise_file(b"x", "JETSETWILLY.TAP.ZIP").unwrap()), [2590]);
    // The same zip a byte longer isn't the same file.
    let mut longer = jsw_zip();
    longer.push(0);
    assert_ne!(db.recognise_file(&longer, "anything.bin").unwrap().first().map(|h| h.why.clone()), Some(Why::Checksum));
    // By its own name, or (TOSEC's way) its title and year.
    let hits = db.recognise_file(b"not a tape", "C:\\Games\\Jetpac.tap").unwrap();
    assert_eq!((ids(&hits), &hits[0].why), (vec![2617], &Why::FileName("Jetpac.tap".into())));
    assert_eq!(ids(&db.recognise_file(b"x", "Manic Miner (1983)(Bug-Byte).tzx").unwrap()), [3012]);
    assert_eq!(ids(&db.recognise_file(b"x", "Manic Miner (2011)(Someone).p").unwrap()), [32032]);
    // By the name of the file inside a zip.
    let zip = crate::geo_shp::zip_write(&[("readme.txt".to_string(), b"hello".to_vec()), ("KnightLore.tzx".to_string(), b"ZXTape!\x1A\x01\x14".to_vec())]);
    let hits = db.recognise_file(&zip, "download.zip").unwrap();
    assert_eq!((ids(&hits), &hits[0].why), (vec![2690], &Why::FileName("KnightLore.tzx".into())));
    // By the names on its headers, leaving out the ones that say nothing, and a name cut short at ten letters.
    let hits = db.recognise_file(&tape_with(&["loader", "Knight Lor"]), "side a.tap").unwrap();
    assert_eq!((ids(&hits), &hits[0].why), (vec![2690], &Why::TapeName("Knight Lor".into())));
    assert_eq!(ids(&db.recognise_file(&tape_with(&["MAZERUNNER"]), "1.tap").unwrap()), [90003]);
    assert!(db.recognise_file(&tape_with(&["loader", "screen", "code1"]), "2.tap").unwrap().is_empty());
    assert!(db.recognise_file(b"plain text", "notes.txt").unwrap().is_empty());
}

/// A download pointed at a file here instead of the web, as the tests fetch them.
fn from_file(download: &Download, path: &Path) -> Download {
    Download { url: Some(format!("file://{}", path.display())), ..download.clone() }
}

#[test]
fn a_fetched_zip_is_unpacked_kept_and_known_by_its_files_from_then_on() {
    let (folder, db) = sample("fetch");
    let tape = tape_with(&["maze"]);
    let zip = crate::geo_shp::zip_write(&[("MazeRunner.tap".to_string(), tape.clone()), ("MazeRunner.txt".to_string(), b"Use Q, A, O and P.".to_vec()), ("setup.exe".to_string(), b"MZ".to_vec())]);
    let served = folder.join("served.zip");
    std::fs::write(&served, &zip).unwrap();
    let entry = db.entry(90003).unwrap().unwrap();
    let download = from_file(entry.programs()[0], &served);
    // Not known before it's fetched (and a .bin isn't read as a tape).
    assert!(db.recognise_file(&tape, "renamed.bin").unwrap().is_empty());
    let progress = Progress::default();
    let main = db.fetch(&download, &progress).unwrap();
    assert_eq!(main, files_folder(&folder).join("90003").join("MazeRunner.tap").join("MazeRunner.tap"));
    assert_eq!(std::fs::read(&main).unwrap(), tape);
    assert!(main.with_file_name("MazeRunner.txt").is_file());
    assert!(!main.with_file_name("setup.exe").exists(), "only what Limoniter opens is kept");
    assert_eq!(progress.amounts().0, zip.len() as u64);
    // Known by its own checksum now, under any name.
    let hits = db.recognise_file(&tape, "renamed.bin").unwrap();
    assert_eq!((ids(&hits), &hits[0].why), (vec![90003], &Why::KnownFile));
    // And kept apart from ZXDB, so a newer ZXDB keeps it.
    assert!(known_path(&folder).is_file());
    // Fetched once: not again (the served file is gone).
    std::fs::remove_file(&served).unwrap();
    assert_eq!(db.fetch(&download, &Progress::default()).unwrap(), main);
}

#[test]
fn fetching_refuses_what_it_mayn_t_and_keeps_names_safe() {
    let (folder, db) = sample("fetch-refused");
    let served = folder.join("served.tap");
    std::fs::write(&served, tape_with(&["evil"])).unwrap();
    let manic = db.entry(3012).unwrap().unwrap();
    for id in [18838, 167240] {
        let download = manic.downloads.iter().find(|d| d.id == id).unwrap();
        let tried = db.fetch(&from_file(download, &served), &Progress::default());
        assert_eq!(tried.unwrap_err(), "Its owner doesn't allow it to be given away (Distribution denied - still for sale).", "even pointed somewhere it could be had");
    }
    let unsafe_name = &db.entry(90001).unwrap().unwrap().downloads[0];
    assert_eq!(unsafe_name.name, "..\\..\\evil.tap");
    let saved = db.fetch(&from_file(unsafe_name, &served), &Progress::default()).unwrap();
    assert_eq!(saved, files_folder(&folder).join("90001").join("_.._evil.tap"));
    // A checksum ZXDB records must be the file's.
    let pokes = manic.downloads.iter().find(|d| d.id == 108626).unwrap();
    assert!(db.fetch(&from_file(pokes, &served), &Progress::default()).unwrap_err().contains("checksum"));
    // A zip with nothing Limoniter opens, and a file that's too big.
    let zip = folder.join("nothing.zip");
    std::fs::write(&zip, crate::geo_shp::zip_write(&[("setup.exe".to_string(), b"MZ".to_vec())])).unwrap();
    let jetpac = db.entry(2617).unwrap().unwrap();
    assert!(db.fetch(&from_file(jetpac.programs()[0], &zip), &Progress::default()).unwrap_err().contains("nothing in"));
    let huge = Download { size: Some(MOST_FETCH + 1), ..from_file(jetpac.programs()[0], &zip) };
    assert_eq!(db.fetch(&huge, &Progress::default()).unwrap_err(), "That's bigger than Limoniter will fetch.");
    // Only the web (and, in the tests, files) is fetched from.
    let elsewhere = Download { url: Some("ftp://example.com/x.tap".into()), ..jetpac.programs()[0].clone() };
    assert!(db.fetch(&elsewhere, &Progress::default()).is_err());
    assert_eq!(safe_name("CON:..//x"), "CON_..__x");
    assert_eq!(safe_name("..."), "file");
    assert!(safe_name(&format!("{}.tzx", "a".repeat(300))).ends_with(".tzx"));
}

#[test]
fn a_magazines_pdf_is_remembered_as_its_issue() {
    let (folder, db) = sample("remember-issue");
    let pdf = b"%PDF-1.4 a scanned magazine";
    assert!(db.recognise_issue(pdf).unwrap().is_none());
    db.remember_issue(pdf, 979).unwrap();
    assert_eq!(db.recognise_issue(pdf).unwrap().map(|i| i.id), Some(979));
    drop(db);
    assert_eq!(Db::open(&folder).unwrap().recognise_issue(pdf).unwrap().map(|i| i.number), Some(Some(12)), "for next time");
}

#[test]
fn a_spectrum_screen_is_drawn_with_its_border() {
    let mut scr = vec![0u8; 6912];
    scr[0] = 0x80;
    scr[6144] = 0x0A | 0x40;
    let plain = screen_image(&scr, None).unwrap();
    assert_eq!(plain.size, [256, 192]);
    assert_eq!(plain.pixels[0], crate::zx_screen::colour(2, true), "ink, bright red");
    assert_eq!(plain.pixels[1], crate::zx_screen::colour(1, true), "paper, bright blue");
    let bordered = screen_image(&scr, Some(2)).unwrap();
    assert_eq!(bordered.size, [320, 240]);
    assert_eq!(bordered.pixels[0], crate::zx_screen::colour(2, false));
    assert_eq!(bordered.pixels[24 * 320 + 32], crate::zx_screen::colour(2, true));
    assert!(screen_image(&scr[..100], None).is_none());
    let folder = temp("picture");
    std::fs::write(folder.join("x.scr"), &scr).unwrap();
    std::fs::write(folder.join("x.gif"), b"GIF89a").unwrap();
    assert!(matches!(picture(&folder.join("x.scr"), Some(7)).unwrap(), catalogue::Picture::Drawn(image) if image.size == [320, 240]));
    assert!(matches!(picture(&folder.join("x.gif"), None).unwrap(), catalogue::Picture::Encoded { ending, bytes } if ending == "gif" && bytes == b"GIF89a"));
}

#[test]
fn zxdbs_machines_are_limoniters() {
    for id in MACHINES {
        assert!(crate::running::Machine::from_id(id).is_some(), "{id}");
    }
    for machinetype in 0..64 {
        for id in machines_of(Some(machinetype)) {
            assert!(MACHINES.contains(&id), "{id}");
        }
    }
}

// ---------- As a catalogue ----------

#[test]
fn zxdb_answers_as_a_catalogue_source() {
    let (folder, db) = sample("source");
    drop(db);
    let zxdb: Arc<dyn Source> = Arc::new(Zxdb::new(folder.clone()));
    assert!(zxdb.installed());
    assert_eq!((zxdb.id(), zxdb.name()), ("zxdb", "ZXDB"));
    assert!(zxdb.credit().contains("ODbL"));
    let hits = catalogue::search(std::slice::from_ref(&zxdb), &query("knight lore")).unwrap();
    assert_eq!((hits[0].source, hits[0].id), ("zxdb", 2690));
    assert!(catalogue::search(std::slice::from_ref(&zxdb), &Query { machine: Some("c64".into()), ..query("knight lore") }).unwrap().is_empty(), "not a machine it covers");
    assert_eq!(zxdb.entry(2690).unwrap().unwrap().title, "Knight Lore");
    assert_eq!(zxdb.label(103).unwrap().unwrap().works.len(), 2);
    assert_eq!(catalogue::recognise(std::slice::from_ref(&zxdb), &jsw_zip(), "x.zip")[0].id, 2590);
    assert_eq!(zxdb.magazines().unwrap().len(), 5);
    assert_eq!(zxdb.issues(51).unwrap().len(), 3);
    assert_eq!(zxdb.type_ins(979).unwrap().len(), 3);
    assert_eq!(zxdb.find_issue("Crash", Some(1), None, None).unwrap()[0].id, 900);
    assert_eq!(zxdb.genres().unwrap().len(), 6);
    // Asked a month after the last time; not before (and the tests never go to the web).
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    std::fs::write(folder.join("zxdb.json"), format!("{{\"checked\": {now}}}")).unwrap();
    assert!(zxdb.check_for_update().unwrap().is_none());
    assert_eq!(crate::zxdb_import::kept(&folder).checked, now);
    let empty = Zxdb::new(temp("source-empty"));
    assert!(!empty.installed());
    assert_eq!(empty.search(&query("x")).unwrap_err(), "ZXDB hasn't been fetched yet.");
}

/// The real dump (`LIMONITER_ZXDB_SQL`, the unzipped `ZXDB_mysql.sql` or its zip), converted, timed and looked at.
/// Run with `--ignored --nocapture` to see the time and the size.
#[test]
#[ignore]
fn the_real_dump_converts_and_answers() {
    let Ok(dump) = std::env::var("LIMONITER_ZXDB_SQL") else {
        eprintln!("LIMONITER_ZXDB_SQL isn't set: nothing to do.");
        return;
    };
    let folder = temp("real");
    let target = database_path(&folder);
    let started = std::time::Instant::now();
    let kept = crate::zxdb_import::Kept::default();
    let converted = if dump.ends_with(".zip") {
        crate::zxdb_import::convert_zip(Path::new(&dump), &target, &kept, &Progress::default()).unwrap()
    } else {
        crate::zxdb_import::convert(std::io::BufReader::new(std::fs::File::open(&dump).unwrap()), &target, &kept, &Progress::default()).unwrap()
    };
    let took = started.elapsed();
    let size = std::fs::metadata(&target).unwrap().len();
    eprintln!("Converted {} tables, {} rows ({} skipped) in {:.1} s; {:.1} MB; FTS5: {}", converted.tables, converted.rows, converted.skipped, took.as_secs_f64(), size as f64 / 1e6, converted.fts);
    assert!(converted.rows > 800_000 && converted.skipped == 0 && converted.fts);
    let db = Db::open(&folder).unwrap();
    let timed = std::time::Instant::now();
    let hits = db.search(&query("manic miner")).unwrap();
    eprintln!("Searching for Manic Miner: {} hits in {:.0} ms", hits.len(), timed.elapsed().as_secs_f64() * 1000.0);
    assert_eq!(hits[0].id, 3012);
    let manic = db.entry(3012).unwrap().unwrap();
    assert!(manic.authors.iter().any(|a| a.label.name == "Matthew Smith"));
    assert!(manic.releases.len() >= 3 && manic.releases[0].publishers.iter().any(|p| p.name.starts_with("Bug-Byte")));
    assert!(manic.downloads.iter().any(|d| d.kind == FileKind::Tape) && manic.downloads.iter().any(|d| d.kind == FileKind::LoadingScreen));
    assert!(manic.references.len() > 10 && manic.references.iter().any(|r| r.kind == "Review" && r.magazine == "Crash"));
    eprintln!("Manic Miner: {} downloads, {} references, availability {:?}", manic.downloads.len(), manic.references.len(), manic.availability.text);
    let jsw = db.search(&query("jet set willy")).unwrap();
    let jsw = db.entry(jsw[0].id).unwrap().unwrap();
    assert_eq!(jsw.title, "Jet Set Willy");
    assert!(jsw.authors.iter().any(|a| a.label.name == "Matthew Smith"));
    let ultimate = db.search(&query("ultimate play the game")).unwrap();
    let knight_lore = ultimate.iter().find(|h| h.title == "Knight Lore").expect("Knight Lore among Ultimate's games");
    let knight_lore = db.entry(knight_lore.id).unwrap().unwrap();
    assert!(knight_lore.authors.iter().any(|a| a.label.name.contains("Stamper")));
    assert!(knight_lore.publishers().iter().any(|p| p.name == "Ultimate Play The Game"));
    eprintln!("Ultimate: {} works; Knight Lore by {:?}", ultimate.len(), knight_lore.authors.iter().map(|a| a.label.name.as_str()).collect::<Vec<_>>());
    let crash = db.magazines().unwrap().into_iter().find(|m| m.name == "Crash").unwrap();
    let issues = db.issues(crash.id).unwrap();
    assert!(issues.len() > 90);
    let first = issues.iter().find(|i| i.number == Some(1) && i.special.is_none() && i.supplement.is_none()).unwrap();
    assert_eq!((first.year, first.month), (Some(1984), Some(2)));
    assert!(first.pdf.as_deref().is_some_and(|p| p.starts_with("https://archive.org/download/crash-magazine-01/")), "{:?}", first.pdf);
    assert!(first.page_scan(1).is_some());
    eprintln!("Crash: {} issues; the first's PDF {:?}", issues.len(), first.pdf);
    // An issue's type-ins in page order: the first Crash issue with any.
    let with_type_ins = issues.iter().find_map(|i| db.type_ins(i.id).ok().filter(|t| !t.is_empty()).map(|t| (i, t)));
    if let Some((issue, type_ins)) = with_type_ins {
        assert!(type_ins.windows(2).all(|w| w[0].page <= w[1].page));
        eprintln!("Crash {}: {} type-ins, from page {}", issue.name(), type_ins.len(), type_ins[0].page);
    }
    assert_eq!(db.find_issue("CRASH!", Some(1), Some(1984), Some(2)).unwrap()[0].id, first.id);
    let screen = manic.screen().unwrap();
    assert!(screen.url.as_deref().is_some_and(|u| u.starts_with("https://")));
}
