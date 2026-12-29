use serde::{Deserialize, Serialize};

pub const STRIP: f32 = 34.;
pub const GAP: f32 = 7.;
pub const HALF: u16 = 5000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Axis {
    Columns,
    Rows,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DropAt {
    Center,
    Edge(Axis, bool),
    Tab(usize),
}

#[derive(Clone, Default, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pane {
    pub id: usize,
    pub ids: Vec<usize>,
    pub selected: Option<usize>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
enum Node {
    Leaf(Pane),
    Branch {
        id: usize,
        axis: Axis,
        ratio: u16,
        first: Box<Node>,
        second: Box<Node>,
    },
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Layout {
    root: Node,
    pub focused: usize,
    next: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Frame {
    pub fn new(w: f32, h: f32) -> Self {
        Self {
            x: 0.,
            y: 0.,
            w: w.max(0.),
            h: h.max(0.),
        }
    }
    pub fn length(self, axis: Axis) -> f32 {
        match axis {
            Axis::Columns => self.w,
            Axis::Rows => self.h,
        }
    }
    fn split(self, axis: Axis, ratio: u16, a: f32, b: f32) -> (Self, Self, Self) {
        let size = self.length(axis);
        let gap = GAP.min(size);
        let space = size - gap;
        let mut n = space * ratio as f32 / 10000.;
        if space >= a + b {
            n = n.clamp(a, space - b);
        } else {
            n = space * a / (a + b);
        }
        let m = space - n;
        match axis {
            Axis::Columns => (
                Self { w: n, ..self },
                Self {
                    x: self.x + n,
                    w: gap,
                    ..self
                },
                Self {
                    x: self.x + n + gap,
                    w: m,
                    ..self
                },
            ),
            Axis::Rows => (
                Self { h: n, ..self },
                Self {
                    y: self.y + n,
                    h: gap,
                    ..self
                },
                Self {
                    y: self.y + n + gap,
                    h: m,
                    ..self
                },
            ),
        }
    }
}

#[derive(Clone, Copy)]
pub struct Divider {
    pub id: usize,
    pub axis: Axis,
    pub bounds: Frame,
    pub parent: Frame,
    pub ratio: u16,
    limits: (f32, f32),
}

impl Divider {
    pub fn dragged(self, delta: f32) -> u16 {
        let space = (self.parent.length(self.axis) - GAP).max(1.);
        let initial = match self.axis {
            Axis::Columns => self.bounds.x - self.parent.x,
            Axis::Rows => self.bounds.y - self.parent.y,
        };
        let (a, b) = self.limits;
        if space <= a + b || delta.abs() < 0.5 {
            return self.ratio;
        }
        ((initial + delta).clamp(a, space - b) * 10000. / space)
            .round()
            .clamp(1., 9999.) as u16
    }
}

#[derive(Default)]
pub struct Geometry<'a> {
    pub panes: Vec<(&'a Pane, Frame)>,
    pub bars: Vec<Divider>,
}

impl Default for Layout {
    fn default() -> Self {
        Self {
            root: Node::Leaf(Pane::default()),
            focused: 0,
            next: 1,
        }
    }
}

impl Node {
    fn find(&self, match_pane: &impl Fn(&Pane) -> bool) -> Option<&Pane> {
        match self {
            Self::Leaf(p) => match_pane(p).then_some(p),
            Self::Branch { first, second, .. } => {
                first.find(match_pane).or_else(|| second.find(match_pane))
            }
        }
    }
    fn leaf_mut(&mut self, id: usize) -> Option<&mut Self> {
        match self {
            Self::Leaf(p) if p.id == id => Some(self),
            Self::Leaf(_) => None,
            Self::Branch { first, second, .. } => {
                first.leaf_mut(id).or_else(|| second.leaf_mut(id))
            }
        }
    }
    fn pane_mut(&mut self, id: usize) -> Option<&mut Pane> {
        if let Some(Self::Leaf(p)) = self.leaf_mut(id) {
            Some(p)
        } else {
            None
        }
    }
    fn remove(&mut self, tab: usize) -> bool {
        match self {
            Self::Leaf(p) => {
                if let Some(i) = p.ids.iter().position(|v| *v == tab) {
                    p.ids.remove(i);
                    if p.selected == Some(tab) {
                        p.selected = p.ids.get(i.min(p.ids.len().saturating_sub(1))).copied();
                    }
                }
                p.ids.is_empty()
            }
            Self::Branch { first, second, .. } => {
                let sibling = if first.remove(tab) {
                    second
                } else if second.remove(tab) {
                    first
                } else {
                    return false;
                };
                *self = std::mem::replace(sibling.as_mut(), Self::Leaf(Pane::default()));
                false
            }
        }
    }
    fn resize(&mut self, target: usize, value: u16) -> bool {
        let Self::Branch {
            id,
            ratio,
            first,
            second,
            ..
        } = self
        else {
            return false;
        };
        if *id == target {
            *ratio = value.clamp(1, 9999);
            true
        } else {
            first.resize(target, value) || second.resize(target, value)
        }
    }
    fn min(&self, axis: Axis) -> f32 {
        match self {
            Self::Leaf(_) => {
                if axis == Axis::Columns {
                    164.
                } else {
                    112.
                }
            }
            Self::Branch {
                axis: direction,
                first,
                second,
                ..
            } => {
                let (a, b) = (first.min(axis), second.min(axis));
                if *direction == axis {
                    a + b + GAP
                } else {
                    a.max(b)
                }
            }
        }
    }
    fn collect<'a>(&'a self, rect: Frame, out: &mut Geometry<'a>) {
        match self {
            Self::Leaf(p) => out.panes.push((p, rect)),
            Self::Branch {
                id,
                axis,
                ratio,
                first,
                second,
            } => {
                let limits = (first.min(*axis), second.min(*axis));
                let (left, bounds, right) = rect.split(*axis, *ratio, limits.0, limits.1);
                out.bars.push(Divider {
                    id: *id,
                    axis: *axis,
                    bounds,
                    parent: rect,
                    limits,
                    ratio: *ratio,
                });
                first.collect(left, out);
                second.collect(right, out);
            }
        }
    }
}

impl Layout {
    pub fn divided(&self) -> bool {
        matches!(self.root, Node::Branch { .. })
    }
    pub fn pane(&self, id: usize) -> Option<&Pane> {
        self.root.find(&|p| p.id == id)
    }
    pub fn owner(&self, tab: usize) -> Option<&Pane> {
        self.root.find(&|p| p.ids.contains(&tab))
    }
    pub fn current(&self) -> Option<usize> {
        self.pane(self.focused)?.selected
    }
    pub fn geometry(&self, bounds: Frame) -> Geometry<'_> {
        let mut out = Geometry::default();
        self.root.collect(bounds, &mut out);
        out
    }
    pub fn insert(&mut self, tab: usize) {
        let p = self.root.pane_mut(self.focused).expect("focused pane");
        p.ids.push(tab);
        p.selected = Some(tab);
    }
    pub fn select(&mut self, tab: usize) {
        if let Some(id) = self.owner(tab).map(|p| p.id) {
            self.focused = id;
            self.root.pane_mut(id).unwrap().selected = Some(tab);
        }
    }
    pub fn remove(&mut self, tab: usize) {
        self.root.remove(tab);
        if self.pane(self.focused).is_none() {
            self.focused = self.root.find(&|_| true).unwrap().id;
        }
    }
    pub fn nudge(&mut self, bounds: Frame, grow: bool) {
        if let Some((id, direction)) = self.root.adjacent(self.focused)
            && let Some(bar) = self.geometry(bounds).bars.into_iter().find(|b| b.id == id)
        {
            self.resize(id, bar.dragged(direction * if grow { 32. } else { -32. }));
        }
    }

    pub fn next_tab(&self, dir: i32) -> Option<usize> {
        let p = self.pane(self.focused)?;
        let i = p.ids.iter().position(|id| Some(*id) == p.selected)?;
        Some(p.ids[(i as i32 + dir.signum()).rem_euclid(p.ids.len() as i32) as usize])
    }
    pub fn resize(&mut self, id: usize, ratio: u16) {
        self.root.resize(id, ratio);
    }
    pub fn dock(&mut self, tab: usize, target: usize, at: DropAt) {
        let Some(source) = self.owner(tab) else {
            return;
        };
        if self.pane(target).is_none() {
            return;
        }
        if source.id == target {
            if source.ids.len() == 1 {
                return;
            }
            if let DropAt::Tab(other) = at {
                let Some(j) = source.ids.iter().position(|v| *v == other) else {
                    return;
                };
                let i = source.ids.iter().position(|v| *v == tab).unwrap();
                let p = self.root.pane_mut(target).unwrap();
                p.ids.remove(i);
                p.ids.insert(j, tab);
                return;
            }
            if at == DropAt::Center {
                return;
            }
        }
        self.remove(tab);
        self.focused = target;
        match at {
            DropAt::Center | DropAt::Tab(_) => {
                let p = self.root.pane_mut(target).unwrap();
                let pos = if let DropAt::Tab(other) = at {
                    p.ids.iter().position(|v| *v == other)
                } else {
                    None
                };
                p.ids.insert(pos.unwrap_or(p.ids.len()), tab);
                p.selected = Some(tab);
            }
            DropAt::Edge(axis, before) => {
                let old = self.root.leaf_mut(target).unwrap();
                let id = self.next;
                self.next += 2;
                let new = Node::Leaf(Pane {
                    id,
                    ids: vec![tab],
                    selected: Some(tab),
                });
                let previous = std::mem::replace(old, Node::Leaf(Pane::default()));
                let (first, second) = if before {
                    (new, previous)
                } else {
                    (previous, new)
                };
                *old = Node::Branch {
                    id: id + 1,
                    axis,
                    ratio: HALF,
                    first: Box::new(first),
                    second: Box::new(second),
                };
                self.focused = id;
            }
        }
    }
    pub fn merge(&mut self, pane: usize) {
        let Some(source) = self.pane(pane).cloned() else {
            return;
        };
        let Some(target) = self.root.sibling(pane) else {
            return;
        };
        for id in source.ids {
            self.dock(id, target, DropAt::Center);
        }
        if let Some(id) = source.selected {
            self.select(id);
        }
    }
    pub fn flatten(&mut self) {
        let selected = self.current();
        let ids = self
            .geometry(Frame::default())
            .panes
            .iter()
            .flat_map(|(p, _)| p.ids.iter().copied())
            .collect();
        self.root = Node::Leaf(Pane {
            id: 0,
            ids,
            selected,
        });
        self.focused = 0;
    }
}

impl Node {
    fn adjacent(&self, pane: usize) -> Option<(usize, f32)> {
        let Self::Branch {
            id, first, second, ..
        } = self
        else {
            return None;
        };
        if matches!(**first,Self::Leaf(ref p) if p.id==pane) {
            return Some((*id, 1.));
        }
        if matches!(**second,Self::Leaf(ref p) if p.id==pane) {
            return Some((*id, -1.));
        }
        first.adjacent(pane).or_else(|| second.adjacent(pane))
    }

    fn sibling(&self, id: usize) -> Option<usize> {
        let Self::Branch {
            axis,
            first,
            second,
            ..
        } = self
        else {
            return None;
        };
        if matches!(**first, Self::Leaf(ref p) if p.id == id) {
            return Some(second.edge_pane(*axis, false));
        }
        if matches!(**second, Self::Leaf(ref p) if p.id == id) {
            return Some(first.edge_pane(*axis, true));
        }
        first.sibling(id).or_else(|| second.sibling(id))
    }

    fn edge_pane(&self, direction: Axis, end: bool) -> usize {
        match self {
            Self::Leaf(p) => p.id,
            Self::Branch {
                axis,
                first,
                second,
                ..
            } => {
                // Across a perpendicular split both children touch the divider.
                let next = if *axis == direction && end {
                    second
                } else {
                    first
                };
                next.edge_pane(direction, end)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn three() -> Layout {
        let mut l = Layout::default();
        for id in 1..=3 {
            l.insert(id);
        }
        l.dock(3, 0, DropAt::Edge(Axis::Columns, false));
        l.dock(2, 0, DropAt::Edge(Axis::Rows, true));
        l
    }

    #[test]
    fn nested_dividers_keep_proportions_and_sibling_geometry() {
        let mut l = three();
        let size = Frame::new(1007., 607.);
        let g = l.geometry(size);
        assert_eq!(g.panes[0].0.selected, Some(2));
        assert_eq!(g.panes[1].0.selected, Some(1));
        assert_eq!(g.panes[2].0.selected, Some(3));
        let (outer, inner) = (g.bars[0], g.bars[1]);
        let right = g.panes[2].1;
        l.resize(inner.id, inner.dragged(60.));
        let g = l.geometry(size);
        assert_eq!(g.panes[0].1.h, 360.);
        assert_eq!(g.panes[2].1, right);
        l.resize(outer.id, outer.dragged(-100.));
        let g = l.geometry(Frame::new(2007., 1007.));
        assert_eq!(g.panes[1].1.w, 800.);
        assert_eq!(g.panes[0].1.h, 600.);
    }

    #[test]
    fn keyboard_resize_only_moves_nearest_divider() {
        let mut l = three();
        let size = Frame::new(1007., 607.);
        l.nudge(size, true);
        let g = l.geometry(size);
        assert!((g.panes[0].1.h - 332.).abs() < 0.1);
        assert_eq!(g.panes[2].1.w, 500.);
        l.select(1);
        l.nudge(size, true);
        assert_eq!(l.geometry(size).panes[0].1.h, 300.);
        l.select(3);
        l.nudge(size, false);
        assert_eq!(l.geometry(size).panes[2].1.w, 468.);
    }

    #[test]
    fn narrow_layout_stays_inside_bounds() {
        let mut l = three();
        let bars = l.geometry(Frame::default()).bars;
        for bar in bars {
            l.resize(bar.id, 1);
        }
        for size in [
            Frame::new(490., 318.),
            Frame::new(210., 90.),
            Frame::new(6., 4.),
        ] {
            let g = l.geometry(size);
            for (_, r) in &g.panes {
                assert!(
                    r.w >= 0.
                        && r.h >= 0.
                        && r.x + r.w <= size.w + 0.001
                        && r.y + r.h <= size.h + 0.001
                );
            }
            assert!(g.panes[0].1.y + g.panes[0].1.h <= g.panes[1].1.y);
            assert!(g.panes[0].1.x + g.panes[0].1.w <= g.panes[2].1.x);
        }
    }

    #[test]
    fn moving_and_merging_preserves_selection_and_all_tabs() {
        let mut l = three();
        let pane = l.focused;
        l.insert(4);
        assert_eq!(l.next_tab(1), Some(2));
        l.dock(4, pane, DropAt::Tab(2));
        assert_eq!(l.pane(pane).unwrap().ids, [4, 2]);
        l.merge(pane);
        assert_eq!(l.current(), Some(4));
        assert_eq!(l.pane(0).unwrap().ids, [1, 4, 2]);
        l.dock(3, 0, DropAt::Center);
        assert!(!l.divided());
        assert_eq!(l.current(), Some(3));
        l.remove(3);
        assert_eq!(l.current(), Some(2));
        l.dock(2, 0, DropAt::Edge(Axis::Columns, true));
        l.flatten();
        assert_eq!(l.pane(0).unwrap().ids, [2, 1, 4]);
        assert_eq!(l.current(), Some(2));
    }

    #[test]
    fn merge_uses_the_touching_pane_in_a_nested_split() {
        for axis in [Axis::Columns, Axis::Rows] {
            for before in [false, true] {
                let mut l = Layout::default();
                for id in 1..=3 {
                    l.insert(id);
                }
                l.dock(3, 0, DropAt::Edge(axis, before));
                let outer = l.focused;
                l.dock(2, 0, DropAt::Edge(axis, before));
                let neighbor = l.focused;
                l.merge(outer);
                assert_eq!(l.pane(neighbor).unwrap().ids, [2, 3]);
                assert_eq!(l.pane(0).unwrap().ids, [1]);
                assert_eq!(l.current(), Some(3));
            }
        }
    }

    #[test]
    fn stale_drop_and_last_tab_are_safe() {
        let mut l = three();
        let pane = l.focused;
        l.remove(2);
        l.dock(3, pane, DropAt::Center);
        assert!(l.owner(3).is_some());
        l.remove(1);
        assert!(!l.divided());
        assert_eq!(l.current(), Some(3));
        l.remove(3);
        assert_eq!(l.next_tab(1), None);
        l.insert(4);
        assert_eq!(l.current(), Some(4));
    }
}
