//! The JavaScript face of `ppef`: the npm package's Node, bundler and web builds, and, with the `wasm-cli` feature, the module behind its `ppef` bin.
//!
//! Node's own modules are reached through `process.getBuiltinModule`, so that no build imports them and the browser builds stay free of Node.

mod analysis;
mod execution;
mod host;
mod js;
mod platform;
mod shapes;

#[cfg(feature = "wasm-cli")]
mod cli;
