//! MCP lives in the harness; this is its name in core, plus the fixture server for core's tests.

pub use muon_harness::mcp::*;

/// Shadows the harness's `fixture`: the fixture runs a test binary with the filter
/// `mcp::fixture::serve_when_asked`, so core's test binary needs that test too.
#[cfg(test)]
pub(crate) mod fixture {
    pub(crate) use muon_harness::mcp::fixture::*;

    /// Core's test binary serves the fixture too when it runs itself as one.
    #[test]
    fn serve_when_asked() {
        muon_harness::mcp::fixture::serve_if_asked()
    }
}
