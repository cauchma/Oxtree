//! Lane assignment for the commit graph.
//!
//! Input: commits in topological order (children before parents), each with
//! the indices of its parents. Output: one [`Row`] per commit describing what
//! to draw in that row: the node, vertical segments passing through, and
//! edges leaving the node towards the bottom of the row.
//!
//! Rules:
//! - a branch keeps its lane (and colour) as long as it lives;
//! - a parent already expected by a lane is joined (curve into that lane);
//! - freed lanes are reused, leftmost first;
//! - lane 0 (colour 0) is reserved for the first-parent chain of HEAD.

use std::collections::HashSet;

/// Number of lane colours (see `theme::p().lanes`).
pub const COLORS: usize = 5;

/// A vertical segment or an edge, with the commits it links.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Segment {
    pub lane: usize,
    pub color: usize,
    /// Child commit that created the expectation.
    pub from: usize,
    /// Parent commit the segment leads to.
    pub to: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Row {
    pub lane: usize,
    pub color: usize,
    pub is_merge: bool,
    /// Segment arriving from the top into the node, on the node lane.
    pub top: Option<Segment>,
    /// Other lanes expecting this commit: curve from their top into the node.
    pub converging: Vec<Segment>,
    /// Lanes crossing the row from top to bottom.
    pub passing: Vec<Segment>,
    /// Edges from the node to the bottom of the row (straight when `lane == self.lane`).
    pub outgoing: Vec<Segment>,
}

#[derive(Debug, Clone)]
pub struct Graph {
    pub rows: Vec<Row>,
    /// Highest lane index used + 1.
    pub width: usize,
    /// Lane free of any commit or line above HEAD, for the "Uncommitted
    /// changes" row: 0, or 1 when commits ahead of HEAD hold lane 0.
    pub wip_lane: usize,
}

#[derive(Clone, Copy)]
struct Expect {
    target: usize,
    color: usize,
    from: usize,
}

/// The commits that continue HEAD's line: from the most recent tip whose
/// first parents lead to HEAD, down to HEAD (left out).
fn ahead_of_head(parents: &[Vec<usize>], head: usize) -> HashSet<usize> {
    let first_parent = |c: usize| parents[c].first().copied();
    let mut leads = vec![false; head];
    for c in (0..head).rev() {
        leads[c] = first_parent(c).is_some_and(|p| p == head || (p < head && leads[p]));
    }
    let tip = leads.iter().position(|&l| l);
    std::iter::successors(tip, |&c| first_parent(c))
        .take_while(|&c| c != head)
        .collect()
}

/// Computes the graph. `head_chain` is the set of commits on HEAD's
/// first-parent chain (may be empty). It holds lane 0, and so do the commits
/// that continue it above HEAD, in their own colour: nothing diverges there.
pub fn layout(parents: &[Vec<usize>], head_chain: &HashSet<usize>) -> Graph {
    let mut lanes: Vec<Option<Expect>> = Vec::new();
    let mut rows = Vec::with_capacity(parents.len());
    let mut width = 0;
    let mut next_color = 0usize;
    let reserve_zero = !head_chain.is_empty();
    let mut line_started = false;
    // Parents come after their children: HEAD is the first of its chain.
    let head = head_chain.iter().min().copied();
    let ahead = head.map_or_else(HashSet::new, |h| ahead_of_head(parents, h));
    let wip_lane = usize::from(!ahead.is_empty());
    // First lane of the other branches.
    let first_lane = |idx: usize| {
        if head.is_some_and(|h| idx < h) {
            1 + wip_lane
        } else {
            usize::from(reserve_zero)
        }
    };

    let mut new_color = || {
        let c = 1 + next_color % (COLORS - 1);
        next_color += 1;
        c
    };

    fn free_lane(lanes: &mut Vec<Option<Expect>>, start: usize) -> usize {
        while lanes.len() <= start {
            lanes.push(None);
        }
        match lanes.iter().skip(start).position(Option::is_none) {
            Some(p) => p + start,
            None => {
                lanes.push(None);
                lanes.len() - 1
            }
        }
    }

    for (idx, ps) in parents.iter().enumerate() {
        let on_head = head_chain.contains(&idx);
        let on_line = on_head || ahead.contains(&idx);
        let expecting: Vec<usize> = lanes
            .iter()
            .enumerate()
            .filter(|(_, e)| e.is_some_and(|e| e.target == idx))
            .map(|(i, _)| i)
            .collect();

        let mut row = Row {
            is_merge: ps.len() > 1,
            ..Row::default()
        };
        if lanes.is_empty() {
            lanes.push(None);
        }
        let lane0_free = lanes[0].is_none();
        if on_line {
            line_started = true;
        }
        let node_lane = if on_line && (expecting.contains(&0) || lane0_free) {
            0
        } else if let Some(&first) = expecting.first() {
            first
        } else {
            free_lane(&mut lanes, first_lane(idx))
        };
        let node_color = match lanes[node_lane] {
            _ if on_head => 0,
            Some(e) if e.target == idx => e.color,
            _ => new_color(),
        };
        if let Some(e) = lanes[node_lane].filter(|e| e.target == idx) {
            row.top = Some(Segment {
                lane: node_lane,
                color: e.color,
                from: e.from,
                to: idx,
            });
        }
        for &l in &expecting {
            if l != node_lane
                && let Some(e) = lanes[l]
            {
                row.converging.push(Segment {
                    lane: l,
                    color: e.color,
                    from: e.from,
                    to: idx,
                });
                lanes[l] = None;
            }
        }
        lanes[node_lane] = None;
        row.lane = node_lane;
        row.color = node_color;

        // Lanes that cross this row untouched.
        for (l, e) in lanes.iter().enumerate() {
            if let Some(e) = e {
                row.passing.push(Segment {
                    lane: l,
                    color: e.color,
                    from: e.from,
                    to: e.target,
                });
            }
        }

        for (k, &p) in ps.iter().enumerate() {
            let parent_on_head = head_chain.contains(&p);
            let parent_on_line = parent_on_head || ahead.contains(&p);
            let existing = lanes.iter().position(|e| e.is_some_and(|e| e.target == p));
            let lane0_free = lanes.first().is_some_and(Option::is_none);
            let seg = match existing {
                // HEAD's line stays on lane 0 whenever lane 0 is free.
                _ if line_started
                    && parent_on_line
                    && lane0_free
                    && (existing.is_none() || on_line) =>
                {
                    let line_color = if on_line { node_color } else { 0 };
                    lanes[0] = Some(Expect {
                        target: p,
                        color: line_color,
                        from: idx,
                    });
                    // Joining main from a branch: coloured like the branch.
                    let color = if node_lane != 0 && k == 0 {
                        node_color
                    } else {
                        line_color
                    };
                    Segment {
                        lane: 0,
                        color,
                        from: idx,
                        to: p,
                    }
                }
                Some(l) => {
                    let color = if k == 0 {
                        node_color
                    } else {
                        lanes[l].map_or(node_color, |e| e.color)
                    };
                    Segment {
                        lane: l,
                        color,
                        from: idx,
                        to: p,
                    }
                }
                None if k == 0 && !(reserve_zero && node_lane == 0 && !on_line) => {
                    lanes[node_lane] = Some(Expect {
                        target: p,
                        color: node_color,
                        from: idx,
                    });
                    Segment {
                        lane: node_lane,
                        color: node_color,
                        from: idx,
                        to: p,
                    }
                }
                None => {
                    let lane = free_lane(&mut lanes, first_lane(idx));
                    let color = if parent_on_head { 0 } else { new_color() };
                    lanes[lane] = Some(Expect {
                        target: p,
                        color,
                        from: idx,
                    });
                    Segment {
                        lane,
                        color,
                        from: idx,
                        to: p,
                    }
                }
            };
            row.outgoing.push(seg);
        }

        // Trim trailing free lanes so the graph stays narrow.
        while lanes.last().is_some_and(Option::is_none) {
            lanes.pop();
        }
        let used = row
            .passing
            .iter()
            .chain(&row.outgoing)
            .chain(&row.converging)
            .map(|s| s.lane)
            .chain([node_lane])
            .max()
            .unwrap_or(0);
        width = width.max(used + 1);
        rows.push(row);
    }
    Graph {
        rows,
        width: width.max(wip_lane + 1),
        wip_lane,
    }
}

/// Layout of the commits of `keep` only (sorted indices). Parents left out
/// are dropped, so `keep` should be closed under parents (a set of
/// ancestors). Rows are indexed like `parents`, with the same commit indices
/// in the segments; the rows of commits left out are empty.
pub fn subgraph(parents: &[Vec<usize>], keep: &[usize], head_chain: &HashSet<usize>) -> Graph {
    let mut new_index = vec![None; parents.len()];
    for (n, &old) in keep.iter().enumerate() {
        if let Some(slot) = new_index.get_mut(old) {
            *slot = Some(n);
        }
    }
    let sub = |c: usize| new_index.get(c).copied().flatten();
    let sub_parents: Vec<Vec<usize>> = keep
        .iter()
        .map(|&old| parents[old].iter().filter_map(|&p| sub(p)).collect())
        .collect();
    let sub_head: HashSet<usize> = head_chain.iter().filter_map(|&c| sub(c)).collect();
    let g = layout(&sub_parents, &sub_head);

    let back = |s: Segment| Segment {
        from: keep[s.from],
        to: keep[s.to],
        ..s
    };
    let mut rows = vec![Row::default(); parents.len()];
    for (n, row) in g.rows.into_iter().enumerate() {
        rows[keep[n]] = Row {
            top: row.top.map(back),
            converging: row.converging.into_iter().map(back).collect(),
            passing: row.passing.into_iter().map(back).collect(),
            outgoing: row.outgoing.into_iter().map(back).collect(),
            ..row
        };
    }
    Graph {
        rows,
        width: g.width,
        wip_lane: g.wip_lane,
    }
}

/// First-parent chain starting at `start`.
pub fn first_parent_chain(parents: &[Vec<usize>], start: Option<usize>) -> HashSet<usize> {
    let mut set = HashSet::new();
    let mut cur = start;
    while let Some(c) = cur {
        if !set.insert(c) {
            break;
        }
        cur = parents.get(c).and_then(|p| p.first().copied());
    }
    set
}

/// All ancestors of `start` (inclusive).
pub fn ancestors(parents: &[Vec<usize>], start: usize) -> HashSet<usize> {
    let mut set = HashSet::new();
    let mut stack = vec![start];
    while let Some(c) = stack.pop() {
        if c < parents.len() && set.insert(c) {
            stack.extend(parents[c].iter().copied());
        }
    }
    set
}

/// All descendants of `start` (inclusive), given the children lists.
pub fn descendants(children: &[Vec<usize>], start: usize) -> HashSet<usize> {
    ancestors(children, start)
}

/// Commits highlighted when a branch is selected: its first-parent chain from
/// the tip, stopping at the first commit of HEAD's first-parent chain (the
/// fork point), unless the branch is HEAD's. Returns (chain, fork point).
pub fn branch_chain(
    parents: &[Vec<usize>],
    tip: usize,
    mainline: &HashSet<usize>,
    is_head_branch: bool,
) -> (HashSet<usize>, Option<usize>) {
    let mut chain = HashSet::new();
    let mut cur = Some(tip);
    while let Some(c) = cur {
        if !is_head_branch && mainline.contains(&c) {
            return (chain, Some(c));
        }
        if !chain.insert(c) {
            break;
        }
        cur = parents.get(c).and_then(|p| p.first().copied());
    }
    (chain, None)
}

/// Number of commits reachable from `tip` and from none of `others` (the
/// tips of every other ref, and HEAD): the commits deleting the ref at
/// `tip` would drop from the graph.
pub fn unique_commits(parents: &[Vec<usize>], tip: usize, others: &[usize]) -> usize {
    let mut kept = vec![false; parents.len()];
    let mut stack: Vec<usize> = others
        .iter()
        .copied()
        .filter(|&c| c < parents.len())
        .collect();
    while let Some(c) = stack.pop() {
        if !kept[c] {
            kept[c] = true;
            stack.extend(parents[c].iter().copied().filter(|&p| p < parents.len()));
        }
    }
    let mut seen = vec![false; parents.len()];
    let mut count = 0;
    let mut stack = vec![tip];
    while let Some(c) = stack.pop() {
        if c >= parents.len() || kept[c] || seen[c] {
            continue;
        }
        seen[c] = true;
        count += 1;
        stack.extend(parents[c].iter().copied());
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(parents: &[Vec<usize>]) -> HashSet<usize> {
        first_parent_chain(parents, if parents.is_empty() { None } else { Some(0) })
    }

    #[test]
    fn subgraph_drops_unrelated_branches() {
        // 0: feature tip (not merged) -> 3 ; 1: HEAD, merge of 2 into 3 ;
        // 2: merged branch -> 3 ; 3: root.
        let parents = vec![vec![3], vec![3, 2], vec![3], vec![]];
        let head = first_parent_chain(&parents, Some(1));
        let full = layout(&parents, &head);
        assert_eq!(full.width, 3);

        let mut keep: Vec<usize> = ancestors(&parents, 1).into_iter().collect();
        keep.sort_unstable();
        assert_eq!(keep, vec![1, 2, 3]);
        let sub = subgraph(&parents, &keep, &head);
        // The unmerged feature lane is gone; the merged branch stays.
        assert_eq!(sub.width, 2);
        assert_eq!(sub.rows.len(), parents.len());
        assert_eq!(sub.rows[0], Row::default());
        assert_eq!(sub.rows[1].lane, 0);
        // Segments keep the original commit indices.
        let mut targets: Vec<usize> = sub.rows[1].outgoing.iter().map(|s| s.to).collect();
        targets.sort_unstable();
        assert_eq!(targets, vec![2, 3]);
        assert!(sub.rows[1].outgoing.iter().all(|s| s.from == 1));
    }

    /// Every edge must lead to a lane that is expected (or occupied by the parent's node).
    fn check_consistency(parents: &[Vec<usize>], g: &Graph) {
        assert_eq!(g.rows.len(), parents.len());
        for (i, row) in g.rows.iter().enumerate() {
            assert_eq!(row.outgoing.len(), parents[i].len(), "row {i}");
            for seg in &row.outgoing {
                let p = seg.to;
                // Follow the lane down until the parent row.
                for (j, r) in g.rows.iter().enumerate().take(p).skip(i + 1) {
                    assert!(
                        r.passing.iter().any(|s| s.lane == seg.lane && s.to == p),
                        "edge {i}->{p} lost at row {j} lane {}",
                        seg.lane
                    );
                }
                let pr = &g.rows[p];
                let arrives =
                    pr.lane == seg.lane || pr.converging.iter().any(|s| s.lane == seg.lane);
                assert!(arrives, "edge {i}->{p} does not arrive (lane {})", seg.lane);
            }
        }
    }

    #[test]
    fn linear_history_uses_one_lane() {
        let parents = vec![vec![1], vec![2], vec![]];
        let g = layout(&parents, &chain(&parents));
        check_consistency(&parents, &g);
        assert_eq!(g.width, 1);
        assert!(g.rows.iter().all(|r| r.lane == 0 && r.color == 0));
        assert!(g.rows[0].top.is_none());
        assert!(g.rows[1].top.is_some());
        assert!(g.rows[2].outgoing.is_empty());
    }

    #[test]
    fn branch_then_merge() {
        // 0: merge(1, 2) ; 1: main ; 2: feature ; 3: base
        let parents = vec![vec![1, 2], vec![3], vec![3], vec![]];
        let g = layout(&parents, &chain(&parents));
        check_consistency(&parents, &g);
        assert!(g.rows[0].is_merge);
        assert_eq!(g.rows[0].lane, 0);
        assert_eq!(g.rows[2].lane, 1, "feature on its own lane");
        assert_ne!(g.rows[2].color, 0);
        // The feature branch curves back into main at its first commit.
        assert_eq!(g.rows[2].outgoing[0].lane, 0);
        assert_eq!(g.rows[3].lane, 0);
        assert_eq!(g.width, 2);
    }

    #[test]
    fn two_parallel_branches_keep_their_lanes() {
        // 0: main tip ; 1: a tip ; 2: b tip ; 3: a ; 4: b ; 5: base
        let parents = vec![vec![5], vec![3], vec![4], vec![5], vec![5], vec![]];
        let head = chain(&parents);
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_eq!(g.rows[1].lane, g.rows[3].lane);
        assert_eq!(g.rows[2].lane, g.rows[4].lane);
        assert_ne!(g.rows[1].lane, g.rows[2].lane);
        assert_eq!(g.rows[1].color, g.rows[3].color);
        assert_ne!(g.rows[1].color, g.rows[2].color);
        assert_eq!(g.rows[5].lane, 0);
    }

    #[test]
    fn octopus_merge_three_parents() {
        let parents = vec![vec![1, 2, 3], vec![4], vec![4], vec![4], vec![]];
        let g = layout(&parents, &chain(&parents));
        check_consistency(&parents, &g);
        assert_eq!(g.rows[0].outgoing.len(), 3);
        let lanes: HashSet<_> = g.rows[0].outgoing.iter().map(|s| s.lane).collect();
        assert_eq!(lanes.len(), 3);
        assert_eq!(g.width, 3);
    }

    #[test]
    fn branch_starting_below_another_commit() {
        // 0: main tip ; 1: feature tip (forked from 3) ; 2: main ; 3: fork point ; 4: base
        let parents = vec![vec![2], vec![3], vec![3], vec![4], vec![]];
        let g = layout(&parents, &chain(&parents));
        check_consistency(&parents, &g);
        assert_eq!(g.rows[1].lane, 1);
        assert_eq!(g.rows[2].lane, 0);
        // Feature passes alongside commit 2 then joins at 3.
        assert!(g.rows[2].passing.iter().any(|s| s.lane == 1 && s.to == 3));
        assert_eq!(g.rows[3].lane, 0);
        assert!(
            g.rows[3].converging.iter().any(|s| s.lane == 1) || g.rows[1].outgoing[0].lane == 0
        );
    }

    #[test]
    fn freed_lanes_are_reused() {
        // Two successive short branches should share lane 1.
        // 0: merge(1,2) ; 1: merge(3,4)?? keep simple: 0 m(1,2); 2 f1 -> 1; 1 m(3,4)...
        let parents = vec![
            vec![1, 2],
            vec![3],
            vec![3],
            vec![4, 5],
            vec![6],
            vec![6],
            vec![],
        ];
        let g = layout(&parents, &chain(&parents));
        check_consistency(&parents, &g);
        assert_eq!(g.rows[2].lane, 1);
        assert_eq!(g.rows[5].lane, 1);
        assert_eq!(g.width, 2);
    }

    /// `wip_lane` is free above HEAD (no node, segment nor curve there): the
    /// dashed line of the "Uncommitted changes" row (T-015) crosses nothing.
    fn assert_wip_lane_free_above(g: &Graph, head: usize, shown: &[usize]) {
        assert_eq!(g.rows[head].lane, 0);
        assert_eq!(g.rows[head].color, 0);
        assert!(g.width > g.wip_lane);
        for &i in shown.iter().filter(|&&i| i < head) {
            let r = &g.rows[i];
            assert_ne!(r.lane, g.wip_lane, "node of row {i}");
            let mut segs = r.passing.iter().chain(&r.converging).chain(&r.outgoing);
            assert!(segs.all(|s| s.lane != g.wip_lane), "segment in row {i}");
        }
        // HEAD's row: the line comes in from its top.
        let r = &g.rows[head];
        let mut from_top = r.passing.iter().chain(&r.converging).chain(&r.top);
        assert!(
            from_top.all(|s| s.lane != g.wip_lane),
            "segment in HEAD's row"
        );
    }

    #[test]
    fn commits_ahead_of_head_stay_on_its_line() {
        // 0 -> 1 -> 2 (HEAD) -> 3: nothing diverges.
        let parents = vec![vec![1], vec![2], vec![3], vec![]];
        let head = first_parent_chain(&parents, Some(2));
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_wip_lane_free_above(&g, 2, &[0, 1, 2, 3]);
        assert_eq!(g.wip_lane, 1);
        assert!(g.rows.iter().all(|r| r.lane == 0));
        // Their own colour, down to HEAD.
        assert_ne!(g.rows[0].color, 0);
        assert_eq!(g.rows[1].color, g.rows[0].color);
        assert_eq!(g.rows[2].top.map(|s| s.color), Some(g.rows[0].color));
        assert_eq!(g.rows[3].top.map(|s| s.color), Some(0));

        // Once committed on HEAD: 0 (HEAD) and 1 -> 2 both start from 3.
        let parents = vec![vec![3], vec![2], vec![3], vec![]];
        let head = first_parent_chain(&parents, Some(0));
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_eq!(g.wip_lane, 0);
        let lanes: Vec<usize> = g.rows.iter().map(|r| r.lane).collect();
        assert_eq!(lanes, [0, 1, 1, 0]);
    }

    #[test]
    fn only_the_latest_branch_ahead_is_aligned() {
        // 0 -> 2 and 1 -> 2: two branches start from HEAD (2).
        let parents = vec![vec![2], vec![2], vec![]];
        let head = first_parent_chain(&parents, Some(2));
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_wip_lane_free_above(&g, 2, &[0, 1, 2]);
        assert_eq!(g.rows[0].lane, 0);
        assert_eq!(g.rows[1].lane, 2);
        assert_ne!(g.rows[0].color, g.rows[1].color);
    }

    #[test]
    fn a_branch_that_merged_head_is_not_aligned() {
        // 0 merges HEAD (2) into 1: HEAD is not on its own line.
        let parents = vec![vec![1, 2], vec![3], vec![3], vec![]];
        let head = first_parent_chain(&parents, Some(2));
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_eq!(g.wip_lane, 0);
        assert_wip_lane_free_above(&g, 2, &[0, 1, 2, 3]);
    }

    #[test]
    fn wip_lane_is_free_above_head() {
        // 0: feature tip -> 2 ; 1: other tip, merge of 2 and 3 ; 2: HEAD ;
        // 3: branch from 4 merged by 1 ; 4: root.
        let parents = vec![vec![2], vec![2, 3], vec![4], vec![4], vec![]];
        let head = first_parent_chain(&parents, Some(2));
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_wip_lane_free_above(&g, 2, &[0, 1, 2, 3, 4]);

        // "Current branch only", with what a pull would bring (1).
        let parents = vec![vec![3], vec![2], vec![3], vec![]];
        let head = first_parent_chain(&parents, Some(2));
        let mut keep: Vec<usize> = ancestors(&parents, 2).into_iter().collect();
        keep.push(1);
        keep.sort_unstable();
        let sub = subgraph(&parents, &keep, &head);
        assert_wip_lane_free_above(&sub, 2, &keep);
        assert_eq!((sub.rows[1].lane, sub.wip_lane), (0, 1));
    }

    #[test]
    fn any_history_keeps_its_edges_and_the_wip_lane() {
        let mut seed = 1u64;
        let mut next = |n: usize| {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            (seed >> 33) as usize % n
        };
        for _ in 0..2000 {
            let n = 3 + next(14);
            let parents: Vec<Vec<usize>> = (0..n)
                .map(|i| {
                    let mut ps = Vec::new();
                    for _ in 0..[1, 1, 1, 2, 2, 3][next(6)] {
                        if i + 1 < n {
                            let p = i + 1 + next((n - i - 1).min(5));
                            if !ps.contains(&p) {
                                ps.push(p);
                            }
                        }
                    }
                    ps
                })
                .collect();
            let at = next(n);
            let g = layout(&parents, &first_parent_chain(&parents, Some(at)));
            check_consistency(&parents, &g);
            assert_wip_lane_free_above(&g, at, &(0..n).collect::<Vec<_>>());
        }
    }

    #[test]
    fn head_not_on_top_stays_on_lane_zero() {
        // 0: other branch tip ; 1: HEAD ; 2: base
        let parents = vec![vec![2], vec![2], vec![]];
        let head = first_parent_chain(&parents, Some(1));
        let g = layout(&parents, &head);
        check_consistency(&parents, &g);
        assert_eq!(g.rows[1].lane, 0);
        assert_eq!(g.rows[1].color, 0);
        assert_eq!(g.rows[0].lane, 1);
        assert_eq!(g.rows[2].lane, 0);
    }

    #[test]
    fn large_history_is_fast() {
        let n = 50_000;
        let parents: Vec<Vec<usize>> = (0..n)
            .map(|i| match i {
                _ if i + 1 >= n => vec![],
                _ if i % 10 == 0 && i + 5 < n => vec![i + 1, i + 5],
                _ => vec![i + 1],
            })
            .collect();
        let start = std::time::Instant::now();
        let g = layout(&parents, &chain(&parents));
        assert_eq!(g.rows.len(), n);
        assert!(start.elapsed().as_secs() < 5);
    }

    #[test]
    fn descendants_follow_children() {
        // 0 -> 1 -> 3, 2 -> 3
        let children = vec![vec![], vec![0], vec![], vec![1, 2]];
        assert_eq!(descendants(&children, 1), HashSet::from([0, 1]));
        assert_eq!(descendants(&children, 3), HashSet::from([0, 1, 2, 3]));
    }

    #[test]
    fn branch_chain_stops_at_fork_point() {
        let parents = vec![vec![2], vec![3], vec![3], vec![4], vec![]];
        let mainline = first_parent_chain(&parents, Some(0));
        let (c, fork) = branch_chain(&parents, 1, &mainline, false);
        assert_eq!(c, HashSet::from([1]));
        assert_eq!(fork, Some(3));
        let (c, fork) = branch_chain(&parents, 0, &mainline, true);
        assert_eq!(c.len(), 4);
        assert_eq!(fork, None);
    }

    #[test]
    fn unique_commits_of_a_branch() {
        // 0 feature tip -> 1 -> 3 ; 2 main tip -> 3 -> 4
        let parents = vec![vec![1], vec![3], vec![3], vec![4], vec![]];
        // Branch ahead of main: its two own commits.
        assert_eq!(unique_commits(&parents, 0, &[2]), 2);
        // Merged branch (an ancestor of main): nothing lost.
        assert_eq!(unique_commits(&parents, 3, &[2]), 0);
        // Tip shared with its upstream: nothing lost.
        assert_eq!(unique_commits(&parents, 0, &[0, 2]), 0);
        // Upstream one commit behind the branch: one lost.
        assert_eq!(unique_commits(&parents, 0, &[1, 2]), 1);
        // A remote branch alone (no local branch on it).
        assert_eq!(unique_commits(&parents, 0, &[2, 3]), 2);
        // A merge commit brings both parents' history.
        let merge = vec![vec![1, 2], vec![3], vec![3], vec![]];
        assert_eq!(unique_commits(&merge, 0, &[3]), 3);
        assert_eq!(unique_commits(&merge, 0, &[1]), 2);
    }
}
