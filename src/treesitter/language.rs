//! A grammar's tables, read from the file `tools/treesitter_convert.py` writes, and the lookups the parser makes
//! in them. Follows the C runtime's `language.c` and `language.h`.
//!
//! The file (zlib-compressed, little-endian) holds, in order: the magic `LTSL` and format version 1; sixteen u32
//! counts (ABI version, symbols, aliases, tokens, external tokens, states, large states, production ids, fields,
//! longest alias sequence, the keyword capture token, reserved-word set size, supertypes, reserved-word sets,
//! external scanner states, and 1 when there's a keyword lexer); the language's name; symbol names; field names;
//! symbol metadata; the public symbol map; the large parse table; the small parse table and its map; the parse
//! actions (eight bytes each); lex modes; field map slices and entries; alias sequences; the non-terminal alias map;
//! primary state ids; the external scanner's symbol map and states; reserved words; supertypes; and the lexers.

use super::lexer::Lexer;
use super::{StateId, Symbol, FieldId, SYM_ERROR, SYM_ERROR_REPEAT};

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct SymbolMetadata {
    pub visible: bool,
    pub named: bool,
    pub supertype: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseAction {
    /// The slot before each run of actions: how many follow and whether the token can be reused.
    Header { count: u8, reusable: bool },
    Shift { state: StateId, extra: bool, repetition: bool },
    Reduce { symbol: Symbol, child_count: u8, dynamic_precedence: i16, production_id: u16 },
    Accept,
    Recover,
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct LexMode {
    pub lex_state: u16,
    pub external_lex_state: u16,
    pub reserved_word_set_id: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldMapEntry {
    pub field_id: FieldId,
    pub child_index: u8,
    pub inherited: bool,
}

/// The actions for a state and a token, as the C `TableEntry`.
#[derive(Clone, Copy)]
pub struct TableEntry<'a> {
    pub actions: &'a [ParseAction],
    pub is_reusable: bool,
}

impl TableEntry<'_> {
    pub const EMPTY: TableEntry<'static> = TableEntry { actions: &[], is_reusable: false };
}

/// What a lexer state does with the next character: nothing (the token ends), advance into the token, or skip it
/// as space before the token.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Move {
    Stop,
    Advance(u16),
    Skip(u16),
}

#[derive(Clone, Debug)]
struct LexState {
    accept: Option<Symbol>,
    at_eof: Move,
    first_range: u32,
    range_count: u32,
}

/// A generated lex function, as data: each state's token (if it can end here) and a sorted list of character
/// ranges and where each leads.
#[derive(Clone, Debug, Default)]
pub struct LexProgram {
    states: Vec<LexState>,
    ranges: Vec<(i32, i32, Move)>,
}

impl LexProgram {
    /// Runs the lexer from `start`, as the C `ts_lex` function does: returns whether a token was found, leaving its
    /// symbol in `lexer.result_symbol` and its end marked.
    pub fn run(&self, lexer: &mut Lexer, start: StateId) -> bool {
        let mut result = false;
        let mut state = start as usize;
        loop {
            let Some(st) = self.states.get(state) else { return result };
            if let Some(symbol) = st.accept {
                result = true;
                lexer.result_symbol = symbol;
                lexer.mark_end();
            }
            let next = if lexer.eof() {
                st.at_eof
            } else {
                let c = lexer.lookahead;
                let ranges = &self.ranges[st.first_range as usize..(st.first_range + st.range_count) as usize];
                match ranges.binary_search_by(|&(lo, hi, _)| {
                    if hi < c {
                        std::cmp::Ordering::Less
                    } else if lo > c {
                        std::cmp::Ordering::Greater
                    } else {
                        std::cmp::Ordering::Equal
                    }
                }) {
                    Ok(i) => ranges[i].2,
                    Err(_) => Move::Stop,
                }
            };
            match next {
                Move::Stop => return result,
                Move::Advance(n) => {
                    state = n as usize;
                    lexer.advance(false);
                }
                Move::Skip(n) => {
                    state = n as usize;
                    lexer.advance(true);
                }
            }
        }
    }
}

pub struct Language {
    pub name: String,
    pub abi_version: u32,
    pub symbol_count: u32,
    pub alias_count: u32,
    pub token_count: u32,
    pub external_token_count: u32,
    pub state_count: u32,
    pub large_state_count: u32,
    pub production_id_count: u32,
    pub field_count: u32,
    pub max_alias_sequence_length: u32,
    pub keyword_capture_token: Symbol,
    pub max_reserved_word_set_size: u32,
    pub supertype_count: u32,
    symbol_names: Vec<String>,
    field_names: Vec<String>,
    symbol_metadata: Vec<SymbolMetadata>,
    public_symbol_map: Vec<Symbol>,
    parse_table: Vec<u16>,
    small_parse_table: Vec<u16>,
    small_parse_table_map: Vec<u32>,
    parse_actions: Vec<ParseAction>,
    lex_modes: Vec<LexMode>,
    field_map_slices: Vec<(u16, u16)>,
    field_map_entries: Vec<FieldMapEntry>,
    alias_sequences: Vec<Symbol>,
    alias_map: Vec<u16>,
    primary_state_ids: Vec<StateId>,
    pub external_symbol_map: Vec<Symbol>,
    external_states: Vec<bool>,
    reserved_words: Vec<Symbol>,
    supertype_symbols: Vec<Symbol>,
    supertype_map_slices: Vec<(u16, u16)>,
    supertype_map_entries: Vec<Symbol>,
    pub lex: LexProgram,
    pub keyword_lex: Option<LexProgram>,
    /// Makes the grammar's external scanner, for grammars that have one.
    pub scanner: Option<fn() -> Box<dyn super::scanners::ExternalScanner>>,
}

impl std::fmt::Debug for Language {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Language({})", self.name)
    }
}

struct ByteReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl ByteReader<'_> {
    fn bytes(&mut self, n: usize) -> Result<&[u8], String> {
        let end = self.pos.checked_add(n).filter(|&e| e <= self.data.len()).ok_or("the table file is cut short")?;
        let s = &self.data[self.pos..end];
        self.pos = end;
        Ok(s)
    }
    fn u8(&mut self) -> Result<u8, String> {
        Ok(self.bytes(1)?[0])
    }
    fn u16(&mut self) -> Result<u16, String> {
        let b = self.bytes(2)?;
        Ok(u16::from_le_bytes([b[0], b[1]]))
    }
    fn i16(&mut self) -> Result<i16, String> {
        Ok(self.u16()? as i16)
    }
    fn u32(&mut self) -> Result<u32, String> {
        let b = self.bytes(4)?;
        Ok(u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
    }
    fn i32(&mut self) -> Result<i32, String> {
        Ok(self.u32()? as i32)
    }
    fn string(&mut self) -> Result<String, String> {
        let n = self.u16()? as usize;
        Ok(String::from_utf8_lossy(self.bytes(n)?).into_owned())
    }
    fn u16s(&mut self, n: usize) -> Result<Vec<u16>, String> {
        (0..n).map(|_| self.u16()).collect()
    }
    fn slices(&mut self, n: usize) -> Result<Vec<(u16, u16)>, String> {
        (0..n).map(|_| Ok((self.u16()?, self.u16()?))).collect()
    }
    fn lex_program(&mut self) -> Result<LexProgram, String> {
        let count = self.u32()? as usize;
        let mut program = LexProgram { states: Vec::with_capacity(count), ranges: Vec::new() };
        let read_move = |kind: u8, target: u16| match kind {
            1 => Move::Advance(target),
            2 => Move::Skip(target),
            _ => Move::Stop,
        };
        for _ in 0..count {
            let accept = self.u16()?;
            let kind = self.u8()?;
            let target = self.u16()?;
            let n = self.u32()?;
            let first = program.ranges.len() as u32;
            for _ in 0..n {
                let lo = self.i32()?;
                let hi = self.i32()?;
                let k = self.u8()?;
                let t = self.u16()?;
                program.ranges.push((lo, hi, read_move(k, t)));
            }
            program.states.push(LexState {
                accept: (accept != u16::MAX).then_some(accept),
                at_eof: read_move(kind, target),
                first_range: first,
                range_count: n,
            });
        }
        Ok(program)
    }
}

impl Language {
    /// Reads a grammar's table file (compressed, as the converter writes it).
    pub fn load(compressed: &[u8]) -> Result<Language, String> {
        let data = miniz_oxide::inflate::decompress_to_vec_zlib(compressed)
            .map_err(|e| format!("the table file can't be uncompressed: {e:?}"))?;
        let mut r = ByteReader { data: &data, pos: 0 };
        if r.bytes(4)? != b"LTSL" || r.u32()? != 1 {
            return Err("not a Tree-sitter table file this version reads".into());
        }
        let mut h = [0u32; 16];
        for v in h.iter_mut() {
            *v = r.u32()?;
        }
        let [abi_version, symbol_count, alias_count, token_count, external_token_count, state_count, large_state_count, production_id_count, field_count, max_alias_sequence_length, keyword_capture_token, max_reserved_word_set_size, supertype_count, reserved_set_count, external_state_count, has_keyword_lex] =
            h;
        let name = r.string()?;
        let total = (symbol_count + alias_count) as usize;
        let symbol_names = (0..total).map(|_| r.string()).collect::<Result<Vec<_>, _>>()?;
        let field_names = (0..=field_count).map(|_| r.string()).collect::<Result<Vec<_>, _>>()?;
        let symbol_metadata = (0..total)
            .map(|_| {
                let b = r.u8()?;
                Ok(SymbolMetadata { visible: b & 1 != 0, named: b & 2 != 0, supertype: b & 4 != 0 })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let public_symbol_map = r.u16s(total)?;
        let parse_table = r.u16s((large_state_count * symbol_count) as usize)?;
        let small_len = r.u32()? as usize;
        let small_parse_table = r.u16s(small_len)?;
        let small_parse_table_map =
            (0..state_count - large_state_count).map(|_| r.u32()).collect::<Result<Vec<_>, _>>()?;
        let action_count = r.u32()? as usize;
        let mut parse_actions = Vec::with_capacity(action_count);
        for _ in 0..action_count {
            let kind = r.u8()?;
            let a = r.u8()?;
            let b = r.u16()?;
            let c = r.i16()?;
            let d = r.u16()?;
            parse_actions.push(match kind {
                0 => ParseAction::Header { count: a, reusable: b != 0 },
                1 => ParseAction::Shift { state: b, extra: a & 1 != 0, repetition: a & 2 != 0 },
                2 => ParseAction::Reduce { symbol: b, child_count: a, dynamic_precedence: c, production_id: d },
                3 => ParseAction::Accept,
                _ => ParseAction::Recover,
            });
        }
        let lex_modes = (0..state_count)
            .map(|_| {
                Ok(LexMode { lex_state: r.u16()?, external_lex_state: r.u16()?, reserved_word_set_id: r.u16()? })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let field_map_slices = r.slices(production_id_count as usize)?;
        let entry_count = r.u32()? as usize;
        let field_map_entries = (0..entry_count)
            .map(|_| Ok(FieldMapEntry { field_id: r.u16()?, child_index: r.u8()?, inherited: r.u8()? != 0 }))
            .collect::<Result<Vec<_>, String>>()?;
        let alias_sequences = r.u16s((production_id_count * max_alias_sequence_length) as usize)?;
        let alias_map_len = r.u32()? as usize;
        let alias_map = r.u16s(alias_map_len)?;
        let primary_state_ids = r.u16s(state_count as usize)?;
        let mut external_symbol_map = Vec::new();
        let mut external_states = Vec::new();
        if external_token_count > 0 {
            external_symbol_map = r.u16s(external_token_count as usize)?;
            for _ in 0..external_state_count * external_token_count {
                external_states.push(r.u8()? != 0);
            }
        }
        let reserved_words = r.u16s((reserved_set_count * max_reserved_word_set_size) as usize)?;
        let mut supertype_symbols = Vec::new();
        let mut supertype_map_slices = Vec::new();
        let mut supertype_map_entries = Vec::new();
        if supertype_count > 0 {
            supertype_symbols = r.u16s(supertype_count as usize)?;
            let n = r.u32()? as usize;
            supertype_map_slices = r.slices(n)?;
            let n = r.u32()? as usize;
            supertype_map_entries = r.u16s(n)?;
        }
        let lex = r.lex_program()?;
        let keyword_lex = if has_keyword_lex != 0 { Some(r.lex_program()?) } else { None };
        Ok(Language {
            name,
            abi_version,
            symbol_count,
            alias_count,
            token_count,
            external_token_count,
            state_count,
            large_state_count,
            production_id_count,
            field_count,
            max_alias_sequence_length,
            keyword_capture_token: keyword_capture_token as Symbol,
            max_reserved_word_set_size,
            supertype_count,
            symbol_names,
            field_names,
            symbol_metadata,
            public_symbol_map,
            parse_table,
            small_parse_table,
            small_parse_table_map,
            parse_actions,
            lex_modes,
            field_map_slices,
            field_map_entries,
            alias_sequences,
            alias_map,
            primary_state_ids,
            external_symbol_map,
            external_states,
            reserved_words,
            supertype_symbols,
            supertype_map_slices,
            supertype_map_entries,
            lex,
            keyword_lex,
            scanner: None,
        })
    }

    /// Every symbol, including aliases.
    pub fn total_symbol_count(&self) -> u32 {
        self.symbol_count + self.alias_count
    }

    /// The table value for a state and symbol: for tokens an index into the actions, for other symbols the next
    /// state. Small states list their symbols in groups that share a value.
    pub fn lookup(&self, state: StateId, symbol: Symbol) -> u16 {
        if state as u32 >= self.large_state_count {
            let index = self.small_parse_table_map[(state as u32 - self.large_state_count) as usize] as usize;
            let data = &self.small_parse_table;
            let mut i = index;
            let group_count = data[i];
            i += 1;
            for _ in 0..group_count {
                let section_value = data[i];
                let symbol_count = data[i + 1] as usize;
                i += 2;
                if data[i..i + symbol_count].contains(&symbol) {
                    return section_value;
                }
                i += symbol_count;
            }
            0
        } else {
            self.parse_table[state as usize * self.symbol_count as usize + symbol as usize]
        }
    }

    pub fn has_actions(&self, state: StateId, symbol: Symbol) -> bool {
        self.lookup(state, symbol) != 0
    }

    fn entry_at(&self, action_index: u16) -> TableEntry<'_> {
        let index = action_index as usize;
        match self.parse_actions[index] {
            ParseAction::Header { count, reusable } => {
                TableEntry { actions: &self.parse_actions[index + 1..index + 1 + count as usize], is_reusable: reusable }
            }
            _ => TableEntry::EMPTY,
        }
    }

    pub fn table_entry(&self, state: StateId, symbol: Symbol) -> TableEntry<'_> {
        if symbol == SYM_ERROR || symbol == SYM_ERROR_REPEAT {
            TableEntry::EMPTY
        } else {
            self.entry_at(self.lookup(state, symbol))
        }
    }

    pub fn actions(&self, state: StateId, symbol: Symbol) -> &[ParseAction] {
        self.table_entry(state, symbol).actions
    }

    pub fn has_reduce_action(&self, state: StateId, symbol: Symbol) -> bool {
        matches!(self.actions(state, symbol).first(), Some(ParseAction::Reduce { .. }))
    }

    /// Every symbol valid in a state, in the order the C lookahead iterator gives them, with its actions (for
    /// tokens) or the next state (for other symbols).
    pub fn lookaheads(&self, state: StateId) -> Vec<(Symbol, TableEntry<'_>, StateId)> {
        let mut out = Vec::new();
        let mut push = |symbol: Symbol, value: u16| {
            if (symbol as u32) < self.token_count {
                out.push((symbol, self.entry_at(value), 0));
            } else {
                out.push((symbol, TableEntry::EMPTY, value));
            }
        };
        if state as u32 >= self.large_state_count {
            let index = self.small_parse_table_map[(state as u32 - self.large_state_count) as usize] as usize;
            let data = &self.small_parse_table;
            let mut i = index;
            let group_count = data[i];
            i += 1;
            for _ in 0..group_count {
                let value = data[i];
                let n = data[i + 1] as usize;
                i += 2;
                for &symbol in &data[i..i + n] {
                    push(symbol, value);
                }
                i += n;
            }
        } else {
            let row = &self.parse_table
                [state as usize * self.symbol_count as usize..(state as usize + 1) * self.symbol_count as usize];
            for (symbol, &value) in row.iter().enumerate() {
                if value != 0 {
                    push(symbol as Symbol, value);
                }
            }
        }
        out
    }

    pub fn state_is_primary(&self, state: StateId) -> bool {
        self.primary_state_ids.get(state as usize).is_none_or(|&p| p == state)
    }

    pub fn enabled_external_tokens(&self, external_lex_state: u16) -> &[bool] {
        let n = self.external_token_count as usize;
        let start = n * external_lex_state as usize;
        self.external_states.get(start..start + n).unwrap_or(&[])
    }

    pub fn alias_sequence(&self, production_id: u16) -> Option<&[Symbol]> {
        if production_id == 0 {
            return None;
        }
        let n = self.max_alias_sequence_length as usize;
        let start = production_id as usize * n;
        self.alias_sequences.get(start..start + n)
    }

    pub fn alias_at(&self, production_id: u16, child_index: usize) -> Symbol {
        self.alias_sequence(production_id).and_then(|s| s.get(child_index).copied()).unwrap_or(0)
    }

    pub fn field_map(&self, production_id: u16) -> &[FieldMapEntry] {
        if self.field_count == 0 {
            return &[];
        }
        let (index, length) = self.field_map_slices[production_id as usize];
        &self.field_map_entries[index as usize..index as usize + length as usize]
    }

    /// The symbols a symbol can be shown as: itself, or the aliases given to it.
    pub fn aliases_for_symbol(&self, original: Symbol) -> Vec<Symbol> {
        let mut idx = 0;
        while let Some(&symbol) = self.alias_map.get(idx) {
            idx += 1;
            if symbol == 0 || symbol > original {
                break;
            }
            let count = self.alias_map[idx] as usize;
            idx += 1;
            if symbol == original {
                return self.alias_map[idx..idx + count].to_vec();
            }
            idx += count;
        }
        vec![self.public_symbol_map[original as usize]]
    }

    pub fn lex_mode(&self, state: StateId) -> LexMode {
        self.lex_modes.get(state as usize).copied().unwrap_or_default()
    }

    pub fn is_reserved_word(&self, state: StateId, symbol: Symbol) -> bool {
        let mode = self.lex_mode(state);
        if mode.reserved_word_set_id > 0 {
            let size = self.max_reserved_word_set_size as usize;
            let start = mode.reserved_word_set_id as usize * size;
            for &word in self.reserved_words.get(start..start + size).unwrap_or(&[]) {
                if word == symbol {
                    return true;
                }
                if word == 0 {
                    break;
                }
            }
        }
        false
    }

    pub fn symbol_metadata(&self, symbol: Symbol) -> SymbolMetadata {
        if symbol == SYM_ERROR {
            SymbolMetadata { visible: true, named: true, supertype: false }
        } else if symbol == SYM_ERROR_REPEAT {
            SymbolMetadata::default()
        } else {
            self.symbol_metadata.get(symbol as usize).copied().unwrap_or_default()
        }
    }

    pub fn public_symbol(&self, symbol: Symbol) -> Symbol {
        if symbol == SYM_ERROR {
            return symbol;
        }
        self.public_symbol_map.get(symbol as usize).copied().unwrap_or(symbol)
    }

    pub fn next_state(&self, state: StateId, symbol: Symbol) -> StateId {
        if symbol == SYM_ERROR
            || symbol == SYM_ERROR_REPEAT
            || symbol as u32 >= self.symbol_count
            || state as u32 >= self.state_count
        {
            0
        } else if (symbol as u32) < self.token_count {
            match self.actions(state, symbol).last() {
                Some(&ParseAction::Shift { state: next, extra, .. }) => {
                    if extra {
                        state
                    } else {
                        next
                    }
                }
                _ => 0,
            }
        } else {
            self.lookup(state, symbol)
        }
    }

    pub fn symbol_name(&self, symbol: Symbol) -> &str {
        if symbol == SYM_ERROR {
            "ERROR"
        } else if symbol == SYM_ERROR_REPEAT {
            "_ERROR"
        } else {
            self.symbol_names.get(symbol as usize).map_or("", |s| s.as_str())
        }
    }

    pub fn symbol_for_name(&self, name: &str, is_named: bool) -> Symbol {
        if is_named && name == "ERROR" {
            return SYM_ERROR;
        }
        for i in 0..self.total_symbol_count() as usize {
            let md = self.symbol_metadata[i];
            if (!md.visible && !md.supertype) || md.named != is_named {
                continue;
            }
            if self.symbol_names[i] == name {
                return self.public_symbol_map[i];
            }
        }
        0
    }

    /// Every public symbol with this name and kind (several grammar symbols can share a name).
    pub fn symbols_for_name(&self, name: &str, is_named: bool) -> Vec<Symbol> {
        let mut out = Vec::new();
        if is_named && name == "ERROR" {
            out.push(SYM_ERROR);
        }
        for i in 0..self.total_symbol_count() as usize {
            let md = self.symbol_metadata[i];
            if (!md.visible && !md.supertype) || md.named != is_named {
                continue;
            }
            if self.symbol_names[i] == name {
                let public = self.public_symbol_map[i];
                if !out.contains(&public) {
                    out.push(public);
                }
            }
        }
        out
    }

    pub fn field_name(&self, id: FieldId) -> Option<&str> {
        if id == 0 {
            return None;
        }
        self.field_names.get(id as usize).map(|s| s.as_str())
    }

    pub fn field_id_for_name(&self, name: &str) -> FieldId {
        self.field_names.iter().skip(1).position(|f| f == name).map_or(0, |i| i as FieldId + 1)
    }

    pub fn supertypes(&self) -> &[Symbol] {
        &self.supertype_symbols
    }

    pub fn subtypes(&self, supertype: Symbol) -> &[Symbol] {
        if !self.symbol_metadata(supertype).supertype {
            return &[];
        }
        match self.supertype_map_slices.get(supertype as usize) {
            Some(&(index, length)) => {
                self.supertype_map_entries.get(index as usize..index as usize + length as usize).unwrap_or(&[])
            }
            None => &[],
        }
    }
}
