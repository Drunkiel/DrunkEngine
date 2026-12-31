//! Icons, drawn in code so that they are sharp at any size and need no files.
//!
//! An icon is a list of [`Mark`]s on a square of 16 by 16 units with Y pointing down.
//! Extensions can define their own in the same way.

use egui::{Color32, Painter, Pos2, Rect, Shape, Stroke, pos2, vec2};

/// The side of icons in rows, buttons and tabs, in points.
pub const SIZE: f32 = 15.0;

const UNITS: f32 = 16.0;
/// Of lines, in units.
const LINE_WIDTH: f32 = 1.4;

type Point = (f32, f32);

/// A part of an icon.
#[derive(Clone, Copy, Debug)]
pub enum Mark {
    /// Lines from point to point.
    Line(&'static [Point]),
    /// Like `Line`, back to the start.
    Outline(&'static [Point]),
    /// A filled area, which must be convex.
    Fill(&'static [Point]),
    /// Center and radius.
    Circle(Point, f32),
    /// A filled circle.
    Disc(Point, f32),
    /// A part of a circle: from one angle to another, in degrees, clockwise from the
    /// right.
    Arc(Point, f32, f32, f32),
    /// Two opposite corners and the radius of all corners.
    Frame(Point, Point, f32),
    /// A filled rectangle.
    Block(Point, Point, f32),
}

/// See the [module](self).
#[derive(Clone, Copy, Debug)]
pub struct Icon(&'static [Mark]);

impl Icon {
    pub const fn new(marks: &'static [Mark]) -> Self {
        Self(marks)
    }

    /// Paints the icon as large as fits into the middle of `rect`.
    pub fn paint(self, painter: &Painter, rect: Rect, color: Color32) {
        let side = rect.width().min(rect.height());
        let scale = side / UNITS;
        let origin = rect.center() - vec2(side, side) / 2.0;
        let at = |(x, y): Point| origin + vec2(x, y) * scale;
        let points = |points: &[Point]| points.iter().map(|point| at(*point)).collect::<Vec<_>>();
        let stroke = Stroke::new((LINE_WIDTH * scale).max(1.0), color);
        for mark in self.0 {
            painter.add(match *mark {
                Mark::Line(line) => Shape::line(points(line), stroke),
                Mark::Outline(line) => Shape::closed_line(points(line), stroke),
                Mark::Fill(area) => Shape::convex_polygon(points(area), color, Stroke::NONE),
                Mark::Circle(center, radius) => {
                    Shape::circle_stroke(at(center), radius * scale, stroke)
                }
                Mark::Disc(center, radius) => {
                    Shape::circle_filled(at(center), radius * scale, color)
                }
                Mark::Arc(center, radius, from, to) => {
                    Shape::line(arc(at(center), radius * scale, from, to), stroke)
                }
                Mark::Frame(min, max, radius) => Shape::rect_stroke(
                    Rect::from_min_max(at(min), at(max)),
                    radius * scale,
                    stroke,
                    egui::StrokeKind::Middle,
                ),
                Mark::Block(min, max, radius) => {
                    Shape::rect_filled(Rect::from_min_max(at(min), at(max)), radius * scale, color)
                }
            });
        }
    }
}

fn arc(center: Pos2, radius: f32, from: f32, to: f32) -> Vec<Pos2> {
    const STEPS: usize = 20;
    (0..=STEPS)
        .map(|step| {
            let angle = egui::lerp(from..=to, step as f32 / STEPS as f32).to_radians();
            pos2(
                center.x + radius * angle.cos(),
                center.y + radius * angle.sin(),
            )
        })
        .collect()
}

macro_rules! icons {
    ($($(#[$attribute:meta])* $name:ident: $($mark:ident($($argument:expr),* $(,)?))*;)*) => {
        $(
            $(#[$attribute])*
            pub const $name: Icon = Icon(&[$(Mark::$mark($($argument),*)),*]);
        )*

        #[cfg(test)]
        const ALL: &[(&str, Icon)] = &[$((stringify!($name), $name)),*];
    };
}

icons! {
    // Actions
    PLUS: Line(&[(8.0, 3.0), (8.0, 13.0)]) Line(&[(3.0, 8.0), (13.0, 8.0)]);
    MINUS: Line(&[(3.0, 8.0), (13.0, 8.0)]);
    CROSS: Line(&[(4.0, 4.0), (12.0, 12.0)]) Line(&[(12.0, 4.0), (4.0, 12.0)]);
    CHECK: Line(&[(3.0, 8.5), (6.5, 12.0), (13.0, 4.5)]);
    SEARCH: Circle((7.0, 7.0), 4.5) Line(&[(10.3, 10.3), (14.0, 14.0)]);
    /// A menu with more actions.
    MORE: Disc((8.0, 3.2), 1.3) Disc((8.0, 8.0), 1.3) Disc((8.0, 12.8), 1.3);
    CHEVRON_LEFT: Line(&[(10.0, 3.5), (5.5, 8.0), (10.0, 12.5)]);
    CHEVRON_RIGHT: Line(&[(6.0, 3.5), (10.5, 8.0), (6.0, 12.5)]);
    CHEVRON_DOWN: Line(&[(3.5, 6.0), (8.0, 10.5), (12.5, 6.0)]);
    COPY: Frame((5.5, 5.5), (13.5, 14.0), 1.2)
        Line(&[(10.5, 2.5), (3.7, 2.5), (2.5, 3.7), (2.5, 10.5)]);
    PASTE: Frame((3.0, 3.0), (13.0, 14.0), 1.2) Block((5.5, 1.5), (10.5, 4.5), 0.8);
    DUPLICATE: Frame((5.5, 5.5), (14.0, 14.0), 1.2)
        Line(&[(10.5, 2.0), (3.2, 2.0), (2.0, 3.2), (2.0, 10.5)])
        Line(&[(9.75, 7.8), (9.75, 11.8)]) Line(&[(7.75, 9.8), (11.75, 9.8)]);
    RENAME: Outline(&[(2.5, 13.5), (3.2, 10.3), (11.0, 2.5), (13.5, 5.0), (5.7, 12.8)])
        Line(&[(9.2, 4.3), (11.7, 6.8)]);
    TRASH: Line(&[(2.5, 4.0), (13.5, 4.0)]) Line(&[(6.0, 3.8), (6.0, 2.0), (10.0, 2.0), (10.0, 3.8)])
        Line(&[(4.0, 4.2), (4.6, 14.0), (11.4, 14.0), (12.0, 4.2)])
        Line(&[(6.8, 6.8), (6.9, 11.5)]) Line(&[(9.2, 6.8), (9.1, 11.5)]);
    UNDO: Arc((8.5, 9.0), 4.8, -160.0, 100.0) Fill(&[(1.8, 3.5), (1.8, 9.2), (7.0, 7.4)]);
    REDO: Arc((7.5, 9.0), 4.8, -20.0, -280.0) Fill(&[(14.2, 3.5), (14.2, 9.2), (9.0, 7.4)]);
    /// Back to the original values.
    RESET: Arc((8.0, 8.5), 5.2, -140.0, 170.0) Fill(&[(2.0, 2.5), (2.4, 8.0), (7.0, 5.0)]);
    SAVE: Outline(&[(2.0, 2.0), (11.0, 2.0), (14.0, 5.0), (14.0, 14.0), (2.0, 14.0)])
        Line(&[(5.0, 2.2), (5.0, 5.5), (10.0, 5.5), (10.0, 2.2)])
        Line(&[(4.5, 13.8), (4.5, 9.5), (11.5, 9.5), (11.5, 13.8)]);
    OPEN: Line(&[(1.8, 12.8), (1.8, 3.2), (6.0, 3.2), (7.5, 5.0), (13.0, 5.0), (13.0, 7.3)])
        Outline(&[(1.8, 13.0), (4.2, 7.5), (14.8, 7.5), (12.5, 13.0)]);
    EXIT: Line(&[(9.5, 2.5), (2.5, 2.5), (2.5, 13.5), (9.5, 13.5)])
        Line(&[(6.5, 8.0), (13.5, 8.0)]) Line(&[(10.8, 5.0), (13.8, 8.0), (10.8, 11.0)]);
    PLAY: Fill(&[(4.0, 2.5), (13.5, 8.0), (4.0, 13.5)]);
    PAUSE: Block((3.8, 3.0), (6.8, 13.0), 0.6) Block((9.2, 3.0), (12.2, 13.0), 0.6);
    STEP: Fill(&[(2.5, 3.0), (10.0, 8.0), (2.5, 13.0)]) Block((11.0, 3.0), (13.5, 13.0), 0.5);
    SELECT_ALL: Line(&[(2.0, 5.0), (2.0, 2.0), (5.0, 2.0)]) Line(&[(11.0, 2.0), (14.0, 2.0), (14.0, 5.0)])
        Line(&[(14.0, 11.0), (14.0, 14.0), (11.0, 14.0)]) Line(&[(5.0, 14.0), (2.0, 14.0), (2.0, 11.0)])
        Block((5.0, 5.0), (11.0, 11.0), 0.8);

    // Tools of the Scene window
    HAND: Line(&[(5.0, 9.0), (5.0, 4.4)]) Line(&[(7.3, 8.0), (7.3, 2.6)])
        Line(&[(9.6, 8.0), (9.6, 3.2)]) Line(&[(11.9, 9.0), (11.9, 5.0)])
        Line(&[(5.4, 11.8), (2.2, 8.2)])
        Fill(&[(4.3, 8.0), (12.6, 8.0), (12.6, 11.0), (10.6, 14.3), (7.0, 14.3), (4.3, 11.8)]);
    MOVE: Line(&[(8.0, 2.5), (8.0, 13.5)]) Line(&[(2.5, 8.0), (13.5, 8.0)])
        Fill(&[(8.0, 0.8), (10.3, 4.0), (5.7, 4.0)]) Fill(&[(8.0, 15.2), (10.3, 12.0), (5.7, 12.0)])
        Fill(&[(0.8, 8.0), (4.0, 5.7), (4.0, 10.3)]) Fill(&[(15.2, 8.0), (12.0, 5.7), (12.0, 10.3)]);
    ROTATE: Arc((8.0, 8.0), 5.4, -150.0, 0.0) Arc((8.0, 8.0), 5.4, 30.0, 180.0)
        Fill(&[(10.6, 7.0), (16.0, 7.0), (13.3, 10.8)]) Fill(&[(0.0, 9.0), (5.4, 9.0), (2.7, 5.2)]);
    SCALE: Frame((2.0, 8.5), (7.5, 14.0), 0.6) Line(&[(8.5, 7.5), (12.5, 3.5)])
        Line(&[(9.0, 2.5), (13.5, 2.5), (13.5, 7.0)]);
    GLOBE: Circle((8.0, 8.0), 6.0) Line(&[(2.2, 8.0), (13.8, 8.0)])
        Arc((13.5, 8.0), 8.0, 134.0, 226.0) Arc((2.5, 8.0), 8.0, -46.0, 46.0);

    // Objects and components
    OBJECT: Outline(&[(8.0, 1.6), (13.8, 4.8), (13.8, 11.2), (8.0, 14.4), (2.2, 11.2), (2.2, 4.8)])
        Line(&[(2.4, 4.9), (8.0, 8.0), (13.6, 4.9)]) Line(&[(8.0, 8.0), (8.0, 14.2)]);
    MESH: Outline(&[(8.0, 1.6), (13.8, 4.8), (13.8, 11.2), (8.0, 14.4), (2.2, 11.2), (2.2, 4.8)])
        Fill(&[(8.0, 1.6), (13.8, 4.8), (8.0, 8.0), (2.2, 4.8)]) Line(&[(8.0, 8.0), (8.0, 14.2)]);
    SPHERE: Circle((8.0, 8.0), 6.0) Arc((8.0, 4.8), 6.4, 28.0, 152.0);
    CYLINDER: Line(&[(3.2, 4.0), (3.2, 12.0)]) Line(&[(12.8, 4.0), (12.8, 12.0)])
        Arc((8.0, 0.6), 5.8, 34.0, 146.0) Arc((8.0, 7.2), 5.8, 214.0, 326.0)
        Arc((8.0, 8.6), 5.8, 34.0, 146.0);
    CAPSULE: Frame((4.5, 1.5), (11.5, 14.5), 3.5);
    PLANE: Outline(&[(8.0, 4.0), (15.0, 8.0), (8.0, 12.0), (1.0, 8.0)]);
    SQUARE: Frame((2.5, 2.5), (13.5, 13.5), 0.8);
    CIRCLE: Circle((8.0, 8.0), 5.8);
    TRIANGLE: Outline(&[(8.0, 2.5), (14.0, 13.0), (2.0, 13.0)]);
    HEXAGON: Outline(&[(8.0, 1.8), (13.5, 4.9), (13.5, 11.1), (8.0, 14.2), (2.5, 11.1), (2.5, 4.9)]);
    TRANSFORM: Line(&[(4.0, 12.0), (4.0, 3.0)]) Line(&[(4.0, 12.0), (13.0, 12.0)])
        Line(&[(4.0, 12.0), (9.5, 6.5)]) Fill(&[(4.0, 0.8), (6.0, 4.0), (2.0, 4.0)])
        Fill(&[(15.2, 12.0), (12.0, 10.0), (12.0, 14.0)]) Disc((4.0, 12.0), 1.6);
    CAMERA: Block((1.2, 4.0), (10.4, 12.0), 1.5) Fill(&[(11.0, 8.0), (15.0, 4.6), (15.0, 11.4)]);
    LIGHT: Disc((8.0, 8.0), 3.0) Line(&[(8.0, 1.0), (8.0, 3.0)]) Line(&[(8.0, 13.0), (8.0, 15.0)])
        Line(&[(1.0, 8.0), (3.0, 8.0)]) Line(&[(13.0, 8.0), (15.0, 8.0)])
        Line(&[(3.0, 3.0), (4.4, 4.4)]) Line(&[(11.6, 11.6), (13.0, 13.0)])
        Line(&[(13.0, 3.0), (11.6, 4.4)]) Line(&[(4.4, 11.6), (3.0, 13.0)]);
    SPOT: Outline(&[(8.0, 2.0), (13.5, 11.0), (2.5, 11.0)]) Line(&[(5.0, 13.0), (4.4, 14.6)])
        Line(&[(8.0, 13.0), (8.0, 14.6)]) Line(&[(11.0, 13.0), (11.6, 14.6)]);
    BULB: Circle((8.0, 6.5), 4.6) Line(&[(6.0, 12.6), (10.0, 12.6)])
        Line(&[(6.8, 14.8), (9.2, 14.8)]);
    SKY: Disc((5.6, 5.4), 2.4) Line(&[(1.5, 13.0), (14.5, 13.0)])
        Arc((9.8, 13.0), 4.4, 180.0, 360.0);
    /// A shiny ball.
    MATERIAL: Circle((8.0, 8.0), 6.0) Disc((6.0, 5.8), 1.7);
    MODEL: Outline(&[(8.0, 1.6), (13.8, 4.8), (13.8, 11.2), (8.0, 14.4), (2.2, 11.2), (2.2, 4.8)])
        Outline(&[(8.0, 5.0), (10.8, 9.8), (5.2, 9.8)]);
    /// A cube that is filled, because it is ready to be used.
    PREFAB: Fill(&[(8.0, 1.4), (13.6, 4.5), (8.0, 7.6), (2.4, 4.5)])
        Fill(&[(1.9, 5.7), (7.4, 8.7), (7.4, 14.8), (1.9, 11.7)])
        Fill(&[(14.1, 5.7), (14.1, 11.7), (8.6, 14.8), (8.6, 8.7)]);
    BONES: Disc((4.0, 12.0), 2.0) Disc((8.0, 6.8), 2.0) Disc((12.6, 3.4), 2.0)
        Line(&[(4.0, 12.0), (8.0, 6.8), (12.6, 3.4)]);
    IMAGE: Frame((1.8, 2.5), (14.2, 13.5), 1.3) Disc((5.2, 6.0), 1.3)
        Line(&[(2.2, 12.2), (6.4, 8.4), (8.8, 10.6), (11.0, 8.4), (13.8, 11.0)]);
    /// Something that falls on the ground.
    BODY: Disc((8.0, 8.6), 3.6) Line(&[(2.0, 14.0), (14.0, 14.0)]) Line(&[(8.0, 1.2), (8.0, 3.4)])
        Line(&[(4.4, 2.0), (4.4, 5.0)]) Line(&[(11.6, 2.0), (11.6, 5.0)]);
    /// The edges of a shape.
    COLLIDER: Line(&[(2.0, 5.5), (2.0, 2.0), (5.5, 2.0)]) Line(&[(10.5, 2.0), (14.0, 2.0), (14.0, 5.5)])
        Line(&[(14.0, 10.5), (14.0, 14.0), (10.5, 14.0)]) Line(&[(5.5, 14.0), (2.0, 14.0), (2.0, 10.5)])
        Frame((5.2, 5.2), (10.8, 10.8), 0.5);
    COLLIDER_ROUND: Circle((8.0, 8.0), 6.2) Disc((8.0, 8.0), 1.7);
    COLLIDER_CAPSULE: Frame((4.0, 1.5), (12.0, 14.5), 4.0) Disc((8.0, 8.0), 1.7);
    JOINT: Circle((4.0, 12.0), 2.3) Circle((12.0, 4.0), 2.3) Line(&[(5.7, 10.3), (10.3, 5.7)]);
    /// Something that an extension has added.
    COMPONENT: Outline(&[(8.0, 1.8), (14.2, 8.0), (8.0, 14.2), (1.8, 8.0)]) Disc((8.0, 8.0), 1.8);

    // User interfaces
    CANVAS: Frame((1.5, 2.5), (14.5, 13.5), 1.2) Block((1.5, 2.5), (14.5, 5.5), 0.8)
        Line(&[(4.0, 8.2), (9.0, 8.2)]) Line(&[(4.0, 10.8), (7.0, 10.8)]);
    RECT: Frame((3.0, 3.5), (13.0, 12.5), 0.0) Disc((3.0, 3.5), 1.6) Disc((13.0, 3.5), 1.6)
        Disc((3.0, 12.5), 1.6) Disc((13.0, 12.5), 1.6);
    TEXT: Line(&[(3.0, 5.0), (3.0, 3.0), (13.0, 3.0), (13.0, 5.0)]) Line(&[(8.0, 3.0), (8.0, 13.2)])
        Line(&[(6.0, 13.2), (10.0, 13.2)]);
    BUTTON: Frame((1.2, 4.0), (14.8, 12.0), 2.2) Line(&[(4.8, 8.0), (11.2, 8.0)]);
    SLIDER: Line(&[(1.5, 8.0), (14.5, 8.0)]) Disc((9.8, 8.0), 3.0);
    TOGGLE: Frame((2.2, 2.2), (13.8, 13.8), 2.0) Line(&[(5.0, 8.2), (7.3, 10.5), (11.2, 5.6)]);
    SCROLLBAR: Frame((5.2, 1.4), (10.8, 14.6), 1.6) Block((6.9, 3.2), (9.1, 8.6), 0.8);
    SCROLL: Frame((1.6, 2.2), (14.4, 13.8), 1.4) Line(&[(11.0, 2.2), (11.0, 13.8)])
        Block((12.0, 4.0), (13.4, 8.4), 0.5) Line(&[(3.8, 5.6), (8.8, 5.6)])
        Line(&[(3.8, 8.2), (8.8, 8.2)]) Line(&[(3.8, 10.8), (7.0, 10.8)]);
    INPUT_FIELD: Frame((1.2, 4.0), (14.8, 12.0), 1.2) Line(&[(4.2, 6.0), (4.2, 10.0)])
        Line(&[(6.4, 8.0), (11.0, 8.0)]);
    DROPDOWN: Frame((1.2, 3.6), (14.8, 12.4), 1.2) Fill(&[(8.8, 6.8), (13.0, 6.8), (10.9, 9.6)])
        Line(&[(3.6, 8.0), (6.8, 8.0)]);
    SHADOW: Block((5.0, 5.0), (14.2, 14.2), 1.0) Frame((1.8, 1.8), (10.6, 10.6), 1.0);
    OUTLINE: Frame((1.6, 1.6), (14.4, 14.4), 2.4) Block((4.6, 4.6), (11.4, 11.4), 1.0);
    LAYOUT: Block((2.0, 2.0), (7.0, 7.0), 0.8) Block((9.0, 2.0), (14.0, 7.0), 0.8)
        Block((2.0, 9.0), (7.0, 14.0), 0.8) Block((9.0, 9.0), (14.0, 14.0), 0.8);
    /// Something happens.
    EVENT: Fill(&[(9.8, 0.8), (3.2, 9.0), (8.2, 9.0)]) Fill(&[(7.8, 7.0), (12.8, 7.0), (6.2, 15.2)]);
    MASK: Frame((1.8, 1.8), (11.0, 11.0), 0.8) Block((6.0, 6.0), (14.2, 14.2), 0.8);

    // Animations
    /// A film.
    CLIP: Frame((1.5, 2.5), (14.5, 13.5), 1.0) Line(&[(5.0, 2.5), (5.0, 13.5)])
        Line(&[(11.0, 2.5), (11.0, 13.5)]) Line(&[(1.5, 6.2), (5.0, 6.2)])
        Line(&[(1.5, 9.8), (5.0, 9.8)]) Line(&[(11.0, 6.2), (14.5, 6.2)])
        Line(&[(11.0, 9.8), (14.5, 9.8)]);
    /// States and the ways between them.
    /// A bent arm that reaches a target.
    IK: Line(&[(2.5, 13.0), (5.0, 6.0), (10.5, 8.5)]) Disc((2.5, 13.0), 1.6)
        Disc((5.0, 5.8), 1.6) Circle((12.0, 9.2), 2.6);
    /// An eye.
    LOOK: Line(&[(1.0, 8.0), (4.0, 4.8), (8.0, 3.6), (12.0, 4.8), (15.0, 8.0)])
        Line(&[(1.0, 8.0), (4.0, 11.2), (8.0, 12.4), (12.0, 11.2), (15.0, 8.0)])
        Disc((8.0, 8.0), 2.4);
    ANIMATOR: Block((1.2, 2.0), (6.8, 5.8), 0.8) Block((9.2, 10.2), (14.8, 14.0), 0.8)
        Line(&[(4.0, 5.8), (4.0, 12.1), (8.0, 12.1)]) Line(&[(12.0, 10.2), (12.0, 3.9), (8.0, 3.9)]);
    KEY: Outline(&[(8.0, 2.2), (13.8, 8.0), (8.0, 13.8), (2.2, 8.0)]);
    ADD_KEY: Outline(&[(6.0, 4.0), (11.0, 9.0), (6.0, 14.0), (1.0, 9.0)])
        Line(&[(12.5, 1.5), (12.5, 6.5)]) Line(&[(10.0, 4.0), (15.0, 4.0)]);
    ADD_EVENT: Line(&[(3.0, 3.0), (3.0, 14.0)]) Fill(&[(3.0, 3.0), (9.0, 5.5), (3.0, 8.0)])
        Line(&[(12.0, 7.5), (12.0, 12.5)]) Line(&[(9.5, 10.0), (14.5, 10.0)]);
    RECORD: Disc((8.0, 8.0), 4.8);
    TO_START: Fill(&[(13.5, 3.0), (6.0, 8.0), (13.5, 13.0)]) Block((2.5, 3.0), (5.0, 13.0), 0.5);
    TO_END: Fill(&[(2.5, 3.0), (10.0, 8.0), (2.5, 13.0)]) Block((11.0, 3.0), (13.5, 13.0), 0.5);
    CURVE: Line(&[(2.0, 2.0), (2.0, 14.0), (14.0, 14.0)])
        Line(&[(3.5, 11.5), (5.5, 11.0), (7.0, 9.0), (8.5, 6.0), (10.0, 4.2), (13.0, 3.5)]);
    /// Sliders with chosen values.
    PRESET: Line(&[(1.5, 4.5), (14.5, 4.5)]) Disc((5.0, 4.5), 2.1)
        Line(&[(1.5, 11.5), (14.5, 11.5)]) Disc((11.0, 11.5), 2.1);

    // Files and windows
    FOLDER: Block((1.3, 2.8), (7.2, 7.0), 1.0) Block((1.3, 4.6), (14.7, 13.4), 1.2);
    FILE: Outline(&[(3.0, 1.5), (9.5, 1.5), (13.0, 5.0), (13.0, 14.5), (3.0, 14.5)])
        Line(&[(9.3, 1.7), (9.3, 5.2), (12.8, 5.2)]);
    SCRIPT: Line(&[(4.8, 4.0), (1.3, 8.0), (4.8, 12.0)]) Line(&[(11.2, 4.0), (14.7, 8.0), (11.2, 12.0)])
        Line(&[(9.3, 2.8), (6.7, 13.2)]);
    SCENE: Outline(&[(8.0, 1.8), (14.5, 5.2), (8.0, 8.6), (1.5, 5.2)])
        Line(&[(1.7, 8.3), (8.0, 11.6), (14.3, 8.3)]) Line(&[(1.7, 11.3), (8.0, 14.6), (14.3, 11.3)]);
    FONT: Line(&[(2.8, 13.2), (8.0, 2.6), (13.2, 13.2)]) Line(&[(4.8, 9.6), (11.2, 9.6)]);
    INPUT: Frame((1.2, 4.0), (14.8, 12.0), 3.6) Line(&[(3.6, 8.0), (6.8, 8.0)])
        Line(&[(5.2, 6.4), (5.2, 9.6)]) Disc((10.0, 9.2), 1.1) Disc((11.9, 6.9), 1.1);
    HIERARCHY: Block((1.8, 1.8), (6.6, 5.2), 0.6) Line(&[(3.8, 5.0), (3.8, 12.6), (8.0, 12.6)])
        Line(&[(3.8, 7.9), (8.0, 7.9)]) Block((8.0, 6.2), (14.4, 9.6), 0.6)
        Block((8.0, 10.9), (14.4, 14.3), 0.6);
    INSPECTOR: Circle((8.0, 8.0), 6.2) Disc((8.0, 4.9), 1.0) Line(&[(8.0, 7.3), (8.0, 11.7)]);
    GRID: Line(&[(5.6, 2.0), (4.6, 14.0)]) Line(&[(11.4, 2.0), (10.4, 14.0)])
        Line(&[(2.4, 5.6), (14.0, 5.6)]) Line(&[(2.0, 10.4), (13.6, 10.4)]);
    GAME: Frame((1.5, 2.2), (14.5, 11.5), 1.2) Fill(&[(6.3, 4.4), (10.8, 6.9), (6.3, 9.4)])
        Line(&[(5.0, 14.2), (11.0, 14.2)]);
    CONSOLE: Frame((1.5, 2.5), (14.5, 13.5), 1.2) Line(&[(4.2, 5.6), (6.8, 8.0), (4.2, 10.4)])
        Line(&[(8.4, 10.6), (11.8, 10.6)]);
    STATS: Block((2.0, 8.0), (5.0, 14.0), 0.5) Block((6.5, 2.0), (9.5, 14.0), 0.5)
        Block((11.0, 5.5), (14.0, 14.0), 0.5);
    SETTINGS: Circle((8.0, 8.0), 4.1) Disc((8.0, 8.0), 1.4)
        Line(&[(8.0, 1.2), (8.0, 3.6)]) Line(&[(8.0, 12.4), (8.0, 14.8)])
        Line(&[(1.2, 8.0), (3.6, 8.0)]) Line(&[(12.4, 8.0), (14.8, 8.0)])
        Line(&[(3.2, 3.2), (4.9, 4.9)]) Line(&[(11.1, 11.1), (12.8, 12.8)])
        Line(&[(12.8, 3.2), (11.1, 4.9)]) Line(&[(4.9, 11.1), (3.2, 12.8)]);
    CROP: Line(&[(4.5, 1.2), (4.5, 11.5), (14.8, 11.5)]) Line(&[(1.2, 4.5), (11.5, 4.5), (11.5, 14.8)]);
    CLOCK: Circle((8.0, 8.0), 6.0) Line(&[(8.0, 4.4), (8.0, 8.0), (10.6, 9.6)]);
    SOUND: Fill(&[(2.0, 5.8), (5.0, 5.8), (5.0, 10.2), (2.0, 10.2)])
        Fill(&[(4.8, 5.8), (8.6, 2.4), (8.6, 13.6), (4.8, 10.2)])
        Arc((8.6, 8.0), 2.6, -50.0, 50.0) Arc((8.6, 8.0), 5.4, -50.0, 50.0);
    WINDOW: Frame((1.5, 2.5), (14.5, 13.5), 1.2) Line(&[(1.5, 5.6), (14.5, 5.6)]);
    /// What is painted on the screen.
    GRAPHICS: Frame((1.5, 2.2), (14.5, 11.5), 1.2) Line(&[(8.0, 11.5), (8.0, 14.0)])
        Line(&[(4.8, 14.2), (11.2, 14.2)]);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_stay_in_their_square() {
        for (name, icon) in ALL {
            for mark in icon.0 {
                let is_inside =
                    |(x, y): Point| (0.0..=UNITS).contains(&x) && (0.0..=UNITS).contains(&y);
                let is_valid = match *mark {
                    Mark::Line(points) => points.len() >= 2 && points.iter().all(|p| is_inside(*p)),
                    Mark::Outline(points) | Mark::Fill(points) => {
                        points.len() >= 3 && points.iter().all(|p| is_inside(*p))
                    }
                    Mark::Circle((x, y), radius) | Mark::Disc((x, y), radius) => {
                        is_inside((x - radius, y - radius)) && is_inside((x + radius, y + radius))
                    }
                    Mark::Arc((x, y), radius, from, to) => {
                        let points = arc(pos2(x, y), radius, from, to);
                        points.iter().all(|point| is_inside((point.x, point.y)))
                    }
                    Mark::Frame(min, max, _) | Mark::Block(min, max, _) => {
                        is_inside(min) && is_inside(max) && min.0 < max.0 && min.1 < max.1
                    }
                };
                assert!(is_valid, "{name}: {mark:?}");
            }
        }
    }
}
