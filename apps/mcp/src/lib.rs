//! MCP application surface for azami.

/// Shared server failure classification for this surface.
pub use azami_client::{ClientError as ServerFailure, RecoveryAction};

/// Startup message until the MCP transport is implemented.
pub const UNAVAILABLE_MESSAGE: &str = "The MCP endpoint over standard input and output is not implemented yet. See ADR 0002 (docs/adr/0002-layout-and-boundaries.md).";
