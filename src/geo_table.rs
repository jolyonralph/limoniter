//! The feature table of the GeoJSON editor, with no window: the properties of every feature as rows and
//! columns, sorting, filtering and the statistics of a number column. Editing goes through `geo_edit`.

use crate::geo_edit::Prop;
use crate::geojson::Geo;
use crate::json_spans::Ty;

pub struct Table {
    /// The union of the property names, in the order first met.
    pub columns: Vec<String>,
    /// For each feature, its property in each column.
    pub cells: Vec<Vec<Option<Prop>>>,
    /// Each feature's properties in the order written.
    pub rows: Vec<Vec<Prop>>,
}

impl Table {
    pub fn build(text: &str, geo: &Geo) -> Table {
        let props = crate::geo_edit::properties_all(text, geo);
        let mut columns: Vec<String> = Vec::new();
        let mut index = std::collections::HashMap::new();
        for row in &props {
            for p in row {
                if !index.contains_key(&p.key) {
                    index.insert(p.key.clone(), columns.len());
                    columns.push(p.key.clone());
                }
            }
        }
        let cells = props
            .iter()
            .map(|row| {
                let mut cells: Vec<Option<Prop>> = vec![None; columns.len()];
                for p in row {
                    let at = index[&p.key];
                    cells[at] = Some(p.clone());
                }
                cells
            })
            .collect();
        Table { columns, cells, rows: props }
    }

    pub fn number(&self, row: usize, col: usize) -> Option<f64> {
        let p = self.cells.get(row)?.get(col)?.as_ref()?;
        (p.ty == Ty::Number).then(|| p.text.trim().parse().ok()).flatten()
    }

    fn is_numeric(&self, col: usize) -> bool {
        let mut any = false;
        for row in &self.cells {
            match row.get(col).and_then(|c| c.as_ref()) {
                Some(p) if p.ty == Ty::Number => any = true,
                Some(p) if p.ty != Ty::Null => return false,
                _ => {}
            }
        }
        any
    }

    /// The rows (feature indexes) that match a filter, in the order of a sort: `sort` is a column and whether it
    /// goes down. A filter matches a row if any cell holds it (ignoring case); `name:text` matches that column.
    pub fn view(&self, filter: &str, sort: Option<(usize, bool)>) -> Vec<usize> {
        let f = filter.trim().to_lowercase();
        let (col, needle) = match f.split_once(':') {
            Some((c, n)) if self.columns.iter().any(|k| k.to_lowercase() == c.trim()) => (self.columns.iter().position(|k| k.to_lowercase() == c.trim()), n.trim().to_string()),
            _ => (None, f),
        };
        let mut rows: Vec<usize> = (0..self.cells.len())
            .filter(|r| {
                needle.is_empty()
                    || match col {
                        Some(c) => self.cells[*r].get(c).and_then(|x| x.as_ref()).is_some_and(|p| p.text.to_lowercase().contains(&needle)),
                        None => self.cells[*r].iter().flatten().any(|p| p.text.to_lowercase().contains(&needle)),
                    }
            })
            .collect();
        if let Some((c, down)) = sort {
            if self.is_numeric(c) {
                rows.sort_by(|a, b| match (self.number(*a, c), self.number(*b, c)) {
                    (Some(x), Some(y)) => x.total_cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                });
            } else {
                let key = |r: &usize| self.cells[*r].get(c).and_then(|x| x.as_ref()).map(|p| p.text.to_lowercase());
                rows.sort_by(|a, b| match (key(a), key(b)) {
                    (Some(x), Some(y)) => x.cmp(&y),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                });
            }
            if down {
                rows.reverse();
            }
        }
        rows
    }

    /// Count, sum, lowest, highest, mean and median of a column's numbers over these rows; None if it has none.
    pub fn stats(&self, col: usize, rows: &[usize]) -> Option<Stats> {
        let mut v: Vec<f64> = rows.iter().filter_map(|r| self.number(*r, col)).collect();
        if v.is_empty() {
            return None;
        }
        v.sort_by(f64::total_cmp);
        let sum: f64 = v.iter().sum();
        let n = v.len();
        let median = if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 };
        Some(Stats { count: n, sum, min: v[0], max: v[n - 1], mean: sum / n as f64, median })
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stats {
    pub count: usize,
    pub sum: f64,
    pub min: f64,
    pub max: f64,
    pub mean: f64,
    pub median: f64,
}

/// A number as the table shows it: no needless decimals.
pub fn number_text(v: f64) -> String {
    if v.fract() == 0.0 && v.abs() < 1e15 { format!("{v:.0}") } else { format!("{v:.4}").trim_end_matches('0').trim_end_matches('.').to_string() }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geo_edit as ed;

    const FILE: &str = "{\"type\":\"FeatureCollection\",\"features\":[\n{\"type\":\"Feature\",\"properties\":{\"name\":\"b\",\"pop\":30},\"geometry\":{\"type\":\"Point\",\"coordinates\":[1,1]}},\n{\"type\":\"Feature\",\"properties\":{\"name\":\"a\",\"pop\":4,\"tag\":\"x\"},\"geometry\":{\"type\":\"Point\",\"coordinates\":[2,2]}},\n{\"type\":\"Feature\",\"properties\":null,\"geometry\":{\"type\":\"Point\",\"coordinates\":[3,3]}},\n{\"type\":\"Feature\",\"properties\":{\"name\":\"c\",\"pop\":100.5},\"geometry\":{\"type\":\"Point\",\"coordinates\":[4,4]}}\n]}\n";

    fn table() -> (Table, Geo) {
        let geo = crate::geojson::parse(FILE);
        (Table::build(FILE, &geo), geo)
    }

    #[test]
    fn columns_are_the_union_in_first_seen_order() {
        let (t, _) = table();
        assert_eq!(t.columns, ["name", "pop", "tag"]);
        assert_eq!(t.cells.len(), 4);
        assert!(t.cells[0][2].is_none());
        assert_eq!(t.cells[1][2].as_ref().unwrap().text, "x");
        assert_eq!(t.cells[2].iter().flatten().count(), 0);
        assert_eq!(t.cells[0][1].as_ref().unwrap().ty, Ty::Number);
    }

    #[test]
    fn sorting_is_numeric_for_numbers_and_missing_last() {
        let (t, _) = table();
        assert_eq!(t.view("", Some((1, false))), [1, 0, 3, 2]);
        assert_eq!(t.view("", Some((1, true))), [2, 3, 0, 1]);
        assert_eq!(t.view("", Some((0, false))), [1, 0, 3, 2]);
        assert_eq!(t.view("", None), [0, 1, 2, 3]);
    }

    #[test]
    fn filters_by_anything_or_a_column() {
        let (t, _) = table();
        assert_eq!(t.view("A", None), [1]);
        assert_eq!(t.view("name:c", None), [3]);
        assert_eq!(t.view("pop:0", None), [0, 3]);
        assert_eq!(t.view("zzz", None), Vec::<usize>::new());
    }

    #[test]
    fn statistics_of_a_number_column() {
        let (t, _) = table();
        let s = t.stats(1, &[0, 1, 2, 3]).unwrap();
        assert_eq!((s.count, s.min, s.max), (3, 4.0, 100.5));
        assert!((s.sum - 134.5).abs() < 1e-9 && (s.median - 30.0).abs() < 1e-9);
        assert!(t.stats(0, &[0, 1]).is_none());
        assert_eq!(t.stats(1, &[1, 3]).unwrap().median, 52.25);
        assert_eq!(number_text(30.0), "30");
        assert_eq!(number_text(100.5), "100.5");
    }

    #[test]
    fn column_edits_reach_every_feature() {
        let (_, geo) = table();
        let starts: Vec<usize> = geo.features.iter().map(|f| f.span.bytes.start).collect();
        let k = |s: &str| vec!["properties".to_string(), s.to_string()];
        let added = ed::set_member_many(FILE, &starts, &k("flag"), "false").unwrap();
        let g = crate::geojson::parse(&added);
        assert!(g.problems.is_empty());
        assert!(g.features.iter().all(|f| f.props.iter().any(|(k, v)| k == "flag" && v == "false")), "{added}");
        let starts: Vec<usize> = g.features.iter().map(|f| f.span.bytes.start).collect();
        let renamed = ed::rename_member_many(&added, &starts, &k("pop"), "people").unwrap();
        let t = Table::build(&renamed, &crate::geojson::parse(&renamed));
        assert!(t.columns.contains(&"people".to_string()) && !t.columns.contains(&"pop".to_string()));
        let starts: Vec<usize> = crate::geojson::parse(&renamed).features.iter().map(|f| f.span.bytes.start).collect();
        let gone = ed::remove_member_many(&renamed, &starts, &k("people")).unwrap();
        let t = Table::build(&gone, &crate::geojson::parse(&gone));
        assert!(!t.columns.contains(&"people".to_string()));
        assert!(t.columns.contains(&"flag".to_string()));
    }

    #[test]
    fn typed_literals() {
        assert_eq!(ed::literal_typed(Ty::String, "12").unwrap(), "\"12\"");
        assert_eq!(ed::literal_typed(Ty::Number, " 12.5 ").unwrap(), "12.5");
        assert!(ed::literal_typed(Ty::Number, "abc").is_err());
        assert_eq!(ed::literal_typed(Ty::Number, "").unwrap(), "null");
        assert_eq!(ed::literal_typed(Ty::Bool, "TRUE").unwrap(), "true");
        assert_eq!(ed::literal_typed(Ty::Null, "7").unwrap(), "7");
        assert_eq!(ed::literal_typed(Ty::Null, "hi").unwrap(), "\"hi\"");
        assert!(ed::literal_typed(Ty::Array, "{}").is_err());
    }
}
