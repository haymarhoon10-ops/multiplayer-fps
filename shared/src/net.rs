use serde::{Deserialize, Serialize};

pub type PlayerId = u8;

pub const MAX_PACKET: usize = 4096;

pub const FLAG_ALIVE: u8 = 1;
pub const FLAG_PROTECTED: u8 = 2;

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum ClientMsg {
    Hello { version: u32, name: String },
    State {
        pos: [f32; 3],
        yaw: f32,
        pitch: f32,
        teleport_ack: u16,
    },
    Shoot { origin: [f32; 3], dir: [f32; 3] },
    RequestLevel,
    Ping { t: f64, rtt_ms: u16 },
    Bye,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NetPlayer {
    pub id: PlayerId,
    pub pos: [f32; 3],
    pub yaw: f32,
    pub pitch: f32,
    pub flags: u8,
    pub teleport: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RosterEntry {
    pub id: PlayerId,
    pub name: String,
    pub color: u8,
    pub kills: u16,
    pub deaths: u16,
    pub ping_ms: u16,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum GameEvent {
    Shot {
        shooter: PlayerId,
        from: [f32; 3],
        to: [f32; 3],
    },
    Kill { killer: PlayerId, victim: PlayerId },
    Joined { id: PlayerId, name: String },
    Left { name: String },
    MatchOver { winner: String, next_level: String },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum ServerMsg {
    Welcome { id: PlayerId },
    Reject { reason: String },
    Level {
        level_id: u32,
        theme: u8,
        number: u8,
        total: u8,
        name: String,
        subtitle: String,
        width: u8,
        height: u8,
        bits: Vec<u8>,
        score_limit: u16,
    },
    Snapshot {
        time: f64,
        level_id: u32,
        time_left: f32,
        intermission: bool,
        players: Vec<NetPlayer>,
    },
    Roster { players: Vec<RosterEntry> },
    Event(GameEvent),
    Pong { t: f64 },
}

// Serializes a message into binary bytes for UDP. Invoked by: Server::send/step, Connection::handshake/send.
pub fn encode<T: Serialize>(msg: &T) -> Vec<u8> {
    bincode::serialize(msg).expect("message serialization cannot fail")
}

// Deserializes UDP bytes into a message with a size limit. Invoked by: Server::step, Connection::handshake/poll.
pub fn decode<'a, T: Deserialize<'a>>(bytes: &'a [u8]) -> Option<T> {
    use bincode::Options;
    bincode::DefaultOptions::new()
        .with_fixint_encoding()
        .allow_trailing_bytes()
        .with_limit(MAX_PACKET as u64)
        .deserialize(bytes)
        .ok()
}

// Returns true for non-fatal UDP socket errors to ignore. Invoked by: Server::step, Connection::handshake/poll.
pub fn is_transient(e: &std::io::Error) -> bool {
    use std::io::ErrorKind::*;
    matches!(
        e.kind(),
        WouldBlock | TimedOut | ConnectionReset | ConnectionRefused | Interrupted
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let m = ClientMsg::Hello {
            version: 1,
            name: "neo".into(),
        };
        assert_eq!(decode::<ClientMsg>(&encode(&m)), Some(m));
        let s = ServerMsg::Snapshot {
            time: 1.5,
            level_id: 3,
            time_left: 20.0,
            intermission: false,
            players: (0..32)
                .map(|i| NetPlayer {
                    id: i,
                    pos: [1.0, 0.0, 2.0],
                    yaw: 0.5,
                    pitch: 0.1,
                    flags: FLAG_ALIVE,
                    teleport: 7,
                })
                .collect(),
        };
        let bytes = encode(&s);
        assert!(bytes.len() < 1200, "snapshot too large: {}", bytes.len());
        assert_eq!(decode::<ServerMsg>(&bytes), Some(s));
        assert_eq!(decode::<ServerMsg>(&[255, 1, 2]), None);
    }
}
