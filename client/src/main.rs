mod game;
mod hud;
mod net;
mod render;
mod theme;

use macroquad::prelude::*;
use std::io::{self, Write};

// Prints a prompt and reads one trimmed line from stdin. Invoked by: main().
fn prompt(label: &str) -> String {
    print!("{label}");
    let _ = io::stdout().flush();
    let mut s = String::new();
    match io::stdin().read_line(&mut s) {
        Ok(0) | Err(_) => {
            println!();
            std::process::exit(0);
        }
        Ok(_) => s.trim().trim_start_matches('\u{feff}').trim().to_string(),
    }
}

// Entry point: prompts for IP and username, connects over UDP, and opens the window. Invoked by: OS / cargo run.
fn main() {
    let conn = loop {
        let input = prompt("Enter IP Address: ");
        let input = if input.is_empty() {
            format!("127.0.0.1:{}", shared::DEFAULT_PORT)
        } else {
            input
        };
        let addr = match net::resolve(&input) {
            Ok(a) => a,
            Err(e) => {
                println!("  ! {e}");
                continue;
            }
        };

        let name = prompt("Enter Name: ");
        let name = if name.is_empty() {
            "Player".into()
        } else {
            name
        };
        let name: String = name.chars().filter(|c| !c.is_control()).take(16).collect();

        println!("Connecting to {addr}...");
        match net::Connection::handshake(addr, &name) {
            Ok(c) => break c,
            Err(e) => {
                println!("  ! {e}");
            }
        }
    };

    println!("Starting...");
    let conf = macroquad::conf::Conf {
        miniquad_conf: miniquad::conf::Conf {
            window_title: "GRIDLOCK".into(),
            window_width: 1280,
            window_height: 720,
            sample_count: 4,
            window_resizable: true,
            ..Default::default()
        },
        draw_call_vertex_capacity: 40_000,
        draw_call_index_capacity: 60_000,
        ..Default::default()
    };
    macroquad::Window::from_config(conf, run(conn));
}

// Main render/update loop: updates game state, draws 3D world, draws HUD. Invoked by: main() via macroquad.
async fn run(conn: net::Connection) {
    prevent_quit();
    let mats = render::Materials::new();
    let mut g = game::Game::new(conn);
    g.set_paused(true);
    loop {
        let dt = get_frame_time().min(0.05);
        g.frame(dt);
        let cam = render::camera(&g);
        render::draw_scene(&g, &mats, &cam);
        hud::draw(&g, &cam);
        if g.quit {
            g.disconnect();
            break;
        }
        next_frame().await;
    }
}
