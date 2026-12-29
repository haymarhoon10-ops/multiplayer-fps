use crate::TILE;

pub const MAX_DIM: usize = 63;
pub const MIN_DIM: usize = 7;

#[derive(Clone, Debug, PartialEq)]
pub struct Maze {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<bool>,
    pub name: String,
}

#[derive(Clone, Debug)]
pub struct LevelSpec {
    pub name: &'static str,
    pub subtitle: &'static str,
    pub map: &'static str,
}

pub const LEVELS: [LevelSpec; 3] = [
    LevelSpec {
        name: "TRAINING GROUNDS",
        subtitle: "Open loops - no dead ends",
        map: "\
###############
#.............#
#.###.###.###.#
#.#.........#.#
#.#.###.###.#.#
#...#.....#...#
#.#.#.###.#.#.#
#.....###.....#
#.#.#.###.#.#.#
#...#.....#...#
#.#.###.###.#.#
#.#.........#.#
#.###.###.###.#
#.............#
###############",
    },
    LevelSpec {
        name: "THE WARRENS",
        subtitle: "Twisting tunnels - some dead ends",
        map: "\
###################
#...#.....#.......#
#.#.#.###.#.#####.#
#.#...#.#.#.#...#.#
#.#####.#.#.#.#.#.#
#.#...#.#...#.#...#
#.#.#.#.#####.###.#
#...#.#.#...#.#...#
#####.#.#.#.#.#.###
#.....#...#...#...#
#.###.#######.###.#
#.#.#.#.....#.#.#.#
#.#.#.#.###.#.#.#.#
#...#.#.#.#.#...#.#
#.###.#.#.#.#####.#
#.#.......#.#.....#
#.#.#######.#.###.#
#...#.......#...#.#
###################",
    },
    LevelSpec {
        name: "BLACKOUT",
        subtitle: "Dense labyrinth - dead ends everywhere",
        map: "\
#######################
#.#.#.#.#.#.#.#.#.#.#.#
#.#.#.#.#.#.#.#.#.#.#.#
#...#...#...#...#...#.#
###.###.###.###.###.#.#
#.....#...#.#...#...#.#
#.###.###.#.#.#.#.#.#.#
#.#...#.......#...#...#
#.#.###.#####.###.#####
#.....#.#.......#.....#
#####.#.#.#.###.#####.#
#...#...#.#.#.#.#...#.#
#.#.#####.#.#.#.#.#.#.#
#.#.#...#...#...#.#...#
#.#.#.#.#########.###.#
#...#.#.#...#...#...#.#
###.###.#.#.#.#.###.#.#
#...#...#.#...#.#...#.#
#.###.###.#####.#.###.#
#.#...#.#.#...#.#.#...#
#.#.#.#.#.#.#.#.#.#.###
#...........#.....#...#
#######################",
    },
];

const DIRS: [(i32, i32); 4] = [(1, 0), (-1, 0), (0, 1), (0, -1)];

impl Maze {
    // Checks if grid coordinates are inside the maze. Invoked by: Maze::is_wall, Maze::set.
    pub fn in_bounds(&self, x: i32, y: i32) -> bool {
        x >= 0 && y >= 0 && (x as usize) < self.width && (y as usize) < self.height
    }

    // Returns true if cell (x, y) is a wall or out of bounds. Invoked by: physics, render, hud, server.
    pub fn is_wall(&self, x: i32, y: i32) -> bool {
        if !self.in_bounds(x, y) {
            return true;
        }
        self.cells[y as usize * self.width + x as usize]
    }

    // Marks grid cell (x, y) as wall or floor. Invoked by: Maze::parse.
    pub fn set(&mut self, x: i32, y: i32, wall: bool) {
        if self.in_bounds(x, y) {
            self.cells[y as usize * self.width + x as usize] = wall;
        }
    }

    // Checks if world position (wx, wz) lies inside a wall. Invoked by: server Game::handle_state.
    pub fn world_is_wall(&self, wx: f32, wz: f32) -> bool {
        let (x, y) = Maze::world_to_cell(wx, wz);
        self.is_wall(x, y)
    }

    // Converts grid cell (x, y) to its world center (wx, wz). Invoked by: server Game::pick_spawn.
    pub fn cell_center(x: i32, y: i32) -> (f32, f32) {
        ((x as f32 + 0.5) * TILE, (y as f32 + 0.5) * TILE)
    }

    // Converts world position (wx, wz) to grid cell coordinates. Invoked by: Maze::world_is_wall, server Game::respawn.
    pub fn world_to_cell(wx: f32, wz: f32) -> (i32, i32) {
        ((wx / TILE).floor() as i32, (wz / TILE).floor() as i32)
    }

    // Lists all walkable floor cells in the maze. Invoked by: Maze::dead_ends, server Game::pick_spawn.
    pub fn floor_cells(&self) -> Vec<(i32, i32)> {
        let mut v = Vec::new();
        for y in 0..self.height as i32 {
            for x in 0..self.width as i32 {
                if !self.is_wall(x, y) {
                    v.push((x, y));
                }
            }
        }
        v
    }

    // Counts walkable cardinal neighbors of cell (x, y). Invoked by: Maze::dead_ends.
    fn open_neighbors(&self, x: i32, y: i32) -> usize {
        DIRS.iter()
            .filter(|(dx, dy)| !self.is_wall(x + dx, y + dy))
            .count()
    }

    // Counts dead-end floor cells (exactly 1 open neighbor). Invoked by: server load_level, client handle_msg.
    pub fn dead_ends(&self) -> usize {
        self.floor_cells()
            .iter()
            .filter(|(x, y)| self.open_neighbors(*x, *y) == 1)
            .count()
    }

    // Loads one of the 3 built-in levels by index. Invoked by: server Game::new/load_level, client Game::new.
    pub fn builtin(index: usize) -> Maze {
        let spec = &LEVELS[index % LEVELS.len()];
        let mut m = Maze::parse(spec.map).expect("built-in level map is valid");
        m.name = spec.name.to_string();
        m
    }

    // Parses an ASCII '#' / '.' maze layout into a Maze grid. Invoked by: Maze::builtin.
    pub fn parse(text: &str) -> Result<Maze, String> {
        let rows: Vec<Vec<bool>> = text
            .lines()
            .map(str::trim_end)
            .filter(|l| !l.is_empty())
            .map(|line| {
                line.chars()
                    .map(|c| match c {
                        '#' => Ok(true),
                        '.' => Ok(false),
                        other => Err(format!("invalid map character '{other}'")),
                    })
                    .collect()
            })
            .collect::<Result<_, _>>()?;
        if rows.is_empty() {
            return Err("map is empty".into());
        }
        let height = rows.len();
        let width = rows.iter().map(|r| r.len()).max().unwrap_or(0);
        if !(MIN_DIM..=MAX_DIM).contains(&width) || !(MIN_DIM..=MAX_DIM).contains(&height) {
            return Err(format!("invalid map dimensions {width}x{height}"));
        }
        let mut m = Maze {
            width,
            height,
            cells: vec![true; width * height],
            name: String::new(),
        };
        for (y, row) in rows.iter().enumerate() {
            for (x, &wall) in row.iter().enumerate() {
                m.set(x as i32, y as i32, wall);
            }
        }
        Ok(m)
    }

    // Packs wall booleans into 1 bit per cell for UDP transfer. Invoked by: server Game::level_msg.
    pub fn pack_bits(&self) -> Vec<u8> {
        let mut bits = vec![0u8; self.cells.len().div_ceil(8)];
        for (i, &w) in self.cells.iter().enumerate() {
            if w {
                bits[i / 8] |= 1 << (i % 8);
            }
        }
        bits
    }

    // Rebuilds a Maze from bit-packed bytes received over UDP. Invoked by: client Game::handle_msg.
    pub fn unpack_bits(width: usize, height: usize, bits: &[u8], name: &str) -> Option<Maze> {
        if !(MIN_DIM..=MAX_DIM).contains(&width) || !(MIN_DIM..=MAX_DIM).contains(&height) {
            return None;
        }
        if bits.len() < (width * height).div_ceil(8) {
            return None;
        }
        let cells = (0..width * height)
            .map(|i| bits[i / 8] & (1 << (i % 8)) != 0)
            .collect();
        Some(Maze {
            width,
            height,
            cells,
            name: name.to_string(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unreachable_cells(m: &Maze) -> Vec<(i32, i32)> {
        let floors = m.floor_cells();
        let Some(&start) = floors.first() else {
            return Vec::new();
        };
        let mut visited = vec![false; m.width * m.height];
        let mut queue = std::collections::VecDeque::new();
        visited[start.1 as usize * m.width + start.0 as usize] = true;
        queue.push_back(start);
        while let Some((x, y)) = queue.pop_front() {
            for (dx, dy) in DIRS {
                let (nx, ny) = (x + dx, y + dy);
                if !m.is_wall(nx, ny) {
                    let i = ny as usize * m.width + nx as usize;
                    if !visited[i] {
                        visited[i] = true;
                        queue.push_back((nx, ny));
                    }
                }
            }
        }
        floors
            .into_iter()
            .filter(|&(x, y)| !visited[y as usize * m.width + x as usize])
            .collect()
    }

    #[test]
    fn levels_get_harder() {
        let ends: Vec<usize> = (0..3).map(|i| Maze::builtin(i).dead_ends()).collect();
        assert!(ends[0] < ends[1] && ends[1] < ends[2], "dead ends: {ends:?}");
        for i in 0..3 {
            let m = Maze::builtin(i);
            let bad = unreachable_cells(&m);
            assert!(bad.is_empty(), "level {} unreachable: {bad:?}", i + 1);
        }
    }

    #[test]
    fn bits_roundtrip() {
        let m = Maze::builtin(1);
        let b = Maze::unpack_bits(m.width, m.height, &m.pack_bits(), &m.name).unwrap();
        assert_eq!(b, m);
    }
}
