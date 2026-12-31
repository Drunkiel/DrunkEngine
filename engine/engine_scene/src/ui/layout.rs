//! Decides where the elements of a canvas are.

use std::collections::HashMap;

use bevy_ecs::{component::Component, entity::Entity, world::World};
use glam::{Mat4, Vec2, Vec3, Vec4, vec2};

use super::{
    AspectMode, AspectRatioFitter, Canvas, CanvasScaler, ContentSizeFitter, Dropdown,
    FillDirection, GridConstraint, GridLayoutGroup, HorizontalLayoutGroup, Image, InputField,
    LayoutElement, Mask, RectMask2D, RectTransform, RenderMode, SafeArea, ScrollRect, Scrollbar,
    Slider, Text, TextAnchor, Toggle, VerticalLayoutGroup, events,
    text::{TextSystem, text_size},
};
use crate::{
    GameObject, ObjectId, Scene,
    assets::Assets,
    components::{Color, Transform},
};

/// Pixels of a sprite per unit of a canvas, with 100 pixels per unit in its settings.
const REFERENCE_PIXELS_PER_UNIT: f32 = 100.0;

/// Where an element of a canvas is.
#[derive(Clone, Copy, Debug)]
pub struct Element {
    pub entity: Entity,
    /// From the element, with its pivot at the origin, to where the canvas is.
    pub matrix: Mat4,
    /// The bottom left corner relative to the pivot.
    pub min: Vec2,
    /// The top right corner relative to the pivot.
    pub max: Vec2,
    /// The masks above the element, as an index in [`Layout::clips`].
    pub clip: usize,
}

impl Element {
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// Bottom left, bottom right, top right, top left.
    pub fn corners(&self) -> [Vec3; 4] {
        let (min, max) = (self.min, self.max);
        [min, vec2(max.x, min.y), max, vec2(min.x, max.y)]
            .map(|corner| self.matrix.transform_point3(corner.extend(0.0)))
    }
}

/// Where the masks above an element let it be seen.
#[derive(Clone, Debug, Default)]
pub struct Clip {
    /// An element is visible where the distance to all of these planes is not negative.
    pub planes: Vec<Vec4>,
    /// Planes whose distance is how opaque an element is, up to 1.
    pub fades: Vec<Vec4>,
    /// The element whose image is the mask, as an index in [`Layout::elements`].
    pub mask: Option<usize>,
}

/// What a text shows instead of its own contents.
#[derive(Clone, Debug)]
pub(crate) struct TextOverride {
    pub text: String,
    pub field: Option<FieldView>,
}

/// How the text of an input field is shown.
#[derive(Clone, Debug)]
pub(crate) struct FieldView {
    pub is_multi_line: bool,
    /// How far the text is moved to the left and up.
    pub scroll: Vec2,
    /// The letter before which writing goes on, if that is shown.
    pub caret: Option<usize>,
    pub caret_width: f32,
    pub caret_color: Color,
    /// The first letter, and the one after the last.
    pub selection: Option<(usize, usize)>,
    pub selection_color: Color,
}

/// The visible elements of a canvas. Later ones are in front.
#[derive(Debug, Default)]
pub struct Layout {
    pub elements: Vec<Element>,
    /// One for every combination of masks. The first one is empty.
    pub clips: Vec<Clip>,
    /// Colors that images get from buttons and other controls. White ones are left out.
    pub(crate) tints: HashMap<Entity, Color>,
    pub(crate) texts: HashMap<Entity, TextOverride>,
}

impl Layout {
    pub fn get(&self, entity: Entity) -> Option<&Element> {
        self.elements.iter().find(|e| e.entity == entity)
    }
}

/// The canvas that an object belongs to: the topmost one above it, or itself.
pub fn canvas_of(scene: &Scene, id: ObjectId) -> Option<ObjectId> {
    std::iter::successors(Some(id), |id| scene.parent(*id))
        .filter(|id| scene.component::<Canvas>(*id).is_some())
        .last()
}

/// Whether the canvas above it decides where the object is.
pub fn is_element(scene: &Scene, id: ObjectId) -> bool {
    scene.component::<RectTransform>(id).is_some()
        && scene
            .parent(id)
            .is_some_and(|parent| canvas_of(scene, parent).is_some())
}

/// Whether a layout group decides where an element is.
pub fn is_in_layout_group(scene: &Scene, id: ObjectId) -> bool {
    let Some(parent) = scene.parent(id) else {
        return false;
    };
    let has_group = scene.component::<HorizontalLayoutGroup>(parent).is_some()
        || scene.component::<VerticalLayoutGroup>(parent).is_some()
        || scene.component::<GridLayoutGroup>(parent).is_some();
    let element = scene.component::<LayoutElement>(id);
    has_group && element.is_none_or(|element| !element.ignore_layout)
}

/// The size of a canvas on the screen in its own units, and the matrix from there to
/// pixels, which count from the bottom left corner.
pub fn screen_matrix(scaler: Option<&CanvasScaler>, screen: Vec2) -> (Vec2, Mat4) {
    let scale = scaler.map_or(1.0, |scaler| scaler.scale(screen));
    let matrix =
        Mat4::from_translation((screen / 2.0).extend(0.0)) * Mat4::from_scale(Vec3::splat(scale));
    (screen / scale, matrix)
}

/// Places the elements of a canvas. `screen` is the size of the screen in pixels, and
/// `matrix` is that of the object with the canvas; only one of them is used, depending on
/// the mode of the canvas.
pub fn layout_canvas(scene: &Scene, canvas: Entity, matrix: Mat4, screen: Vec2) -> Layout {
    let mut text = scene.world().resource::<super::TextCache>().lock();
    place_canvas(scene, &mut text, canvas, matrix, screen)
}

pub(crate) fn place_canvas(
    scene: &Scene,
    text: &mut TextSystem,
    canvas: Entity,
    matrix: Mat4,
    screen: Vec2,
) -> Layout {
    let world = scene.world();
    let is_in_world = world
        .get::<Canvas>(canvas)
        .is_some_and(|canvas| canvas.render_mode == RenderMode::WorldSpace);
    let (rect, matrix) = if is_in_world {
        let rect = world.get::<RectTransform>(canvas);
        let rect = rect.copied().unwrap_or_default();
        (Rect::new(rect.pivot, rect.size_delta), matrix)
    } else {
        let (size, matrix) = screen_matrix(world.get(canvas), screen);
        (Rect::new(Vec2::splat(0.5), size), matrix)
    };
    let mut layouter = Layouter {
        scene,
        world,
        assets: world.resource::<Assets>(),
        text,
        layout: Layout {
            elements: Vec::new(),
            clips: vec![Clip::default()],
            tints: HashMap::new(),
            texts: HashMap::new(),
        },
        anchors: Vec::new(),
        hidden: Vec::new(),
        popups: events::popups(scene),
        postponed: Vec::new(),
    };
    layouter.add(canvas, matrix, rect, 0);
    while let Some((entity, matrix, rect)) = layouter.postponed.pop() {
        layouter.add_child(entity, matrix, rect, None, 0);
    }
    layouter.layout
}

/// The rectangle of an element relative to its pivot.
#[derive(Clone, Copy)]
struct Rect {
    pivot: Vec2,
    size: Vec2,
}

impl Rect {
    fn new(pivot: Vec2, size: Vec2) -> Self {
        Self { pivot, size }
    }

    fn min(&self) -> Vec2 {
        -self.pivot * self.size
    }
}

/// What a layout group decides about an element: the top left corner within the
/// parent, with Y down, and the size.
type Slot = (Vec2, Vec2);

/// The fields that horizontal and vertical groups have in common. The main axis is the
/// one along which elements are placed.
struct Group<'a> {
    entity: Entity,
    is_vertical: bool,
    padding_min: Vec2,
    padding_max: Vec2,
    spacing: f32,
    alignment: TextAnchor,
    control: [bool; 2],
    expand: [bool; 2],
    children: &'a [Entity],
}

struct Layouter<'a> {
    scene: &'a Scene,
    world: &'a World,
    assets: &'a Assets,
    text: &'a mut TextSystem,
    layout: Layout,
    /// Anchors that a slider has set: the element, the axis, and both ends.
    anchors: Vec<(Entity, usize, f32, f32)>,
    /// Elements that a control hides.
    hidden: Vec<Entity>,
    /// Elements in front of all others, which masks do not hide.
    popups: Vec<Entity>,
    /// Those of them that are not placed yet, with their parents.
    postponed: Vec<(Entity, Mat4, Rect)>,
}

impl Layouter<'_> {
    fn get<T: Component>(&self, entity: Entity) -> Option<&T> {
        self.world.get(entity)
    }

    fn add(&mut self, entity: Entity, matrix: Mat4, rect: Rect, clip: usize) {
        let index = self.layout.elements.len();
        let text = self.layout.texts.get(&entity);
        let own_clip = if text.is_some_and(|text| text.field.is_some()) {
            // What is written in a field stays within it. The caret can be at its edge.
            self.add_mask(matrix, rect, -1.0, Vec2::ZERO, clip)
        } else {
            clip
        };
        self.layout.elements.push(Element {
            entity,
            matrix,
            min: rect.min(),
            max: rect.min() + rect.size,
            clip: own_clip,
        });
        self.add_controls(entity);
        let mut clip = clip;
        if let Some(mask) = self.get::<RectMask2D>(entity) {
            let (padding, softness) = (mask.padding, mask.softness);
            clip = self.add_mask(matrix, rect, padding, softness, clip);
        }
        if self.get::<Mask>(entity).is_some() && self.get::<Image>(entity).is_some() {
            let new = self.add_mask(matrix, rect, 0.0, Vec2::ZERO, clip);
            if new != clip {
                self.layout.clips[new].mask = Some(index);
            }
            clip = new;
        }
        let children = self.scene.children(entity);
        let slots = self.group_slots(entity, rect.size);
        for (index, child) in children.iter().enumerate() {
            let is_active = self.get::<GameObject>(*child).is_some_and(|o| o.active);
            if !is_active || self.hidden.contains(child) {
                continue;
            }
            if self.popups.contains(child) {
                self.postponed.push((*child, matrix, rect));
                continue;
            }
            let slot = slots.as_ref().and_then(|slots| slots[index]);
            self.add_child(*child, matrix, rect, slot, clip);
        }
    }

    fn add_child(
        &mut self,
        entity: Entity,
        parent_matrix: Mat4,
        parent: Rect,
        slot: Option<Slot>,
        clip: usize,
    ) {
        let transform = self.get::<Transform>(entity).copied().unwrap_or_default();
        let Some(mut rect_transform) = self.get::<RectTransform>(entity).copied() else {
            // An object that only holds others together.
            let rect = Rect::new(Vec2::splat(0.5), parent.size);
            self.add(entity, parent_matrix * transform.matrix(), rect, clip);
            return;
        };
        for (_, axis, min, max) in self.anchors.iter().filter(|(e, ..)| *e == entity) {
            rect_transform.anchor_min[*axis] = *min;
            rect_transform.anchor_max[*axis] = *max;
        }
        let pivot = rect_transform.pivot;
        let (mut size, mut position) = match slot {
            Some((corner, size)) => {
                // From the top left corner of the parent to its bottom left corner.
                let bottom = parent.size.y - corner.y - size.y;
                (size, vec2(corner.x, bottom) + pivot * size)
            }
            None => {
                let min = rect_transform.anchor_min * parent.size;
                let max = rect_transform.anchor_max * parent.size;
                let size = max - min + rect_transform.size_delta;
                let place = min + (max - min) * pivot;
                (size, place + rect_transform.anchored_position)
            }
        };
        if slot.is_none()
            && let Some(fitter) = self.get::<ContentSizeFitter>(entity)
        {
            let (fit_width, fit_height) = (fitter.fit_width, fitter.fit_height);
            if fit_width {
                size.x = self.preferred(entity, 0, None);
            }
            if fit_height {
                size.y = self.preferred(entity, 1, Some(size.x));
            }
        }
        if slot.is_none() {
            self.fit(entity, parent.size, pivot, &mut size, &mut position);
        }
        size = size.max(Vec2::ZERO);
        position += parent.min();
        let matrix = parent_matrix
            * Mat4::from_scale_rotation_translation(
                transform.scale,
                transform.quaternion(),
                position.extend(0.0),
            );
        self.add(entity, matrix, Rect::new(pivot, size), clip);
    }

    /// Changes the size, and the place of the pivot in the parent, to keep proportions or to
    /// stay within the safe area.
    fn fit(&self, entity: Entity, parent: Vec2, pivot: Vec2, size: &mut Vec2, position: &mut Vec2) {
        if let Some(area) = self.get::<SafeArea>(entity) {
            let margin = vec2(area.horizontal_margin, area.vertical_margin);
            *size = parent * (Vec2::ONE - 2.0 * margin.clamp(Vec2::ZERO, Vec2::splat(0.49)));
            if area.max_aspect_ratio > 0.0 {
                size.x = size.x.min(size.y * area.max_aspect_ratio);
            }
            *position = parent / 2.0 + (pivot - 0.5) * *size;
        }
        let Some(fitter) = self.get::<AspectRatioFitter>(entity) else {
            return;
        };
        let ratio = fitter.aspect_ratio.max(1e-3);
        let covers = match fitter.aspect_mode {
            AspectMode::None => return,
            AspectMode::WidthControlsHeight => {
                size.y = size.x / ratio;
                return;
            }
            AspectMode::HeightControlsWidth => {
                size.x = size.y * ratio;
                return;
            }
            AspectMode::FitInParent => false,
            AspectMode::EnvelopeParent => true,
        };
        let is_wider = parent.x > parent.y * ratio;
        *size = if is_wider == covers {
            vec2(parent.x, parent.x / ratio)
        } else {
            vec2(parent.y * ratio, parent.y)
        };
        *position = parent / 2.0 + (pivot - 0.5) * *size;
    }

    /// Lets controls change the elements they refer to.
    fn add_controls(&mut self, entity: Entity) {
        if let Some((graphic, color)) = events::tint(self.scene, entity)
            && color != Color::WHITE
        {
            self.layout.tints.insert(graphic, color);
        }
        if let Some(slider) = self.get::<Slider>(entity) {
            let value = slider.normalized_value();
            let (axis, start, end) = match slider.direction {
                FillDirection::LeftToRight => (0, 0.0, value),
                FillDirection::RightToLeft => (0, 1.0 - value, 1.0),
                FillDirection::BottomToTop => (1, 0.0, value),
                FillDirection::TopToBottom => (1, 1.0 - value, 1.0),
            };
            let handle = if slider.direction.is_reversed() {
                start
            } else {
                end
            };
            let find = |id: Option<ObjectId>| id.and_then(|id| self.scene.entity(id));
            let fill_rect = find(slider.fill_rect.get());
            let handle_rect = find(slider.handle_rect.get());
            self.anchors
                .extend(fill_rect.map(|entity| (entity, axis, start, end)));
            self.anchors
                .extend(handle_rect.map(|entity| (entity, axis, handle, handle)));
        }
        if let Some(scrollbar) = self.get::<Scrollbar>(entity)
            && let Some(id) = scrollbar.handle_rect.get()
        {
            let axis = usize::from(scrollbar.direction.is_vertical());
            let [start, end] = scrollbar.handle();
            let handle = self.scene.entity(id);
            self.anchors
                .extend(handle.map(|entity| (entity, axis, start, end)));
        }
        if let Some(scroll) = self.get::<ScrollRect>(entity)
            && scroll.auto_hide_scrollbars
        {
            for bar in [scroll.horizontal_scrollbar, scroll.vertical_scrollbar] {
                let bar = bar.get().and_then(|id| self.scene.entity(id));
                let is_full = |bar: &Entity| {
                    self.get::<Scrollbar>(*bar)
                        .is_some_and(|bar| bar.size > 0.999)
                };
                self.hidden.extend(bar.filter(is_full));
            }
        }
        if let Some(field) = self.world.get::<InputField>(entity) {
            let find = |id: Option<ObjectId>| id.and_then(|id| self.scene.entity(id));
            if !field.text.is_empty() {
                self.hidden.extend(find(field.placeholder.get()));
            }
            if let Some(text) = find(field.text_component.get()) {
                let shown = TextOverride {
                    text: field.displayed(),
                    field: Some(events::field_view(self.scene, entity, field)),
                };
                self.layout.texts.insert(text, shown);
            }
        }
        if let Some(dropdown) = self.get::<Dropdown>(entity)
            && let Some(id) = dropdown.caption_text.get()
            && let Some(caption) = self.scene.entity(id)
        {
            let shown = TextOverride {
                text: dropdown.chosen().to_owned(),
                field: None,
            };
            self.layout.texts.insert(caption, shown);
        }
        if let Some(toggle) = self.get::<Toggle>(entity)
            && !toggle.is_on
            && let Some(id) = toggle.checkmark.get()
        {
            self.hidden.extend(self.scene.entity(id));
        }
    }

    fn add_mask(
        &mut self,
        matrix: Mat4,
        rect: Rect,
        padding: f32,
        softness: Vec2,
        clip: usize,
    ) -> usize {
        let inverse = matrix.inverse();
        if !inverse.is_finite() {
            return clip;
        }
        let min = rect.min() + padding;
        let max = rect.min() + rect.size - padding;
        let mut clip = self.layout.clips[clip].clone();
        for (axis, row) in [inverse.row(0), inverse.row(1)].into_iter().enumerate() {
            for plane in [row - Vec4::W * min[axis], Vec4::W * max[axis] - row] {
                clip.planes.push(plane);
                if softness[axis] > 0.0 {
                    clip.fades.push(plane / softness[axis]);
                }
            }
        }
        self.layout.clips.push(clip);
        self.layout.clips.len() - 1
    }

    /// The size that an element would like to have.
    fn preferred(&mut self, entity: Entity, axis: usize, width: Option<f32>) -> f32 {
        let element = self.get::<LayoutElement>(entity);
        let wish = element.map(|e| [e.preferred_width, e.preferred_height][axis]);
        let min = element.map_or(0.0, |e| [e.min_width, e.min_height][axis]);
        if let Some(wish) = wish.filter(|wish| *wish >= 0.0) {
            return wish.max(min);
        }
        self.contents_size(entity, axis, width).max(min)
    }

    fn contents_size(&mut self, entity: Entity, axis: usize, width: Option<f32>) -> f32 {
        if let Some(group) = self.group(entity) {
            return self.group_size(&group, axis, width);
        }
        if let Some(grid) = self.get::<GridLayoutGroup>(entity) {
            let count = self.layout_children(entity).count();
            let padding_x = grid.padding_left + grid.padding_right;
            let [columns, rows] = grid_counts(grid, count, width.map(|w| w - padding_x));
            let (count, padding) = if axis == 0 {
                (columns, padding_x)
            } else {
                (rows, grid.padding_top + grid.padding_bottom)
            };
            let count = count as f32;
            return count * grid.cell_size[axis]
                + (count - 1.0).max(0.0) * grid.spacing[axis]
                + padding;
        }
        if let Some(text) = self.world.get::<Text>(entity) {
            let width = width.filter(|_| axis == 1);
            let shown = self.layout.texts.get(&entity);
            let is_rich = text.rich_text && shown.is_none_or(|shown| shown.field.is_none());
            let shown = shown.map_or(&text.text, |shown| &shown.text);
            return text_size(self.text, self.assets, text, shown, is_rich, width)[axis];
        }
        let sprite = self
            .get::<Image>(entity)
            .and_then(|image| image.sprite.get(self.assets));
        sprite.map_or(0.0, |sprite| {
            sprite.size()[axis] * REFERENCE_PIXELS_PER_UNIT
        })
    }

    // Layout groups

    /// The children that a layout group places.
    fn layout_children(&self, entity: Entity) -> impl Iterator<Item = Entity> {
        let children = self.scene.children(entity).iter().copied();
        children.filter(|child| self.is_placed_by_group(*child))
    }

    fn is_placed_by_group(&self, child: Entity) -> bool {
        self.get::<RectTransform>(child).is_some()
            && self.get::<GameObject>(child).is_some_and(|o| o.active)
            && !self.hidden.contains(&child)
            && self
                .get::<LayoutElement>(child)
                .is_none_or(|element| !element.ignore_layout)
    }

    fn group(&self, entity: Entity) -> Option<Group<'static>> {
        macro_rules! group {
            ($type:ty, $is_vertical:literal) => {
                if let Some(group) = self.get::<$type>(entity) {
                    return Some(Group {
                        entity,
                        is_vertical: $is_vertical,
                        padding_min: vec2(group.padding_left, group.padding_top),
                        padding_max: vec2(group.padding_right, group.padding_bottom),
                        spacing: group.spacing,
                        alignment: group.child_alignment,
                        control: [group.control_child_width, group.control_child_height],
                        expand: [group.expand_child_width, group.expand_child_height],
                        children: &[],
                    });
                }
            };
        }
        group!(HorizontalLayoutGroup, false);
        group!(VerticalLayoutGroup, true);
        None
    }

    /// The size of a child before free space is distributed.
    fn child_size(
        &mut self,
        group: &Group<'_>,
        child: Entity,
        axis: usize,
        width: Option<f32>,
    ) -> f32 {
        if group.control[axis] {
            return self.preferred(child, axis, width);
        }
        let rect = self.get::<RectTransform>(child);
        rect.map_or(0.0, |rect| rect.size_delta[axis].max(0.0))
    }

    fn group_size(&mut self, group: &Group<'_>, axis: usize, width: Option<f32>) -> f32 {
        let children: Vec<_> = self.layout_children(group.entity).collect();
        let padding = group.padding_min[axis] + group.padding_max[axis];
        let inner_width = width.map(|w| w - group.padding_min.x - group.padding_max.x);
        let is_main = axis == usize::from(group.is_vertical);
        let mut size: f32 = 0.0;
        for child in &children {
            // How wide the children of a horizontal group become is not known here.
            let width = inner_width.filter(|_| group.is_vertical);
            let child = self.child_size(group, *child, axis, width);
            size = if is_main {
                size + child
            } else {
                size.max(child)
            };
        }
        if is_main {
            size += group.spacing * children.len().saturating_sub(1) as f32;
        }
        size + padding
    }

    /// Where the children of a layout group are, in the order of the hierarchy.
    fn group_slots(&mut self, entity: Entity, size: Vec2) -> Option<Vec<Option<Slot>>> {
        let all = self.scene.children(entity);
        let slots = if let Some(group) = self.group(entity) {
            let children: Vec<_> = self.layout_children(entity).collect();
            self.line_slots(
                &Group {
                    children: &children,
                    ..group
                },
                size,
            )
        } else {
            let grid = self.get::<GridLayoutGroup>(entity)?;
            grid_slots(grid, self.layout_children(entity).count(), size)
        };
        let mut slots = slots.into_iter();
        let place = |child: &Entity| {
            self.is_placed_by_group(*child)
                .then(|| slots.next())
                .flatten()
        };
        Some(all.iter().map(place).collect())
    }

    fn line_slots(&mut self, group: &Group<'_>, size: Vec2) -> Vec<Slot> {
        let main = usize::from(group.is_vertical);
        let cross = 1 - main;
        let inner = size - group.padding_min - group.padding_max;
        let alignment = group.alignment.factors();
        let count = group.children.len();

        // Widths have to be known before heights, because of texts with several lines.
        let mut sizes = vec![Vec2::ZERO; count];
        // Along the main axis, slots can be larger than what is in them.
        let mut lengths = vec![0.0; count];
        for axis in [0, 1] {
            for (index, child) in group.children.iter().enumerate() {
                let width = (axis == 1).then_some(sizes[index].x);
                sizes[index][axis] = self.child_size(group, *child, axis, width);
                if axis == cross && group.control[axis] {
                    let flexible = self.flexible(*child, axis);
                    let limit = inner[axis].max(0.0);
                    sizes[index][axis] = if group.expand[axis] || flexible > 0.0 {
                        limit
                    } else {
                        sizes[index][axis].min(limit)
                    };
                }
            }
            if axis == main {
                self.distribute(group, inner[main], &mut sizes, &mut lengths);
            }
        }

        let used = lengths.iter().sum::<f32>() + group.spacing * count.saturating_sub(1) as f32;
        let mut position = group.padding_min[main] + (inner[main] - used) * alignment[main];
        let mut slots = Vec::with_capacity(count);
        for (size, length) in sizes.into_iter().zip(lengths) {
            let mut corner = Vec2::ZERO;
            corner[main] = position + (length - size[main]) * alignment[main];
            corner[cross] =
                group.padding_min[cross] + (inner[cross] - size[cross]) * alignment[cross];
            slots.push((corner, size));
            position += length + group.spacing;
        }
        slots
    }

    fn flexible(&self, entity: Entity, axis: usize) -> f32 {
        let element = self.get::<LayoutElement>(entity);
        element.map_or(0.0, |e| {
            [e.flexible_width, e.flexible_height][axis].max(0.0)
        })
    }

    /// Divides what is left of the main axis, or takes away what is missing.
    fn distribute(
        &self,
        group: &Group<'_>,
        available: f32,
        sizes: &mut [Vec2],
        lengths: &mut [f32],
    ) {
        let main = usize::from(group.is_vertical);
        let spacing = group.spacing * sizes.len().saturating_sub(1) as f32;
        let used: f32 = sizes.iter().map(|size| size[main]).sum();
        let free = available - spacing - used;
        let weights: Vec<f32> = group
            .children
            .iter()
            .map(|child| {
                let flexible = self.flexible(*child, main);
                if group.expand[main] {
                    flexible.max(1.0)
                } else if group.control[main] {
                    flexible
                } else {
                    0.0
                }
            })
            .collect();
        let total: f32 = weights.iter().sum();
        let min = |child: Entity| {
            let element = self.get::<LayoutElement>(child);
            element.map_or(0.0, |e| [e.min_width, e.min_height][main].max(0.0))
        };
        let shrinkable: f32 = group
            .children
            .iter()
            .zip(sizes.iter())
            .map(|(child, size)| (size[main] - min(*child)).max(0.0))
            .sum();
        for (index, child) in group.children.iter().enumerate() {
            let size = &mut sizes[index][main];
            lengths[index] = *size;
            if free > 0.0 && total > 0.0 {
                lengths[index] += free * weights[index] / total;
            } else if free < 0.0 && group.control[main] && shrinkable > 0.0 {
                let share = (*size - min(*child)).max(0.0) / shrinkable;
                lengths[index] = (*size + free * share).max(min(*child));
            }
            if group.control[main] {
                *size = lengths[index];
            }
        }
    }
}

/// Columns and rows. `width` is without the padding.
fn grid_counts(grid: &GridLayoutGroup, count: usize, width: Option<f32>) -> [usize; 2] {
    let limit = usize::try_from(grid.constraint_count).unwrap_or(1).max(1);
    let columns = match grid.constraint {
        GridConstraint::FixedColumnCount => limit,
        GridConstraint::FixedRowCount => count.div_ceil(limit),
        GridConstraint::Flexible => match width {
            Some(width) => {
                let step = (grid.cell_size.x + grid.spacing.x).max(1e-3);
                ((width + grid.spacing.x + 1e-3) / step).floor().max(1.0) as usize
            }
            None => count,
        },
    };
    let columns = columns.clamp(1, count.max(1));
    [columns, count.div_ceil(columns)]
}

fn grid_slots(grid: &GridLayoutGroup, count: usize, size: Vec2) -> Vec<Slot> {
    let padding = vec2(grid.padding_left, grid.padding_top);
    let inner = size - padding - vec2(grid.padding_right, grid.padding_bottom);
    let [columns, rows] = grid_counts(grid, count, Some(inner.x));
    let step = grid.cell_size + grid.spacing;
    let used = vec2(columns as f32, rows as f32) * step - grid.spacing;
    let start = padding + (inner - used) * grid.child_alignment.factors();
    (0..count)
        .map(|index| {
            let cell = vec2((index % columns) as f32, (index / columns) as f32);
            (start + cell * step, grid.cell_size)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::ComponentRegistry;

    const SCREEN: Vec2 = vec2(800.0, 600.0);

    struct Ui {
        scene: Scene,
        canvas: ObjectId,
    }

    impl Ui {
        fn new() -> Self {
            let registry = Arc::new(ComponentRegistry::with_engine_components());
            let mut scene = Scene::new(registry);
            let canvas = scene.create("Canvas", None);
            scene.add_component(canvas, super::super::CANVAS);
            Self { scene, canvas }
        }

        fn add(&mut self, parent: ObjectId, rect: RectTransform) -> ObjectId {
            let id = self.scene.create("Element", Some(parent));
            self.insert(id, rect);
            id
        }

        fn insert(&mut self, id: ObjectId, component: impl Component) {
            let entity = self.scene.entity(id).unwrap();
            self.scene.world_mut().entity_mut(entity).insert(component);
        }

        fn layout(&self) -> Layout {
            let canvas = self.scene.entity(self.canvas).unwrap();
            layout_canvas(&self.scene, canvas, Mat4::IDENTITY, SCREEN)
        }

        /// The bottom left and top right corners in pixels.
        fn corners(&self, id: ObjectId) -> [f32; 4] {
            let layout = self.layout();
            let element = layout.get(self.scene.entity(id).unwrap()).unwrap();
            let [min, _, max, _] = element.corners();
            [min.x, min.y, max.x, max.y].map(|value| (value * 100.0).round() / 100.0)
        }
    }

    #[test]
    fn anchors_place_elements() {
        let mut ui = Ui::new();
        let canvas = ui.canvas;
        assert_eq!(ui.corners(canvas), [0.0, 0.0, 800.0, 600.0]);
        let center = ui.add(canvas, RectTransform::with_size(100.0, 50.0));
        assert_eq!(ui.corners(center), [350.0, 275.0, 450.0, 325.0]);
        let stretched = ui.add(canvas, RectTransform::stretched(10.0));
        assert_eq!(ui.corners(stretched), [10.0, 10.0, 790.0, 590.0]);
        let corner = ui.add(
            stretched,
            RectTransform {
                anchor_min: Vec2::ONE,
                anchor_max: Vec2::ONE,
                pivot: Vec2::ONE,
                anchored_position: vec2(-5.0, -5.0),
                size_delta: vec2(20.0, 30.0),
            },
        );
        assert_eq!(ui.corners(corner), [765.0, 555.0, 785.0, 585.0]);

        ui.insert(
            canvas,
            CanvasScaler {
                ui_scale_mode: super::super::ScaleMode::ScaleWithScreenSize,
                reference_resolution: vec2(400.0, 300.0),
                ..Default::default()
            },
        );
        assert_eq!(ui.corners(canvas), [0.0, 0.0, 800.0, 600.0]);
        assert_eq!(ui.corners(center), [300.0, 250.0, 500.0, 350.0]);
    }

    #[test]
    fn groups_place_their_children() {
        let mut ui = Ui::new();
        let group = ui.add(ui.canvas, RectTransform::stretched(0.0));
        let children =
            [100.0, 200.0].map(|width| ui.add(group, RectTransform::with_size(width, 50.0)));
        let horizontal = HorizontalLayoutGroup {
            padding_left: 10.0,
            spacing: 5.0,
            expand_child_width: false,
            ..Default::default()
        };
        ui.insert(group, horizontal.clone());
        assert_eq!(ui.corners(children[0]), [10.0, 550.0, 110.0, 600.0]);
        assert_eq!(ui.corners(children[1]), [115.0, 550.0, 315.0, 600.0]);

        // Controlled elements without contents share all of the space.
        ui.insert(
            group,
            HorizontalLayoutGroup {
                control_child_width: true,
                control_child_height: true,
                expand_child_width: true,
                spacing: 0.0,
                padding_left: 0.0,
                ..horizontal.clone()
            },
        );
        ui.insert(
            children[1],
            LayoutElement {
                flexible_width: 3.0,
                ..Default::default()
            },
        );
        assert_eq!(ui.corners(children[0]), [0.0, 0.0, 200.0, 600.0]);
        assert_eq!(ui.corners(children[1]), [200.0, 0.0, 800.0, 600.0]);

        // Hidden children leave no gap.
        ui.insert(group, horizontal);
        ui.scene.set_active(children[0], false);
        assert_eq!(ui.corners(children[1])[0], 10.0);
    }

    #[test]
    fn grids_fill_rows() {
        let mut ui = Ui::new();
        let group = ui.add(ui.canvas, RectTransform::with_size(230.0, 400.0));
        ui.insert(
            group,
            GridLayoutGroup {
                spacing: vec2(10.0, 10.0),
                ..Default::default()
            },
        );
        ui.insert(group, ContentSizeFitter::default());
        let children: Vec<_> = (0..3)
            .map(|_| ui.add(group, RectTransform::default()))
            .collect();
        // Two columns and two rows, in the middle of the screen.
        assert_eq!(ui.corners(group), [285.0, 195.0, 515.0, 405.0]);
        assert_eq!(ui.corners(children[1]), [395.0, 305.0, 495.0, 405.0]);
        assert_eq!(ui.corners(children[2]), [285.0, 195.0, 385.0, 295.0]);
    }

    #[test]
    fn elements_fit_their_text() {
        let mut ui = Ui::new();
        let id = ui.add(ui.canvas, RectTransform::with_size(150.0, 10.0));
        ui.insert(id, Text::default());
        ui.insert(id, ContentSizeFitter::default());
        let one_line = ui.corners(id);
        assert!(
            (25.0..35.0).contains(&(one_line[3] - one_line[1])),
            "{one_line:?}"
        );
        ui.scene.edit_component(id, |text: &mut Text| {
            text.text = "New Text in several lines".to_owned();
        });
        let several = ui.corners(id);
        assert!(several[3] - several[1] > 2.0 * (one_line[3] - one_line[1]));
    }

    #[test]
    fn sliders_and_toggles_change_their_parts() {
        let mut ui = Ui::new();
        let slider = ui.add(ui.canvas, RectTransform::with_size(200.0, 20.0));
        let fill = ui.add(slider, RectTransform::stretched(0.0));
        let handle = ui.add(slider, RectTransform::with_size(20.0, 20.0));
        ui.insert(
            slider,
            Slider {
                max_value: 10.0,
                value: 2.5,
                fill_rect: crate::ObjectReference::new(Some(fill)),
                handle_rect: crate::ObjectReference::new(Some(handle)),
                ..Default::default()
            },
        );
        assert_eq!(ui.corners(fill), [300.0, 290.0, 350.0, 310.0]);
        assert_eq!(ui.corners(handle)[0], 340.0);
        ui.insert(
            slider,
            Toggle {
                is_on: false,
                checkmark: crate::ObjectReference::new(Some(handle)),
                ..Default::default()
            },
        );
        let handle = ui.scene.entity(handle).unwrap();
        assert!(ui.layout().get(handle).is_none());
    }

    #[test]
    fn proportions_and_safe_areas_are_kept() {
        let mut ui = Ui::new();
        let id = ui.add(ui.canvas, RectTransform::with_size(200.0, 10.0));
        let mut corners = |aspect_mode| {
            ui.insert(
                id,
                AspectRatioFitter {
                    aspect_mode,
                    aspect_ratio: 2.0,
                },
            );
            ui.corners(id)
        };
        let expected = [300.0, 250.0, 500.0, 350.0];
        assert_eq!(corners(AspectMode::WidthControlsHeight), expected);
        let expected = [0.0, 100.0, 800.0, 500.0];
        assert_eq!(corners(AspectMode::FitInParent), expected);
        let expected = [-200.0, 0.0, 1000.0, 600.0];
        assert_eq!(corners(AspectMode::EnvelopeParent), expected);

        let area = ui.add(ui.canvas, RectTransform::default());
        ui.insert(
            area,
            SafeArea {
                horizontal_margin: 0.0,
                vertical_margin: 0.1,
                max_aspect_ratio: 1.0,
            },
        );
        assert_eq!(ui.corners(area), [160.0, 60.0, 640.0, 540.0]);
    }

    #[test]
    fn scales_fit_or_cover_the_reference() {
        let mut scaler = CanvasScaler {
            ui_scale_mode: super::super::ScaleMode::ScaleWithScreenSize,
            reference_resolution: vec2(400.0, 100.0),
            screen_match_mode: super::super::ScreenMatchMode::Expand,
            ..Default::default()
        };
        assert_eq!(screen_matrix(Some(&scaler), SCREEN).0, vec2(400.0, 300.0));
        scaler.screen_match_mode = super::super::ScreenMatchMode::Shrink;
        let (size, _) = screen_matrix(Some(&scaler), SCREEN);
        assert!((size - vec2(133.333, 100.0)).length() < 0.01);
    }

    #[test]
    fn masks_add_planes() {
        let mut ui = Ui::new();
        let mask = ui.add(ui.canvas, RectTransform::with_size(100.0, 100.0));
        ui.insert(mask, RectMask2D::default());
        let inside = ui.add(mask, RectTransform::default());
        let layout = ui.layout();
        let clip = |id| layout.get(ui.scene.entity(id).unwrap()).unwrap().clip;
        assert_eq!(clip(mask), 0);
        let planes = &layout.clips[clip(inside)].planes;
        let is_visible = |x: f32, y: f32| {
            let point = glam::vec4(x, y, 0.0, 1.0);
            planes.iter().all(|plane| plane.dot(point) >= 0.0)
        };
        assert!(is_visible(351.0, 349.0));
        assert!(!is_visible(349.0, 300.0) && !is_visible(400.0, 351.0));
    }
}
