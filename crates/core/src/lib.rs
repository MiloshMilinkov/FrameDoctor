/*
 * FrameDoctor
 * Copyright (c) 2026 Miloš Milinkov. All rights reserved.
 * Proprietary and confidential. Use, copying, modification or distribution
 * without written permission is prohibited. See the LICENSE file.
 */
//! FrameDoctor core: every rule, model and parser, with no Windows dependencies.

pub mod analysis;
pub mod apps;
pub mod autostart;
pub mod changelog;
pub mod checks;
pub mod clock;
pub mod journal;
pub mod library;
pub mod model;
pub mod path;
pub mod presentmon;
pub mod record;
pub mod session;
pub mod setting;
pub mod store;
pub mod traits;

#[cfg(test)]
pub(crate) mod testutil;
