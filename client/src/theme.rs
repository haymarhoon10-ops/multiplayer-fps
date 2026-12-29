use macroquad::prelude::*;

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub sky_top: Color,
    pub sky_horizon: Color,
    pub fog: Color,
    pub fog_near: f32,
    pub fog_far: f32,
    pub wall: Color,
    pub wall_alt: Color,
    pub wall_edge: Color,
    pub floor_a: Color,
    pub floor_b: Color,
    pub floor_line: Color,
    pub map_wall: Color,
    pub map_floor: Color,
    pub accent: Color,
}

// Converts 0..255 RGB bytes into a macroquad Color. Invoked by: palette(), player_color().
const fn rgb(r: u8, g: u8, b: u8) -> Color {
    Color::new(r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0, 1.0)
}

// Returns the visual & fog color palette for levels 1..3. Invoked by: Game::new(), Game::handle_msg().
pub fn palette(theme: u8) -> Palette {
    match theme {
        0 => Palette {
            sky_top: rgb(64, 140, 235),
            sky_horizon: rgb(196, 226, 255),
            fog: rgb(196, 226, 255),
            fog_near: 45.0,
            fog_far: 140.0,
            wall: rgb(222, 226, 236),
            wall_alt: rgb(196, 204, 222),
            wall_edge: rgb(30, 36, 58),
            floor_a: rgb(122, 134, 150),
            floor_b: rgb(110, 121, 137),
            floor_line: rgb(88, 98, 114),
            map_wall: rgb(230, 234, 245),
            map_floor: rgb(40, 46, 62),
            accent: rgb(255, 196, 0),
        },
        1 => Palette {
            sky_top: rgb(40, 22, 70),
            sky_horizon: rgb(250, 140, 90),
            fog: rgb(196, 110, 92),
            fog_near: 22.0,
            fog_far: 75.0,
            wall: rgb(226, 160, 112),
            wall_alt: rgb(200, 130, 96),
            wall_edge: rgb(58, 20, 32),
            floor_a: rgb(92, 66, 74),
            floor_b: rgb(82, 58, 66),
            floor_line: rgb(60, 40, 48),
            map_wall: rgb(250, 170, 110),
            map_floor: rgb(46, 26, 40),
            accent: rgb(255, 120, 60),
        },
        _ => Palette {
            sky_top: rgb(2, 2, 8),
            sky_horizon: rgb(18, 8, 34),
            fog: rgb(10, 6, 22),
            fog_near: 8.0,
            fog_far: 38.0,
            wall: rgb(44, 50, 90),
            wall_alt: rgb(34, 40, 74),
            wall_edge: rgb(0, 240, 255),
            floor_a: rgb(12, 12, 22),
            floor_b: rgb(16, 15, 28),
            floor_line: rgb(255, 0, 170),
            map_wall: rgb(0, 200, 230),
            map_floor: rgb(10, 8, 22),
            accent: rgb(255, 0, 170),
        },
    }
}

// Maps a server-assigned color index to a distinct player color. Invoked by: Game::color_of(), hud::draw_minimap/draw_scoreboard.
pub fn player_color(i: u8) -> Color {
    const C: [Color; 16] = [
        rgb(255, 70, 70),
        rgb(60, 160, 255),
        rgb(80, 220, 100),
        rgb(255, 200, 40),
        rgb(200, 90, 255),
        rgb(255, 130, 30),
        rgb(40, 230, 220),
        rgb(255, 100, 190),
        rgb(170, 230, 60),
        rgb(120, 120, 255),
        rgb(255, 240, 160),
        rgb(160, 80, 40),
        rgb(0, 150, 120),
        rgb(230, 230, 230),
        rgb(140, 0, 60),
        rgb(90, 90, 110),
    ];
    C[(i % 16) as usize]
}

// Scales RGB brightness by factor k. Invoked by: render::build_world, render::draw_player, render::draw_scene.
pub fn scale(c: Color, k: f32) -> Color {
    Color::new(
        (c.r * k).min(1.0),
        (c.g * k).min(1.0),
        (c.b * k).min(1.0),
        c.a,
    )
}

// Returns a copy of color c with alpha a. Invoked by: render.rs, hud.rs.
pub fn with_alpha(c: Color, a: f32) -> Color {
    Color::new(c.r, c.g, c.b, a.clamp(0.0, 1.0))
}

// Linearly blends between colors a and b. Invoked by: render::draw_sky().
pub fn lerp_color(a: Color, b: Color, t: f32) -> Color {
    Color::new(
        a.r + (b.r - a.r) * t,
        a.g + (b.g - a.g) * t,
        a.b + (b.b - a.b) * t,
        a.a + (b.a - a.a) * t,
    )
}
