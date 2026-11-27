//! FrameDoctor Windows layer: real implementations of the core traits and event sources.
#![cfg(windows)]

pub mod actions;
pub mod display;
pub mod elevate;
pub mod foreground;
pub mod gpu;
pub mod libraries;
pub mod paths;
pub mod power;
pub mod presentmon;
pub mod probe;
pub mod process;
pub mod qpc;
pub mod recorder;
pub mod registry;
pub mod sampler;
pub mod storage;
pub mod wide;
pub mod wmi;
