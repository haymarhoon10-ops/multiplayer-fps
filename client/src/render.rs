use crate::game::{Game, Remote, FOV};
use crate::theme::{self, Palette};
use macroquad::miniquad::{BlendFactor, BlendState, BlendValue, Equation, PrimitiveType};
use macroquad::models::Vertex;
use macroquad::prelude::*;
use shared::maze::Maze;
use shared::physics as phys;
use shared::{TILE, WALL_HEIGHT};

const VERTEX: &str = r#"#version 100
attribute vec3 position;
attribute vec2 texcoord;
attribute vec4 color0;
varying lowp vec4 color;
varying lowp vec2 uv;
varying highp float dist;
uniform mat4 Model;
uniform mat4 Projection;
void main() {
    gl_Position = Projection * Model * vec4(position, 1.0);
    color = color0 / 255.0;
    uv = texcoord;
    dist = gl_Position.w;
}
"#;

const FRAGMENT: &str = r#"#version 100
precision mediump float;
varying lowp vec4 color;
varying lowp vec2 uv;
varying highp float dist;
uniform sampler2D Texture;
uniform vec4 fog_color;
uniform vec2 fog_range;
void main() {
    vec4 c = color * texture2D(Texture, uv);
    float f = clamp((dist - fog_range.x) / (fog_range.y - fog_range.x), 0.0, 1.0);
    gl_FragColor = vec4(mix(c.rgb, fog_color.rgb, f), c.a);
}
"#;

pub struct Materials {
    pub tri: Material,
    pub line: Material,
}

impl Materials {
    // Compiles the GLSL distance-fog shader for triangles and lines. Invoked by: client run().
    pub fn new() -> Materials {
        let make = |primitive_type: PrimitiveType| {
            load_material(
                ShaderSource::Glsl {
                    vertex: VERTEX,
                    fragment: FRAGMENT,
                },
                MaterialParams {
                    pipeline_params: PipelineParams {
                        depth_test: Comparison::LessOrEqual,
                        depth_write: true,
                        color_blend: Some(BlendState::new(
                            Equation::Add,
                            BlendFactor::Value(BlendValue::SourceAlpha),
                            BlendFactor::OneMinusValue(BlendValue::SourceAlpha),
                        )),
                        primitive_type,
                        ..Default::default()
                    },
                    uniforms: vec![
                        UniformDesc::new("fog_color", UniformType::Float4),
                        UniformDesc::new("fog_range", UniformType::Float2),
                    ],
                    textures: vec![],
                },
            )
            .expect("fog shader failed to compile")
        };
        Materials {
            tri: make(PrimitiveType::Triangles),
            line: make(PrimitiveType::Lines),
        }
    }

    // Uploads fog color and near/far distance uniforms to both shaders. Invoked by: draw_scene().
    fn set_fog(&self, color: Color, near: f32, far: f32) {
        for m in [&self.tri, &self.line] {
            m.set_uniform("fog_color", vec4(color.r, color.g, color.b, 1.0));
            m.set_uniform("fog_range", vec2(near, far));
        }
    }
}

pub struct World {
    meshes: Vec<Mesh>,
}

struct MeshBuilder {
    done: Vec<Mesh>,
    verts: Vec<Vertex>,
    idx: Vec<u16>,
}

impl MeshBuilder {
    // Appends one colored quad (2 triangles) to the current mesh batch. Invoked by: build_world().
    fn quad(&mut self, p: [Vec3; 4], c: [Color; 4]) {
        if self.verts.len() + 4 > 4000 {
            self.flush();
        }
        let base = self.verts.len() as u16;
        for i in 0..4 {
            self.verts.push(Vertex::new2(p[i], Vec2::ZERO, c[i]));
        }
        self.idx
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    // Finalizes buffered vertices into a finished Mesh. Invoked by: MeshBuilder::quad(), build_world().
    fn flush(&mut self) {
        if self.verts.is_empty() {
            return;
        }
        self.done.push(Mesh {
            vertices: std::mem::take(&mut self.verts),
            indices: std::mem::take(&mut self.idx),
            texture: None,
        });
    }
}

// Deterministic tile hash for subtle wall shading variation. Invoked by: build_world().
fn hash(x: i32, y: i32) -> f32 {
    let mut h = (x as u32).wrapping_mul(374_761_393) ^ (y as u32).wrapping_mul(668_265_263);
    h = (h ^ (h >> 13)).wrapping_mul(1_274_126_177);
    (h & 0xffff) as f32 / 65535.0
}

// Pre-bakes the maze floor, visible walls, and vector outlines into batched meshes. Invoked by: Game::new(), Game::handle_msg().
pub fn build_world(maze: &Maze, pal: &Palette) -> World {
    let mut b = MeshBuilder {
        done: Vec::new(),
        verts: Vec::new(),
        idx: Vec::new(),
    };
    let h = WALL_HEIGHT;
    let edge_w = if pal.wall_edge.r + pal.wall_edge.g + pal.wall_edge.b > 1.5 {
        0.06
    } else {
        0.07
    };
    let lift = 0.015;
    for y in 0..maze.height as i32 {
        for x in 0..maze.width as i32 {
            let (x0, z0) = (x as f32 * TILE, y as f32 * TILE);
            let (x1, z1) = (x0 + TILE, z0 + TILE);
            if !maze.is_wall(x, y) {
                let c = if (x + y) % 2 == 0 {
                    pal.floor_a
                } else {
                    pal.floor_b
                };
                b.quad(
                    [
                        vec3(x0, 0.0, z0),
                        vec3(x1, 0.0, z0),
                        vec3(x1, 0.0, z1),
                        vec3(x0, 0.0, z1),
                    ],
                    [c; 4],
                );
                continue;
            }
            let base = if hash(x, y) > 0.7 {
                pal.wall_alt
            } else {
                pal.wall
            };
            let tint = 0.95 + hash(y, x) * 0.08;
            let faces = [
                (1, 0, 0.78, [vec3(x1, 0.0, z0), vec3(x1, 0.0, z1)]),
                (-1, 0, 0.78, [vec3(x0, 0.0, z1), vec3(x0, 0.0, z0)]),
                (0, 1, 1.0, [vec3(x1, 0.0, z1), vec3(x0, 0.0, z1)]),
                (0, -1, 1.0, [vec3(x0, 0.0, z0), vec3(x1, 0.0, z0)]),
            ];
            for (dx, dy, shade, [a, bb]) in faces {
                if maze.is_wall(x + dx, y + dy) {
                    continue;
                }
                let top = theme::scale(base, shade * tint);
                let bottom = theme::scale(base, shade * tint * 0.62);
                let up = vec3(0.0, h, 0.0);
                b.quad([a, bb, bb + up, a + up], [bottom, bottom, top, top]);
                let n = vec3(dx as f32, 0.0, dy as f32) * lift;
                let t = (bb - a).normalize() * edge_w;
                let e = vec3(0.0, edge_w, 0.0);
                let c = [pal.wall_edge; 4];
                let (a, bb) = (a + n, bb + n);
                b.quad([a + up - e, bb + up - e, bb + up, a + up], c);
                b.quad([a, bb, bb + e, a + e], c);
                b.quad([a, a + t, a + t + up, a + up], c);
                b.quad([bb - t, bb, bb + up, bb - t + up], c);
            }
        }
    }
    let y = 0.012;
    let fw = 0.035;
    let (w, d) = (maze.width as f32 * TILE, maze.height as f32 * TILE);
    let fc = [theme::with_alpha(pal.floor_line, 1.0); 4];
    for i in 0..=maze.width {
        let x = i as f32 * TILE;
        b.quad(
            [
                vec3(x - fw, y, 0.0),
                vec3(x + fw, y, 0.0),
                vec3(x + fw, y, d),
                vec3(x - fw, y, d),
            ],
            fc,
        );
    }
    for j in 0..=maze.height {
        let z = j as f32 * TILE;
        b.quad(
            [
                vec3(0.0, y, z - fw),
                vec3(w, y, z - fw),
                vec3(w, y, z + fw),
                vec3(0.0, y, z + fw),
            ],
            fc,
        );
    }
    b.flush();
    World { meshes: b.done }
}

// Builds the first-person 3D camera (or orbiting camera while dead). Invoked by: client run().
pub fn camera(g: &Game) -> Camera3D {
    let (eye, target) = if g.alive || g.death.is_none() {
        let eye = g.eye();
        let f = phys::forward(g.yaw, g.pitch);
        (eye, eye + vec3(f[0], f[1], f[2]))
    } else {
        let t = g
            .death
            .as_ref()
            .map(|(_, at)| (g.time - at) as f32)
            .unwrap_or(0.0);
        let rise = (t * 2.0).min(1.0);
        let ang = g.yaw + t * 0.4;
        let center = g.pos + vec3(0.0, 0.5, 0.0);
        let eye = center
            + vec3(
                ang.cos() * -4.0 * rise,
                1.6 + rise * 6.0,
                ang.sin() * -4.0 * rise,
            );
        (eye, center)
    };
    Camera3D {
        position: eye,
        target,
        up: Vec3::Y,
        fovy: FOV.to_radians(),
        z_near: 0.08,
        z_far: 500.0,
        ..Default::default()
    }
}

// Draws the pitch-adjusted sky gradient behind the 3D maze. Invoked by: draw_scene().
fn draw_sky(pal: &Palette, cam: &Camera3D) {
    set_default_camera();
    clear_background(pal.fog);
    let (w, h) = (screen_width(), screen_height());
    let dir = (cam.target - cam.position).normalize_or_zero();
    let pitch = dir.y.clamp(-0.999, 0.999).asin();
    let horizon = h * 0.5 + pitch.tan() / (cam.fovy * 0.5).tan() * h * 0.5;
    if horizon <= 0.0 {
        return;
    }
    let strips = 40;
    let top = horizon.min(h);
    for i in 0..strips {
        let y0 = top * i as f32 / strips as f32;
        let y1 = top * (i + 1) as f32 / strips as f32;
        let k = (y0 / horizon).powf(1.6);
        let c = theme::lerp_color(pal.sky_top, pal.sky_horizon, k);
        draw_rectangle(0.0, y0, w, y1 - y0 + 1.0, c);
    }
}

// Pushes a 3D transform matrix onto macroquad's GL stack. Invoked by: draw_player().
fn push(m: Mat4) {
    unsafe { get_internal_gl().quad_gl.push_model_matrix(m) }
}

// Pops the top 3D transform matrix from macroquad's GL stack. Invoked by: draw_player().
fn pop() {
    unsafe { get_internal_gl().quad_gl.pop_model_matrix() }
}

const EYEBALL_Y: f32 = phys::EYE_HEIGHT;
const EYEBALL_R: f32 = phys::EYEBALL_RADIUS;

// Renders a remote player as a floating Maze Wars eyeball with colored iris and pupil. Invoked by: draw_scene().
fn draw_player(r: &Remote, color: Color, t: f64) {
    let flash = r.protected && (t * 10.0).sin() > 0.0;
    let iris = if flash {
        theme::scale(color, 1.6)
    } else {
        color
    };
    let hover = (t * 2.0).sin() as f32 * 0.04;

    push(
        Mat4::from_translation(r.pos + vec3(0.0, EYEBALL_Y + hover, 0.0))
            * Mat4::from_rotation_y(-r.yaw)
            * Mat4::from_rotation_z(r.pitch),
    );
    draw_sphere(
        Vec3::ZERO,
        EYEBALL_R,
        None,
        Color::new(0.95, 0.95, 0.92, 1.0),
    );
    push(
        Mat4::from_translation(vec3(EYEBALL_R * 0.86, 0.0, 0.0))
            * Mat4::from_scale(vec3(0.35, 1.0, 1.0)),
    );
    draw_sphere(Vec3::ZERO, EYEBALL_R * 0.5, None, iris);
    pop();
    push(
        Mat4::from_translation(vec3(EYEBALL_R * 0.97, 0.0, 0.0))
            * Mat4::from_scale(vec3(0.35, 1.0, 1.0)),
    );
    draw_sphere(
        Vec3::ZERO,
        EYEBALL_R * 0.25,
        None,
        Color::new(0.03, 0.03, 0.05, 1.0),
    );
    pop();
    pop();
}

// Computes the front-of-pupil world position where remote tracers start. Invoked by: Game::handle_event().
pub fn remote_muzzle(r: &Remote) -> Vec3 {
    let (c, s) = (r.yaw.cos(), r.yaw.sin());
    let lx = EYEBALL_R + 0.1;
    r.pos + vec3(lx * c, EYEBALL_Y, lx * s)
}

// Renders the full 3D frame: sky, fogged maze, eyeballs, tracers, and spawn shields. Invoked by: client run().
pub fn draw_scene(g: &Game, mats: &Materials, cam: &Camera3D) {
    let pal = &g.palette;
    draw_sky(pal, cam);
    set_camera(cam);
    mats.set_fog(pal.fog, pal.fog_near, pal.fog_far);

    gl_use_material(&mats.tri);
    for m in &g.world.meshes {
        draw_mesh(m);
    }
    let t = g.time;
    for (id, r) in &g.remotes {
        if r.alive {
            draw_player(r, g.color_of(*id), t);
        }
    }

    gl_use_material(&mats.line);
    for tr in &g.tracers {
        let a = (tr.life / 0.09).clamp(0.0, 1.0);
        draw_line_3d(
            tr.from,
            tr.to,
            theme::with_alpha(theme::scale(tr.color, 1.4), a),
        );
    }
    for (_, r) in g.remotes.iter().filter(|(_, r)| r.alive && r.protected) {
        draw_sphere_wires(
            r.pos + vec3(0.0, EYEBALL_Y, 0.0),
            EYEBALL_R + 0.25,
            None,
            theme::with_alpha(SKYBLUE, 0.35),
        );
    }

    gl_use_default_material();
    set_default_camera();
}

// Projects a 3D world point to 2D screen coordinates (None if behind camera). Invoked by: hud::draw_name_tags().
pub fn project(view_proj: &Mat4, p: Vec3) -> Option<Vec2> {
    let c = *view_proj * p.extend(1.0);
    if c.w <= 0.05 {
        return None;
    }
    let ndc = c.truncate() / c.w;
    if ndc.x.abs() > 1.2 || ndc.y.abs() > 1.2 {
        return None;
    }
    Some(vec2(
        (ndc.x + 1.0) * 0.5 * screen_width(),
        (1.0 - ndc.y) * 0.5 * screen_height(),
    ))
}
