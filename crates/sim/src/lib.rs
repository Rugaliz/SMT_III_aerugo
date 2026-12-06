//! Game logic for Shin Megami Tensei III: Nocturne.
//!
//! The logic runs at a fixed tick ([`tick::GAME_TICK_HZ`]) and is deterministic for given inputs.
//! This crate has no graphics, audio or window dependencies.

pub mod automap;
pub mod blocks;
mod bolt_table;
pub mod collision;
pub mod config;
mod config_tables;
pub mod credits;
pub mod cut;
pub mod cut_files;
pub mod demon_search;
pub mod effect_files;
pub mod effects;
pub mod event;
pub mod event_models;
pub mod fade;
pub mod field;
pub mod field_effects;
pub mod field_files;
pub mod field_music;
pub mod flash;
pub mod global;
pub mod ground;
pub mod input;
pub mod kernel;
pub mod lift;
pub mod lips;
pub mod load_game;
pub mod magatsuhi;
pub mod message;
pub mod message_text;
pub mod mode_select;
pub mod movie;
pub mod name_entry;
pub mod name_entry_tables;
pub mod name_tags;
pub mod names;
pub mod overview;
pub mod particles;
pub mod people;
pub mod picture;
pub mod process;
pub mod quake;
pub mod rings;
pub mod rng;
pub mod save;
pub mod scene;
pub mod scene_files;
pub mod screen_effects;
pub mod script;
pub mod script_commands;
pub mod script_process;
pub mod sequence;
pub mod settings;
pub mod sky;
mod sky_tables;
pub mod sound;
pub mod sound_ids;
pub mod talk;
#[cfg(test)]
mod test_support;
pub mod tick;
pub mod title;
pub mod treasure;
pub mod unit_models;
pub mod walk;
pub mod word_wrap;

pub use fade::{Fade, FadeHost};
pub use kernel::{Kernel, KernelHost};
pub use movie::{MovieBackend, MovieHost, MovieManager, MovieRequest};
pub use process::{FlagScope, ProcessFn, ProcessHost, ProcessId, Scheduler, State};
pub use rng::{LocalTime, Rng};
pub use sequence::{SequenceHooks, SequenceHost};
pub use tick::{FixedTimestep, GAME_TICK_HZ, Steps};
