//! Loads the reachable commit graph, marks commits missing from the upstream,
//! and prepares the history for scrolling.

use std::{collections::HashSet, path::Path, sync::Arc};

use super::{git_text, run_git};

const VISIBLE_LANES: usize = 3;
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

/// A commit or a standalone connector in Git's topological graph.
#[derive(Default)]
pub(crate) struct HistoryRow {
    pub(crate) graph: String,
    pub(crate) commit: Option<Commit>,
    /// The graph column where the side lane bends back into this commit.
    pub(crate) join: Option<usize>,
    /// The graph column where a side lane bends away from this commit.
    pub(crate) fork: Option<usize>,
    pub(crate) lane_colors: [usize; VISIBLE_LANES],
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
            "--graph",
            "--no-color",
            "--no-decorate",
            "--no-show-signature",
            "--encoding=UTF-8",
            "--format=tformat:%x09%H%x00%P%x00%an%x00%ai%x00%s",
            "--branches",
            "--remotes",
            "--tags",
        ]
        .into_iter()
        .chain(head.is_some().then_some("HEAD"))
        .chain(["--"]);
        let log = run_git(root, args)?;
        let mut rows = parse_graph(&String::from_utf8_lossy(&log));
        let pending_push = if let Some(upstream) = upstream.as_deref() {
            let range = format!("{upstream}..HEAD");
            git_text(root, ["rev-list", range.as_str()])?
                .lines()
                .map(str::to_owned)
                .collect::<HashSet<_>>()
        } else {
            HashSet::new()
        };
        for commit in rows.iter_mut().filter_map(|row| row.commit.as_mut()) {
            commit.pending_push = pending_push.contains(&commit.hash);
        }
        let graph_width = prepare_lanes(&mut rows);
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
        self.rows.iter().any(|row| {
            row.commit
                .as_ref()
                .is_some_and(|commit| commit.pending_push)
        })
    }

    pub(super) fn local_branches(&self) -> impl Iterator<Item = &str> {
        self.refs.lines().filter_map(|line| {
            let (name, _) = line.split_once('\0')?;
            name.strip_prefix("refs/heads/")
        })
    }
}

/// Folds simple lane turns into their adjacent commit rows.
fn parse_graph(log: &str) -> Vec<HistoryRow> {
    let mut rows = log
        .lines()
        .map(|line| {
            let (graph, fields) = line.split_once('\t').unwrap_or((line, ""));
            let commit = (|| {
                let mut fields = fields.splitn(5, '\0');
                let hash = fields.next()?;
                let parents = fields.next()?;
                Some(Commit {
                    hash: hash.to_owned(),
                    merge: parents.contains(' '),
                    author: fields.next()?.to_owned(),
                    author_date: fields.next()?.to_owned(),
                    summary: fields.next()?.to_owned(),
                    pending_push: false,
                })
            })();
            HistoryRow {
                graph: graph.trim_end().to_owned(),
                commit,
                ..HistoryRow::default()
            }
        })
        .peekable();
    let mut history = Vec::<HistoryRow>::new();
    while let Some(row) = rows.next() {
        let graph = row.graph.as_bytes();
        // A single trailing turn can share a commit row when its left end is
        // the commit node. Keep separate rows for crossings or lane shifts.
        if let [vertical @ .., b'|', turn @ (b'/' | b'\\')] = graph
            && vertical.iter().all(|line| matches!(line, b' ' | b'|'))
        {
            let node = vertical.len();
            let target = if *turn == b'/' {
                rows.peek_mut()
            } else {
                history.last_mut()
            };
            if let Some(target) = target
                && target.graph.as_bytes().get(node) == Some(&b'*')
                && target.graph.len() == node + 1
            {
                if *turn == b'/' {
                    target.join = Some(node + 2);
                } else {
                    target.fork = Some(node + 2);
                }
                continue;
            }
        }
        history.push(row);
    }
    history
}

/// Keeps each fork's color along its lane and measures the visible gutter once.
fn prepare_lanes(history: &mut [HistoryRow]) -> u16 {
    let mut active_lanes = vec![0];
    let mut next_color = 1;
    let mut width = 0;
    for row in history {
        let base = row.graph.len() + usize::from(row.graph.ends_with(['/', '\\']));
        width = row
            .join
            .into_iter()
            .chain(row.fork)
            .fold(width.max(base), |width, column| width.max(column + 1));
        for (cell, color) in row.lane_colors.iter_mut().zip(&active_lanes) {
            *cell = *color;
        }
        let join = row.join.map(|column| column / 2);
        let fork = row.fork.map(|column| {
            let color = next_color;
            next_color += 1;
            (column / 2, color)
        });
        if let Some((lane, color)) = fork
            && join != Some(lane)
            && let Some(cell) = row.lane_colors.get_mut(lane)
        {
            *cell = color;
        }
        if let Some(lane) = join
            && lane > 0
            && lane < active_lanes.len()
        {
            active_lanes.remove(lane);
        }
        if let Some((mut lane, color)) = fork {
            if join.is_some_and(|joined| joined < lane) {
                lane -= 1;
            }
            active_lanes.resize(active_lanes.len().max(lane), 0);
            active_lanes.insert(lane, color);
        }
    }
    width.min(usize::from(HISTORY_GRAPH_COLUMNS)) as u16
}
