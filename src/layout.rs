//! Where everything goes in the movie. Only numbers, nothing is drawn here.

use eframe::egui::{Rect, Vec2, pos2, vec2};
use serde::{Deserialize, Serialize};

/// The biggest picture that H.264 video can hold.
const MAX_SIDE: f32 = 4096.0;
const MAX_AREA: f32 = 4096.0 * 2304.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Corner {
    TopLeft,
    TopRight,
    BottomLeft,
    #[default]
    BottomRight,
}

impl Corner {
    pub const ALL: [Corner; 4] = [
        Corner::TopLeft,
        Corner::TopRight,
        Corner::BottomLeft,
        Corner::BottomRight,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Corner::TopLeft => "Top left",
            Corner::TopRight => "Top right",
            Corner::BottomLeft => "Bottom left",
            Corner::BottomRight => "Bottom right",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Size {
    Small,
    #[default]
    Medium,
    Large,
}

impl Size {
    pub const ALL: [Size; 3] = [Size::Small, Size::Medium, Size::Large];

    pub fn name(self) -> &'static str {
        match self {
            Size::Small => "Small",
            Size::Medium => "Medium",
            Size::Large => "Large",
        }
    }

    /// Height of the camera, compared to the height of the picture.
    fn share(self) -> f32 {
        match self {
            Size::Small => 0.18,
            Size::Medium => 0.26,
            Size::Large => 0.38,
        }
    }
}

/// Puts screens next to each other the way they stand on the desk. Screens in between that are
/// left out leave no hole.
pub fn pack(screens: &[Rect]) -> Vec<Rect> {
    let columns: Vec<_> = screens.iter().map(|s| (s.min.x, s.max.x)).collect();
    let rows: Vec<_> = screens.iter().map(|s| (s.min.y, s.max.y)).collect();
    screens
        .iter()
        .map(|screen| {
            let corner = pos2(filled(&columns, screen.min.x), filled(&rows, screen.min.y));
            Rect::from_min_size(corner, screen.size())
        })
        .collect()
}

/// How much of the way up to `end` is covered by at least one of the spans.
fn filled(spans: &[(f32, f32)], end: f32) -> f32 {
    let mut spans = spans.to_vec();
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let (mut sum, mut reached) = (0.0, f32::MIN);
    for (from, to) in spans {
        let (from, to) = (from.max(reached), to.min(end));
        if to > from {
            sum += to - from;
            reached = to;
        }
    }
    sum
}

/// The size of everything together, starting at zero.
pub fn bounds(places: &[Rect]) -> Vec2 {
    let corner = |sum: Vec2, place: &Rect| sum.max(place.max.to_vec2());
    places.iter().fold(Vec2::ZERO, corner)
}

/// Size of the movie in pixels. Is as big as the content, unless video cannot be that big.
pub fn movie_size(content: Vec2) -> [u32; 2] {
    let scale = (MAX_SIDE / content.x)
        .min(MAX_SIDE / content.y)
        .min((MAX_AREA / (content.x * content.y)).sqrt())
        .min(1.0);
    // Video needs even numbers.
    let even = |side: f32| ((side * scale / 2.0) as u32 * 2).max(64);
    [even(content.x), even(content.y)]
}

/// As big as possible in the middle of `area`, without changing the shape.
pub fn fit(content: Vec2, area: Rect) -> Rect {
    let scale = (area.width() / content.x).min(area.height() / content.y);
    // A few pixels of difference are not worth blurring everything.
    let scale = if (scale - 1.0).abs() < 0.004 {
        1.0
    } else {
        scale
    };
    Rect::from_center_size(area.center(), content * scale)
}

/// Where the camera goes on top of the movie.
pub fn camera_place(movie: Vec2, camera: Vec2, corner: Corner, size: Size) -> Rect {
    // Several screens next to each other should not get a giant camera, nor a phone-like
    // window one that is as wide as the window.
    let height = movie.y.min(movie.x * 9.0 / 16.0);
    let camera = vec2(camera.x / camera.y, 1.0) * height * size.share();
    let space = height * 0.025;
    let left = space;
    let right = movie.x - space - camera.x;
    let top = space;
    let bottom = movie.y - space - camera.y;
    let corner = match corner {
        Corner::TopLeft => pos2(left, top),
        Corner::TopRight => pos2(right, top),
        Corner::BottomLeft => pos2(left, bottom),
        Corner::BottomRight => pos2(right, bottom),
    };
    Rect::from_min_size(corner, camera)
}

/// How round the corners of the camera are.
pub fn camera_rounding(place: Rect) -> f32 {
    place.height() * 0.08
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(x: f32, y: f32, w: f32, h: f32) -> Rect {
        Rect::from_min_size(pos2(x, y), vec2(w, h))
    }

    #[test]
    fn screens_stand_like_on_the_desk() {
        // The second one is left of the main screen and a little lower.
        let screens = [
            screen(0.0, 0.0, 1920.0, 1080.0),
            screen(-1280.0, 200.0, 1280.0, 1024.0),
        ];
        let packed = pack(&screens);
        assert_eq!(packed[0], screen(1280.0, 0.0, 1920.0, 1080.0));
        assert_eq!(packed[1], screen(0.0, 200.0, 1280.0, 1024.0));
        assert_eq!(bounds(&packed), vec2(3200.0, 1224.0));
    }

    #[test]
    fn no_hole_for_a_screen_that_is_left_out() {
        let packed = pack(&[
            screen(0.0, 0.0, 1920.0, 1080.0),
            screen(3840.0, 0.0, 1920.0, 1080.0),
        ]);
        assert_eq!(packed[1], screen(1920.0, 0.0, 1920.0, 1080.0));
        // A single screen always starts at zero.
        let single = pack(&[screen(1920.0, -300.0, 1920.0, 1080.0)]);
        assert_eq!(single, [screen(0.0, 0.0, 1920.0, 1080.0)]);
        assert_eq!(bounds(&[]), Vec2::ZERO);
    }

    #[test]
    fn movies_fit_into_video() {
        assert_eq!(movie_size(vec2(1920.0, 1080.0)), [1920, 1080]);
        assert_eq!(movie_size(vec2(1919.0, 1079.0)), [1918, 1078]);
        assert_eq!(movie_size(vec2(5120.0, 1440.0)), [4096, 1152]);
        assert_eq!(movie_size(vec2(2160.0, 3840.0)), [2160, 3840]);
        assert_eq!(movie_size(vec2(10.0, 10.0)), [64, 64]);
        let [w, h] = movie_size(vec2(5000.0, 5000.0));
        assert!(w == h && w * h <= 4096 * 2304 && w > 3000);
    }

    #[test]
    fn camera_stays_inside() {
        for movie in [
            vec2(1920.0, 1080.0),
            vec2(3840.0, 1080.0),
            vec2(500.0, 1100.0),
        ] {
            let area = Rect::from_min_size(pos2(0.0, 0.0), movie);
            for corner in Corner::ALL {
                for size in Size::ALL {
                    let place = camera_place(movie, vec2(1280.0, 720.0), corner, size);
                    assert!(area.contains_rect(place), "{movie:?} {corner:?} {size:?}");
                    assert!((place.aspect_ratio() - 16.0 / 9.0).abs() < 0.01);
                }
            }
        }
    }
}
