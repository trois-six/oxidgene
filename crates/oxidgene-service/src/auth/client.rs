//! The address a request comes from (docs/authentication.md §9.2): what the
//! per-address rate limits count by. The transport reads it off each
//! request behind the trusted proxies (`oxidgene-api`'s `auth::client`);
//! it is held in a counter for its window and nowhere else: never stored,
//! never logged.

use std::net::IpAddr;

/// The address of the client of a request, as far as the trusted proxies
/// tell: a request extension, absent when the server was given no peer
/// address.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClientAddress(pub IpAddr);

impl ClientAddress {
    /// What the address is counted under: itself for IPv4, its /64 for
    /// IPv6, where one subscriber holds a whole prefix.
    pub fn bucket(self) -> String {
        match self.0 {
            IpAddr::V4(address) => address.to_string(),
            IpAddr::V6(address) => {
                let [a, b, c, d, ..] = address.segments();
                format!("{a:x}:{b:x}:{c:x}:{d:x}::/64")
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn address(text: &str) -> IpAddr {
        text.parse().expect("an address")
    }

    #[test]
    fn an_ipv6_client_is_counted_by_its_prefix() {
        assert_eq!(
            ClientAddress(address("203.0.113.9")).bucket(),
            "203.0.113.9"
        );
        assert_eq!(
            ClientAddress(address("2001:db8:1:2:3:4:5:6")).bucket(),
            ClientAddress(address("2001:db8:1:2::1")).bucket()
        );
        assert_ne!(
            ClientAddress(address("2001:db8:1:2::1")).bucket(),
            ClientAddress(address("2001:db8:1:3::1")).bucket()
        );
    }
}
