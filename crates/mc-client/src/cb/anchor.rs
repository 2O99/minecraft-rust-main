//! `ui.module.GuiAnchor`, `Position` and `AnchorHelper`: the nine-ish
//! screen sections a HUD mod is pinned to, and the maths that maps a
//! point to its section.
//!
//! `sw`/`sh` are `ScaledResolution.getScaledWidth/Height` (integers, so
//! `sw / 2` and `sw / 3` divide as Java's `int`s do).

/// `GuiAnchor`, in Java's declaration order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GuiAnchor {
    LeftTop,
    LeftMiddle,
    LeftBottom,
    MiddleTop,
    MiddleMiddle,
    MiddleBottomLeft,
    MiddleBottomRight,
    RightTop,
    RightMiddle,
    RightBottom,
}

impl GuiAnchor {
    /// `GuiAnchor.values()`.
    pub const ALL: [GuiAnchor; 10] = [
        GuiAnchor::LeftTop,
        GuiAnchor::LeftMiddle,
        GuiAnchor::LeftBottom,
        GuiAnchor::MiddleTop,
        GuiAnchor::MiddleMiddle,
        GuiAnchor::MiddleBottomLeft,
        GuiAnchor::MiddleBottomRight,
        GuiAnchor::RightTop,
        GuiAnchor::RightMiddle,
        GuiAnchor::RightBottom,
    ];

    /// `getLabel`: the constant's name, as the profiles store it.
    pub fn label(self) -> &'static str {
        match self {
            GuiAnchor::LeftTop => "LEFT_TOP",
            GuiAnchor::LeftMiddle => "LEFT_MIDDLE",
            GuiAnchor::LeftBottom => "LEFT_BOTTOM",
            GuiAnchor::MiddleTop => "MIDDLE_TOP",
            GuiAnchor::MiddleMiddle => "MIDDLE_MIDDLE",
            GuiAnchor::MiddleBottomLeft => "MIDDLE_BOTTOM_LEFT",
            GuiAnchor::MiddleBottomRight => "MIDDLE_BOTTOM_RIGHT",
            GuiAnchor::RightTop => "RIGHT_TOP",
            GuiAnchor::RightMiddle => "RIGHT_MIDDLE",
            GuiAnchor::RightBottom => "RIGHT_BOTTOM",
        }
    }

    /// The anchor whose label equals `s`, ignoring case.
    pub fn from_label(s: &str) -> Option<GuiAnchor> {
        GuiAnchor::ALL
            .into_iter()
            .find(|a| a.label().eq_ignore_ascii_case(s))
    }

    /// `AnchorHelper.getHorizontalPositionEnum`.
    pub fn horizontal(self) -> Position {
        match self {
            GuiAnchor::LeftTop
            | GuiAnchor::LeftMiddle
            | GuiAnchor::LeftBottom
            | GuiAnchor::MiddleBottomRight => Position::Left,
            GuiAnchor::MiddleTop | GuiAnchor::MiddleMiddle => Position::Center,
            GuiAnchor::RightTop
            | GuiAnchor::RightMiddle
            | GuiAnchor::MiddleBottomLeft
            | GuiAnchor::RightBottom => Position::Right,
        }
    }

    /// `AnchorHelper.getVerticalPositionEnum`.
    pub fn vertical(self) -> Position {
        match self {
            GuiAnchor::LeftTop | GuiAnchor::RightTop | GuiAnchor::MiddleTop => Position::Top,
            GuiAnchor::LeftMiddle | GuiAnchor::RightMiddle | GuiAnchor::MiddleMiddle => {
                Position::Center
            }
            GuiAnchor::LeftBottom
            | GuiAnchor::MiddleBottomRight
            | GuiAnchor::MiddleBottomLeft
            | GuiAnchor::RightBottom => Position::Bottom,
        }
    }
}

/// `ui.module.Position`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Position {
    Bottom,
    Top,
    Center,
    Left,
    Right,
}

/// `AnchorHelper.getAnchor`: the section of the screen `(x, y)` is in.
pub fn anchor_at(x: f32, y: f32, sw: i32, sh: i32) -> GuiAnchor {
    let (w3, h3) = ((sw / 3) as f32, (sh / 3) as f32);
    let (w23, h23) = ((sw / 3 * 2) as f32, (sh / 3 * 2) as f32);
    if x < w3 && y < h3 {
        return GuiAnchor::LeftTop;
    }
    if x > w23 && y < h3 {
        return GuiAnchor::RightTop;
    }
    if y < h3 {
        return GuiAnchor::MiddleTop;
    }
    if x < w3 && y < h23 {
        return GuiAnchor::LeftMiddle;
    }
    if x > w23 && y < h23 {
        return GuiAnchor::RightMiddle;
    }
    if y < h23 {
        return GuiAnchor::MiddleMiddle;
    }
    if x < w3 {
        return GuiAnchor::LeftBottom;
    }
    if x < w23 {
        if x > (sw / 3 + sw / 6) as f32 {
            return GuiAnchor::MiddleBottomRight;
        }
        return GuiAnchor::MiddleBottomLeft;
    }
    GuiAnchor::RightBottom
}

/// `AnchorHelper.getPositions(float, float, ScaledResolution)`: the top
/// left corner of the section `(x, y)` is in.
pub fn section_origin(x: f32, y: f32, sw: i32, sh: i32) -> [f32; 2] {
    let (w, h) = (sw as f32, sh as f32);
    match anchor_at(x, y, sw, sh) {
        GuiAnchor::LeftTop => [0.0, 0.0],
        GuiAnchor::RightTop => [w / 3.0 * 2.0, 0.0],
        GuiAnchor::MiddleTop => [w / 3.0, 0.0],
        GuiAnchor::LeftMiddle => [0.0, h / 3.0],
        GuiAnchor::RightMiddle => [w / 3.0 * 2.0, h / 3.0],
        GuiAnchor::MiddleMiddle => [w / 3.0, h / 3.0],
        GuiAnchor::LeftBottom => [0.0, h / 3.0 * 2.0],
        GuiAnchor::MiddleBottomRight => [w / 3.0 + w / 6.0, h / 3.0 * 2.0],
        GuiAnchor::MiddleBottomLeft => [w / 3.0, h / 3.0 * 2.0],
        GuiAnchor::RightBottom => [w / 3.0 * 2.0, h / 3.0 * 2.0],
    }
}

/// `AnchorHelper.getPositions(GuiAnchor, ScaledResolution, w, h, scale)`
/// and the offsets of `AbstractModule.scaleAndTranslate` /
/// `getScaledPoints`: where a box of `w`×`h` (already multiplied by the
/// scale) sits in `anchor` before its translation.
pub fn anchor_offset(anchor: GuiAnchor, sw: i32, sh: i32, w: f32, h: f32) -> [f32; 2] {
    let (hw, hh) = ((sw / 2) as f32, (sh / 2) as f32);
    let (fw, fh) = (sw as f32, sh as f32);
    match anchor {
        GuiAnchor::LeftTop => [2.0, 2.0],
        GuiAnchor::LeftMiddle => [2.0, hh - h / 2.0],
        GuiAnchor::LeftBottom => [2.0, fh - h - 2.0],
        GuiAnchor::MiddleTop => [hw - w / 2.0, 2.0],
        GuiAnchor::MiddleMiddle => [hw - w / 2.0, hh - h / 2.0],
        GuiAnchor::MiddleBottomLeft => [hw - w, fh - h - 2.0],
        GuiAnchor::MiddleBottomRight => [hw, fh - h - 2.0],
        GuiAnchor::RightTop => [fw - w - 2.0, 2.0],
        GuiAnchor::RightMiddle => [fw - w, hh - h / 2.0],
        GuiAnchor::RightBottom => [fw - w, fh - h],
    }
}

/// `AnchorHelper.getPositions(AbstractModule, float, float, ...)`: where a
/// mod of `w`×`h` (scaled) dropped at `(x, y)` is centred in its new
/// section.
pub fn module_section_center(x: f32, y: f32, sw: i32, sh: i32, w: f32, h: f32) -> [f32; 2] {
    let (fw, fh) = (sw as f32, sh as f32);
    match anchor_at(x, y, sw, sh) {
        GuiAnchor::LeftTop => [w / 2.0, h / 2.0],
        GuiAnchor::RightTop => [fw / 3.0 - w / 2.0, h / 2.0],
        GuiAnchor::MiddleTop => [fw / 6.0, h / 2.0],
        GuiAnchor::LeftMiddle => [w / 2.0, fh / 6.0],
        GuiAnchor::RightMiddle => [fw / 3.0 - w / 2.0, fh / 6.0],
        GuiAnchor::MiddleMiddle => [fw / 6.0, fh / 6.0],
        GuiAnchor::LeftBottom | GuiAnchor::MiddleBottomRight => [w / 2.0, fh / 3.0 - h / 2.0],
        GuiAnchor::MiddleBottomLeft => [fw / 6.0 - w / 2.0, fh / 3.0 - h / 2.0],
        GuiAnchor::RightBottom => [fw / 3.0 - w / 2.0, fh / 3.0 - h / 2.0],
    }
}

/// `AnchorHelper.getSnapPositions`.
pub fn snap_offset(anchor: GuiAnchor) -> [f32; 2] {
    match anchor {
        GuiAnchor::RightMiddle => [-2.0, 0.0],
        GuiAnchor::LeftBottom => [2.0, -34.0],
        GuiAnchor::MiddleMiddle => [0.0, -50.0],
        _ => [0.0, 0.0],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sections_of_a_427x240_screen() {
        // 854×480 at GUI scale 2.
        let (sw, sh) = (427, 240);
        assert_eq!(anchor_at(10.0, 10.0, sw, sh), GuiAnchor::LeftTop);
        assert_eq!(anchor_at(141.9, 79.9, sw, sh), GuiAnchor::LeftTop);
        assert_eq!(anchor_at(142.0, 10.0, sw, sh), GuiAnchor::MiddleTop);
        assert_eq!(anchor_at(284.0, 10.0, sw, sh), GuiAnchor::MiddleTop);
        assert_eq!(anchor_at(284.5, 10.0, sw, sh), GuiAnchor::RightTop);
        assert_eq!(anchor_at(10.0, 100.0, sw, sh), GuiAnchor::LeftMiddle);
        assert_eq!(anchor_at(200.0, 100.0, sw, sh), GuiAnchor::MiddleMiddle);
        assert_eq!(anchor_at(300.0, 100.0, sw, sh), GuiAnchor::RightMiddle);
        assert_eq!(anchor_at(10.0, 200.0, sw, sh), GuiAnchor::LeftBottom);
        // 427 / 3 + 427 / 6 = 142 + 71 = 213.
        assert_eq!(anchor_at(213.0, 200.0, sw, sh), GuiAnchor::MiddleBottomLeft);
        assert_eq!(
            anchor_at(213.5, 200.0, sw, sh),
            GuiAnchor::MiddleBottomRight
        );
        assert_eq!(anchor_at(400.0, 200.0, sw, sh), GuiAnchor::RightBottom);
    }

    #[test]
    fn offsets_use_integer_halves() {
        // sw / 2 = 213 for 427.
        assert_eq!(
            anchor_offset(GuiAnchor::MiddleBottomRight, 427, 240, 50.0, 13.0),
            [213.0, 225.0]
        );
        assert_eq!(
            anchor_offset(GuiAnchor::MiddleBottomLeft, 427, 240, 50.0, 13.0),
            [163.0, 225.0]
        );
        assert_eq!(
            anchor_offset(GuiAnchor::RightTop, 427, 240, 56.0, 13.0),
            [369.0, 2.0]
        );
        assert_eq!(
            anchor_offset(GuiAnchor::RightBottom, 427, 240, 56.0, 13.0),
            [371.0, 227.0]
        );
        assert_eq!(
            anchor_offset(GuiAnchor::LeftMiddle, 427, 241, 56.0, 13.0),
            [2.0, 113.5]
        );
        assert_eq!(
            section_origin(400.0, 200.0, 427, 240),
            [427.0 / 3.0 * 2.0, 160.0]
        );
        assert_eq!(snap_offset(GuiAnchor::LeftBottom), [2.0, -34.0]);
        assert_eq!(
            GuiAnchor::from_label("right_top"),
            Some(GuiAnchor::RightTop)
        );
        assert_eq!(GuiAnchor::MiddleBottomLeft.horizontal(), Position::Right);
    }
}
