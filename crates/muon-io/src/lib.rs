//! The network and file helpers Muon's crates share: retrying requests ([`net`]), HTTP clients
//! that keep keys on their origin and card-driven requests on public addresses ([`http_guard`]),
//! and writes that never leave half a file ([`fs`]).

pub mod fs;
pub mod http_guard;
pub mod net;
