use crate::hud::FpsCounter;
use crate::net::Connection;
use crate::render::{self, World};
use crate::theme::{self, Palette};
use macroquad::prelude::*;
use shared::maze::Maze;
use shared::net::{
    ClientMsg, GameEvent, NetPlayer, PlayerId, RosterEntry, ServerMsg, FLAG_ALIVE, FLAG_PROTECTED,
};
use shared::physics as phys;
use shared::weapon;
use std::collections::{BTreeMap, HashMap, VecDeque};

pub const INTERP_DELAY: f64 = 0.1;
pub const FOV: f32 = 70.0;
const MOUSE_SENS: f32 = 0.0022;

pub struct LevelInfo {
    pub level_id: u32,
    pub theme: u8,
    pub number: u8,
    pub total: u8,
    pub name: String,
    pub subtitle: String,
    pub score_limit: u16,
    pub dead_ends: usize,
}

pub struct Remote {
    buf: VecDeque<(f64, NetPlayer)>,
    pub pos: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    pub alive: bool,
    pub protected: bool,
    pub last_shot: f64,
}

impl Remote {
    // Creates an empty interpolation buffer for a remote player. Invoked by: Game::handle_msg().
    fn new() -> Remote {
        Remote {
            buf: VecDeque::new(),
            pos: Vec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            alive: false,
            protected: false,
            last_shot: -10.0,
        }
    }

    // Interpolates remote player position and aim at render time t (snapping on teleport). Invoked by: Game::interpolate().
    fn interpolate(&mut self, t: f64) {
        let (Some(first), Some(last)) = (self.buf.front(), self.buf.back()) else {
            return;
        };
        let (a, b, k) = if t <= first.0 {
            (first, first, 0.0)
        } else if t >= last.0 {
            (last, last, 0.0)
        } else {
            let i = self
                .buf
                .iter()
                .position(|(st, _)| *st > t)
                .unwrap_or(self.buf.len() - 1);
            let a = &self.buf[i - 1];
            let b = &self.buf[i];
            let k = ((t - a.0) / (b.0 - a.0).max(1e-6)) as f32;
            (a, b, k)
        };
        let (pa, pb) = (&a.1, &b.1);
        let (k, src) = if pa.teleport != pb.teleport {
            (
                if k < 0.5 { 0.0 } else { 1.0 },
                if k < 0.5 { pa } else { pb },
            )
        } else {
            (k, if k < 0.5 { pa } else { pb })
        };
        self.pos = vec3(
            pa.pos[0] + (pb.pos[0] - pa.pos[0]) * k,
            pa.pos[1] + (pb.pos[1] - pa.pos[1]) * k,
            pa.pos[2] + (pb.pos[2] - pa.pos[2]) * k,
        );
        self.yaw = lerp_angle(pa.yaw, pb.yaw, k);
        self.pitch = pa.pitch + (pb.pitch - pa.pitch) * k;
        self.alive = src.flags & FLAG_ALIVE != 0;
        self.protected = src.flags & FLAG_PROTECTED != 0;
    }
}

// Interpolates along the shortest circular path between angles a and b. Invoked by: Remote::interpolate().
fn lerp_angle(a: f32, b: f32, k: f32) -> f32 {
    let mut d = (b - a) % std::f32::consts::TAU;
    if d > std::f32::consts::PI {
        d -= std::f32::consts::TAU;
    } else if d < -std::f32::consts::PI {
        d += std::f32::consts::TAU;
    }
    a + d * k
}

pub struct Tracer {
    pub from: Vec3,
    pub to: Vec3,
    pub color: Color,
    pub life: f32,
}

pub struct FeedEntry {
    pub parts: Vec<(String, Color)>,
    pub t: f32,
}

pub struct MatchOver {
    pub winner: String,
    pub next: String,
    pub at: f64,
}

pub struct Game {
    pub conn: Connection,
    pub my_id: PlayerId,
    pub level: LevelInfo,
    pub maze: Maze,
    pub palette: Palette,
    pub world: World,
    pub roster: BTreeMap<PlayerId, RosterEntry>,
    pub remotes: HashMap<PlayerId, Remote>,

    pub pos: Vec3,
    pub vel: Vec2,
    pub yaw: f32,
    pub pitch: f32,
    pub alive: bool,
    pub protected: bool,
    teleport_ack: u16,
    spawned: bool,

    pub fire_cd: f32,

    pub time: f64,
    server_time: f64,
    render_time: f64,
    pub last_packet: f64,
    pub time_left: f32,
    pub intermission: bool,
    pub rtt_ms: f32,
    last_ping: f64,
    state_accum: f32,
    last_level_req: f64,

    pub tracers: Vec<Tracer>,
    pub feed: Vec<FeedEntry>,
    pub death: Option<(String, f64)>,
    pub banner_t: f32,
    pub match_over: Option<MatchOver>,

    pub paused: bool,
    pub show_scores: bool,
    pub fps: FpsCounter,
    pub quit: bool,
    mouse_last: Option<Vec2>,
}

impl Game {
    // Initializes client game state and applies handshake messages. Invoked by: client run().
    pub fn new(conn: Connection) -> Game {
        let maze = Maze::builtin(0);
        let palette = theme::palette(0);
        let world = render::build_world(&maze, &palette);
        let my_id = conn.my_id;
        let mut g = Game {
            conn,
            my_id,
            level: LevelInfo {
                level_id: u32::MAX,
                theme: 0,
                number: 1,
                total: 3,
                name: String::new(),
                subtitle: String::new(),
                score_limit: 0,
                dead_ends: 0,
            },
            maze,
            palette,
            world,
            roster: BTreeMap::new(),
            remotes: HashMap::new(),
            pos: Vec3::ZERO,
            vel: Vec2::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            alive: false,
            protected: false,
            teleport_ack: 0,
            spawned: false,
            fire_cd: 0.0,
            time: get_time(),
            server_time: 0.0,
            render_time: 0.0,
            last_packet: get_time(),
            time_left: 0.0,
            intermission: false,
            rtt_ms: 0.0,
            last_ping: 0.0,
            state_accum: 0.0,
            last_level_req: 0.0,
            tracers: Vec::new(),
            feed: Vec::new(),
            death: None,
            banner_t: 0.0,
            match_over: None,
            paused: false,
            show_scores: false,
            fps: FpsCounter::new(),
            quit: false,
            mouse_last: None,
        };
        let pending = std::mem::take(&mut g.conn.pending);
        for m in pending {
            g.handle_msg(m);
        }
        g
    }

    // Looks up a player's display name from the roster. Invoked by: handle_event(), hud::draw_name_tags().
    pub fn name_of(&self, id: PlayerId) -> String {
        self.roster
            .get(&id)
            .map(|r| r.name.clone())
            .unwrap_or_else(|| format!("#{id}"))
    }

    // Looks up a player's assigned color from the roster. Invoked by: handle_event(), render::draw_scene(), hud.rs.
    pub fn color_of(&self, id: PlayerId) -> Color {
        self.roster
            .get(&id)
            .map(|r| theme::player_color(r.color))
            .unwrap_or(WHITE)
    }

    // Returns the local player's 3D eye position. Invoked by: fire(), render::camera(), hud::draw_minimap/name_tags.
    pub fn eye(&self) -> Vec3 {
        self.pos + vec3(0.0, phys::EYE_HEIGHT, 0.0)
    }

    // Returns the local player's scoreboard entry. Invoked by: hud::draw_vitals(), hud::draw_minimap().
    pub fn my_entry(&self) -> Option<&RosterEntry> {
        self.roster.get(&self.my_id)
    }

    // Advances one client frame: FPS, network, input, movement, weapon, sync, interpolation, effects. Invoked by: client run().
    pub fn frame(&mut self, dt: f32) {
        self.time = get_time();
        self.fps.tick(get_frame_time());
        self.network();
        self.input();
        self.simulate(dt);
        self.weapon(dt);
        self.send_state(dt);
        self.interpolate(dt);
        self.update_fx(dt);
    }

    // Polls incoming UDP packets and sends a 1 Hz Ping. Invoked by: Game::frame().
    fn network(&mut self) {
        for msg in self.conn.poll() {
            self.last_packet = self.time;
            self.handle_msg(msg);
        }
        if self.time - self.last_ping > 1.0 {
            self.last_ping = self.time;
            self.conn.send(&ClientMsg::Ping {
                t: self.time,
                rtt_ms: self.rtt_ms.round() as u16,
            });
        }
    }

    // Applies an incoming ServerMsg (level rebuild, snapshot buffering, roster, events, pong). Invoked by: Game::new(), Game::network().
    fn handle_msg(&mut self, msg: ServerMsg) {
        match msg {
            ServerMsg::Level {
                level_id,
                theme,
                number,
                total,
                name,
                subtitle,
                width,
                height,
                bits,
                score_limit,
            } => {
                if level_id == self.level.level_id {
                    return;
                }
                let Some(maze) = Maze::unpack_bits(width as usize, height as usize, &bits, &name)
                else {
                    return;
                };
                self.level = LevelInfo {
                    level_id,
                    theme,
                    number,
                    total,
                    name,
                    subtitle,
                    score_limit,
                    dead_ends: maze.dead_ends(),
                };
                self.palette = theme::palette(theme);
                self.world = render::build_world(&maze, &self.palette);
                self.maze = maze;
                self.remotes.clear();
                self.tracers.clear();
                self.banner_t = 5.0;
                self.match_over = None;
                self.death = None;
                self.spawned = false;
            }
            ServerMsg::Snapshot {
                time,
                level_id,
                time_left,
                intermission,
                players,
            } => {
                if level_id != self.level.level_id {
                    if self.time - self.last_level_req > 0.5 {
                        self.last_level_req = self.time;
                        self.conn.send(&ClientMsg::RequestLevel);
                    }
                    return;
                }
                if time <= self.server_time {
                    return;
                }
                if self.server_time == 0.0 {
                    self.render_time = time - INTERP_DELAY;
                }
                self.server_time = time;
                self.time_left = time_left;
                if !intermission && self.intermission {
                    self.match_over = None;
                }
                self.intermission = intermission;
                for p in &players {
                    if p.id == self.my_id {
                        self.apply_self(p);
                    } else {
                        let r = self.remotes.entry(p.id).or_insert_with(Remote::new);
                        r.buf.push_back((time, p.clone()));
                        while r.buf.len() > 2 && r.buf[1].0 < time - 1.0 {
                            r.buf.pop_front();
                        }
                    }
                }
                self.remotes
                    .retain(|id, _| players.iter().any(|p| p.id == *id));
            }
            ServerMsg::Roster { players } => {
                self.roster = players.into_iter().map(|p| (p.id, p)).collect();
            }
            ServerMsg::Event(e) => self.handle_event(e),
            ServerMsg::Pong { t } => {
                let rtt = ((self.time - t) * 1000.0) as f32;
                self.rtt_ms = if self.rtt_ms == 0.0 {
                    rtt
                } else {
                    self.rtt_ms * 0.7 + rtt * 0.3
                };
            }
            ServerMsg::Welcome { .. } | ServerMsg::Reject { .. } => {}
        }
    }

    // Reconciles local alive/shield state and snaps position on server teleports. Invoked by: Game::handle_msg().
    fn apply_self(&mut self, p: &NetPlayer) {
        let alive = p.flags & FLAG_ALIVE != 0;
        self.protected = p.flags & FLAG_PROTECTED != 0;
        if p.teleport != self.teleport_ack || !self.spawned {
            self.pos = vec3(p.pos[0], p.pos[1], p.pos[2]);
            self.vel = Vec2::ZERO;
            if !self.alive || !self.spawned {
                self.yaw = p.yaw;
                self.pitch = 0.0;
            }
            self.teleport_ack = p.teleport;
            self.spawned = true;
        }
        if alive && !self.alive {
            self.fire_cd = 0.0;
            self.death = None;
        }
        if !alive && self.alive && self.death.is_none() {
            self.death = Some((String::new(), self.time));
        }
        self.alive = alive;
    }

    // Handles instant server events (remote shot tracers, kill feed, join/leave, round over). Invoked by: Game::handle_msg().
    fn handle_event(&mut self, e: GameEvent) {
        match e {
            GameEvent::Shot { shooter, from, to } => {
                if shooter == self.my_id {
                    return;
                }
                let from = vec3(from[0], from[1], from[2]);
                let to = vec3(to[0], to[1], to[2]);
                let color = self.color_of(shooter);
                let time = self.time;
                let muzzle = if let Some(r) = self.remotes.get_mut(&shooter) {
                    r.last_shot = time;
                    render::remote_muzzle(r)
                } else {
                    from
                };
                self.tracers.push(Tracer {
                    from: muzzle,
                    to,
                    color,
                    life: 0.09,
                });
            }
            GameEvent::Kill { killer, victim } => {
                let kc = self.color_of(killer);
                let vc = self.color_of(victim);
                let (kn, vn) = (self.name_of(killer), self.name_of(victim));
                self.feed.push(FeedEntry {
                    parts: vec![(kn.clone(), kc), ("  >>  ".into(), WHITE), (vn, vc)],
                    t: 6.0,
                });
                if victim == self.my_id {
                    self.death = Some((kn, self.time));
                }
            }
            GameEvent::Joined { id, name } => {
                if id != self.my_id {
                    self.feed.push(FeedEntry {
                        parts: vec![(format!("{name} joined the game"), GRAY)],
                        t: 5.0,
                    });
                }
            }
            GameEvent::Left { name } => self.feed.push(FeedEntry {
                parts: vec![(format!("{name} left the game"), GRAY)],
                t: 5.0,
            }),
            GameEvent::MatchOver { winner, next_level } => {
                self.match_over = Some(MatchOver {
                    winner,
                    next: next_level,
                    at: self.time,
                });
            }
        }
        if self.feed.len() > 6 {
            let extra = self.feed.len() - 6;
            self.feed.drain(0..extra);
        }
    }

    // Sends local position, aim, and teleport_ack to the server at 60 Hz. Invoked by: Game::frame().
    fn send_state(&mut self, dt: f32) {
        self.state_accum += dt;
        if self.state_accum < 1.0 / 60.0 {
            return;
        }
        self.state_accum = 0.0;
        self.conn.send(&ClientMsg::State {
            pos: [self.pos.x, self.pos.y, self.pos.z],
            yaw: self.yaw,
            pitch: self.pitch,
            teleport_ack: self.teleport_ack,
        });
    }

    // Advances render_time 100 ms behind server_time and interpolates all remote players. Invoked by: Game::frame().
    fn interpolate(&mut self, dt: f32) {
        self.render_time += dt as f64;
        let target = self.server_time - INTERP_DELAY;
        let err = target - self.render_time;
        if err.abs() > 0.4 {
            self.render_time = target;
        } else {
            self.render_time += err * (1.0 - (-dt as f64 * 6.0).exp());
        }
        let t = self.render_time;
        for r in self.remotes.values_mut() {
            r.interpolate(t);
        }
    }

    // Reads mouse look, Esc pause, Tab scoreboard, and quit input. Invoked by: Game::frame().
    fn input(&mut self) {
        if is_quit_requested() {
            self.quit = true;
        }
        if self.paused {
            if is_mouse_button_pressed(MouseButton::Left) {
                self.set_paused(false);
            }
            if is_key_pressed(KeyCode::Q) {
                self.quit = true;
            }
        } else if is_key_pressed(KeyCode::Escape) {
            self.set_paused(true);
        }
        self.show_scores = is_key_down(KeyCode::Tab);

        let mp: Vec2 = mouse_position().into();
        if !self.paused {
            if let Some(last) = self.mouse_last {
                let d = mp - last;
                self.yaw += d.x * MOUSE_SENS;
                self.pitch -= d.y * MOUSE_SENS;
            }
        }
        self.mouse_last = Some(mp);
        self.pitch = self.pitch.clamp(-1.45, 1.45);
        self.yaw %= std::f32::consts::TAU;
    }

    // Toggles pause state and mouse cursor capture. Invoked by: client run(), Game::input().
    pub fn set_paused(&mut self, paused: bool) {
        self.paused = paused;
        set_cursor_grab(!paused);
        show_mouse(paused);
        self.mouse_last = None;
    }

    // Returns true if key k is held while unpaused. Invoked by: Game::simulate().
    fn key(&self, k: KeyCode) -> bool {
        !self.paused && is_key_down(k)
    }

    // Predicts local WASD/arrow movement and slides against maze walls. Invoked by: Game::frame().
    fn simulate(&mut self, dt: f32) {
        if !self.alive {
            self.vel = Vec2::ZERO;
            return;
        }
        let f = vec2(self.yaw.cos(), self.yaw.sin());
        let r = vec2(-f.y, f.x);
        let mut wish = Vec2::ZERO;
        if self.key(KeyCode::W) || self.key(KeyCode::Up) {
            wish += f;
        }
        if self.key(KeyCode::S) || self.key(KeyCode::Down) {
            wish -= f;
        }
        if self.key(KeyCode::D) || self.key(KeyCode::Right) {
            wish += r;
        }
        if self.key(KeyCode::A) || self.key(KeyCode::Left) {
            wish -= r;
        }
        let wish = wish.normalize_or_zero();
        let target = wish * phys::WALK_SPEED;
        self.vel = self.vel.lerp(target, 1.0 - (-14.0 * dt).exp());

        let (nx, nz) = phys::move_and_collide(
            &self.maze,
            self.pos.x,
            self.pos.z,
            self.vel.x * dt,
            self.vel.y * dt,
            phys::PLAYER_RADIUS,
        );
        let moved = vec2(nx - self.pos.x, nz - self.pos.z);
        if dt > 0.0 {
            self.vel = moved / dt;
        }
        self.pos.x = nx;
        self.pos.z = nz;
    }

    // Updates fire cooldown and triggers a shot on left click. Invoked by: Game::frame().
    fn weapon(&mut self, dt: f32) {
        self.fire_cd -= dt;
        let can_act = self.alive && !self.paused;
        if can_act
            && is_mouse_button_pressed(MouseButton::Left)
            && self.fire_cd <= 0.0
            && !self.intermission
        {
            self.fire();
        }
    }

    // Sends ClientMsg::Shoot to the server and adds a local predicted tracer line. Invoked by: Game::weapon().
    fn fire(&mut self) {
        self.fire_cd = weapon::FIRE_INTERVAL;
        let d = phys::forward(self.yaw, self.pitch);
        let eye = self.eye();
        let origin = [eye.x, eye.y, eye.z];
        self.conn.send(&ClientMsg::Shoot { origin, dir: d });

        let mut t = phys::ray_wall(&self.maze, origin, d, weapon::RANGE);
        for r in self.remotes.values().filter(|r| r.alive) {
            if let Some(h) = phys::ray_player(origin, d, [r.pos.x, r.pos.y, r.pos.z]) {
                if h < t {
                    t = h;
                }
            }
        }
        let dir = vec3(d[0], d[1], d[2]);
        let end = eye + dir * t;
        self.tracers.push(Tracer {
            from: eye + dir * 0.4 + vec3(0.0, -0.1, 0.0),
            to: end,
            color: self.palette.accent,
            life: 0.07,
        });
    }

    // Decays tracer lifetimes, kill feed entries, and level banner timer. Invoked by: Game::frame().
    fn update_fx(&mut self, dt: f32) {
        for t in &mut self.tracers {
            t.life -= dt;
        }
        self.tracers.retain(|t| t.life > 0.0);
        for f in &mut self.feed {
            f.t -= dt;
        }
        self.feed.retain(|f| f.t > 0.0);
        self.banner_t -= dt;
    }

    // Sends Bye packets so the server frees our slot immediately on quit. Invoked by: client run().
    pub fn disconnect(&self) {
        for _ in 0..3 {
            self.conn.send(&ClientMsg::Bye);
        }
    }

    // Returns true if no packet arrived from the server in the last 5 seconds. Invoked by: hud::draw().
    pub fn connection_lost(&self) -> bool {
        self.time - self.last_packet > 5.0
    }
}
