mod jobs;
#[cfg(target_arch = "wasm32")]
mod wire;

pub use jobs::{Desk, Job};
