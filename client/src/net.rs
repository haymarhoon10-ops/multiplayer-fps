use shared::net::{self, ClientMsg, PlayerId, ServerMsg};
use shared::{DEFAULT_PORT, PROTOCOL_VERSION};
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::time::{Duration, Instant};

pub struct Connection {
    socket: UdpSocket,
    pub server: SocketAddr,
    pub my_id: PlayerId,
    pub pending: Vec<ServerMsg>,
}

// Parses IP/hostname and appends default port 34254 if omitted. Invoked by: client main().
pub fn resolve(input: &str) -> Result<SocketAddr, String> {
    let input = input.trim();
    if input.is_empty() {
        return Err("empty address".into());
    }
    let with_port = if input.parse::<SocketAddr>().is_ok() || input.contains(':') {
        input.to_string()
    } else {
        format!("{input}:{DEFAULT_PORT}")
    };
    let addrs: Vec<SocketAddr> = with_port
        .to_socket_addrs()
        .map_err(|e| format!("cannot resolve '{input}': {e}"))?
        .collect();
    addrs
        .iter()
        .find(|a| a.is_ipv4())
        .or(addrs.first())
        .copied()
        .ok_or_else(|| format!("cannot resolve '{input}'"))
}

impl Connection {
    // Retries Hello over UDP until Welcome and Level arrive, then sets non-blocking. Invoked by: client main().
    pub fn handshake(server: SocketAddr, name: &str) -> Result<Connection, String> {
        let bind = if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" };
        let socket = UdpSocket::bind(bind).map_err(|e| format!("cannot open UDP socket: {e}"))?;
        socket
            .set_read_timeout(Some(Duration::from_millis(100)))
            .map_err(|e| e.to_string())?;
        let hello = net::encode(&ClientMsg::Hello {
            version: PROTOCOL_VERSION,
            name: name.to_string(),
        });
        let start = Instant::now();
        let mut last_send: Option<Instant> = None;
        let mut my_id = None;
        let mut pending = Vec::new();
        let mut have_level = false;
        let mut buf = [0u8; net::MAX_PACKET];
        while start.elapsed() < Duration::from_secs(5) {
            if last_send.map_or(true, |t| t.elapsed() > Duration::from_millis(300)) {
                let _ = socket.send_to(&hello, server);
                last_send = Some(Instant::now());
            }
            match socket.recv_from(&mut buf) {
                Ok((n, from)) if from.port() == server.port() => {
                    match net::decode::<ServerMsg>(&buf[..n]) {
                        Some(ServerMsg::Welcome { id }) => my_id = Some(id),
                        Some(ServerMsg::Reject { reason }) => {
                            return Err(format!("server refused connection: {reason}"))
                        }
                        Some(m @ ServerMsg::Level { .. }) => {
                            have_level = true;
                            pending.push(m);
                        }
                        Some(m @ ServerMsg::Roster { .. }) => pending.push(m),
                        _ => {}
                    }
                }
                Ok(_) => {}
                Err(e) if net::is_transient(&e) => {}
                Err(e) => return Err(format!("network error: {e}")),
            }
            if let (Some(id), true) = (my_id, have_level) {
                socket.set_nonblocking(true).map_err(|e| e.to_string())?;
                return Ok(Connection {
                    socket,
                    server,
                    my_id: id,
                    pending,
                });
            }
        }
        Err(format!(
            "no answer from {server} (is the server running and the UDP port open?)"
        ))
    }

    // Encodes and sends one ClientMsg datagram to the server. Invoked by: Game::network/handle_msg/send_state/fire/disconnect.
    pub fn send(&self, msg: &ClientMsg) {
        let _ = self.socket.send_to(&net::encode(msg), self.server);
    }

    // Drains all queued UDP messages from the server without blocking. Invoked by: Game::network().
    pub fn poll(&self) -> Vec<ServerMsg> {
        let mut out = Vec::new();
        let mut buf = [0u8; net::MAX_PACKET];
        loop {
            match self.socket.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if from.port() == self.server.port() {
                        if let Some(m) = net::decode::<ServerMsg>(&buf[..n]) {
                            out.push(m);
                        }
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(e) if net::is_transient(&e) => continue,
                Err(_) => break,
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_ip_and_default_port() {
        let a = resolve("127.0.0.1").unwrap();
        assert_eq!(a.port(), DEFAULT_PORT);
        let b = resolve("127.0.0.1:4567").unwrap();
        assert_eq!(b.port(), 4567);
        assert!(resolve("").is_err());
    }
}

