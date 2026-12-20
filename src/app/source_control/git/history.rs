//! Loads the reachable commit graph, marks commits missing from the upstream,
//! and prepares the history for scrolling.

use std::{collections::HashSet, path::Path, sync::Arc};

use super::{git_text, run_git};

const VISIBLE_LANES: usize = 6;
const LANE_COLORS: u8 = 8;
pub(crate) const HISTORY_GRAPH_COLUMNS: u16 = (VISIBLE_LANES * 2 - 1) as u16;

/// Lightweight commit metadata for the history list.
pub(crate) struct Commit {
    pub(crate) hash: String,
    pub(crate) summary: String,
    pub(crate) author: String,
    /// The author's recorded time, including its original UTC offset.
    pub(crate) author_date: String,
    pub(crate) merge: bool,
    /// Whether this commit is reachable from the local branch but not its upstream.
    pub(crate) pending_push: bool,
}

/// A commit and the part of its graph that can fit in the workbench gutter.
pub(crate) struct HistoryRow {
    pub(crate) graph: Vec<GraphCell>,
    pub(crate) commit: Commit,
    /// The node can be beyond the stored cells when many branches are active.
    pub(crate) node_column: usize,
    pub(crate) node_color: u8,
    pub(crate) clipped: bool,
}

/// One terminal cell, with the color of any rail continuing into detail rows.
pub(crate) struct GraphCell {
    pub(crate) symbol: char,
    pub(crate) color: u8,
    pub(crate) below: Option<u8>,
}

/// Shares prepared graph data while refs, `HEAD`, and its upstream are unchanged.
#[derive(Default)]
pub(crate) struct History {
    pub(crate) rows: Vec<HistoryRow>,
    pub(crate) graph_width: u16,
    refs: String,
    head: Option<String>,
    upstream: Option<String>,
}

impl History {
    pub(super) fn read(
        root: &Path,
        previous: Option<&Arc<Self>>,
        upstream: Option<&str>,
    ) -> Result<Arc<Self>, String> {
        let refs = git_text(
            root,
            [
                "for-each-ref",
                "--sort=refname",
                "--format=%(refname)%00%(objectname)",
                "refs/heads",
                "refs/remotes",
                "refs/tags",
                "refs/replace",
            ],
        )?;
        let head = git_text(
            root,
            [
                "rev-parse",
                "--is-shallow-repository",
                "--verify",
                "--quiet",
                "HEAD",
            ],
        )
        .ok();
        let upstream = upstream.map(str::to_owned);
        // Deepening a shallow clone can change its graph without changing a ref.
        if let Some(previous) = previous
            && head.as_deref().and_then(|output| output.lines().next()) == Some("false")
            && previous.head == head
            && previous.refs == refs
            && previous.upstream == upstream
        {
            return Ok(Arc::clone(previous));
        }
        let args = [
            "log",
            "--topo-order",
            "--no-color",
            "--no-decorate",
            "--no-show-signature",
            "--encoding=UTF-8",
            "--format=tformat:%H%x00%P%x00%an%x00%ai%x00%s",
            "--branches",
            "--remotes",
            "--tags",
        ]
        .into_iter()
        .chain(head.is_some().then_some("HEAD"))
        .chain(["--"]);
        let log = run_git(root, args)?;
        let pending_push = if let Some(upstream) = upstream.as_deref() {
            let range = format!("{upstream}..HEAD");
            git_text(root, ["rev-list", range.as_str()])?
                .lines()
                .map(str::to_owned)
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };
        let mut lanes = Lanes::default();
        let log = String::from_utf8_lossy(&log);
        let rows: Vec<_> = log
            .lines()
            .filter_map(|line| lanes.commit(line, &pending_push))
            .collect();
        let graph_width = rows
            .iter()
            .map(|row| row.graph.len() as u16)
            .max()
            .unwrap_or(0);
        Ok(Arc::new(Self {
            rows,
            graph_width,
            refs,
            head,
            upstream,
        }))
    }

    /// Reports whether the current branch has commits that are absent upstream.
    pub(crate) fn has_pending_push(&self) -> bool {
        self.rows.iter().any(|row| row.commit.pending_push)
    }

    pub(super) fn local_branches(&self) -> impl Iterator<Item = &str> {
        self.refs.lines().filter_map(|line| {
            let (name, _) = line.split_once('\0')?;
            name.strip_prefix("refs/heads/")
        })
    }
}

/// Tracks the next commit expected on each rail. Vacated rails can be reused
/// without shifting their neighbors, so branches stay vertical between joins.
#[derive(Default)]
struct Lanes<'a> {
    slots: Vec<Option<Lane<'a>>>,
    next_color: u8,
}

struct Lane<'a> {
    target: &'a str,
    color: u8,
}

struct Link {
    column: usize,
    color: u8,
    kind: LinkKind,
}

enum LinkKind {
    Open,
    Join,
    Close,
}

impl<'a> Lanes<'a> {
    fn commit(&mut self, line: &'a str, pending: &HashSet<String>) -> Option<HistoryRow> {
        let mut fields = line.splitn(5, '\0');
        let hash = fields.next()?;
        let parents = fields.next()?;
        let commit = Commit {
            hash: hash.to_owned(),
            author: fields.next()?.to_owned(),
            author_date: fields.next()?.to_owned(),
            summary: fields.next()?.to_owned(),
            merge: parents.contains(' '),
            pending_push: pending.contains(hash),
        };
        let origin = self.find(hash).unwrap_or_else(|| self.vacant(None));
        let color = self.slots[origin]
            .take()
            .map_or_else(|| self.color(None), |lane| lane.color);
        let mut links = Vec::new();
        let mut closing = None;
        for (index, parent) in parents.split_ascii_whitespace().enumerate() {
            if let Some(target) = self.find(parent) {
                if index == 0 && target > origin {
                    // When a side rail reaches a shared ancestor first, keep
                    // the leftmost rail as the continuation of the trunk.
                    self.slots[origin] = Some(Lane {
                        target: parent,
                        color,
                    });
                    closing = Some(target);
                    links.push(Link {
                        column: target * 2,
                        color: self.rail(target).unwrap_or(color),
                        kind: LinkKind::Close,
                    });
                } else if target != origin {
                    links.push(Link {
                        column: target * 2,
                        color: if index == 0 {
                            color
                        } else {
                            self.rail(target).unwrap_or(color)
                        },
                        kind: LinkKind::Join,
                    });
                }
            } else if index == 0 {
                // Follow the first parent straight down unless it already has a rail.
                self.slots[origin] = Some(Lane {
                    target: parent,
                    color,
                });
            } else {
                let target = self.vacant(Some(origin));
                let branch_color = self.color(Some(color));
                self.slots[target] = Some(Lane {
                    target: parent,
                    color: branch_color,
                });
                links.push(Link {
                    column: target * 2,
                    color: branch_color,
                    kind: LinkKind::Open,
                });
            }
        }
        if let Some(target) = closing {
            self.slots[target] = None;
        }
        while self.slots.last().is_some_and(Option::is_none) {
            self.slots.pop();
        }
        let lane_count = self
            .slots
            .len()
            .max(origin + 1)
            .max(closing.map_or(0, |lane| lane + 1));
        let node_column = origin * 2;
        let width = lane_count.min(VISIBLE_LANES) * 2 - 1;
        let graph = (0..width)
            .map(|column| {
                let below = column
                    .is_multiple_of(2)
                    .then(|| self.rail(column / 2))
                    .flatten();
                let (symbol, color) = if column == node_column {
                    (if commit.merge { '◉' } else { '●' }, color)
                } else {
                    connector(column, node_column, below, &links)
                };
                GraphCell {
                    symbol,
                    color,
                    below,
                }
            })
            .collect();
        Some(HistoryRow {
            graph,
            commit,
            node_column,
            node_color: color,
            clipped: lane_count > VISIBLE_LANES,
        })
    }

    fn find(&self, hash: &str) -> Option<usize> {
        self.slots
            .iter()
            .position(|slot| slot.as_ref().is_some_and(|lane| lane.target == hash))
    }

    fn vacant(&mut self, reserved: Option<usize>) -> usize {
        if let Some(index) =
            self.slots.iter().enumerate().find_map(|(index, slot)| {
                (reserved != Some(index) && slot.is_none()).then_some(index)
            })
        {
            return index;
        }
        self.slots.push(None);
        self.slots.len() - 1
    }

    /// Rotates colors while avoiding those on rails the user can already see.
    fn color(&mut self, reserved: Option<u8>) -> u8 {
        let color = (0..LANE_COLORS)
            .map(|offset| (self.next_color + offset) % LANE_COLORS)
            .find(|&candidate| {
                reserved != Some(candidate)
                    && self
                        .slots
                        .iter()
                        .take(VISIBLE_LANES)
                        .flatten()
                        .all(|lane| lane.color != candidate)
            })
            .unwrap_or(self.next_color);
        self.next_color = (color + 1) % LANE_COLORS;
        color
    }

    fn rail(&self, lane: usize) -> Option<u8> {
        self.slots.get(lane)?.as_ref().map(|lane| lane.color)
    }
}

/// Draws connections from a commit to the rails of its parents below it.
///
/// The nearest parent colors each horizontal segment. A crossing with an
/// unrelated rail uses a different glyph from a parent junction.
fn connector(column: usize, origin: usize, below: Option<u8>, links: &[Link]) -> (char, u8) {
    let from_left = column > origin;
    let mut paths = links.iter().filter(|link| {
        if from_left {
            link.column >= column
        } else {
            link.column <= column
        }
    });
    let Some(nearest) = paths
        .clone()
        .min_by_key(|link| link.column.abs_diff(column))
    else {
        return below.map_or((' ', 0), |color| ('│', color));
    };
    if nearest.column == column {
        let through = paths.any(|link| link.column != column);
        let symbol = match (&nearest.kind, through, from_left) {
            (LinkKind::Open, true, _) => '┬',
            (LinkKind::Open, false, true) => '╮',
            (LinkKind::Open, false, false) => '╭',
            (LinkKind::Join, true, _) => '┼',
            (LinkKind::Join, false, true) => '┤',
            (LinkKind::Join, false, false) => '├',
            (LinkKind::Close, true, _) => '┴',
            (LinkKind::Close, false, _) => '╯',
        };
        (symbol, below.unwrap_or(nearest.color))
    } else if let Some(color) = below {
        ('╪', color)
    } else {
        ('─', nearest.color)
    }
}
