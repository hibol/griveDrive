//! "Is the network reachable?" (SPEC.md §4.5, step 3).
//!
//! Inside a systemd *user* session `network-online.target` is not reliable, so
//! the program checks for itself. No network is not an error: the run is just
//! skipped and the next timer tick tries again.

use std::net::{TcpStream, ToSocketAddrs};
use std::time::Duration;

pub trait NetworkCheck {
    fn is_online(&self) -> bool;
}

/// Opens a TCP connection to a host. A successful connection means DNS works
/// and the host is reachable, which is what a backup to it needs.
pub struct TcpNetworkCheck {
    pub host: String,
    pub port: u16,
    pub timeout: Duration,
}

impl TcpNetworkCheck {
    /// v1 only offers Google Drive, so we probe a Google API host. Isolated
    /// here so another provider can bring its own check.
    pub fn google_drive() -> Self {
        Self {
            host: "www.googleapis.com".to_string(),
            port: 443,
            timeout: Duration::from_secs(5),
        }
    }
}

impl NetworkCheck for TcpNetworkCheck {
    fn is_online(&self) -> bool {
        let Ok(addresses) = (self.host.as_str(), self.port).to_socket_addrs() else {
            return false; // name resolution failed
        };
        addresses
            .into_iter()
            .any(|address| TcpStream::connect_timeout(&address, self.timeout).is_ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpListener;

    #[test]
    fn reaches_a_local_listener() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let check = TcpNetworkCheck {
            host: "127.0.0.1".into(),
            port: listener.local_addr().unwrap().port(),
            timeout: Duration::from_secs(2),
        };
        assert!(check.is_online());
    }

    #[test]
    fn a_closed_port_is_offline() {
        // Bind then drop to get a port that is very likely closed.
        let port = TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        let check = TcpNetworkCheck {
            host: "127.0.0.1".into(),
            port,
            timeout: Duration::from_secs(2),
        };
        assert!(!check.is_online());
    }

    #[test]
    fn an_unresolvable_name_is_offline() {
        let check = TcpNetworkCheck {
            host: "no-such-host.invalid".into(),
            port: 443,
            timeout: Duration::from_secs(2),
        };
        assert!(!check.is_online());
    }
}
