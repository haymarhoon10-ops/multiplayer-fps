pub mod maze;
pub mod net;
pub mod physics;

pub const DEFAULT_PORT: u16 = 34254;
pub const PROTOCOL_VERSION: u32 = 2;
pub const MAX_PLAYERS: usize = 32;
pub const TILE: f32 = 3.0;
pub const WALL_HEIGHT: f32 = 3.4;
pub const TICK_RATE: u32 = 60;
pub const SNAPSHOT_EVERY: u32 = 2;

pub mod weapon {
    pub const FIRE_INTERVAL: f32 = 0.5;
    pub const RANGE: f32 = 200.0;
    pub const RESPAWN_TIME: f32 = 3.0;
    pub const SPAWN_PROTECTION: f32 = 2.0;
}
