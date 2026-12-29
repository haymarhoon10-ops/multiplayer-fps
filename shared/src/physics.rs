use crate::maze::Maze;
use crate::TILE;

pub const PLAYER_RADIUS: f32 = 0.42;
pub const EYE_HEIGHT: f32 = 1.25;
pub const EYEBALL_RADIUS: f32 = 0.55;
pub const WALK_SPEED: f32 = 7.5;
pub const MAX_TOLERATED_SPEED: f32 = 11.0;

pub type V3 = [f32; 3];

// Computes unit view direction vector from yaw and pitch. Invoked by: client Game::fire, render::camera.
pub fn forward(yaw: f32, pitch: f32) -> V3 {
    [
        yaw.cos() * pitch.cos(),
        pitch.sin(),
        yaw.sin() * pitch.cos(),
    ]
}

// Normalizes a 3D vector to unit length. Invoked by: server Game::fire.
pub fn normalize(v: V3) -> V3 {
    let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
    if l < 1e-6 {
        [1.0, 0.0, 0.0]
    } else {
        [v[0] / l, v[1] / l, v[2] / l]
    }
}

// Computes Euclidean distance between two 3D points. Invoked by: line_of_sight, server pick_spawn/handle.
pub fn dist(a: V3, b: V3) -> f32 {
    let d = [a[0] - b[0], a[1] - b[1], a[2] - b[2]];
    (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt()
}

// Pushes a circle of radius r out of overlapping wall tiles. Invoked by: move_and_collide.
fn resolve(maze: &Maze, mut x: f32, mut z: f32, r: f32) -> (f32, f32) {
    for _ in 0..3 {
        let mut moved = false;
        let (x0, x1) = (((x - r) / TILE).floor() as i32, ((x + r) / TILE).floor() as i32);
        let (z0, z1) = (((z - r) / TILE).floor() as i32, ((z + r) / TILE).floor() as i32);
        for cz in z0..=z1 {
            for cx in x0..=x1 {
                if !maze.is_wall(cx, cz) {
                    continue;
                }
                let (bx0, bz0) = (cx as f32 * TILE, cz as f32 * TILE);
                let (bx1, bz1) = (bx0 + TILE, bz0 + TILE);
                let px = x.clamp(bx0, bx1);
                let pz = z.clamp(bz0, bz1);
                let (dx, dz) = (x - px, z - pz);
                let d2 = dx * dx + dz * dz;
                if d2 >= r * r {
                    continue;
                }
                if d2 > 1e-8 {
                    let d = d2.sqrt();
                    x = px + dx / d * r;
                    z = pz + dz / d * r;
                } else {
                    let opts = [
                        (x - bx0, -1.0, 0.0),
                        (bx1 - x, 1.0, 0.0),
                        (z - bz0, 0.0, -1.0),
                        (bz1 - z, 0.0, 1.0),
                    ];
                    let best = opts
                        .iter()
                        .min_by(|a, b| a.0.total_cmp(&b.0))
                        .copied()
                        .unwrap_or((0.0, 1.0, 0.0));
                    x += best.1 * (best.0 + r);
                    z += best.2 * (best.0 + r);
                }
                moved = true;
            }
        }
        if !moved {
            break;
        }
    }
    (x, z)
}

// Moves a player circle with sub-steps and slides along walls. Invoked by: client Game::simulate.
pub fn move_and_collide(maze: &Maze, x: f32, z: f32, dx: f32, dz: f32, r: f32) -> (f32, f32) {
    let steps = ((dx.abs().max(dz.abs())) / (r * 0.5)).ceil().max(1.0) as i32;
    let (sx, sz) = (dx / steps as f32, dz / steps as f32);
    let (mut x, mut z) = (x, z);
    for _ in 0..steps {
        let (nx, nz) = resolve(maze, x + sx, z + sz, r);
        x = nx;
        z = nz;
    }
    (x, z)
}

// Casts a 3D ray across the grid (DDA) and returns distance to the first wall. Invoked by: line_of_sight, server/client Game::fire.
pub fn ray_wall(maze: &Maze, origin: V3, dir: V3, max_dist: f32) -> f32 {
    let mut limit = max_dist;
    if dir[1] < -1e-6 {
        limit = limit.min(origin[1] / -dir[1]);
    }
    let (ox, oz) = (origin[0] / TILE, origin[2] / TILE);
    let (dx, dz) = (dir[0], dir[2]);
    let mut cx = ox.floor() as i32;
    let mut cz = oz.floor() as i32;
    if maze.is_wall(cx, cz) {
        return 0.0;
    }
    let step_x = if dx > 0.0 { 1 } else { -1 };
    let step_z = if dz > 0.0 { 1 } else { -1 };
    let t_delta_x = if dx.abs() < 1e-9 { f32::INFINITY } else { TILE / dx.abs() };
    let t_delta_z = if dz.abs() < 1e-9 { f32::INFINITY } else { TILE / dz.abs() };
    let mut t_max_x = if dx.abs() < 1e-9 {
        f32::INFINITY
    } else if dx > 0.0 {
        ((cx as f32 + 1.0) - ox) * TILE / dx
    } else {
        (ox - cx as f32) * TILE / -dx
    };
    let mut t_max_z = if dz.abs() < 1e-9 {
        f32::INFINITY
    } else if dz > 0.0 {
        ((cz as f32 + 1.0) - oz) * TILE / dz
    } else {
        (oz - cz as f32) * TILE / -dz
    };
    loop {
        let t = if t_max_x < t_max_z {
            let t = t_max_x;
            t_max_x += t_delta_x;
            cx += step_x;
            t
        } else {
            let t = t_max_z;
            t_max_z += t_delta_z;
            cz += step_z;
            t
        };
        if t >= limit {
            return limit;
        }
        if maze.is_wall(cx, cz) {
            return t;
        }
    }
}

// Tests ray intersection against a player's eyeball sphere. Invoked by: server/client Game::fire.
pub fn ray_player(origin: V3, dir: V3, feet: V3) -> Option<f32> {
    let c = [feet[0], feet[1] + EYE_HEIGHT, feet[2]];
    let oc = [c[0] - origin[0], c[1] - origin[1], c[2] - origin[2]];
    let t = oc[0] * dir[0] + oc[1] * dir[1] + oc[2] * dir[2];
    if t < 0.0 {
        return None;
    }
    let d2 = (oc[0] * oc[0] + oc[1] * oc[1] + oc[2] * oc[2]) - t * t;
    let r2 = EYEBALL_RADIUS * EYEBALL_RADIUS;
    if d2 > r2 {
        return None;
    }
    Some((t - (r2 - d2).sqrt()).max(0.0))
}

// Returns true if no wall blocks the straight line between a and b. Invoked by: hud::draw_minimap, hud::draw_name_tags.
pub fn line_of_sight(maze: &Maze, a: V3, b: V3) -> bool {
    let d = dist(a, b);
    if d < 1e-4 {
        return true;
    }
    let dir = [(b[0] - a[0]) / d, (b[1] - a[1]) / d, (b[2] - a[2]) / d];
    ray_wall(maze, a, dir, d + 0.01) >= d - 0.01
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corridor() -> Maze {
        Maze::parse("#######\n#.....#\n#######\n#######\n#######\n#######\n#######").unwrap()
    }

    #[test]
    fn walls_block_movement() {
        let m = corridor();
        let (x, z) = Maze::cell_center(1, 1);
        let (_, nz) = move_and_collide(&m, x, z, 0.0, -5.0, PLAYER_RADIUS);
        assert!(nz >= TILE + PLAYER_RADIUS - 1e-3);
        let (nx, _) = move_and_collide(&m, x, z, 3.0, 0.0, PLAYER_RADIUS);
        assert!((nx - (x + 3.0)).abs() < 1e-3);
    }

    #[test]
    fn ray_hits_end_wall() {
        let m = corridor();
        let (x, z) = Maze::cell_center(1, 1);
        let d = ray_wall(&m, [x, 1.5, z], [1.0, 0.0, 0.0], 100.0);
        assert!((d - (6.0 * TILE - x)).abs() < 1e-3, "{d}");
    }

    #[test]
    fn eyeball_hit_detection() {
        let h = ray_player([0.0, EYE_HEIGHT, 0.0], [1.0, 0.0, 0.0], [5.0, 0.0, 0.0]).unwrap();
        assert!((h - (5.0 - EYEBALL_RADIUS)).abs() < 1e-3, "{h}");
        assert!(ray_player([0.0, EYE_HEIGHT + 1.0, 0.0], [1.0, 0.0, 0.0], [5.0, 0.0, 0.0]).is_none());
        assert!(ray_player([0.0, EYE_HEIGHT, 0.0], [0.0, 0.0, 1.0], [5.0, 0.0, 0.0]).is_none());
        assert!(ray_player([0.0, EYE_HEIGHT, 0.0], [-1.0, 0.0, 0.0], [5.0, 0.0, 0.0]).is_none());
    }
}
