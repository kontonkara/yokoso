//! The clipboard watched and set from anywhere: every selection any program
//! makes told to the shell with the kinds it can be had as, read when asked
//! for, and replaced without the keyboard. Through the compositor's data
//! control: `ext-data-control-v1`, or the older
//! `wlr-data-control-unstable-v1` where that is all there is.

pub mod pipe;

pub use pipe::End;
