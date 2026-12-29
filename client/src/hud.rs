use crate::game::Game;
use crate::render::project;
use crate::theme::{self, with_alpha};
use macroquad::prelude::*;
use shared::physics as phys;
use shared::{weapon, TILE};

pub struct FpsCounter {
    frames: u32,
    acc: f32,
    pub fps: f32,
}

impl FpsCounter {
    // Creates a zeroed FPS counter. Invoked by: Game::new().
    pub fn new() -> FpsCounter {
        FpsCounter {
            frames: 0,
            acc: 0.0,
            fps: 0.0,
        }
    }

    // Updates measured FPS every 0.5 seconds. Invoked by: Game::frame().
    pub fn tick(&mut self, dt: f32) {
        self.frames += 1;
        self.acc += dt;
        if self.acc >= 0.5 {
            self.fps = self.frames as f32 / self.acc;
            self.frames = 0;
            self.acc = 0.0;
        }
    }
}

// Draws shadowed text at (x, y). Invoked by: HUD drawing helpers and overlays.
fn text(s: &str, x: f32, y: f32, size: f32, color: Color) {
    draw_text(
        s,
        x + 2.0,
        y + 2.0,
        size,
        Color::new(0.0, 0.0, 0.0, color.a * 0.55),
    );
    draw_text(s, x, y, size, color);
}

// Measures pixel width of a string at a font size. Invoked by: text_c(), text_r(), draw_feed().
fn text_w(s: &str, size: f32) -> f32 {
    measure_text(s, None, size as u16, 1.0).width
}

// Draws horizontally centered text at cx. Invoked by: draw(), draw_top_bar(), overlays.
fn text_c(s: &str, cx: f32, y: f32, size: f32, color: Color) {
    text(s, cx - text_w(s, size) * 0.5, y, size, color);
}

// Draws right-aligned text ending at rx. Invoked by: draw_pause().
fn text_r(s: &str, rx: f32, y: f32, size: f32, color: Color) {
    text(s, rx - text_w(s, size), y, size, color);
}

// Draws a translucent dark UI box with border. Invoked by: draw_fps/vitals/top_bar/scoreboard/pause.
fn panel(x: f32, y: f32, w: f32, h: f32, a: f32) {
    draw_rectangle(x, y, w, h, Color::new(0.03, 0.04, 0.07, a));
    draw_rectangle_lines(x, y, w, h, 1.0, Color::new(1.0, 1.0, 1.0, a * 0.25));
}

// Formats remaining seconds as MM:SS. Invoked by: draw_top_bar().
fn fmt_time(secs: f32) -> String {
    let s = secs.max(0.0).ceil() as u32;
    format!("{:02}:{:02}", s / 60, s % 60)
}

// Draws the entire 2D HUD, minimap, FPS, and active overlays. Invoked by: client run().
pub fn draw(g: &Game, cam: &Camera3D) {
    let (w, h) = (screen_width(), screen_height());
    let view_proj = cam.matrix();

    if g.alive {
        draw_name_tags(g, &view_proj);
        draw_crosshair(g, w, h);
        draw_vitals(g, h);
    }
    draw_top_bar(g, w);
    draw_minimap(g, w, h);
    draw_feed(g, w, h);
    draw_fps(g);
    if g.banner_t > 0.0 {
        draw_banner(g, w, h);
    }
    if !g.alive && g.match_over.is_none() {
        draw_death(g, w, h);
    }
    if g.match_over.is_some() {
        draw_match_over(g, w, h);
    } else if g.show_scores {
        draw_scoreboard(g, w, h, "SCOREBOARD");
    }
    if g.paused {
        draw_pause(g, w, h);
    }
    if g.connection_lost() {
        draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.6));
        text_c("CONNECTION LOST", w * 0.5, h * 0.45, 48.0, RED);
        text_c(
            "No data from the server for 5 seconds - waiting... (Esc, then Q to quit)",
            w * 0.5,
            h * 0.45 + 40.0,
            22.0,
            WHITE,
        );
    }
}

// Draws the top-left FPS and ping readout (green >= 50 FPS). Invoked by: draw().
fn draw_fps(g: &Game) {
    let col = if g.fps.fps >= 50.0 {
        Color::new(0.35, 1.0, 0.45, 1.0)
    } else {
        Color::new(1.0, 0.3, 0.3, 1.0)
    };
    panel(10.0, 10.0, 130.0, 58.0, 0.55);
    text(&format!("FPS {:.0}", g.fps.fps), 20.0, 38.0, 30.0, col);
    text(&format!("ping {:.0} ms", g.rtt_ms), 20.0, 58.0, 16.0, LIGHTGRAY);
}

// Draws the center crosshair and fire cooldown bar. Invoked by: draw().
fn draw_crosshair(g: &Game, w: f32, h: f32) {
    let (cx, cy) = (w * 0.5, h * 0.5);
    let white = Color::new(1.0, 1.0, 1.0, 0.95);
    let (gap, len) = (5.0, 9.0);
    for (dx, dy) in [(1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)] {
        let (x0, y0) = (cx + dx * gap, cy + dy * gap);
        let (x1, y1) = (cx + dx * (gap + len), cy + dy * (gap + len));
        draw_line(
            x0 + 1.0,
            y0 + 1.0,
            x1 + 1.0,
            y1 + 1.0,
            3.0,
            Color::new(0.0, 0.0, 0.0, 0.5),
        );
        draw_line(x0, y0, x1, y1, 2.0, white);
    }
    let ready = g.fire_cd <= 0.0;
    let dot = if ready {
        g.palette.accent
    } else {
        with_alpha(g.palette.accent, 0.3)
    };
    draw_circle(cx, cy, 1.8, dot);
    if g.fire_cd > 0.0 {
        let p = 1.0 - g.fire_cd / weapon::FIRE_INTERVAL;
        draw_rectangle(cx - 20.0, cy + 26.0, 40.0, 3.0, Color::new(0.0, 0.0, 0.0, 0.5));
        draw_rectangle(cx - 20.0, cy + 26.0, 40.0 * p, 3.0, g.palette.accent);
    }
}

// Draws the bottom-left kills, deaths, and spawn-shield indicator. Invoked by: draw().
fn draw_vitals(g: &Game, h: f32) {
    panel(20.0, h - 86.0, 280.0, 66.0, 0.55);
    if let Some(e) = g.my_entry() {
        text(&format!("{}", e.kills), 34.0, h - 38.0, 52.0, WHITE);
        text("KILLS", 34.0, h - 26.0, 16.0, LIGHTGRAY);
        text(&format!("{}", e.deaths), 150.0, h - 38.0, 52.0, LIGHTGRAY);
        text("DEATHS", 150.0, h - 26.0, 16.0, LIGHTGRAY);
    }
    if g.protected {
        text("SPAWN SHIELD", 34.0, h - 70.0, 16.0, SKYBLUE);
    }
}

// Draws the top-center round timer, current level, and leader. Invoked by: draw().
fn draw_top_bar(g: &Game, w: f32) {
    let cx = w * 0.5;
    panel(cx - 150.0, 10.0, 300.0, 58.0, 0.55);
    let tc = if g.time_left < 30.0 && !g.intermission {
        RED
    } else {
        WHITE
    };
    text_c(&fmt_time(g.time_left), cx, 42.0, 34.0, tc);
    let leader = g
        .roster
        .values()
        .max_by_key(|e| (e.kills, std::cmp::Reverse(e.deaths)));
    let line = match leader {
        Some(l) if l.kills > 0 => format!(
            "LEVEL {}/{}  -  LEADER {} ({}/{})",
            g.level.number, g.level.total, l.name, l.kills, g.level.score_limit
        ),
        _ => format!(
            "LEVEL {}/{}  -  FIRST TO {} KILLS",
            g.level.number, g.level.total, g.level.score_limit
        ),
    };
    text_c(&line, cx, 60.0, 16.0, LIGHTGRAY);
}

// Computes top-right minimap origin and pixel cell size. Invoked by: draw_minimap(), draw_feed().
fn minimap_rect(g: &Game, w: f32, h: f32) -> (f32, f32, f32) {
    let max_dim = g.maze.width.max(g.maze.height) as f32;
    let size = (h * 0.3).clamp(150.0, 260.0);
    let cell = (size / max_dim).floor().max(2.0);
    let total = cell * max_dim;
    (w - total - 14.0, 14.0, cell)
}

// Draws the full maze minimap, live player arrow/view cone, and visible/pinged enemies. Invoked by: draw().
fn draw_minimap(g: &Game, w: f32, h: f32) {
    let (ox, oy, cell) = minimap_rect(g, w, h);
    let (mw, mh) = (g.maze.width as f32 * cell, g.maze.height as f32 * cell);
    let pal = &g.palette;
    draw_rectangle(ox - 4.0, oy - 4.0, mw + 8.0, mh + 8.0, Color::new(0.0, 0.0, 0.0, 0.6));
    draw_rectangle(ox, oy, mw, mh, with_alpha(pal.map_floor, 0.85));
    for y in 0..g.maze.height as i32 {
        for x in 0..g.maze.width as i32 {
            if g.maze.is_wall(x, y) {
                draw_rectangle(
                    ox + x as f32 * cell,
                    oy + y as f32 * cell,
                    cell,
                    cell,
                    with_alpha(pal.map_wall, 0.9),
                );
            }
        }
    }
    draw_rectangle_lines(
        ox - 4.0,
        oy - 4.0,
        mw + 8.0,
        mh + 8.0,
        2.0,
        with_alpha(pal.accent, 0.8),
    );
    let to_map = |p: Vec3| vec2(ox + p.x / TILE * cell, oy + p.z / TILE * cell);

    let eye = [g.eye().x, g.eye().y, g.eye().z];
    for (id, r) in &g.remotes {
        if !r.alive {
            continue;
        }
        let chest = [r.pos.x, r.pos.y + 1.1, r.pos.z];
        let visible = g.alive && phys::line_of_sight(&g.maze, eye, chest);
        let pinged = g.time - r.last_shot < 1.2;
        if visible || pinged {
            let p = to_map(r.pos);
            let c = g.color_of(*id);
            let rad = (cell * 0.45).max(3.0);
            if pinged && !visible {
                let k = ((g.time - r.last_shot) / 1.2) as f32;
                draw_circle_lines(p.x, p.y, rad + k * cell * 2.0, 1.5, with_alpha(c, 1.0 - k));
            }
            draw_circle(p.x, p.y, rad, c);
            draw_circle_lines(p.x, p.y, rad, 1.0, BLACK);
        }
    }

    let p = to_map(g.pos);
    let fov = 0.6;
    let len = cell * 4.0;
    let a = vec2((g.yaw - fov).cos(), (g.yaw - fov).sin()) * len + p;
    let b = vec2((g.yaw + fov).cos(), (g.yaw + fov).sin()) * len + p;
    draw_triangle(p, a, b, with_alpha(WHITE, 0.15));
    let s = (cell * 0.9).max(6.0);
    let f = vec2(g.yaw.cos(), g.yaw.sin());
    let r = vec2(-f.y, f.x);
    let tip = p + f * s;
    let l = p - f * s * 0.6 + r * s * 0.6;
    let rr = p - f * s * 0.6 - r * s * 0.6;
    let me = g
        .my_entry()
        .map(|e| theme::player_color(e.color))
        .unwrap_or(YELLOW);
    draw_triangle(tip, l, rr, me);
    draw_triangle_lines(tip, l, rr, 1.5, WHITE);
}

// Draws recent kill and join/leave messages below the minimap. Invoked by: draw().
fn draw_feed(g: &Game, w: f32, h: f32) {
    let (_, oy, cell) = minimap_rect(g, w, h);
    let mut y = g.maze.height as f32 * cell + oy + 24.0;
    for e in &g.feed {
        let a = e.t.min(1.0);
        let total: f32 = e.parts.iter().map(|(s, _)| text_w(s, 18.0)).sum();
        let mut x = w - 16.0 - total;
        draw_rectangle(
            x - 8.0,
            y - 17.0,
            total + 16.0,
            24.0,
            Color::new(0.0, 0.0, 0.0, 0.45 * a),
        );
        for (s, c) in &e.parts {
            text(s, x, y, 18.0, with_alpha(*c, a));
            x += text_w(s, 18.0);
        }
        y += 28.0;
    }
}

// Draws floating player names above visible remote eyeballs. Invoked by: draw().
fn draw_name_tags(g: &Game, vp: &Mat4) {
    let eye = g.eye();
    for (id, r) in &g.remotes {
        if !r.alive {
            continue;
        }
        let head = r.pos + vec3(0.0, phys::EYE_HEIGHT + phys::EYEBALL_RADIUS + 0.35, 0.0);
        let d = (head - eye).length();
        if d > 45.0 || !phys::line_of_sight(&g.maze, eye.into(), head.into()) {
            continue;
        }
        let Some(s) = project(vp, head) else {
            continue;
        };
        let label = g.name_of(*id);
        let size = (22.0 - d * 0.2).max(13.0);
        let c = g.color_of(*id);
        text_c(&label, s.x, s.y, size, c);
    }
}

// Draws the fading level-start banner with difficulty bars. Invoked by: draw().
fn draw_banner(g: &Game, w: f32, h: f32) {
    let a = (g.banner_t.min(1.0))
        .min((5.0 - g.banner_t) * 3.0)
        .clamp(0.0, 1.0);
    let y = h * 0.2;
    draw_rectangle(0.0, y - 60.0, w, 130.0, Color::new(0.0, 0.0, 0.0, 0.55 * a));
    let accent = with_alpha(g.palette.accent, a);
    let label = format!("LEVEL {} OF {}", g.level.number, g.level.total);
    text_c(&label, w * 0.5, y - 28.0, 22.0, accent);
    text_c(&g.level.name, w * 0.5, y + 20.0, 60.0, with_alpha(WHITE, a));
    text_c(
        &format!("{}   |   {} dead ends", g.level.subtitle, g.level.dead_ends),
        w * 0.5,
        y + 52.0,
        20.0,
        with_alpha(LIGHTGRAY, a),
    );
    let diff = (g.level.theme.min(2) + 1) as usize;
    for i in 0..3 {
        let c = if i < diff {
            accent
        } else {
            Color::new(1.0, 1.0, 1.0, 0.2 * a)
        };
        draw_rectangle(w * 0.5 - 45.0 + i as f32 * 32.0, y + 62.0, 26.0, 5.0, c);
    }
}

// Draws the eliminated screen and respawn countdown. Invoked by: draw().
fn draw_death(g: &Game, w: f32, h: f32) {
    let Some((killer, at)) = &g.death else {
        return;
    };
    let t = (g.time - at) as f32;
    let a = (t * 3.0).min(1.0);
    draw_rectangle(0.0, 0.0, w, h, Color::new(0.35, 0.0, 0.0, 0.25 * a));
    text_c(
        "ELIMINATED",
        w * 0.5,
        h * 0.38,
        64.0,
        Color::new(1.0, 0.25, 0.25, a),
    );
    if !killer.is_empty() {
        text_c(
            &format!("by {killer}"),
            w * 0.5,
            h * 0.38 + 40.0,
            28.0,
            with_alpha(WHITE, a),
        );
    }
    let left = (weapon::RESPAWN_TIME - t).max(0.0);
    text_c(
        &format!("respawning in {left:.1}"),
        w * 0.5,
        h * 0.38 + 76.0,
        22.0,
        with_alpha(LIGHTGRAY, a),
    );
}

// Draws the sorted player standings table. Invoked by: draw(), draw_match_over().
fn draw_scoreboard(g: &Game, w: f32, h: f32, title: &str) {
    let mut rows: Vec<_> = g.roster.values().collect();
    rows.sort_by_key(|e| (std::cmp::Reverse(e.kills), e.deaths));
    let pw = 620.0f32.min(w - 40.0);
    let ph = 110.0 + rows.len() as f32 * 28.0;
    let (x, y) = ((w - pw) * 0.5, (h - ph) * 0.5);
    panel(x, y, pw, ph, 0.82);
    text_c(title, w * 0.5, y + 38.0, 32.0, g.palette.accent);
    let cols = [
        x + 20.0,
        x + pw - 300.0,
        x + pw - 230.0,
        x + pw - 160.0,
        x + pw - 80.0,
    ];
    let hy = y + 72.0;
    for (i, label) in ["PLAYER", "KILLS", "DEATHS", "K/D", "PING"].iter().enumerate() {
        text(label, cols[i], hy, 16.0, GRAY);
    }
    for (i, e) in rows.iter().enumerate() {
        let ry = hy + 28.0 + i as f32 * 28.0;
        if e.id == g.my_id {
            draw_rectangle(
                x + 8.0,
                ry - 19.0,
                pw - 16.0,
                26.0,
                Color::new(1.0, 1.0, 1.0, 0.08),
            );
        }
        let c = theme::player_color(e.color);
        draw_rectangle(cols[0], ry - 13.0, 10.0, 10.0, c);
        text(&format!("{}. {}", i + 1, e.name), cols[0] + 18.0, ry, 20.0, WHITE);
        text(&e.kills.to_string(), cols[1], ry, 20.0, WHITE);
        text(&e.deaths.to_string(), cols[2], ry, 20.0, WHITE);
        let kd = e.kills as f32 / e.deaths.max(1) as f32;
        text(&format!("{kd:.2}"), cols[3], ry, 20.0, WHITE);
        text(&format!("{}", e.ping_ms), cols[4], ry, 20.0, LIGHTGRAY);
    }
}

// Draws the round-over winner screen and next-level countdown. Invoked by: draw().
fn draw_match_over(g: &Game, w: f32, h: f32) {
    let Some(m) = &g.match_over else {
        return;
    };
    let t = (g.time - m.at) as f32;
    draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, (t * 2.0).min(0.55)));
    text_c("ROUND OVER", w * 0.5, 120.0, 64.0, g.palette.accent);
    text_c(&format!("{} WINS", m.winner), w * 0.5, 165.0, 34.0, WHITE);
    draw_scoreboard(g, w, h, "FINAL STANDINGS");
    let left = (8.0 - t).max(0.0);
    text_c(
        &format!("NEXT: {}  in {:.0}s", m.next, left.ceil()),
        w * 0.5,
        h - 60.0,
        26.0,
        LIGHTGRAY,
    );
}

// Draws the pause / controls overlay when mouse is released. Invoked by: draw().
fn draw_pause(g: &Game, w: f32, h: f32) {
    draw_rectangle(0.0, 0.0, w, h, Color::new(0.0, 0.0, 0.0, 0.6));
    let pw = 560.0f32.min(w - 40.0);
    let ph = 340.0;
    let (x, y) = ((w - pw) * 0.5, (h - ph) * 0.5);
    panel(x, y, pw, ph, 0.9);
    text_c("G R I D L O C K", w * 0.5, y + 50.0, 44.0, g.palette.accent);
    text_c("CLICK TO PLAY", w * 0.5, y + 90.0, 26.0, WHITE);
    let lines = [
        ("WASD / arrows", "move"),
        ("Mouse", "look"),
        ("Left click", "fire (one hit kills)"),
        ("Tab", "scoreboard"),
        ("Q", "quit game"),
    ];
    for (i, (k, v)) in lines.iter().enumerate() {
        let ly = y + 140.0 + i as f32 * 26.0;
        text_r(k, w * 0.5 - 12.0, ly, 18.0, g.palette.accent);
        text(v, w * 0.5 + 12.0, ly, 18.0, LIGHTGRAY);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fps_counter_measures_above_fifty_fps() {
        let mut fps = FpsCounter::new();
        for _ in 0..35 {
            fps.tick(1.0 / 60.0);
        }
        assert!(fps.fps > 50.0, "expected > 50 fps, got {}", fps.fps);
    }
}

