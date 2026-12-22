//! The parse stack: a graph of states and subtrees with several heads ("versions"), so ambiguous input can be
//! parsed several ways at once and the ways merged again when they meet. Follows the C runtime's `stack.c`; the
//! nodes live in an arena and refer to each other by index, with the same reference counts the C version keeps.

use super::subtree::Subtree;
use super::{Length, StateId, ERROR_COST_PER_RECOVERY, ERROR_STATE, SYM_ERROR_REPEAT};

const MAX_LINK_COUNT: usize = 8;
const MAX_ITERATOR_COUNT: usize = 64;

pub type StackVersion = usize;
pub const STACK_VERSION_NONE: StackVersion = usize::MAX;

type NodeId = u32;

#[derive(Clone)]
struct StackLink {
    node: NodeId,
    subtree: Option<Subtree>,
    is_pending: bool,
}

struct StackNode {
    state: StateId,
    position: Length,
    links: Vec<StackLink>,
    ref_count: u32,
    error_cost: u32,
    node_count: u32,
    dynamic_precedence: i32,
}

#[derive(Clone)]
struct StackIterator {
    node: NodeId,
    subtrees: Vec<Subtree>,
    subtree_count: u32,
    is_pending: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Active,
    Paused,
    Halted,
}

#[derive(Clone, Copy, Debug)]
pub struct StackSummaryEntry {
    pub position: Length,
    pub depth: u32,
    pub state: StateId,
}

struct StackHead {
    node: NodeId,
    summary: Option<Vec<StackSummaryEntry>>,
    node_count_at_last_error: u32,
    last_external_token: Option<Subtree>,
    lookahead_when_paused: Option<Subtree>,
    status: Status,
}

pub struct StackSlice {
    pub subtrees: Vec<Subtree>,
    pub version: StackVersion,
}

const ACTION_NONE: u32 = 0;
const ACTION_STOP: u32 = 1;
const ACTION_POP: u32 = 2;

pub struct Stack {
    heads: Vec<StackHead>,
    nodes: Vec<StackNode>,
    free: Vec<NodeId>,
    base_node: NodeId,
}

fn subtree_node_count(subtree: &Subtree) -> u32 {
    let mut count = subtree.visible_descendant_count();
    if subtree.visible() {
        count += 1;
    }
    if subtree.symbol() == SYM_ERROR_REPEAT {
        count += 1;
    }
    count
}

fn subtree_is_equivalent(left: &Option<Subtree>, right: &Option<Subtree>) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(l), Some(r)) => {
            if l.ptr_eq(r) {
                return true;
            }
            if l.symbol() != r.symbol() {
                return false;
            }
            if l.error_cost() > 0 && r.error_cost() > 0 {
                return true;
            }
            l.padding().bytes == r.padding().bytes
                && l.size().bytes == r.size().bytes
                && l.child_count() == r.child_count()
                && l.extra() == r.extra()
                && l.external_scanner_state() == r.external_scanner_state()
        }
        _ => false,
    }
}

/// Whether two optional external tokens leave the scanner in the same state.
pub fn external_state_eq(a: &Option<Subtree>, b: &Option<Subtree>) -> bool {
    let sa = a.as_ref().map_or(&[][..], |s| s.external_scanner_state());
    let sb = b.as_ref().map_or(&[][..], |s| s.external_scanner_state());
    sa == sb
}

impl Stack {
    pub fn new() -> Stack {
        let mut stack = Stack { heads: Vec::new(), nodes: Vec::new(), free: Vec::new(), base_node: 0 };
        stack.base_node = stack.node_new(None, None, false, 1);
        stack.clear();
        stack
    }

    fn alloc(&mut self, node: StackNode) -> NodeId {
        if let Some(id) = self.free.pop() {
            self.nodes[id as usize] = node;
            id
        } else {
            self.nodes.push(node);
            (self.nodes.len() - 1) as NodeId
        }
    }

    fn node(&self, id: NodeId) -> &StackNode {
        &self.nodes[id as usize]
    }

    fn node_mut(&mut self, id: NodeId) -> &mut StackNode {
        &mut self.nodes[id as usize]
    }

    fn retain(&mut self, id: NodeId) {
        self.node_mut(id).ref_count += 1;
    }

    fn release(&mut self, mut id: NodeId) {
        loop {
            let node = self.node_mut(id);
            node.ref_count -= 1;
            if node.ref_count > 0 {
                return;
            }
            let links = std::mem::take(&mut node.links);
            let mut first_predecessor = None;
            if !links.is_empty() {
                for link in links[1..].iter().rev() {
                    self.release(link.node);
                }
                first_predecessor = Some(links[0].node);
            }
            drop(links);
            self.free.push(id);
            match first_predecessor {
                Some(p) => id = p,
                None => return,
            }
        }
    }

    fn node_new(&mut self, previous: Option<NodeId>, subtree: Option<Subtree>, is_pending: bool, state: StateId) -> NodeId {
        let mut node = StackNode {
            state,
            position: Length::ZERO,
            links: Vec::new(),
            ref_count: 1,
            error_cost: 0,
            node_count: 0,
            dynamic_precedence: 0,
        };
        if let Some(p) = previous {
            let prev = self.node(p);
            node.position = prev.position;
            node.error_cost = prev.error_cost;
            node.dynamic_precedence = prev.dynamic_precedence;
            node.node_count = prev.node_count;
            if let Some(st) = &subtree {
                node.error_cost += st.error_cost();
                node.position = node.position.add(st.total_size());
                node.node_count += subtree_node_count(st);
                node.dynamic_precedence += st.dynamic_precedence();
            }
            node.links.push(StackLink { node: p, subtree, is_pending });
        }
        self.alloc(node)
    }

    fn node_last_external_token(&self, mut id: NodeId) -> Option<Subtree> {
        loop {
            let node = self.node(id);
            let link = node.links.first()?;
            if let Some(st) = &link.subtree
                && st.has_external_tokens() {
                    return st.last_external_token();
                }
            id = link.node;
        }
    }

    fn add_link(&mut self, id: NodeId, link: StackLink) {
        if link.node == id {
            return;
        }
        for i in 0..self.node(id).links.len() {
            let existing = self.node(id).links[i].clone();
            if !subtree_is_equivalent(&existing.subtree, &link.subtree) {
                continue;
            }
            if existing.node == link.node {
                let new_prec = link.subtree.as_ref().map_or(0, |s| s.dynamic_precedence());
                let old_prec = existing.subtree.as_ref().map_or(0, |s| s.dynamic_precedence());
                if new_prec > old_prec {
                    let dynamic_precedence = self.node(link.node).dynamic_precedence + new_prec;
                    let node = self.node_mut(id);
                    node.links[i].subtree = link.subtree.clone();
                    node.dynamic_precedence = dynamic_precedence;
                }
                return;
            }
            let (en, ln) = (self.node(existing.node), self.node(link.node));
            if en.state == ln.state
                && en.position.bytes == ln.position.bytes
                && en.error_cost == ln.error_cost
                && ((!existing.subtree.as_ref().is_some_and(|s| s.has_external_tokens())
                    && !link.subtree.as_ref().is_some_and(|s| s.has_external_tokens()))
                    || external_state_eq(
                        &self.node_last_external_token(existing.node),
                        &self.node_last_external_token(link.node),
                    ))
            {
                let links = self.node(link.node).links.clone();
                for l in links {
                    self.add_link(existing.node, l);
                }
                let mut dynamic_precedence = self.node(link.node).dynamic_precedence;
                if let Some(st) = &link.subtree {
                    dynamic_precedence += st.dynamic_precedence();
                }
                let node = self.node_mut(id);
                if dynamic_precedence > node.dynamic_precedence {
                    node.dynamic_precedence = dynamic_precedence;
                }
                return;
            }
        }
        if self.node(id).links.len() == MAX_LINK_COUNT {
            return;
        }
        self.retain(link.node);
        let mut node_count = self.node(link.node).node_count;
        let mut dynamic_precedence = self.node(link.node).dynamic_precedence;
        if let Some(st) = &link.subtree {
            node_count += subtree_node_count(st);
            dynamic_precedence += st.dynamic_precedence();
        }
        let node = self.node_mut(id);
        node.links.push(link);
        if node_count > node.node_count {
            node.node_count = node_count;
        }
        if dynamic_precedence > node.dynamic_precedence {
            node.dynamic_precedence = dynamic_precedence;
        }
    }

    fn delete_head(&mut self, head: StackHead) {
        self.release(head.node);
    }

    fn add_version(&mut self, original_version: StackVersion, node: NodeId) -> StackVersion {
        let original = &self.heads[original_version];
        let head = StackHead {
            node,
            summary: None,
            node_count_at_last_error: original.node_count_at_last_error,
            last_external_token: original.last_external_token.clone(),
            lookahead_when_paused: None,
            status: Status::Active,
        };
        self.heads.push(head);
        self.retain(node);
        self.heads.len() - 1
    }

    fn add_slice(&mut self, slices: &mut Vec<StackSlice>, original_version: StackVersion, node: NodeId, subtrees: Vec<Subtree>) {
        for i in (0..slices.len()).rev() {
            let version = slices[i].version;
            if self.heads[version].node == node {
                slices.insert(i + 1, StackSlice { subtrees, version });
                return;
            }
        }
        let version = self.add_version(original_version, node);
        slices.push(StackSlice { subtrees, version });
    }

    fn iterate(
        &mut self,
        version: StackVersion,
        mut callback: impl FnMut(&StackNode, &StackIterator) -> u32,
        goal_subtree_count: i32,
    ) -> Vec<StackSlice> {
        let mut slices = Vec::new();
        let include_subtrees = goal_subtree_count >= 0;
        let mut iterators = vec![StackIterator {
            node: self.heads[version].node,
            subtrees: Vec::new(),
            subtree_count: 0,
            is_pending: true,
        }];
        while !iterators.is_empty() {
            let mut i = 0;
            let mut size = iterators.len();
            while i < size {
                let node_id = iterators[i].node;
                let action = callback(self.node(node_id), &iterators[i]);
                let should_pop = action & ACTION_POP != 0;
                let should_stop = action & ACTION_STOP != 0 || self.node(node_id).links.is_empty();
                if should_pop {
                    let mut subtrees = if should_stop {
                        std::mem::take(&mut iterators[i].subtrees)
                    } else {
                        iterators[i].subtrees.clone()
                    };
                    subtrees.reverse();
                    self.add_slice(&mut slices, version, node_id, subtrees);
                }
                if should_stop {
                    iterators.remove(i);
                    size -= 1;
                    continue;
                }
                let links = self.node(node_id).links.clone();
                let link_count = links.len();
                for j in 1..=link_count {
                    let (link, next_index) = if j == link_count {
                        (&links[0], i)
                    } else {
                        if iterators.len() >= MAX_ITERATOR_COUNT {
                            continue;
                        }
                        let copy = iterators[i].clone();
                        iterators.push(copy);
                        (&links[j], iterators.len() - 1)
                    };
                    let it = &mut iterators[next_index];
                    it.node = link.node;
                    if let Some(st) = &link.subtree {
                        if include_subtrees {
                            it.subtrees.push(st.clone());
                        }
                        if !st.extra() {
                            it.subtree_count += 1;
                            if !link.is_pending {
                                it.is_pending = false;
                            }
                        }
                    } else {
                        it.subtree_count += 1;
                        it.is_pending = false;
                    }
                }
                i += 1;
            }
        }
        slices
    }

    pub fn version_count(&self) -> usize {
        self.heads.len()
    }

    pub fn halted_version_count(&self) -> usize {
        self.heads.iter().filter(|h| h.status == Status::Halted).count()
    }

    pub fn state(&self, version: StackVersion) -> StateId {
        self.node(self.heads[version].node).state
    }

    pub fn position(&self, version: StackVersion) -> Length {
        self.node(self.heads[version].node).position
    }

    pub fn last_external_token(&self, version: StackVersion) -> Option<Subtree> {
        self.heads[version].last_external_token.clone()
    }

    pub fn set_last_external_token(&mut self, version: StackVersion, token: Option<Subtree>) {
        self.heads[version].last_external_token = token;
    }

    pub fn error_cost(&self, version: StackVersion) -> u32 {
        let head = &self.heads[version];
        let node = self.node(head.node);
        let mut result = node.error_cost;
        if head.status == Status::Paused
            || (node.state == ERROR_STATE && node.links.first().is_none_or(|l| l.subtree.is_none()))
        {
            result += ERROR_COST_PER_RECOVERY;
        }
        result
    }

    pub fn node_count_since_error(&mut self, version: StackVersion) -> u32 {
        let node_count = self.node(self.heads[version].node).node_count;
        let head = &mut self.heads[version];
        if node_count < head.node_count_at_last_error {
            head.node_count_at_last_error = node_count;
        }
        node_count - head.node_count_at_last_error
    }

    pub fn push(&mut self, version: StackVersion, subtree: Option<Subtree>, pending: bool, state: StateId) {
        let is_none = subtree.is_none();
        let new_node = self.node_new(Some(self.heads[version].node), subtree, pending, state);
        if is_none {
            self.heads[version].node_count_at_last_error = self.node(new_node).node_count;
        }
        self.heads[version].node = new_node;
    }

    pub fn pop_count(&mut self, version: StackVersion, count: u32) -> Vec<StackSlice> {
        self.iterate(
            version,
            |_, it| if it.subtree_count == count { ACTION_POP | ACTION_STOP } else { ACTION_NONE },
            count as i32,
        )
    }

    pub fn pop_pending(&mut self, version: StackVersion) -> Vec<StackSlice> {
        let mut pop = self.iterate(
            version,
            |_, it| {
                if it.subtree_count >= 1 {
                    if it.is_pending {
                        ACTION_POP | ACTION_STOP
                    } else {
                        ACTION_STOP
                    }
                } else {
                    ACTION_NONE
                }
            },
            0,
        );
        if !pop.is_empty() {
            self.renumber_version(pop[0].version, version);
            pop[0].version = version;
        }
        pop
    }

    pub fn pop_error(&mut self, version: StackVersion) -> Vec<Subtree> {
        let node = self.heads[version].node;
        let has_error_link =
            self.node(node).links.iter().any(|l| l.subtree.as_ref().is_some_and(|s| s.is_error()));
        if has_error_link {
            let mut found_error = false;
            let mut pop = self.iterate(
                version,
                |_, it| {
                    if !it.subtrees.is_empty() {
                        if !found_error && it.subtrees[0].is_error() {
                            found_error = true;
                            ACTION_POP | ACTION_STOP
                        } else {
                            ACTION_STOP
                        }
                    } else {
                        ACTION_NONE
                    }
                },
                1,
            );
            if !pop.is_empty() {
                let slice = pop.swap_remove(0);
                self.renumber_version(slice.version, version);
                return slice.subtrees;
            }
        }
        Vec::new()
    }

    pub fn pop_all(&mut self, version: StackVersion) -> Vec<StackSlice> {
        self.iterate(version, |node, _| if node.links.is_empty() { ACTION_POP } else { ACTION_NONE }, 0)
    }

    pub fn record_summary(&mut self, version: StackVersion, max_depth: u32) {
        let mut summary: Vec<StackSummaryEntry> = Vec::new();
        self.iterate(
            version,
            |node, it| {
                let state = node.state;
                let depth = it.subtree_count;
                if depth > max_depth {
                    return ACTION_STOP;
                }
                for entry in summary.iter().rev() {
                    if entry.depth < depth {
                        break;
                    }
                    if entry.depth == depth && entry.state == state {
                        return ACTION_NONE;
                    }
                }
                summary.push(StackSummaryEntry { position: node.position, depth, state });
                ACTION_NONE
            },
            -1,
        );
        self.heads[version].summary = Some(summary);
    }

    pub fn get_summary(&self, version: StackVersion) -> Option<&Vec<StackSummaryEntry>> {
        self.heads[version].summary.as_ref()
    }

    pub fn dynamic_precedence(&self, version: StackVersion) -> i32 {
        self.node(self.heads[version].node).dynamic_precedence
    }

    pub fn has_advanced_since_error(&self, version: StackVersion) -> bool {
        let head = &self.heads[version];
        let mut node = self.node(head.node);
        if node.error_cost == 0 {
            return true;
        }
        loop {
            if let Some(link) = node.links.first()
                && let Some(subtree) = &link.subtree {
                    if subtree.total_bytes() > 0 {
                        return true;
                    } else if node.node_count > head.node_count_at_last_error && subtree.error_cost() == 0 {
                        node = self.node(link.node);
                        continue;
                    }
                }
            break;
        }
        false
    }

    pub fn remove_version(&mut self, version: StackVersion) {
        let head = self.heads.remove(version);
        self.delete_head(head);
    }

    pub fn renumber_version(&mut self, v1: StackVersion, v2: StackVersion) {
        if v1 == v2 {
            return;
        }
        let mut source = self.heads.remove(v1);
        if self.heads[v2].summary.is_some() && source.summary.is_none() {
            source.summary = self.heads[v2].summary.take();
        }
        let old = std::mem::replace(&mut self.heads[v2], source);
        self.delete_head(old);
    }

    pub fn swap_versions(&mut self, v1: StackVersion, v2: StackVersion) {
        self.heads.swap(v1, v2);
    }

    pub fn copy_version(&mut self, version: StackVersion) -> StackVersion {
        let head = &self.heads[version];
        let copy = StackHead {
            node: head.node,
            summary: None,
            node_count_at_last_error: head.node_count_at_last_error,
            last_external_token: head.last_external_token.clone(),
            lookahead_when_paused: head.lookahead_when_paused.clone(),
            status: head.status,
        };
        self.retain(copy.node);
        self.heads.push(copy);
        self.heads.len() - 1
    }

    pub fn merge(&mut self, version1: StackVersion, version2: StackVersion) -> bool {
        if !self.can_merge(version1, version2) {
            return false;
        }
        let node1 = self.heads[version1].node;
        let links = self.node(self.heads[version2].node).links.clone();
        for link in links {
            self.add_link(node1, link);
        }
        if self.node(node1).state == ERROR_STATE {
            self.heads[version1].node_count_at_last_error = self.node(node1).node_count;
        }
        self.remove_version(version2);
        true
    }

    pub fn can_merge(&self, version1: StackVersion, version2: StackVersion) -> bool {
        let head1 = &self.heads[version1];
        let head2 = &self.heads[version2];
        let (n1, n2) = (self.node(head1.node), self.node(head2.node));
        head1.status == Status::Active
            && head2.status == Status::Active
            && n1.state == n2.state
            && n1.position.bytes == n2.position.bytes
            && n1.error_cost == n2.error_cost
            && external_state_eq(&head1.last_external_token, &head2.last_external_token)
    }

    pub fn halt(&mut self, version: StackVersion) {
        self.heads[version].status = Status::Halted;
    }

    pub fn pause(&mut self, version: StackVersion, lookahead: Subtree) {
        let node_count = self.node(self.heads[version].node).node_count;
        let head = &mut self.heads[version];
        head.status = Status::Paused;
        head.lookahead_when_paused = Some(lookahead);
        head.node_count_at_last_error = node_count;
    }

    pub fn is_active(&self, version: StackVersion) -> bool {
        self.heads[version].status == Status::Active
    }

    pub fn is_halted(&self, version: StackVersion) -> bool {
        self.heads[version].status == Status::Halted
    }

    pub fn is_paused(&self, version: StackVersion) -> bool {
        self.heads[version].status == Status::Paused
    }

    pub fn resume(&mut self, version: StackVersion) -> Option<Subtree> {
        let head = &mut self.heads[version];
        head.status = Status::Active;
        head.lookahead_when_paused.take()
    }

    pub fn clear(&mut self) {
        self.retain(self.base_node);
        let heads = std::mem::take(&mut self.heads);
        for head in heads {
            self.delete_head(head);
        }
        self.heads.push(StackHead {
            node: self.base_node,
            summary: None,
            node_count_at_last_error: 0,
            last_external_token: None,
            lookahead_when_paused: None,
            status: Status::Active,
        });
    }
}
