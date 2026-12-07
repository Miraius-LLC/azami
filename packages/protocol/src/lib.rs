//! Rust bindings for the azami wire protocol, generated from `proto/`.
//!
//! The checked-in bindings use buffa messages and Connect RPC clients and
//! services with the Protobuf codec. Ordinary Cargo builds compile these
//! files directly. The regeneration tool uses a bundled `protoc` and
//! includes the Protobuf well-known types it ships with, so regeneration
//! also works without a system compiler.
//!
//! Run `cargo run --locked -p azami-protocol --example regenerate` after
//! editing the schema or updating code generation dependencies. The
//! workspace check compares a fresh generation with the checked-in files.

#[rustfmt::skip]
mod generated;

pub use generated::azami;
