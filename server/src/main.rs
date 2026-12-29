use rand::rngs::StdRng;
use rand::{Rng, SeedableRng};
use shared::maze::{Maze, LEVELS};
use shared::net::{
    self, ClientMsg, GameEvent, NetPlayer, PlayerId, RosterEntry, ServerMsg, FLAG_ALIVE,
    FLAG_PROTECTED,
};
use shared::physics::{self, V3};
use shared::{weapon, DEFAULT_PORT, MAX_PLAYERS, PROTOCOL_VERSION, SNAPSHOT_EVERY, TICK_RATE};
use std::collections::{BTreeMap, HashMap};
use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const CLIENT_TIMEOUT: f64 = 6.0;
const INTERMISSION: f32 = 8.0;
const SCORE_LIMIT: u16 = 15;
const TIME_LIMIT: f32 = 300.0;

struct Args {
    port: u16,
    start_level: usize,
}

// Parses optional --port and --level CLI arguments. Invoked by: main().
fn parse_args() -> Args {
    let mut a = Args {
        port: DEFAULT_PORT,
        start_level: 0,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        let mut val = |name: &str| {
            it.next().unwrap_or_else(|| {
                eprintln!("missing value for {name}");
                std::process::exit(2)
            })
        };
        let bad = |name: &str| -> ! {
            eprintln!("invalid value for {name}");
            std::process::exit(2)
        };
        match arg.as_str() {
            "--port" | "-p" => a.port = val("--port").parse().unwrap_or_else(|_| bad("--port")),
            "--level" | "-l" => {
                let l: usize = val("--level").parse().unwrap_or_else(|_| bad("--level"));
                if !(1..=LEVELS.len()).contains(&l) {
                    bad("--level")
                }
                a.start_level = l - 1;
            }
            other => {
                eprintln!("unknown argument '{other}'");
                std::process::exit(2)
            }
        }
    }
    a
}

struct Player {
    id: PlayerId,
    name: String,
    color: u8,
    pos: V3,
    yaw: f32,
    pitch: f32,
    alive: bool,
    respawn_in: f32,
    protect: f32,
    kills: u16,
    deaths: u16,
    teleport: u16,
    last_shot: f64,
    last_seen: f64,
    last_state: f64,
    ping_ms: u16,
}

struct Game {
    maze: Maze,
    players: BTreeMap<PlayerId, Player>,
    time: f64,
    theme: u8,
    level_id: u32,
    level_slot: usize,
    score_limit: u16,
    time_limit: f32,
    time_left: f32,
    intermission: Option<f32>,
    events: Vec<GameEvent>,
    roster_dirty: bool,
    rng: StdRng,
}

// Strips control chars, trims to 16 chars, defaults empty names to "Player". Invoked by: Game::add_player().
fn sanitize_name(raw: &str) -> String {
    let s: String = raw
        .chars()
        .filter(|c| !c.is_control())
        .take(16)
        .collect::<String>()
        .trim()
        .to_string();
    if s.is_empty() {
        "Player".into()
    } else {
        s
    }
}

impl Game {
    // Creates initial server game state and loads the starting level. Invoked by: main().
    fn new(args: &Args) -> Game {
        let mut g = Game {
            maze: Maze::builtin(args.start_level),
            players: BTreeMap::new(),
            time: 0.0,
            theme: 0,
            level_id: 0,
            level_slot: args.start_level,
            score_limit: SCORE_LIMIT,
            time_limit: TIME_LIMIT,
            time_left: 0.0,
            intermission: None,
            events: Vec::new(),
            roster_dirty: true,
            rng: StdRng::from_entropy(),
        };
        g.load_level(args.start_level);
        g
    }

    // Loads level by slot, resets scores/timers, and respawns all players. Invoked by: Game::new(), Game::update().
    fn load_level(&mut self, slot: usize) {
        self.level_slot = slot % LEVELS.len();
        self.maze = Maze::builtin(self.level_slot);
        self.theme = self.level_slot as u8;
        self.level_id = self.level_id.wrapping_add(1);
        self.time_left = self.time_limit;
        self.intermission = None;
        let ids: Vec<PlayerId> = self.players.keys().copied().collect();
        for id in ids {
            if let Some(p) = self.players.get_mut(&id) {
                p.kills = 0;
                p.deaths = 0;
            }
            self.respawn(id);
        }
        self.roster_dirty = true;
        log(&format!(
            "level {} / {}: {} ({}x{}, {} dead ends)",
            self.level_slot + 1,
            LEVELS.len(),
            self.maze.name,
            self.maze.width,
            self.maze.height,
            self.maze.dead_ends()
        ));
    }

    // Builds the bit-packed ServerMsg::Level packet for the active maze. Invoked by: Server::handle(), Server::step().
    fn level_msg(&self) -> ServerMsg {
        ServerMsg::Level {
            level_id: self.level_id,
            theme: self.theme,
            number: self.level_slot as u8 + 1,
            total: LEVELS.len() as u8,
            name: self.maze.name.clone(),
            subtitle: LEVELS[self.level_slot].subtitle.to_string(),
            width: self.maze.width as u8,
            height: self.maze.height as u8,
            bits: self.maze.pack_bits(),
            score_limit: self.score_limit,
        }
    }

    // Finds the lowest unused player ID. Invoked by: Game::add_player().
    fn free_id(&self) -> Option<PlayerId> {
        (0..=254u8).find(|id| !self.players.contains_key(id))
    }

    // Picks an unused player color index (0..16). Invoked by: Game::add_player().
    fn free_color(&self) -> u8 {
        (0..16u8)
            .find(|c| self.players.values().all(|p| p.color != *c))
            .unwrap_or_else(|| (self.players.len() % 16) as u8)
    }

    // Registers a new player with a unique name/ID/color and spawns them. Invoked by: Server::handle().
    fn add_player(&mut self, name: &str) -> Option<PlayerId> {
        let id = self.free_id()?;
        let mut name = sanitize_name(name);
        let base = name.clone();
        let mut n = 2;
        while self.players.values().any(|p| p.name.eq_ignore_ascii_case(&name)) {
            name = format!("{base}{n}");
            n += 1;
        }
        self.players.insert(
            id,
            Player {
                id,
                name: name.clone(),
                color: self.free_color(),
                pos: [0.0; 3],
                yaw: 0.0,
                pitch: 0.0,
                alive: false,
                respawn_in: 0.0,
                protect: 0.0,
                kills: 0,
                deaths: 0,
                teleport: 0,
                last_shot: -10.0,
                last_seen: self.time,
                last_state: self.time,
                ping_ms: 0,
            },
        );
        self.respawn(id);
        self.events.push(GameEvent::Joined {
            id,
            name: name.clone(),
        });
        self.roster_dirty = true;
        Some(id)
    }

    // Removes a disconnected player and emits GameEvent::Left. Invoked by: Server::handle(), Server::step().
    fn remove_player(&mut self, id: PlayerId, reason: &str) {
        if let Some(p) = self.players.remove(&id) {
            log(&format!("{} left ({reason})", p.name));
            self.events.push(GameEvent::Left { name: p.name });
            self.roster_dirty = true;
        }
    }

    // Samples floor tiles and chooses the spawn farthest from living enemies. Invoked by: Game::respawn().
    fn pick_spawn(&mut self, exclude: PlayerId) -> V3 {
        let floors = self.maze.floor_cells();
        let others: Vec<V3> = self
            .players
            .values()
            .filter(|p| p.alive && p.id != exclude)
            .map(|p| p.pos)
            .collect();
        let mut best = (f32::MIN, floors[0]);
        for _ in 0..24 {
            let c = floors[self.rng.gen_range(0..floors.len())];
            let (x, z) = Maze::cell_center(c.0, c.1);
            let score = others
                .iter()
                .map(|o| physics::dist([x, 0.0, z], *o))
                .fold(1000.0f32, f32::min)
                + self.rng.gen::<f32>() * 3.0;
            if score > best.0 {
                best = (score, c);
            }
        }
        let (x, z) = Maze::cell_center(best.1 .0, best.1 .1);
        [x, 0.0, z]
    }

    // Places a player at a safe spawn facing the longest open corridor with spawn shield. Invoked by: load_level(), add_player(), update().
    fn respawn(&mut self, id: PlayerId) {
        let pos = self.pick_spawn(id);
        let (cx, cz) = Maze::world_to_cell(pos[0], pos[2]);
        let mut yaw = 0.0;
        let mut best_len = -1;
        for (i, (dx, dz)) in [(1, 0), (0, 1), (-1, 0), (0, -1)].iter().enumerate() {
            let mut len = 0;
            while !self.maze.is_wall(cx + dx * (len + 1), cz + dz * (len + 1)) && len < 20 {
                len += 1;
            }
            if len > best_len {
                best_len = len;
                yaw = i as f32 * std::f32::consts::FRAC_PI_2;
            }
        }
        if let Some(p) = self.players.get_mut(&id) {
            p.pos = pos;
            p.yaw = yaw;
            p.pitch = 0.0;
            p.alive = true;
            p.protect = weapon::SPAWN_PROTECTION;
            p.teleport = p.teleport.wrapping_add(1);
        }
    }

    // Authoritative hitscan shot: checks walls then eyeballs, applies one-hit kill and score. Invoked by: Server::handle().
    fn fire(&mut self, shooter: PlayerId, origin: V3, dir: V3) {
        if self.intermission.is_some() {
            return;
        }
        let dir = physics::normalize(dir);
        let mut t_max = physics::ray_wall(&self.maze, origin, dir, weapon::RANGE);
        let mut hit: Option<PlayerId> = None;
        for p in self.players.values() {
            if p.id == shooter || !p.alive {
                continue;
            }
            if let Some(t) = physics::ray_player(origin, dir, p.pos) {
                if t < t_max {
                    t_max = t;
                    hit = Some(p.id);
                }
            }
        }
        let to = [
            origin[0] + dir[0] * t_max,
            origin[1] + dir[1] * t_max,
            origin[2] + dir[2] * t_max,
        ];
        if let Some(s) = self.players.get_mut(&shooter) {
            s.last_shot = self.time;
            s.protect = 0.0;
        }
        self.events.push(GameEvent::Shot {
            shooter,
            from: origin,
            to,
        });
        let Some(victim) = hit else {
            return;
        };
        let Some(v) = self.players.get_mut(&victim) else {
            return;
        };
        if v.protect > 0.0 {
            return;
        }
        v.alive = false;
        v.respawn_in = weapon::RESPAWN_TIME;
        v.deaths += 1;
        let victim_name = v.name.clone();
        let Some(k) = self.players.get_mut(&shooter) else {
            return;
        };
        k.kills += 1;
        let (kills, killer_name) = (k.kills, k.name.clone());
        log(&format!("{killer_name} eliminated {victim_name}"));
        self.events.push(GameEvent::Kill {
            killer: shooter,
            victim,
        });
        self.roster_dirty = true;
        if kills >= self.score_limit {
            self.end_round();
        }
    }

    // Picks round winner, emits MatchOver, and starts 8s intermission before next level. Invoked by: Game::fire(), Game::update().
    fn end_round(&mut self) {
        if self.intermission.is_some() {
            return;
        }
        let winner = self
            .players
            .values()
            .max_by_key(|p| (p.kills, std::cmp::Reverse(p.deaths)))
            .map(|p| p.name.clone())
            .unwrap_or_else(|| "Nobody".into());
        let next_slot = (self.level_slot + 1) % LEVELS.len();
        let next_level = LEVELS[next_slot].name.to_string();
        log(&format!("round over - {winner} wins; next: {next_level}"));
        self.events.push(GameEvent::MatchOver { winner, next_level });
        self.intermission = Some(INTERMISSION);
    }

    // Validates client position against walls/speed and snaps invalid moves via teleport. Invoked by: Server::handle().
    fn handle_state(&mut self, id: PlayerId, pos: V3, yaw: f32, pitch: f32, ack: u16) {
        let time = self.time;
        let maze_ok = !self.maze.world_is_wall(pos[0], pos[2]);
        let Some(p) = self.players.get_mut(&id) else {
            return;
        };
        if yaw.is_finite() && pitch.is_finite() {
            p.yaw = yaw;
            p.pitch = pitch.clamp(-1.5, 1.5);
        }
        if ack != p.teleport || !p.alive {
            p.last_state = time;
            return;
        }
        let elapsed = ((time - p.last_state) as f32).clamp(1.0 / 60.0, 1.0);
        p.last_state = time;
        let finite = pos.iter().all(|v| v.is_finite());
        let horiz = ((pos[0] - p.pos[0]).powi(2) + (pos[2] - p.pos[2]).powi(2)).sqrt();
        let allowed = physics::MAX_TOLERATED_SPEED * elapsed + 1.0;
        if !finite || !maze_ok || horiz > allowed || pos[1] != 0.0 {
            p.teleport = p.teleport.wrapping_add(1);
            return;
        }
        p.pos = pos;
    }

    // Ticks round timer, intermission level switch, spawn shields, and respawn timers. Invoked by: Server::step().
    fn update(&mut self, dt: f32) {
        if let Some(t) = self.intermission.as_mut() {
            *t -= dt;
            if *t <= 0.0 {
                let next = self.level_slot + 1;
                self.load_level(next);
            }
        } else {
            self.time_left -= dt;
            if self.time_left <= 0.0 {
                self.time_left = 0.0;
                self.end_round();
            }
        }

        let ids: Vec<PlayerId> = self.players.keys().copied().collect();
        for &id in &ids {
            let mut respawn = false;
            if let Some(p) = self.players.get_mut(&id) {
                if p.alive {
                    p.protect = (p.protect - dt).max(0.0);
                } else {
                    p.respawn_in -= dt;
                    respawn = p.respawn_in <= 0.0;
                }
            }
            if respawn {
                self.respawn(id);
            }
        }
    }

    // Builds a compact Snapshot of all players' positions, angles, and flags. Invoked by: Server::step().
    fn snapshot(&self) -> ServerMsg {
        ServerMsg::Snapshot {
            time: self.time,
            level_id: self.level_id,
            time_left: self.time_left,
            intermission: self.intermission.is_some(),
            players: self
                .players
                .values()
                .map(|p| NetPlayer {
                    id: p.id,
                    pos: p.pos,
                    yaw: p.yaw,
                    pitch: p.pitch,
                    flags: (if p.alive { FLAG_ALIVE } else { 0 })
                        | (if p.protect > 0.0 { FLAG_PROTECTED } else { 0 }),
                    teleport: p.teleport,
                })
                .collect(),
        }
    }

    // Builds the full Roster packet with names, colors, kills, deaths, and ping. Invoked by: Server::handle(), Server::step().
    fn roster(&self) -> ServerMsg {
        ServerMsg::Roster {
            players: self
                .players
                .values()
                .map(|p| RosterEntry {
                    id: p.id,
                    name: p.name.clone(),
                    color: p.color,
                    kills: p.kills,
                    deaths: p.deaths,
                    ping_ms: p.ping_ms,
                })
                .collect(),
        }
    }
}

struct Server {
    socket: UdpSocket,
    game: Game,
    by_addr: HashMap<SocketAddr, PlayerId>,
}

impl Server {
    // Encodes and sends one ServerMsg to a single client address. Invoked by: Server::handle().
    fn send(&self, addr: SocketAddr, msg: &ServerMsg) {
        let _ = self.socket.send_to(&net::encode(msg), addr);
    }

    // Sends pre-encoded bytes to every connected client. Invoked by: Server::step().
    fn broadcast_bytes(&self, bytes: &[u8]) {
        for addr in self.by_addr.keys() {
            let _ = self.socket.send_to(bytes, addr);
        }
    }

    // Processes one incoming ClientMsg (join, movement, shot, level request, ping, quit). Invoked by: Server::step().
    fn handle(&mut self, addr: SocketAddr, msg: ClientMsg) {
        if let ClientMsg::Hello { version, name } = &msg {
            if let Some(&id) = self.by_addr.get(&addr) {
                self.send(addr, &ServerMsg::Welcome { id });
                self.send(addr, &self.game.level_msg());
                return;
            }
            if *version != PROTOCOL_VERSION {
                self.send(
                    addr,
                    &ServerMsg::Reject {
                        reason: format!(
                            "version mismatch (server {PROTOCOL_VERSION}, client {version})"
                        ),
                    },
                );
                return;
            }
            if self.game.players.len() >= MAX_PLAYERS {
                self.send(
                    addr,
                    &ServerMsg::Reject {
                        reason: format!("server is full ({MAX_PLAYERS} players)"),
                    },
                );
                return;
            }
            let Some(id) = self.game.add_player(name) else {
                return;
            };
            self.by_addr.insert(addr, id);
            log(&format!(
                "{} joined from {addr} (id {id}, {} online)",
                self.game.players[&id].name,
                self.by_addr.len()
            ));
            self.send(addr, &ServerMsg::Welcome { id });
            self.send(addr, &self.game.level_msg());
            self.send(addr, &self.game.roster());
            return;
        }

        let Some(&id) = self.by_addr.get(&addr) else {
            return;
        };
        let now = self.game.time;
        if let Some(p) = self.game.players.get_mut(&id) {
            p.last_seen = now;
        }
        match msg {
            ClientMsg::Hello { .. } => {}
            ClientMsg::State {
                pos,
                yaw,
                pitch,
                teleport_ack,
            } => self.game.handle_state(id, pos, yaw, pitch, teleport_ack),
            ClientMsg::Shoot { origin, dir } => {
                let Some(p) = self.game.players.get(&id) else {
                    return;
                };
                if !p.alive || ((now - p.last_shot) as f32) < weapon::FIRE_INTERVAL * 0.8 {
                    return;
                }
                if !origin.iter().chain(dir.iter()).all(|v| v.is_finite()) {
                    return;
                }
                let eye = [p.pos[0], p.pos[1] + physics::EYE_HEIGHT, p.pos[2]];
                let origin = if physics::dist(origin, eye) > 2.0 { eye } else { origin };
                self.game.fire(id, origin, dir);
            }
            ClientMsg::RequestLevel => self.send(addr, &self.game.level_msg()),
            ClientMsg::Ping { t, rtt_ms } => {
                if let Some(p) = self.game.players.get_mut(&id) {
                    p.ping_ms = rtt_ms;
                }
                self.send(addr, &ServerMsg::Pong { t });
            }
            ClientMsg::Bye => {
                self.by_addr.remove(&addr);
                self.game.remove_player(id, "quit");
            }
        }
    }

    // Runs one 60 Hz tick: drains UDP socket, drops timed-out clients, updates game, broadcasts state. Invoked by: Server::run(), tests.
    fn step(
        &mut self,
        now: f64,
        tick_count: &mut u64,
        last_roster: &mut f64,
        buf: &mut [u8; net::MAX_PACKET],
    ) {
        loop {
            match self.socket.recv_from(buf) {
                Ok((n, addr)) => {
                    if let Some(msg) = net::decode::<ClientMsg>(&buf[..n]) {
                        self.handle(addr, msg);
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if net::is_transient(&e) => continue,
                Err(e) => {
                    eprintln!("socket error: {e}");
                    break;
                }
            }
        }

        let dt = 1.0 / TICK_RATE as f32;
        self.game.time = now;

        let timed_out: Vec<(SocketAddr, PlayerId)> = self
            .by_addr
            .iter()
            .filter(|(_, id)| {
                self.game
                    .players
                    .get(id)
                    .map_or(true, |p| now - p.last_seen > CLIENT_TIMEOUT)
            })
            .map(|(a, id)| (*a, *id))
            .collect();
        for (addr, id) in timed_out {
            self.by_addr.remove(&addr);
            self.game.remove_player(id, "timed out");
        }
        let level_before = self.game.level_id;
        self.game.update(dt);

        if self.game.level_id != level_before {
            let bytes = net::encode(&self.game.level_msg());
            self.broadcast_bytes(&bytes);
        }
        for ev in std::mem::take(&mut self.game.events) {
            let bytes = net::encode(&ServerMsg::Event(ev));
            self.broadcast_bytes(&bytes);
        }
        if *tick_count % SNAPSHOT_EVERY as u64 == 0 {
            let bytes = net::encode(&self.game.snapshot());
            self.broadcast_bytes(&bytes);
        }
        if self.game.roster_dirty || now - *last_roster > 1.0 {
            self.game.roster_dirty = false;
            *last_roster = now;
            let bytes = net::encode(&self.game.roster());
            self.broadcast_bytes(&bytes);
        }
        *tick_count += 1;
    }

    // Main fixed-rate 60 Hz server loop with sleep pacing. Invoked by: main().
    fn run(&mut self) {
        let start = Instant::now();
        let tick = Duration::from_secs_f64(1.0 / TICK_RATE as f64);
        let mut next_tick = Instant::now();
        let mut tick_count: u64 = 0;
        let mut last_roster = 0.0;
        let mut buf = [0u8; net::MAX_PACKET];
        loop {
            let now = start.elapsed().as_secs_f64();
            self.step(now, &mut tick_count, &mut last_roster, &mut buf);

            next_tick += tick;
            let now_i = Instant::now();
            if next_tick > now_i {
                std::thread::sleep(next_tick - now_i);
            } else if now_i - next_tick > Duration::from_millis(250) {
                next_tick = now_i;
            }
        }
    }
}

// Prints a UTC-timestamped server log line. Invoked by: Game and Server methods.
fn log(msg: &str) {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let (h, m, s) = ((secs / 3600) % 24, (secs / 60) % 60, secs % 60);
    println!("[{h:02}:{m:02}:{s:02} UTC] {msg}");
}

// Queries OS routing table for this machine's LAN IP without sending packets. Invoked by: main().
fn lan_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:80").ok()?;
    s.local_addr().ok().map(|a| a.ip())
}

// Entry point: binds 0.0.0.0 UDP socket, prints local/LAN addresses, and starts server loop. Invoked by: OS / cargo run --bin server.
fn main() {
    let args = parse_args();
    let socket = match UdpSocket::bind(("0.0.0.0", args.port)) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("could not bind UDP port {}: {e}", args.port);
            std::process::exit(1);
        }
    };
    socket.set_nonblocking(true).expect("non-blocking socket");

    let game = Game::new(&args);

    println!("==================================================");
    println!("   G R I D L O C K   -   dedicated server");
    println!("==================================================");
    println!("  UDP port      : {}", args.port);
    println!("  local clients : 127.0.0.1:{}", args.port);
    if let Some(ip) = lan_ip() {
        println!("  LAN clients   : {ip}:{}", args.port);
    }
    println!("  max players   : {MAX_PLAYERS}");
    println!("==================================================");

    let mut server = Server {
        socket,
        game,
        by_addr: HashMap::new(),
    };
    server.run();
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_server() -> (Server, SocketAddr) {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        let addr = socket.local_addr().unwrap();
        socket.set_nonblocking(true).unwrap();
        let args = Args {
            port: addr.port(),
            start_level: 0,
        };
        let server = Server {
            socket,
            game: Game::new(&args),
            by_addr: HashMap::new(),
        };
        (server, addr)
    }

    fn drain(sock: &UdpSocket) -> Vec<ServerMsg> {
        let mut msgs = Vec::new();
        let mut buf = [0u8; net::MAX_PACKET];
        while let Ok((n, _)) = sock.recv_from(&mut buf) {
            if let Some(m) = net::decode::<ServerMsg>(&buf[..n]) {
                msgs.push(m);
            }
        }
        msgs
    }

    #[test]
    fn accepts_twelve_simultaneous_udp_clients() {
        let (mut server, addr) = test_server();
        let mut tick_count = 0u64;
        let mut last_roster = 0.0;
        let mut buf = [0u8; net::MAX_PACKET];

        let clients: Vec<UdpSocket> = (0..12)
            .map(|i| {
                let s = UdpSocket::bind("127.0.0.1:0").unwrap();
                s.set_nonblocking(true).unwrap();
                let hello = ClientMsg::Hello {
                    version: PROTOCOL_VERSION,
                    name: format!("Player{i}"),
                };
                s.send_to(&net::encode(&hello), addr).unwrap();
                s
            })
            .collect();

        server.step(0.05, &mut tick_count, &mut last_roster, &mut buf);
        server.step(0.10, &mut tick_count, &mut last_roster, &mut buf);

        assert_eq!(server.game.players.len(), 12);
        for s in &clients {
            let msgs = drain(s);
            assert!(msgs.iter().any(|m| matches!(m, ServerMsg::Welcome { .. })));
            assert!(msgs.iter().any(|m| matches!(m, ServerMsg::Level { .. })));
            assert!(msgs.iter().any(|m| matches!(
                m,
                ServerMsg::Snapshot { players, .. } if players.len() == 12
            )));
        }
    }

    #[test]
    fn udp_movement_shoot_kill_and_disconnect() {
        let (mut server, addr) = test_server();
        let mut tick_count = 0u64;
        let mut last_roster = 0.0;
        let mut buf = [0u8; net::MAX_PACKET];

        let c1 = UdpSocket::bind("127.0.0.1:0").unwrap();
        let c2 = UdpSocket::bind("127.0.0.1:0").unwrap();
        c1.set_nonblocking(true).unwrap();
        c2.set_nonblocking(true).unwrap();

        c1.send_to(
            &net::encode(&ClientMsg::Hello {
                version: PROTOCOL_VERSION,
                name: "Alice".into(),
            }),
            addr,
        )
        .unwrap();
        c2.send_to(
            &net::encode(&ClientMsg::Hello {
                version: PROTOCOL_VERSION,
                name: "Bob".into(),
            }),
            addr,
        )
        .unwrap();

        server.step(0.1, &mut tick_count, &mut last_roster, &mut buf);
        let id1 = match drain(&c1)
            .into_iter()
            .find(|m| matches!(m, ServerMsg::Welcome { .. }))
        {
            Some(ServerMsg::Welcome { id }) => id,
            _ => panic!("missing welcome for Alice"),
        };
        let id2 = match drain(&c2)
            .into_iter()
            .find(|m| matches!(m, ServerMsg::Welcome { .. }))
        {
            Some(ServerMsg::Welcome { id }) => id,
            _ => panic!("missing welcome for Bob"),
        };

        let (x1, z1) = Maze::cell_center(1, 1);
        let (x2, z2) = Maze::cell_center(3, 1);
        server.game.players.get_mut(&id1).unwrap().pos = [x1, 0.0, z1];
        server.game.players.get_mut(&id1).unwrap().protect = 0.0;
        let tp1 = server.game.players[&id1].teleport;
        server.game.players.get_mut(&id2).unwrap().pos = [x2, 0.0, z2];
        server.game.players.get_mut(&id2).unwrap().protect = 0.0;

        let moved_pos = [x1 + 0.5, 0.0, z1];
        c1.send_to(
            &net::encode(&ClientMsg::State {
                pos: moved_pos,
                yaw: 0.0,
                pitch: 0.0,
                teleport_ack: tp1,
            }),
            addr,
        )
        .unwrap();
        server.step(0.2, &mut tick_count, &mut last_roster, &mut buf);
        assert_eq!(server.game.players[&id1].pos, moved_pos);

        c1.send_to(
            &net::encode(&ClientMsg::Shoot {
                origin: [moved_pos[0], physics::EYE_HEIGHT, moved_pos[2]],
                dir: [1.0, 0.0, 0.0],
            }),
            addr,
        )
        .unwrap();
        server.step(0.3, &mut tick_count, &mut last_roster, &mut buf);

        assert_eq!(server.game.players[&id1].kills, 1);
        assert_eq!(server.game.players[&id2].deaths, 1);
        assert!(!server.game.players[&id2].alive);

        c2.send_to(&net::encode(&ClientMsg::Bye), addr).unwrap();
        server.step(0.4, &mut tick_count, &mut last_roster, &mut buf);
        assert_eq!(server.game.players.len(), 1);
    }

    #[test]
    fn rotates_through_all_three_levels_with_increasing_difficulty() {
        let args = Args {
            port: DEFAULT_PORT,
            start_level: 0,
        };
        let mut game = Game::new(&args);
        let mut ends = Vec::new();
        for slot in 0..LEVELS.len() {
            game.load_level(slot);
            ends.push(game.maze.dead_ends());
        }
        assert_eq!(ends.len(), 3);
        assert!(ends[0] < ends[1] && ends[1] < ends[2]);
    }
}

