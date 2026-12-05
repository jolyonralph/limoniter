//! What a model's use would cost at the tools' API prices, for where a log holds tokens and no cost (Claude Code's
//! logs hold none at all). The prices are in `data/model-prices.txt`, with the date they were looked up and where
//! from. A model that isn't in the table has no cost: a guess would look like a fact.

use crate::usage_logs::Counts;

/// One model's prices, in dollars for a million tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Price {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
}

impl Price {
    pub fn cost(&self, counts: Counts) -> f64 {
        (counts.input as f64 * self.input + counts.output as f64 * self.output + counts.cache_write as f64 * self.cache_write + counts.cache_read as f64 * self.cache_read) / 1_000_000.0
    }
}

pub struct Table {
    pub date: String,
    pub sources: Vec<String>,
    rows: Vec<(String, Price)>,
}

const DATA: &str = include_str!("../data/model-prices.txt");

impl Table {
    pub fn parse(text: &str) -> Table {
        let mut table = Table { date: String::new(), sources: Vec::new(), rows: Vec::new() };
        let mut last_was_source = false;
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("# date:") {
                table.date = rest.trim().to_string();
                last_was_source = false;
            } else if let Some(rest) = line.strip_prefix("# source:") {
                table.sources.push(rest.trim().to_string());
                last_was_source = true;
            } else if let Some(rest) = line.strip_prefix("#   ").filter(|_| last_was_source) {
                // A source goes on over several lines.
                if let Some(last) = table.sources.last_mut() {
                    last.push(' ');
                    last.push_str(rest.trim());
                }
            } else {
                last_was_source = false;
                let parts: Vec<&str> = line.split_whitespace().collect();
                if line.starts_with('#') || parts.len() != 5 {
                    continue;
                }
                let numbers: Vec<f64> = parts[1..].iter().filter_map(|p| p.parse().ok()).collect();
                if numbers.len() == 4 {
                    table.rows.push((parts[0].to_string(), Price { input: numbers[0], output: numbers[1], cache_write: numbers[2], cache_read: numbers[3] }));
                }
            }
        }
        table
    }

    /// The price of a model by the name a log gives it: the same id, or that id with a date on the end.
    pub fn price(&self, model: &str) -> Option<Price> {
        self.rows
            .iter()
            .filter(|(id, _)| model == id || model.strip_prefix(id.as_str()).and_then(|rest| rest.strip_prefix('-')).is_some_and(|date| date.len() >= 6 && date.chars().all(|c| c.is_ascii_digit())))
            .max_by_key(|(id, _)| id.len())
            .map(|(_, price)| *price)
    }

    /// What this use would cost, or None for a model not in the table.
    pub fn cost(&self, model: &str, counts: Counts) -> Option<f64> {
        self.price(model).map(|price| price.cost(counts))
    }
}

/// The table that comes with Limoniter.
pub fn table() -> &'static Table {
    static TABLE: std::sync::OnceLock<Table> = std::sync::OnceLock::new();
    TABLE.get_or_init(|| Table::parse(DATA))
}

/// A cost for people: cents for small ones.
pub fn dollars(cost: f64) -> String {
    if cost < 0.01 { "<$0.01".to_string() } else if cost < 100.0 { format!("${cost:.2}") } else { format!("${cost:.0}") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_has_its_date_and_sources_and_every_row_reads() {
        let table = table();
        assert_eq!(table.date, "3 December 2026");
        assert_eq!(table.sources.len(), 2);
        assert!(table.sources[1].contains("developers.openai.com") && table.sources[0].contains("Haiku 5.5"), "a source goes on over lines");
        let rows = DATA.lines().filter(|l| !l.starts_with('#') && !l.trim().is_empty()).count();
        assert_eq!(table.rows.len(), rows, "no row is skipped as unreadable");
    }

    #[test]
    fn cost_adds_the_four_kinds_at_their_own_prices() {
        // Opus 5.5: $4 in, $20 out, $5 to write the cache, $0.20 to read it.
        let counts = Counts { input: 1_000_000, output: 500_000, cache_read: 10_000_000, cache_write: 200_000 };
        let cost = table().cost("claude-opus-5-5", counts).unwrap();
        assert!((cost - (4.0 + 10.0 + 2.0 + 1.0)).abs() < 1e-9, "{cost}");
        // Codex: nothing to write the cache.
        let cost = table().cost("gpt-5.5", Counts { input: 100_000, output: 10_000, cache_read: 1_000_000, cache_write: 0 }).unwrap();
        assert!((cost - (0.5 + 0.3 + 0.5)).abs() < 1e-9, "{cost}");
    }

    #[test]
    fn a_dated_name_is_the_same_model_and_an_unknown_one_has_no_cost() {
        let counts = Counts { input: 1_000_000, ..Counts::default() };
        assert_eq!(table().cost("claude-haiku-4-5-20251001", counts), Some(1.0));
        // The longest id wins: gpt-5.4-mini isn't gpt-5.4.
        assert_eq!(table().cost("gpt-5.4-mini", counts), Some(0.75));
        assert_eq!(table().cost("gpt-5.4", counts), Some(2.5));
        // Not in the table, or only like one that is: no cost, not a guess.
        for model in ["claude-sonnet-4-5-20250929", "claude-opus-5-9", "unknown", "", "gpt-5.4-turbo", "claude-opus-5-5-fast"] {
            assert_eq!(table().cost(model, counts), None, "{model}");
        }
    }

    #[test]
    fn costs_read_well() {
        assert_eq!(dollars(0.004), "<$0.01");
        assert_eq!(dollars(1.239), "$1.24");
        assert_eq!(dollars(1234.5), "$1234");
    }
}
