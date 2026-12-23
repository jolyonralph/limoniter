//! The GLR parser: lexes tokens, shifts and reduces them on the parse stack, splits the stack where the grammar is
//! ambiguous, recovers from errors, and reuses unchanged parts of the previous tree after an edit. Follows the C
//! runtime's `parser.c` function by function.

use std::collections::HashMap;

use super::language::{Language, ParseAction, TableEntry};
use super::lexer::Lexer;
use super::node::Tree;
use super::scanners::ExternalScanner;
use super::stack::{external_state_eq, Stack, StackVersion, STACK_VERSION_NONE};
use super::subtree::{self, Subtree};
use super::{
    Length, StateId, Symbol, ERROR_COST_PER_SKIPPED_CHAR, ERROR_COST_PER_SKIPPED_LINE, ERROR_COST_PER_SKIPPED_TREE,
    ERROR_STATE, SYM_END, SYM_ERROR, SYM_ERROR_REPEAT, TREE_STATE_NONE,
};

const MAX_VERSION_COUNT: usize = 6;
const MAX_VERSION_COUNT_OVERFLOW: usize = 4;
const MAX_SUMMARY_DEPTH: u32 = 16;
const MAX_COST_DIFFERENCE: u32 = 18 * ERROR_COST_PER_SKIPPED_TREE;

#[derive(Clone, Copy)]
struct ReduceAction {
    count: u32,
    symbol: Symbol,
    dynamic_precedence: i32,
    production_id: u16,
}

#[derive(Clone, Copy)]
struct ErrorStatus {
    cost: u32,
    node_count: u32,
    dynamic_precedence: i32,
    is_in_error: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ErrorComparison {
    TakeLeft,
    PreferLeft,
    None,
    PreferRight,
    TakeRight,
}

#[derive(Default)]
struct TokenCache {
    token: Option<Subtree>,
    last_external_token: Option<Subtree>,
    byte_index: u32,
}

#[derive(Clone)]
struct ReusableEntry {
    tree: Subtree,
    child_index: usize,
    byte_offset: u32,
}

/// Walks the previous tree alongside the parse, offering its subtrees for reuse.
#[derive(Default)]
struct ReusableNode {
    stack: Vec<ReusableEntry>,
    last_external_token: Option<Subtree>,
}

impl ReusableNode {
    fn clear(&mut self) {
        self.stack.clear();
        self.last_external_token = None;
    }

    fn tree(&self) -> Option<Subtree> {
        self.stack.last().map(|e| e.tree.clone())
    }

    fn byte_offset(&self) -> u32 {
        self.stack.last().map_or(u32::MAX, |e| e.byte_offset)
    }

    fn advance(&mut self) {
        let Some(last) = self.stack.last().cloned() else { return };
        let byte_offset = last.byte_offset + last.tree.total_bytes();
        if last.tree.has_external_tokens() {
            self.last_external_token = last.tree.last_external_token();
        }
        let mut tree;
        let mut next_index;
        loop {
            let popped = self.stack.pop().expect("reusable node stack");
            next_index = popped.child_index + 1;
            let Some(top) = self.stack.last() else { return };
            tree = top.tree.clone();
            if tree.child_count() > next_index {
                break;
            }
        }
        self.stack.push(ReusableEntry { tree: tree.children()[next_index].clone(), child_index: next_index, byte_offset });
    }

    fn descend(&mut self) -> bool {
        let Some(last) = self.stack.last() else { return false };
        if last.tree.child_count() > 0 {
            let entry = ReusableEntry { tree: last.tree.children()[0].clone(), child_index: 0, byte_offset: last.byte_offset };
            self.stack.push(entry);
            true
        } else {
            false
        }
    }

    fn advance_past_leaf(&mut self) {
        while self.descend() {}
        self.advance();
    }

    fn reset(&mut self, tree: Subtree) {
        self.clear();
        self.stack.push(ReusableEntry { tree, child_index: 0, byte_offset: 0 });
        // The root is never reused: when it was accepted it was given the end-of-input child and any extras.
        if !self.descend() {
            self.clear();
        }
    }
}

fn remove_trailing_extras(trees: &mut Vec<Subtree>) -> Vec<Subtree> {
    let mut destination = Vec::new();
    while let Some(last) = trees.last() {
        if last.extra() {
            destination.push(trees.pop().expect("checked"));
        } else {
            break;
        }
    }
    destination.reverse();
    destination
}

/// A parser for one language. Parse a text with [`Parser::parse`]; after an edit, [`Tree::edit`] the old tree
/// and pass it back so the unchanged parts are reused.
pub struct Parser {
    lexer: Lexer,
    stack: Stack,
    language: Option<&'static Language>,
    reduce_actions: Vec<ReduceAction>,
    finished_tree: Option<Subtree>,
    token_cache: TokenCache,
    reusable_node: ReusableNode,
    scanner: Option<Box<dyn ExternalScanner>>,
    accept_count: u32,
    old_tree: Option<Subtree>,
    has_error: bool,
    /// The plain leaves made so far in this parse, so that an identical one (the same token with the same
    /// space before it, in the same parse state) is shared rather than stored again. The C library gets the
    /// same saving by keeping small leaves inside their parent's list of children.
    leaves: HashMap<LeafKey, Subtree>,
}

/// Everything that makes one plain leaf differ from another.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct LeafKey {
    symbol: Symbol,
    padding: Length,
    size: Length,
    lookahead_bytes: u32,
    parse_state: StateId,
    depends_on_column: bool,
    is_keyword: bool,
}

/// No more leaves than this are remembered for sharing, so a huge file's parse doesn't grow the table forever.
const MOST_SHARED_LEAVES: usize = 1 << 16;

impl Default for Parser {
    fn default() -> Self {
        Parser::new()
    }
}

impl Parser {
    pub fn new() -> Parser {
        Parser {
            lexer: Lexer::new(),
            stack: Stack::new(),
            language: None,
            reduce_actions: Vec::new(),
            finished_tree: None,
            token_cache: TokenCache::default(),
            reusable_node: ReusableNode::default(),
            scanner: None,
            accept_count: 0,
            old_tree: None,
            has_error: false,
            leaves: HashMap::new(),
        }
    }

    pub fn set_language(&mut self, language: &'static Language) {
        self.reset();
        self.language = Some(language);
    }

    pub fn language(&self) -> Option<&'static Language> {
        self.language
    }

    fn lang(&self) -> &'static Language {
        self.language.expect("the parser has a language")
    }

    fn reset(&mut self) {
        self.scanner = None;
        self.old_tree = None;
        self.reusable_node.clear();
        self.lexer.reset(Length::ZERO);
        self.stack.clear();
        self.token_cache = TokenCache::default();
        self.finished_tree = None;
        self.accept_count = 0;
        self.has_error = false;
        self.leaves = HashMap::new();
    }

    fn is_empty_node(&self, tree: &Subtree) -> bool {
        let lang = self.lang();
        tree.child_count() == 0 && (tree.symbol() as u32) >= lang.token_count && (tree.symbol() as u32) < lang.symbol_count
    }

    fn breakdown_top_of_stack(&mut self, version: StackVersion) -> bool {
        let lang = self.lang();
        let mut did_break_down = false;
        loop {
            let pop = self.stack.pop_pending(version);
            if pop.is_empty() {
                break;
            }
            did_break_down = true;
            let mut pending = false;
            for slice in pop {
                let mut state = self.stack.state(slice.version);
                let mut trees = slice.subtrees.into_iter();
                let parent = trees.next().expect("a popped pending subtree");
                for child in parent.children() {
                    if self.is_empty_node(child) {
                        break;
                    }
                    pending = child.child_count() > 0;
                    if child.is_error() {
                        state = ERROR_STATE;
                    } else if !child.extra() {
                        state = lang.next_state(state, child.symbol());
                    }
                    self.stack.push(slice.version, Some(child.clone()), pending, state);
                }
                for tree in trees {
                    self.stack.push(slice.version, Some(tree), false, state);
                }
            }
            if !pending {
                break;
            }
        }
        did_break_down
    }

    fn breakdown_lookahead(&mut self, lookahead: &mut Subtree, state: StateId) {
        let mut did_descend = false;
        let mut tree = self.reusable_node.tree();
        while let Some(t) = &tree {
            if t.child_count() == 0 || t.parse_state() == state {
                break;
            }
            self.reusable_node.descend();
            tree = self.reusable_node.tree();
            did_descend = true;
        }
        if did_descend && let Some(t) = tree {
            *lookahead = t;
        }
    }

    fn compare_versions(a: ErrorStatus, b: ErrorStatus) -> ErrorComparison {
        if !a.is_in_error && b.is_in_error {
            return if a.cost < b.cost { ErrorComparison::TakeLeft } else { ErrorComparison::PreferLeft };
        }
        if a.is_in_error && !b.is_in_error {
            return if b.cost < a.cost { ErrorComparison::TakeRight } else { ErrorComparison::PreferRight };
        }
        if a.cost < b.cost {
            return if (b.cost - a.cost).wrapping_mul(1 + a.node_count) > MAX_COST_DIFFERENCE {
                ErrorComparison::TakeLeft
            } else {
                ErrorComparison::PreferLeft
            };
        }
        if b.cost < a.cost {
            return if (a.cost - b.cost).wrapping_mul(1 + b.node_count) > MAX_COST_DIFFERENCE {
                ErrorComparison::TakeRight
            } else {
                ErrorComparison::PreferRight
            };
        }
        if a.dynamic_precedence > b.dynamic_precedence {
            return ErrorComparison::PreferLeft;
        }
        if b.dynamic_precedence > a.dynamic_precedence {
            return ErrorComparison::PreferRight;
        }
        ErrorComparison::None
    }

    fn version_status(&mut self, version: StackVersion) -> ErrorStatus {
        let mut cost = self.stack.error_cost(version);
        let is_paused = self.stack.is_paused(version);
        if is_paused {
            cost += ERROR_COST_PER_SKIPPED_TREE;
        }
        ErrorStatus {
            cost,
            node_count: self.stack.node_count_since_error(version),
            dynamic_precedence: self.stack.dynamic_precedence(version),
            is_in_error: is_paused || self.stack.state(version) == ERROR_STATE,
        }
    }

    fn better_version_exists(&mut self, version: StackVersion, is_in_error: bool, cost: u32) -> bool {
        if let Some(finished) = &self.finished_tree
            && finished.error_cost() <= cost
        {
            return true;
        }
        let position = self.stack.position(version);
        let status = ErrorStatus {
            cost,
            is_in_error,
            dynamic_precedence: self.stack.dynamic_precedence(version),
            node_count: self.stack.node_count_since_error(version),
        };
        let n = self.stack.version_count();
        for i in 0..n {
            if i == version || !self.stack.is_active(i) || self.stack.position(i).bytes < position.bytes {
                continue;
            }
            let status_i = self.version_status(i);
            match Parser::compare_versions(status, status_i) {
                ErrorComparison::TakeRight => return true,
                ErrorComparison::PreferRight if self.stack.can_merge(i, version) => return true,
                _ => {}
            }
        }
        false
    }

    fn can_reuse_first_leaf(&self, state: StateId, tree: &Subtree, entry: &TableEntry) -> bool {
        let lang = self.lang();
        let leaf_symbol = tree.leaf_symbol();
        let leaf_state = tree.leaf_parse_state();
        let current = lang.lex_mode(state);
        let leaf_mode = lang.lex_mode(leaf_state);
        if current.lex_state == u16::MAX {
            return false;
        }
        if !entry.actions.is_empty()
            && leaf_mode == current
            && (leaf_symbol != lang.keyword_capture_token || (!tree.is_keyword() && tree.parse_state() == state))
        {
            return true;
        }
        if tree.size().bytes == 0 && leaf_symbol != SYM_END {
            return false;
        }
        current.external_lex_state == 0
            && entry.is_reusable
            && (leaf_symbol != lang.keyword_capture_token || leaf_mode.reserved_word_set_id == current.reserved_word_set_id)
    }

    fn lex(&mut self, version: StackVersion, parse_state: StateId) -> Option<Subtree> {
        let lang = self.lang();
        let mut lex_mode = lang.lex_mode(parse_state);
        if lex_mode.lex_state == u16::MAX {
            return None;
        }
        let start_position = self.stack.position(version);
        let external_token = self.stack.last_external_token(version);
        let external_state: Vec<u8> = external_token.as_ref().map_or(Vec::new(), |t| t.external_scanner_state().to_vec());
        let mut found_external_token = false;
        let mut error_mode = parse_state == ERROR_STATE;
        let mut skipped_error = false;
        let mut called_get_column = false;
        let mut first_error_character = 0i32;
        let mut error_start_position = Length::ZERO;
        let mut error_end_position = Length::ZERO;
        let mut lookahead_end_byte = 0u32;
        let mut serialized: Vec<u8> = Vec::new();
        let mut external_scanner_state_changed = false;
        self.lexer.reset(start_position);
        loop {
            let current_position = self.lexer.current_position;
            let column_data = self.lexer.column_data;
            if lex_mode.external_lex_state != 0 {
                self.lexer.start();
                let mut found_token = false;
                if let Some(scanner) = self.scanner.as_mut() {
                    scanner.deserialize(&external_state);
                    found_token = scanner.scan(&mut self.lexer, lang.enabled_external_tokens(lex_mode.external_lex_state));
                }
                called_get_column |= self.lexer.did_get_column;
                self.lexer.finish(&mut lookahead_end_byte);
                if found_token {
                    serialized = self.scanner.as_ref().map_or(Vec::new(), |s| s.serialize());
                    external_scanner_state_changed = serialized != external_state;
                    if self.lexer.token_end_position.bytes <= current_position.bytes && !external_scanner_state_changed {
                        let symbol = lang.external_symbol_map[self.lexer.result_symbol as usize];
                        let next_parse_state = lang.next_state(parse_state, symbol);
                        let token_is_extra = next_parse_state == parse_state;
                        if error_mode || !self.stack.has_advanced_since_error(version) || token_is_extra {
                            found_token = false;
                        }
                    }
                }
                if found_token {
                    found_external_token = true;
                    break;
                }
                self.lexer.reset(current_position);
                self.lexer.column_data = column_data;
            }
            self.lexer.start();
            let found_token = lang.lex.run(&mut self.lexer, lex_mode.lex_state);
            self.lexer.finish(&mut lookahead_end_byte);
            if found_token {
                break;
            }
            if !error_mode {
                error_mode = true;
                lex_mode = lang.lex_mode(ERROR_STATE);
                self.lexer.reset(start_position);
                continue;
            }
            if !skipped_error {
                skipped_error = true;
                error_start_position = self.lexer.token_start_position;
                error_end_position = self.lexer.token_start_position;
                first_error_character = self.lexer.lookahead;
            }
            if self.lexer.current_position.bytes == error_end_position.bytes {
                if self.lexer.eof() {
                    self.lexer.result_symbol = SYM_ERROR;
                    break;
                }
                self.lexer.advance(false);
            }
            error_end_position = self.lexer.current_position;
        }

        let result = if skipped_error {
            let padding = error_start_position.sub(start_position);
            let size = error_end_position.sub(error_start_position);
            let lookahead_bytes = lookahead_end_byte.wrapping_sub(error_end_position.bytes);
            Subtree::new_error(first_error_character, padding, size, lookahead_bytes, parse_state, lang)
        } else {
            let mut is_keyword = false;
            let mut symbol = self.lexer.result_symbol;
            let padding = self.lexer.token_start_position.sub(start_position);
            let size = self.lexer.token_end_position.sub(self.lexer.token_start_position);
            let lookahead_bytes = lookahead_end_byte.wrapping_sub(self.lexer.token_end_position.bytes);
            if found_external_token {
                symbol = lang.external_symbol_map[symbol as usize];
            } else if symbol == lang.keyword_capture_token
                && symbol != 0
                && let Some(keyword_lex) = &lang.keyword_lex
            {
                let end_byte = self.lexer.token_end_position.bytes;
                self.lexer.reset(self.lexer.token_start_position);
                self.lexer.start();
                is_keyword = keyword_lex.run(&mut self.lexer, 0);
                if is_keyword
                    && self.lexer.token_end_position.bytes == end_byte
                    && (lang.has_actions(parse_state, self.lexer.result_symbol)
                        || lang.is_reserved_word(parse_state, self.lexer.result_symbol))
                {
                    symbol = self.lexer.result_symbol;
                }
            }
            if !found_external_token {
                let key = LeafKey {
                    symbol,
                    padding,
                    size,
                    lookahead_bytes,
                    parse_state,
                    depends_on_column: called_get_column,
                    is_keyword,
                };
                if let Some(shared) = self.leaves.get(&key) {
                    return Some(shared.clone());
                }
                let leaf =
                    Subtree::new_leaf(symbol, padding, size, lookahead_bytes, parse_state, false, called_get_column, is_keyword, false, lang);
                if self.leaves.len() < MOST_SHARED_LEAVES {
                    self.leaves.insert(key, leaf.clone());
                }
                return Some(leaf);
            }
            let mut leaf = Subtree::new_leaf(
                symbol,
                padding,
                size,
                lookahead_bytes,
                parse_state,
                found_external_token,
                called_get_column,
                is_keyword,
                false,
                lang,
            );
            if found_external_token {
                let data = leaf.make_mut();
                data.external_scanner_state = serialized;
                data.has_external_scanner_state_change = external_scanner_state_changed;
            }
            leaf
        };
        Some(result)
    }

    fn get_cached_token(
        &self,
        state: StateId,
        position: u32,
        last_external_token: &Option<Subtree>,
    ) -> Option<(Subtree, TableEntry<'static>)> {
        let cache = &self.token_cache;
        let token = cache.token.as_ref()?;
        if cache.byte_index == position && external_state_eq(&cache.last_external_token, last_external_token) {
            let entry = self.lang().table_entry(state, token.symbol());
            if self.can_reuse_first_leaf(state, token, &entry) {
                return Some((token.clone(), entry));
            }
        }
        None
    }

    fn set_cached_token(&mut self, byte_index: u32, last_external_token: Option<Subtree>, token: Option<Subtree>) {
        self.token_cache = TokenCache { token, last_external_token, byte_index };
    }

    fn reuse_node(
        &mut self,
        version: StackVersion,
        state: &mut StateId,
        position: u32,
        last_external_token: &Option<Subtree>,
    ) -> Option<(Subtree, TableEntry<'static>)> {
        let lang = self.lang();
        while let Some(result) = self.reusable_node.tree() {
            let byte_offset = self.reusable_node.byte_offset();
            let mut end_byte_offset = byte_offset.wrapping_add(result.total_bytes());
            if result.is_eof() {
                end_byte_offset = u32::MAX;
            }
            if byte_offset > position {
                break;
            }
            if byte_offset < position {
                if end_byte_offset <= position || !self.reusable_node.descend() {
                    self.reusable_node.advance();
                }
                continue;
            }
            if !external_state_eq(&self.reusable_node.last_external_token, last_external_token) {
                self.reusable_node.advance();
                continue;
            }
            if result.has_changes() || result.is_error() || result.missing() || result.is_fragile() {
                if !self.reusable_node.descend() {
                    self.reusable_node.advance();
                    self.breakdown_top_of_stack(version);
                    *state = self.stack.state(version);
                } else if result.extra() {
                    self.breakdown_top_of_stack(version);
                    *state = self.stack.state(version);
                }
                continue;
            }
            let leaf_symbol = result.leaf_symbol();
            if (leaf_symbol as u32) >= lang.token_count && (leaf_symbol as u32) < lang.symbol_count {
                self.reusable_node.advance();
                continue;
            }
            let entry = lang.table_entry(*state, leaf_symbol);
            if !self.can_reuse_first_leaf(*state, &result, &entry) {
                if result.extra() {
                    self.breakdown_top_of_stack(version);
                    *state = self.stack.state(version);
                }
                self.reusable_node.advance_past_leaf();
                break;
            }
            return Some((result, entry));
        }
        None
    }

    fn select_tree(&self, left: Option<&Subtree>, right: Option<&Subtree>) -> bool {
        let Some(left) = left else { return true };
        let Some(right) = right else { return false };
        if right.error_cost() < left.error_cost() {
            return true;
        }
        if left.error_cost() < right.error_cost() {
            return false;
        }
        if right.dynamic_precedence() > left.dynamic_precedence() {
            return true;
        }
        if left.dynamic_precedence() > right.dynamic_precedence() {
            return false;
        }
        if left.error_cost() > 0 {
            return true;
        }
        match Subtree::compare(left, right) {
            std::cmp::Ordering::Less => false,
            std::cmp::Ordering::Greater => true,
            std::cmp::Ordering::Equal => false,
        }
    }

    fn select_children(&self, left: &Subtree, children: &[Subtree]) -> bool {
        let scratch = Subtree::new_node(left.symbol(), children.to_vec(), 0, self.lang());
        self.select_tree(Some(left), Some(&scratch))
    }

    fn shift(&mut self, version: StackVersion, state: StateId, lookahead: Subtree, extra: bool) {
        let is_leaf = lookahead.child_count() == 0;
        let mut subtree_to_push = lookahead;
        if extra != subtree_to_push.extra() && is_leaf {
            subtree_to_push.set_extra(extra);
        }
        let last_external = if subtree_to_push.has_external_tokens() { subtree_to_push.last_external_token() } else { None };
        let has_external = subtree_to_push.has_external_tokens();
        self.stack.push(version, Some(subtree_to_push), !is_leaf, state);
        if has_external {
            self.stack.set_last_external_token(version, last_external);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn reduce(
        &mut self,
        version: StackVersion,
        symbol: Symbol,
        count: u32,
        dynamic_precedence: i32,
        production_id: u16,
        is_fragile: bool,
        end_of_non_terminal_extra: bool,
    ) -> StackVersion {
        let lang = self.lang();
        let initial_version_count = self.stack.version_count();
        let has_competitors = initial_version_count > 1 || self.finished_tree.is_some();
        let mut pop = self.stack.pop_count(version, count);
        let pop_len = pop.len();
        let mut removed_version_count = 0;
        let halted_version_count = self.stack.halted_version_count();
        let mut i = 0;
        while i < pop_len {
            let slice_original_version = pop[i].version;
            let slice_version = slice_original_version - removed_version_count;
            if slice_version > MAX_VERSION_COUNT + MAX_VERSION_COUNT_OVERFLOW + halted_version_count {
                self.stack.remove_version(slice_version);
                removed_version_count += 1;
                while i + 1 < pop_len && pop[i + 1].version == slice_original_version {
                    i += 1;
                }
                i += 1;
                continue;
            }
            let mut children = std::mem::take(&mut pop[i].subtrees);
            let mut trailing_extras = remove_trailing_extras(&mut children);
            let mut parent = Subtree::new_node(symbol, children, production_id, lang);
            while i + 1 < pop_len && pop[i + 1].version == slice_original_version {
                i += 1;
                let mut next_children = std::mem::take(&mut pop[i].subtrees);
                let trailing_extras2 = remove_trailing_extras(&mut next_children);
                if self.select_children(&parent, &next_children) {
                    trailing_extras = trailing_extras2;
                    parent = Subtree::new_node(symbol, next_children, production_id, lang);
                }
            }
            let state = self.stack.state(slice_version);
            let next_state = lang.next_state(state, symbol);
            {
                let data = parent.make_mut();
                if end_of_non_terminal_extra && next_state == state {
                    data.extra = true;
                }
                if is_fragile || pop_len > 1 || has_competitors {
                    data.fragile_left = true;
                    data.fragile_right = true;
                    data.parse_state = TREE_STATE_NONE;
                } else {
                    data.parse_state = state;
                }
                data.dynamic_precedence += dynamic_precedence;
            }
            self.stack.push(slice_version, Some(parent), false, next_state);
            for extra in trailing_extras {
                self.stack.push(slice_version, Some(extra), false, next_state);
            }
            for j in 0..slice_version {
                if j == version {
                    continue;
                }
                if self.stack.merge(j, slice_version) {
                    removed_version_count += 1;
                    break;
                }
            }
            i += 1;
        }
        if self.stack.version_count() > initial_version_count {
            initial_version_count
        } else {
            STACK_VERSION_NONE
        }
    }

    fn accept(&mut self, version: StackVersion, lookahead: Subtree) {
        let lang = self.lang();
        self.stack.push(version, Some(lookahead), false, 1);
        let pop = self.stack.pop_all(version);
        let first_version = pop.first().map(|s| s.version);
        for slice in pop {
            let mut trees = slice.subtrees;
            let mut root = None;
            for j in (0..trees.len()).rev() {
                if !trees[j].extra() {
                    let tree = trees[j].clone();
                    let children = tree.children().to_vec();
                    trees.splice(j..j + 1, children);
                    root = Some(Subtree::new_node(tree.symbol(), trees, tree.data().production_id, lang));
                    break;
                }
            }
            let Some(root) = root else { continue };
            self.accept_count += 1;
            if self.finished_tree.is_some() {
                if self.select_tree(self.finished_tree.as_ref(), Some(&root)) {
                    self.finished_tree = Some(root);
                }
            } else {
                self.finished_tree = Some(root);
            }
        }
        if let Some(v) = first_version {
            self.stack.remove_version(v);
        }
        self.stack.halt(version);
    }

    fn process_candidate_recovery_actions(&mut self, actions: &[ParseAction]) -> bool {
        let mut has_shift_action = false;
        for action in actions {
            match *action {
                ParseAction::Shift { extra, repetition, .. } => {
                    if !extra && !repetition {
                        has_shift_action = true;
                    }
                }
                ParseAction::Recover => has_shift_action = true,
                ParseAction::Reduce { symbol, child_count, dynamic_precedence, production_id }
                    if child_count > 0 => {
                        let new = ReduceAction {
                            symbol,
                            count: child_count as u32,
                            dynamic_precedence: dynamic_precedence as i32,
                            production_id,
                        };
                        if !self.reduce_actions.iter().any(|a| a.symbol == new.symbol && a.count == new.count) {
                            self.reduce_actions.push(new);
                        }
                    }
                _ => {}
            }
        }
        has_shift_action
    }

    fn do_all_potential_reductions(&mut self, starting_version: StackVersion, lookahead_symbol: Symbol) -> bool {
        let lang = self.lang();
        let initial_version_count = self.stack.version_count();
        let mut can_shift_lookahead_symbol = false;
        let mut version = starting_version;
        let mut i = 0usize;
        loop {
            let version_count = self.stack.version_count();
            if version >= version_count {
                break;
            }
            let mut merged = false;
            for j in initial_version_count..version {
                if self.stack.merge(j, version) {
                    merged = true;
                    break;
                }
            }
            if merged {
                i += 1;
                continue;
            }
            let state = self.stack.state(version);
            let mut has_shift_action = false;
            self.reduce_actions.clear();
            if lookahead_symbol != 0 {
                let entry = lang.table_entry(state, lookahead_symbol);
                has_shift_action = self.process_candidate_recovery_actions(entry.actions);
            } else {
                for (symbol, entry, _) in lang.lookaheads(state) {
                    if symbol == SYM_END || symbol as u32 >= lang.token_count {
                        continue;
                    }
                    if self.process_candidate_recovery_actions(entry.actions) {
                        has_shift_action = true;
                    }
                }
                // Sort by symbol, largest first, as the C insertion sort does.
                for j in 1..self.reduce_actions.len() {
                    let key = self.reduce_actions[j];
                    let mut k = j as isize - 1;
                    while k >= 0 && self.reduce_actions[k as usize].symbol < key.symbol {
                        self.reduce_actions[k as usize + 1] = self.reduce_actions[k as usize];
                        k -= 1;
                    }
                    self.reduce_actions[(k + 1) as usize] = key;
                }
            }
            let mut reduction_version = STACK_VERSION_NONE;
            let actions = self.reduce_actions.clone();
            for action in actions {
                reduction_version = self.reduce(
                    version,
                    action.symbol,
                    action.count,
                    action.dynamic_precedence,
                    action.production_id,
                    true,
                    false,
                );
            }
            if has_shift_action {
                can_shift_lookahead_symbol = true;
            } else if reduction_version != STACK_VERSION_NONE && i < MAX_VERSION_COUNT {
                self.stack.renumber_version(reduction_version, version);
                i += 1;
                continue;
            } else if lookahead_symbol != 0 {
                self.stack.remove_version(version);
                i += 1;
                continue;
            }
            if version == starting_version {
                version = version_count;
            } else {
                version += 1;
            }
            i += 1;
        }
        can_shift_lookahead_symbol
    }

    fn recover_to_state(&mut self, version: StackVersion, depth: u32, goal_state: StateId) -> bool {
        let lang = self.lang();
        let pop = self.stack.pop_count(version, depth);
        let mut previous_version = STACK_VERSION_NONE;
        for slice in pop {
            if slice.version == previous_version {
                continue;
            }
            if self.stack.state(slice.version) != goal_state {
                self.stack.halt(slice.version);
                continue;
            }
            let mut subtrees = slice.subtrees;
            let error_trees = self.stack.pop_error(slice.version);
            if let Some(error_tree) = error_trees.first()
                && error_tree.child_count() > 0 {
                    let nested = Subtree::new_node(SYM_ERROR_REPEAT, error_tree.children().to_vec(), 0, lang);
                    subtrees.insert(0, nested);
                }
            drop(error_trees);
            let trailing_extras = remove_trailing_extras(&mut subtrees);
            if !subtrees.is_empty() {
                let error = Subtree::new_error_node(subtrees, true, lang);
                self.stack.push(slice.version, Some(error), false, goal_state);
            }
            for tree in trailing_extras {
                self.stack.push(slice.version, Some(tree), false, goal_state);
            }
            previous_version = slice.version;
        }
        previous_version != STACK_VERSION_NONE
    }

    fn recover(&mut self, version: StackVersion, mut lookahead: Subtree) {
        let lang = self.lang();
        let mut did_recover = false;
        let previous_version_count = self.stack.version_count();
        let position = self.stack.position(version);
        let summary = self.stack.get_summary(version).cloned();
        let node_count_since_error = self.stack.node_count_since_error(version);
        let current_error_cost = self.stack.error_cost(version);

        if let Some(summary) = summary
            && !lookahead.is_error() {
                for entry in summary {
                    if entry.state == ERROR_STATE || entry.position.bytes == position.bytes {
                        continue;
                    }
                    let mut depth = entry.depth;
                    if node_count_since_error > 0 {
                        depth += 1;
                    }
                    let would_merge = (0..previous_version_count).any(|j| {
                        self.stack.state(j) == entry.state && self.stack.position(j).bytes == position.bytes
                    });
                    if would_merge {
                        continue;
                    }
                    let new_cost = current_error_cost
                        .wrapping_add(entry.depth.wrapping_mul(ERROR_COST_PER_SKIPPED_TREE))
                        .wrapping_add(
                            position.bytes.wrapping_sub(entry.position.bytes).wrapping_mul(ERROR_COST_PER_SKIPPED_CHAR),
                        )
                        .wrapping_add(
                            position
                                .extent
                                .row
                                .wrapping_sub(entry.position.extent.row)
                                .wrapping_mul(ERROR_COST_PER_SKIPPED_LINE),
                        );
                    if self.better_version_exists(version, false, new_cost) {
                        break;
                    }
                    if lang.has_actions(entry.state, lookahead.symbol())
                        && self.recover_to_state(version, depth, entry.state)
                    {
                        did_recover = true;
                        break;
                    }
                }
            }

        let mut i = previous_version_count;
        while i < self.stack.version_count() {
            if !self.stack.is_active(i) {
                self.stack.remove_version(i);
            } else {
                i += 1;
            }
        }

        if lookahead.is_eof() {
            let parent = Subtree::new_error_node(Vec::new(), false, lang);
            self.stack.push(version, Some(parent), false, 1);
            self.accept(version, lookahead);
            return;
        }

        if did_recover && self.stack.version_count() > MAX_VERSION_COUNT {
            self.stack.halt(version);
            return;
        }

        if did_recover && lookahead.has_external_scanner_state_change() {
            self.stack.halt(version);
            return;
        }

        let new_cost = current_error_cost
            .wrapping_add(ERROR_COST_PER_SKIPPED_TREE)
            .wrapping_add(lookahead.total_bytes().wrapping_mul(ERROR_COST_PER_SKIPPED_CHAR))
            .wrapping_add(lookahead.total_size().extent.row.wrapping_mul(ERROR_COST_PER_SKIPPED_LINE));
        if self.better_version_exists(version, false, new_cost) {
            self.stack.halt(version);
            return;
        }

        if let Some(ParseAction::Shift { extra: true, .. }) = lang.actions(1, lookahead.symbol()).last() {
            lookahead.set_extra(true);
        }

        let has_external_tokens = lookahead.has_external_tokens();
        let last_external = if has_external_tokens { lookahead.last_external_token() } else { None };
        let mut error_repeat = Subtree::new_node(SYM_ERROR_REPEAT, vec![lookahead], 0, lang);

        if node_count_since_error > 0 {
            let mut pop = self.stack.pop_count(version, 1);
            if pop.len() > 1 {
                pop.truncate(1);
                while self.stack.version_count() > pop[0].version + 1 {
                    self.stack.remove_version(pop[0].version + 1);
                }
            }
            if let Some(mut first) = pop.into_iter().next() {
                self.stack.renumber_version(first.version, version);
                first.subtrees.push(error_repeat);
                error_repeat = Subtree::new_node(SYM_ERROR_REPEAT, first.subtrees, 0, lang);
            }
        }

        self.stack.push(version, Some(error_repeat), false, ERROR_STATE);
        if has_external_tokens {
            self.stack.set_last_external_token(version, last_external);
        }

        let mut has_error = true;
        for i in 0..self.stack.version_count() {
            let status = self.version_status(i);
            if !status.is_in_error {
                has_error = false;
                break;
            }
        }
        self.has_error = has_error;
    }

    fn handle_error(&mut self, version: StackVersion, mut lookahead: Subtree) {
        let lang = self.lang();
        let previous_version_count = self.stack.version_count();
        self.do_all_potential_reductions(version, 0);
        let version_count = self.stack.version_count();
        let position = self.stack.position(version);

        let mut did_insert_missing_token = false;
        let mut v = version;
        while v < version_count {
            if !did_insert_missing_token {
                let state = self.stack.state(v);
                for missing_symbol in 1..lang.token_count as Symbol {
                    let state_after_missing_symbol = lang.next_state(state, missing_symbol);
                    if state_after_missing_symbol == 0 || state_after_missing_symbol == state {
                        continue;
                    }
                    if lang.has_reduce_action(state_after_missing_symbol, lookahead.leaf_symbol()) {
                        self.lexer.reset(position);
                        self.lexer.mark_end();
                        let padding = self.lexer.token_end_position.sub(position);
                        let lookahead_bytes = lookahead.total_bytes() + lookahead.lookahead_bytes();
                        let version_with_missing_tree = self.stack.copy_version(v);
                        let missing_tree =
                            Subtree::new_missing_leaf(missing_symbol, state, padding, lookahead_bytes, lang);
                        self.stack.push(version_with_missing_tree, Some(missing_tree), false, state_after_missing_symbol);
                        if self.do_all_potential_reductions(version_with_missing_tree, lookahead.leaf_symbol()) {
                            did_insert_missing_token = true;
                            break;
                        }
                    }
                }
            }
            self.stack.push(v, None, false, ERROR_STATE);
            v = if v == version { previous_version_count } else { v + 1 };
        }

        for _ in previous_version_count..version_count {
            self.stack.merge(version, previous_version_count);
        }

        self.stack.record_summary(version, MAX_SUMMARY_DEPTH);

        if lookahead.child_count() > 0 {
            self.breakdown_lookahead(&mut lookahead, ERROR_STATE);
        }
        self.recover(version, lookahead);
    }

    fn advance(&mut self, version: StackVersion, allow_node_reuse: bool) -> bool {
        let lang = self.lang();
        let mut state = self.stack.state(version);
        let position = self.stack.position(version).bytes;
        let last_external_token = self.stack.last_external_token(version);

        let mut did_reuse = true;
        let mut lookahead: Option<Subtree> = None;
        let mut table_entry = TableEntry::EMPTY;

        if allow_node_reuse
            && let Some((tree, entry)) = self.reuse_node(version, &mut state, position, &last_external_token) {
                lookahead = Some(tree);
                table_entry = entry;
            }
        if lookahead.is_none() {
            did_reuse = false;
            if let Some((tree, entry)) = self.get_cached_token(state, position, &last_external_token) {
                lookahead = Some(tree);
                table_entry = entry;
            }
        }

        let mut needs_lex = lookahead.is_none();
        loop {
            if needs_lex {
                needs_lex = false;
                lookahead = self.lex(version, state);
                if let Some(token) = &lookahead {
                    self.set_cached_token(position, last_external_token.clone(), Some(token.clone()));
                    table_entry = lang.table_entry(state, token.symbol());
                } else {
                    table_entry = lang.table_entry(state, SYM_END);
                }
            }

            let mut did_reduce = false;
            let mut last_reduction_version = STACK_VERSION_NONE;
            for &action in table_entry.actions {
                match action {
                    ParseAction::Shift { state: shift_state, extra, repetition } => {
                        if repetition {
                            continue;
                        }
                        let mut next_state = if extra { state } else { shift_state };
                        let Some(mut token) = lookahead.take() else { continue };
                        if token.child_count() > 0 {
                            self.breakdown_lookahead(&mut token, state);
                            next_state = lang.next_state(state, token.symbol());
                        }
                        self.shift(version, next_state, token, extra);
                        if did_reuse {
                            self.reusable_node.advance();
                        }
                        return true;
                    }
                    ParseAction::Reduce { symbol, child_count, dynamic_precedence, production_id } => {
                        let is_fragile = table_entry.actions.len() > 1;
                        let end_of_non_terminal_extra = lookahead.is_none();
                        let reduction_version = self.reduce(
                            version,
                            symbol,
                            child_count as u32,
                            dynamic_precedence as i32,
                            production_id,
                            is_fragile,
                            end_of_non_terminal_extra,
                        );
                        did_reduce = true;
                        if reduction_version != STACK_VERSION_NONE {
                            last_reduction_version = reduction_version;
                        }
                    }
                    ParseAction::Accept => {
                        if let Some(token) = lookahead.take() {
                            self.accept(version, token);
                        }
                        return true;
                    }
                    ParseAction::Recover => {
                        let Some(mut token) = lookahead.take() else { continue };
                        if token.child_count() > 0 {
                            self.breakdown_lookahead(&mut token, ERROR_STATE);
                        }
                        self.recover(version, token);
                        if did_reuse {
                            self.reusable_node.advance();
                        }
                        return true;
                    }
                    ParseAction::Header { .. } => {}
                }
            }

            if last_reduction_version != STACK_VERSION_NONE {
                self.stack.renumber_version(last_reduction_version, version);
                state = self.stack.state(version);
                match &lookahead {
                    None => needs_lex = true,
                    Some(token) => table_entry = lang.table_entry(state, token.leaf_symbol()),
                }
                continue;
            }

            if did_reduce {
                self.stack.halt(version);
                return true;
            }

            let Some(mut token) = lookahead.take() else {
                self.stack.halt(version);
                return true;
            };

            let mut first_leaf = token.clone();
            while first_leaf.child_count() > 0 {
                first_leaf = first_leaf.children()[0].clone();
            }
            if first_leaf.is_keyword()
                && first_leaf.symbol() != lang.keyword_capture_token
                && !lang.is_reserved_word(state, first_leaf.symbol())
            {
                table_entry = lang.table_entry(state, lang.keyword_capture_token);
                if !table_entry.actions.is_empty() {
                    if token.child_count() > 0 {
                        self.breakdown_lookahead(&mut token, state);
                    }
                    token.set_symbol(lang.keyword_capture_token, lang);
                    lookahead = Some(token);
                    continue;
                }
            }

            if state == ERROR_STATE {
                self.recover(version, token);
                return true;
            }

            if self.breakdown_top_of_stack(version) {
                state = self.stack.state(version);
                drop(token);
                needs_lex = true;
                continue;
            }

            self.stack.pause(version, token);
            return true;
        }
    }

    fn condense_stack(&mut self) -> u32 {
        let mut min_error_cost = u32::MAX;
        let mut i = 0usize;
        while i < self.stack.version_count() {
            if self.stack.is_halted(i) {
                self.stack.remove_version(i);
                continue;
            }
            let status_i = self.version_status(i);
            if !status_i.is_in_error && status_i.cost < min_error_cost {
                min_error_cost = status_i.cost;
            }
            let mut j = 0usize;
            while j < i {
                let status_j = self.version_status(j);
                match Parser::compare_versions(status_j, status_i) {
                    ErrorComparison::TakeLeft => {
                        self.stack.remove_version(i);
                        i -= 1;
                        j = i;
                    }
                    ErrorComparison::PreferLeft | ErrorComparison::None => {
                        if self.stack.merge(j, i) {
                            i -= 1;
                            j = i;
                        }
                    }
                    ErrorComparison::PreferRight => {
                        if self.stack.merge(j, i) {
                            i -= 1;
                            j = i;
                        } else {
                            self.stack.swap_versions(i, j);
                        }
                    }
                    ErrorComparison::TakeRight => {
                        self.stack.remove_version(j);
                        i -= 1;
                        j = j.wrapping_sub(1);
                    }
                }
                j = j.wrapping_add(1);
            }
            i += 1;
        }

        while self.stack.version_count() > MAX_VERSION_COUNT {
            self.stack.remove_version(MAX_VERSION_COUNT);
        }

        if self.stack.version_count() > 0 {
            let mut has_unpaused_version = false;
            let mut i = 0usize;
            let mut n = self.stack.version_count();
            while i < n {
                if self.stack.is_paused(i) {
                    if !has_unpaused_version && self.accept_count < MAX_VERSION_COUNT as u32 {
                        min_error_cost = self.stack.error_cost(i);
                        if let Some(lookahead) = self.stack.resume(i) {
                            self.handle_error(i, lookahead);
                        }
                        has_unpaused_version = true;
                    } else {
                        self.stack.remove_version(i);
                        i = i.wrapping_sub(1);
                        n -= 1;
                    }
                } else {
                    has_unpaused_version = true;
                }
                i = i.wrapping_add(1);
            }
        }
        min_error_cost
    }

    /// Parses a UTF-8 text. With `old_tree` (already told of the edits with [`Tree::edit`]), the parts of it the
    /// edits didn't touch are reused.
    pub fn parse(&mut self, text: &[u8], old_tree: Option<&Tree>) -> Option<Tree> {
        let lang = self.language?;
        if let Some(old) = old_tree
            && !std::ptr::eq(old.language, lang) {
                return None;
            }
        self.lexer.set_input(text);
        self.scanner = lang.scanner.map(|make| make());
        if let Some(old) = old_tree {
            self.old_tree = Some(old.root.clone());
            self.reusable_node.reset(old.root.clone());
        } else {
            self.reusable_node.clear();
        }

        let mut last_position = 0u32;
        let mut version_count;
        loop {
            let mut version = 0;
            loop {
                version_count = self.stack.version_count();
                if version >= version_count {
                    break;
                }
                let allow_node_reuse = version_count == 1;
                while self.stack.is_active(version) {
                    let position_before_advance = self.stack.position(version).bytes;
                    self.advance(version, allow_node_reuse);
                    let position = self.stack.position(version).bytes;
                    if position > last_position
                        || (version > 0 && position == last_position && position > position_before_advance)
                    {
                        last_position = position;
                        break;
                    }
                }
                version += 1;
            }

            let min_error_cost = self.condense_stack();
            if let Some(finished) = &self.finished_tree
                && finished.error_cost() < min_error_cost {
                    self.stack.clear();
                    break;
                }
            if version_count == 0 {
                break;
            }
        }

        let result = self.finished_tree.take().map(|mut root| {
            subtree::balance(&mut root, lang);
            Tree { root, language: lang }
        });
        self.reset();
        result
    }
}
