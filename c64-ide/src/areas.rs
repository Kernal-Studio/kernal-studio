//! Areas of the editor view (decision 0040): a binary tree (BSP) whose nodes
//! cut a rectangle in two and whose leaves are areas, each with its own tabs.
//! Only the tree is here, without any drawing; the documents are known by
//! their identifier.

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

/// Identifier of a document (`Document::id`).
pub type DocId = u64;
/// Identifier of an area, never used again once it is closed.
pub type AreaId = u64;

/// Thickness of the line between two areas.
pub const GAP: f32 = 5.0;
/// Smallest size of an area when a line is dragged.
const MIN_SIZE: Vec2 = vec2(140.0, 90.0);

/// How the two halves of a cut are placed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Axis {
    /// Side by side: a vertical line.
    Horizontal,
    /// One above the other: a horizontal line.
    Vertical,
}

impl Axis {
    pub fn of(self, v: Vec2) -> f32 {
        match self {
            Self::Horizontal => v.x,
            Self::Vertical => v.y,
        }
    }

    pub fn at(self, p: Pos2) -> f32 {
        self.of(p.to_vec2())
    }
}

/// An area: tabs, one of them shown.
#[derive(Debug, PartialEq, Eq)]
pub struct Area {
    pub id: AreaId,
    tabs: Vec<DocId>,
    active: Option<DocId>,
}

impl Area {
    pub fn tabs(&self) -> &[DocId] {
        &self.tabs
    }

    pub fn active(&self) -> Option<DocId> {
        self.active
    }

    fn insert(&mut self, doc: DocId, at: usize) {
        if !self.tabs.contains(&doc) {
            self.tabs.insert(at.min(self.tabs.len()), doc);
        }
    }

    /// Removes a tab; the one that takes its place is shown.
    fn remove(&mut self, doc: DocId) {
        let Some(at) = self.tabs.iter().position(|&d| d == doc) else {
            return;
        };
        self.tabs.remove(at);
        if self.active == Some(doc) {
            let last = self.tabs.len().saturating_sub(1);
            self.active = self.tabs.get(at.min(last)).copied();
        }
    }
}

#[derive(Debug)]
enum Node {
    Area(Area),
    Cut {
        id: u64,
        axis: Axis,
        /// Share of the first half.
        ratio: f32,
        halves: Box<[Node; 2]>,
    },
}

/// The tree without its identifiers, to save it (decision 0040).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Shape<T> {
    Area(T),
    Cut {
        axis: Axis,
        ratio: f32,
        halves: Box<[Shape<T>; 2]>,
    },
}

/// Line between two halves, dragged to resize them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Divider {
    pub cut: u64,
    pub axis: Axis,
    pub rect: Rect,
    /// Rectangle of the two halves.
    pub space: Rect,
}

/// The tree, and the area that has the commands. There is always at least
/// one area; only an area alone can be empty.
#[derive(Debug)]
pub struct Areas {
    root: Node,
    focused: AreaId,
    next: u64,
}

impl Default for Areas {
    fn default() -> Self {
        Self {
            root: Node::Area(Area {
                id: 0,
                tabs: Vec::new(),
                active: None,
            }),
            focused: 0,
            next: 1,
        }
    }
}

impl Areas {
    /// The areas, in the order of the tree.
    pub fn all(&self) -> Vec<&Area> {
        let mut out = Vec::new();
        self.root.collect(&mut out);
        out
    }

    pub fn get(&self, id: AreaId) -> Option<&Area> {
        self.all().into_iter().find(|a| a.id == id)
    }

    fn get_mut(&mut self, id: AreaId) -> Option<&mut Area> {
        self.root.find_mut(id)
    }

    #[cfg(test)]
    fn is_split(&self) -> bool {
        matches!(self.root, Node::Cut { .. })
    }

    /// Area the commands and the opened files go to.
    pub fn focused(&self) -> &Area {
        self.get(self.focused).expect("the focused area exists")
    }

    pub fn focus(&mut self, id: AreaId) {
        if self.get(id).is_some() {
            self.focused = id;
        }
    }

    /// Does the area have a tab of the document?
    pub fn has(&self, area: AreaId, doc: DocId) -> bool {
        self.get(area).is_some_and(|a| a.tabs.contains(&doc))
    }

    /// Is the document the visible one of the area?
    pub fn shows(&self, area: AreaId, doc: DocId) -> bool {
        self.get(area).is_some_and(|a| a.active == Some(doc))
    }

    /// Number of areas with a tab of the document.
    pub fn count(&self, doc: DocId) -> usize {
        self.all().iter().filter(|a| a.tabs.contains(&doc)).count()
    }

    /// Area where to show an open document: the focused one if it has it,
    /// otherwise one where it is visible, otherwise one that has it.
    pub fn holder(&self, doc: DocId) -> Option<AreaId> {
        if self.has(self.focused, doc) {
            return Some(self.focused);
        }
        let all = self.all();
        all.iter()
            .find(|a| a.active == Some(doc))
            .or_else(|| all.iter().find(|a| a.tabs.contains(&doc)))
            .map(|a| a.id)
    }

    /// Shows a document in an area, in a new last tab if it has none there,
    /// and gives the area the focus.
    pub fn show(&mut self, area: AreaId, doc: DocId) {
        if let Some(a) = self.get_mut(area) {
            a.insert(doc, usize::MAX);
            a.active = Some(doc);
            self.focused = area;
        }
    }

    /// Adds a tab at a place of an area, without showing it.
    pub fn insert(&mut self, area: AreaId, doc: DocId, at: usize) {
        if let Some(a) = self.get_mut(area) {
            a.insert(doc, at);
        }
    }

    /// Shows no document in the area; its tabs stay.
    pub fn show_none(&mut self, area: AreaId) {
        if let Some(a) = self.get_mut(area) {
            a.active = None;
        }
    }

    /// Closes a tab. An area without tabs is closed: the other half of its
    /// cut takes the whole place, its own cuts kept.
    pub fn close(&mut self, area: AreaId, doc: DocId) {
        if let Some(a) = self.get_mut(area) {
            a.remove(doc);
            if a.tabs.is_empty() {
                self.close_area(area);
            }
        }
    }

    /// Closes the tabs of a document everywhere.
    pub fn close_everywhere(&mut self, doc: DocId) {
        let ids: Vec<AreaId> = self.all().iter().map(|a| a.id).collect();
        for id in ids {
            self.close(id, doc);
        }
    }

    fn close_area(&mut self, area: AreaId) {
        if let Some(neighbour) = self.root.remove(area)
            && self.focused == area
        {
            self.focused = neighbour;
        }
    }

    /// Cuts an area in two halves of the same size. The document goes to the
    /// new area, on the right or below, which gets the focus. The only tab of
    /// an area is shown in both, as `copy` if given.
    pub fn split(
        &mut self,
        area: AreaId,
        doc: DocId,
        axis: Axis,
        copy: Option<DocId>,
    ) -> Option<AreaId> {
        if !self.has(area, doc) {
            return None;
        }
        let (cut, new) = (self.next, self.next + 1);
        self.next += 2;
        let old = self.get_mut(area)?;
        let doc = if old.tabs.len() > 1 {
            old.remove(doc);
            doc
        } else {
            copy.unwrap_or(doc)
        };
        let second = Area {
            id: new,
            tabs: vec![doc],
            active: Some(doc),
        };
        self.root.cut(area, cut, axis, second);
        self.focused = new;
        Some(new)
    }

    /// Moves a tab to another area, or elsewhere in its own: before the tab
    /// now at `at`, or last. It is shown there; an area left empty closes.
    pub fn move_tab(&mut self, from: AreaId, doc: DocId, to: AreaId, at: Option<usize>) {
        if !self.has(from, doc) || self.get(to).is_none() {
            return;
        }
        let at = at.unwrap_or(usize::MAX);
        if from == to {
            if let Some(a) = self.get_mut(to)
                && let Some(old) = a.tabs.iter().position(|&d| d == doc)
            {
                a.tabs.remove(old);
                let at = if at > old { at.saturating_sub(1) } else { at };
                a.tabs.insert(at.min(a.tabs.len()), doc);
            }
        } else {
            self.insert(to, doc, at);
            self.close(from, doc);
        }
        self.show(to, doc);
    }

    /// The tree, with what `save` says of each area.
    pub fn shape<T>(&self, mut save: impl FnMut(&Area) -> T) -> Shape<T> {
        self.root.shape(&mut save)
    }

    /// Replaces the tree by a saved one. `open` gives the tabs of an area and
    /// the visible one; an area left without tabs is closed. The first area
    /// gets the focus. Returns whether there is any tab.
    pub fn restore<T>(
        &mut self,
        shape: &Shape<T>,
        mut open: impl FnMut(AreaId, &T) -> (Vec<DocId>, Option<DocId>),
    ) -> bool {
        // The identifiers go on: those of the former areas are not used again.
        let root = Node::restore(shape, &mut self.next, &mut open);
        let any = root.is_some();
        self.root = root.unwrap_or_else(|| {
            self.next += 1;
            Node::Area(Area {
                id: self.next - 1,
                tabs: Vec::new(),
                active: None,
            })
        });
        self.focused = self.root.edge(false);
        any
    }

    /// Rectangle of each area in `rect`, and the lines between them.
    pub fn rects(&self, rect: Rect) -> (Vec<(AreaId, Rect)>, Vec<Divider>) {
        let (mut areas, mut dividers) = (Vec::new(), Vec::new());
        self.root.place(rect, &mut areas, &mut dividers);
        (areas, dividers)
    }

    /// Puts the start of a dragged line at `start` (coordinate on its axis).
    pub fn drag(&mut self, divider: &Divider, start: f32) {
        self.root.drag(divider, start);
    }
}

impl Node {
    fn shape<T>(&self, save: &mut impl FnMut(&Area) -> T) -> Shape<T> {
        match self {
            Self::Area(a) => Shape::Area(save(a)),
            Self::Cut {
                axis,
                ratio,
                halves,
                ..
            } => Shape::Cut {
                axis: *axis,
                ratio: *ratio,
                halves: Box::new([halves[0].shape(save), halves[1].shape(save)]),
            },
        }
    }

    fn restore<T>(
        shape: &Shape<T>,
        next: &mut u64,
        open: &mut impl FnMut(AreaId, &T) -> (Vec<DocId>, Option<DocId>),
    ) -> Option<Self> {
        let id = *next;
        *next += 1;
        match shape {
            Shape::Area(saved) => {
                let (docs, active) = open(id, saved);
                let mut area = Area {
                    id,
                    tabs: Vec::new(),
                    active: None,
                };
                for doc in docs {
                    area.insert(doc, usize::MAX);
                }
                area.active = active.filter(|d| area.tabs.contains(d));
                (!area.tabs.is_empty()).then_some(Self::Area(area))
            }
            Shape::Cut {
                axis,
                ratio,
                halves,
            } => {
                let first = Self::restore(&halves[0], next, open);
                let second = Self::restore(&halves[1], next, open);
                match (first, second) {
                    (Some(first), Some(second)) => Some(Self::Cut {
                        id,
                        axis: *axis,
                        // The file can be edited by hand.
                        ratio: if ratio.is_finite() {
                            ratio.clamp(0.02, 0.98)
                        } else {
                            0.5
                        },
                        halves: Box::new([first, second]),
                    }),
                    (first, second) => first.or(second),
                }
            }
        }
    }

    fn collect<'a>(&'a self, out: &mut Vec<&'a Area>) {
        match self {
            Self::Area(a) => out.push(a),
            Self::Cut { halves, .. } => halves.iter().for_each(|h| h.collect(out)),
        }
    }

    fn find_mut(&mut self, area: AreaId) -> Option<&mut Area> {
        match self {
            Self::Area(a) => (a.id == area).then_some(a),
            Self::Cut { halves, .. } => halves.iter_mut().find_map(|h| h.find_mut(area)),
        }
    }

    fn is(&self, area: AreaId) -> bool {
        matches!(self, Self::Area(a) if a.id == area)
    }

    /// Area of this node nearest to its start or its end.
    fn edge(&self, last: bool) -> AreaId {
        match self {
            Self::Area(a) => a.id,
            Self::Cut { halves, .. } => halves[usize::from(last)].edge(last),
        }
    }

    /// Replaces the cut around an area by its other half. Returns the area
    /// next to the closed one; `None` if there was no such cut.
    fn remove(&mut self, area: AreaId) -> Option<AreaId> {
        let Self::Cut { halves, .. } = self else {
            return None;
        };
        let Some(gone) = halves.iter().position(|h| h.is(area)) else {
            return halves.iter_mut().find_map(|h| h.remove(area));
        };
        let neighbour = halves[1 - gone].edge(gone == 1);
        let empty = Self::Area(Area {
            id: area,
            tabs: Vec::new(),
            active: None,
        });
        *self = std::mem::replace(&mut halves[1 - gone], empty);
        Some(neighbour)
    }

    fn cut(&mut self, area: AreaId, id: u64, axis: Axis, second: Area) {
        match self {
            Self::Area(a) if a.id == area => {
                let first = Self::Area(Area {
                    id: a.id,
                    tabs: std::mem::take(&mut a.tabs),
                    active: a.active,
                });
                *self = Self::Cut {
                    id,
                    axis,
                    ratio: 0.5,
                    halves: Box::new([first, Self::Area(second)]),
                };
            }
            Self::Area(_) => {}
            Self::Cut { halves, .. } => {
                let half = usize::from(halves[0].find_mut(area).is_none());
                halves[half].cut(area, id, axis, second);
            }
        }
    }

    fn min_size(&self) -> Vec2 {
        match self {
            Self::Area(_) => MIN_SIZE,
            Self::Cut { axis, halves, .. } => {
                let (a, b) = (halves[0].min_size(), halves[1].min_size());
                match axis {
                    Axis::Horizontal => vec2(a.x + GAP + b.x, a.y.max(b.y)),
                    Axis::Vertical => vec2(a.x.max(b.x), a.y + GAP + b.y),
                }
            }
        }
    }

    fn place(&self, rect: Rect, areas: &mut Vec<(AreaId, Rect)>, dividers: &mut Vec<Divider>) {
        match self {
            Self::Area(a) => areas.push((a.id, rect)),
            Self::Cut {
                id,
                axis,
                ratio,
                halves,
            } => {
                let room = (axis.of(rect.size()) - GAP).max(0.0);
                let size = (room * ratio).round();
                let (first, line, second) = match axis {
                    Axis::Horizontal => {
                        let x = rect.left() + size;
                        (
                            Rect::from_min_max(rect.min, pos2(x, rect.bottom())),
                            Rect::from_min_max(pos2(x, rect.top()), pos2(x + GAP, rect.bottom())),
                            Rect::from_min_max(pos2(x + GAP, rect.top()), rect.max),
                        )
                    }
                    Axis::Vertical => {
                        let y = rect.top() + size;
                        (
                            Rect::from_min_max(rect.min, pos2(rect.right(), y)),
                            Rect::from_min_max(pos2(rect.left(), y), pos2(rect.right(), y + GAP)),
                            Rect::from_min_max(pos2(rect.left(), y + GAP), rect.max),
                        )
                    }
                };
                dividers.push(Divider {
                    cut: *id,
                    axis: *axis,
                    rect: line,
                    space: rect,
                });
                halves[0].place(first, areas, dividers);
                halves[1].place(second, areas, dividers);
            }
        }
    }

    fn drag(&mut self, divider: &Divider, start: f32) {
        let Self::Cut {
            id,
            axis,
            ratio,
            halves,
        } = self
        else {
            return;
        };
        if *id != divider.cut {
            halves.iter_mut().for_each(|h| h.drag(divider, start));
            return;
        }
        let room = axis.of(divider.space.size()) - GAP;
        let least = axis.of(halves[0].min_size());
        let most = room - axis.of(halves[1].min_size());
        // Not enough room for both: the line stays where it is.
        if least <= most {
            *ratio = (start - axis.at(divider.space.min)).clamp(least, most) / room;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: Rect = Rect {
        min: Pos2::ZERO,
        max: pos2(1005.0, 805.0),
    };

    fn with_tabs(docs: &[DocId]) -> Areas {
        let mut areas = Areas::default();
        for &d in docs {
            areas.show(0, d);
        }
        areas
    }

    fn rect_of(areas: &Areas, id: AreaId) -> Rect {
        let rects = areas.rects(VIEW).0;
        rects.iter().find(|(a, _)| *a == id).unwrap().1
    }

    /// The areas and the lines fill the view, without overlap.
    fn check_filled(areas: &Areas) {
        let (rects, dividers) = areas.rects(VIEW);
        let all: Vec<Rect> = rects
            .iter()
            .map(|r| r.1)
            .chain(dividers.iter().map(|d| d.rect))
            .collect();
        let surface: f32 = all.iter().map(|r| r.area()).sum();
        assert!((surface - VIEW.area()).abs() < 1.0);
        for (i, a) in all.iter().enumerate() {
            assert!(VIEW.contains_rect(*a));
            for b in &all[i + 1..] {
                assert!(!a.shrink(0.1).intersects(b.shrink(0.1)));
            }
        }
    }

    #[test]
    fn a_split_takes_the_tab_away() {
        let mut areas = with_tabs(&[1, 2, 3]);
        let new = areas.split(0, 2, Axis::Horizontal, None).unwrap();
        assert_eq!(areas.get(0).unwrap().tabs(), [1, 3]);
        assert_eq!(areas.get(0).unwrap().active(), Some(3));
        assert_eq!(areas.focused().id, new);
        assert_eq!(areas.focused().tabs(), [2]);
        assert_eq!(rect_of(&areas, 0).width(), 500.0);
        assert_eq!(rect_of(&areas, new).left(), 505.0);
        check_filled(&areas);
    }

    #[test]
    fn the_only_tab_is_shown_twice() {
        let mut areas = with_tabs(&[1]);
        let below = areas.split(0, 1, Axis::Vertical, None).unwrap();
        assert_eq!(areas.count(1), 2);
        assert!(areas.shows(0, 1) && areas.shows(below, 1));
        assert_eq!(rect_of(&areas, below).top(), 405.0);
        // Documentation: the new area gets a page of its own.
        areas.split(0, 1, Axis::Vertical, Some(9)).unwrap();
        assert_eq!(areas.focused().tabs(), [9]);
        assert_eq!(areas.count(1), 2);
    }

    #[test]
    fn closing_an_area_keeps_the_other_cuts() {
        let mut areas = with_tabs(&[1]);
        let right = areas.split(0, 1, Axis::Horizontal, Some(2)).unwrap();
        let below = areas.split(right, 2, Axis::Vertical, Some(3)).unwrap();
        let corner = areas.split(below, 3, Axis::Horizontal, Some(4)).unwrap();
        let divider = areas.rects(VIEW).1[1];
        assert_eq!(divider.axis, Axis::Vertical);
        areas.drag(&divider, 200.0);
        let before = rect_of(&areas, right).height();
        check_filled(&areas);

        // The left area goes: the right half takes the whole view.
        areas.close(0, 1);
        assert!(areas.get(0).is_none());
        assert_eq!(rect_of(&areas, right).width(), VIEW.width());
        assert_eq!(rect_of(&areas, right).height(), before);
        assert_eq!(rect_of(&areas, corner).width(), 500.0);
        check_filled(&areas);

        areas.close(right, 2);
        assert_eq!(rect_of(&areas, below).height(), VIEW.height());
        areas.close(corner, 4);
        assert_eq!(rect_of(&areas, below), VIEW);
        assert!(!areas.is_split());
        // The last area stays, empty.
        areas.close(below, 3);
        assert!(areas.focused().tabs().is_empty());
        assert_eq!(areas.focused().active(), None);
    }

    #[test]
    fn the_focus_goes_to_the_neighbour() {
        let mut areas = with_tabs(&[1]);
        let b = areas.split(0, 1, Axis::Horizontal, Some(2)).unwrap();
        let c = areas.split(b, 2, Axis::Horizontal, Some(3)).unwrap();
        areas.focus(0);
        areas.close(0, 1);
        assert_eq!(areas.focused().id, b);
        areas.focus(c);
        areas.close(c, 3);
        assert_eq!(areas.focused().id, b);
        // Unknown area: nothing changes.
        areas.focus(99);
        assert_eq!(areas.focused().id, b);
    }

    #[test]
    fn moving_tabs() {
        let mut areas = with_tabs(&[1, 2, 3]);
        // In the same area: before the tab at this place.
        areas.move_tab(0, 1, 0, Some(2));
        assert_eq!(areas.get(0).unwrap().tabs(), [2, 1, 3]);
        areas.move_tab(0, 3, 0, Some(0));
        assert_eq!(areas.get(0).unwrap().tabs(), [3, 2, 1]);
        areas.move_tab(0, 3, 0, None);
        assert_eq!(areas.get(0).unwrap().tabs(), [2, 1, 3]);

        let right = areas.split(0, 3, Axis::Horizontal, None).unwrap();
        areas.move_tab(0, 1, right, Some(0));
        assert_eq!(areas.get(right).unwrap().tabs(), [1, 3]);
        assert!(areas.shows(right, 1));
        assert_eq!(areas.focused().id, right);
        // The last tab closes its area.
        areas.move_tab(0, 2, right, None);
        assert_eq!(areas.focused().tabs(), [1, 3, 2]);
        assert!(!areas.is_split());
    }

    #[test]
    fn moving_to_an_area_that_has_the_document() {
        let mut areas = with_tabs(&[1]);
        let right = areas.split(0, 1, Axis::Horizontal, None).unwrap();
        areas.move_tab(0, 1, right, Some(0));
        assert_eq!(areas.focused().tabs(), [1]);
        assert!(!areas.is_split());
    }

    #[test]
    fn closing_a_document_everywhere() {
        let mut areas = with_tabs(&[1]);
        areas.split(0, 1, Axis::Horizontal, None).unwrap();
        areas.show(0, 2);
        areas.close_everywhere(1);
        assert_eq!(areas.count(1), 0);
        assert_eq!(areas.focused().id, 0);
        assert_eq!(rect_of(&areas, 0), VIEW);
    }

    #[test]
    fn an_open_document_is_found_where_it_is_visible() {
        let mut areas = with_tabs(&[1, 2]);
        let right = areas.split(0, 2, Axis::Horizontal, None).unwrap();
        areas.show(0, 2);
        areas.show(0, 1);
        areas.show(0, 3);
        areas.focus(0);
        assert_eq!(areas.holder(2), Some(0));
        let last = areas.split(0, 3, Axis::Vertical, None).unwrap();
        areas.show(0, 1);
        areas.focus(last);
        assert_eq!(areas.holder(2), Some(right));
        assert_eq!(areas.holder(8), None);
    }

    #[test]
    fn a_saved_tree_comes_back() {
        let mut areas = with_tabs(&[1, 2]);
        let right = areas.split(0, 2, Axis::Horizontal, None).unwrap();
        areas.split(right, 2, Axis::Vertical, Some(3)).unwrap();
        let divider = areas.rects(VIEW).1[0];
        areas.drag(&divider, 300.0);
        let save = |a: &Area| (a.tabs().to_vec(), a.active());
        let shape = areas.shape(save);
        let places =
            |areas: &Areas| -> Vec<Rect> { areas.rects(VIEW).0.iter().map(|r| r.1).collect() };

        let mut back = with_tabs(&[8]);
        assert!(back.restore(&shape, |_, a| a.clone()));
        assert_eq!(back.shape(save), shape);
        assert_eq!(places(&back), places(&areas));
        // New identifiers, all different.
        let mut ids: Vec<_> = back.all().iter().map(|a| a.id).collect();
        ids.dedup();
        assert!(ids.len() == 3 && !ids.contains(&0));
        assert_eq!(back.focused().id, ids[0]);

        // The document 2 is gone: its area too.
        back.restore(&shape, |_, (tabs, active)| {
            let tabs = tabs.iter().copied().filter(|&d| d != 2).collect();
            (tabs, *active)
        });
        assert_eq!(back.all().len(), 2);
        check_filled(&back);

        // Nothing left: one empty area.
        assert!(!back.restore(&shape, |_, _| (Vec::new(), None)));
        assert_eq!(places(&back), [VIEW]);
        assert!(back.focused().tabs().is_empty());
    }

    #[test]
    fn a_line_leaves_room_for_every_area() {
        let mut areas = with_tabs(&[1]);
        let b = areas.split(0, 1, Axis::Horizontal, Some(2)).unwrap();
        areas.split(b, 2, Axis::Horizontal, Some(3)).unwrap();
        let divider = areas.rects(VIEW).1[0];
        areas.drag(&divider, 5000.0);
        assert_eq!(rect_of(&areas, 0).width(), 1000.0 - 2.0 * MIN_SIZE.x - GAP);
        areas.drag(&divider, -50.0);
        assert_eq!(rect_of(&areas, 0).width(), MIN_SIZE.x);
        check_filled(&areas);
    }
}
