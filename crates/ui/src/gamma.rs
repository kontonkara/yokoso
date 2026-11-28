//! The colours of the outputs: how much each shows of red, green and blue,
//! set through wlr-gamma-control where the compositor has it. An output's
//! tables are held only while something is asked of them: given up, the
//! compositor puts the output back as it was, and another program may take
//! them. Where the compositor has no such protocol nothing here does
//! anything, and that is no error.

use std::{
    io::{Seek, Write},
    os::fd::AsFd,
};

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        client::{Connection, Proxy, QueueHandle, globals::GlobalList, protocol::wl_output::WlOutput},
        protocols_wlr::gamma_control::v1::client::{
            zwlr_gamma_control_manager_v1::ZwlrGammaControlManagerV1,
            zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
        },
    },
};

use crate::{
    app::{App, Shell, Ui},
    scale::Silent,
};

/// The outputs' tables, where the compositor lets them be set.
pub struct Gamma {
    manager: Option<ZwlrGammaControlManagerV1>,
    outputs: Vec<WlOutput>,
    /// What every output is to keep of red, green and blue, 1 for all of it;
    /// None for as the compositor has them.
    white: Option<[f32; 3]>,
    held: Vec<Held>,
    /// Tables sent so far.
    sets: u64,
}

/// An output's tables, taken.
struct Held {
    /// The output's protocol id.
    output: u32,
    control: ZwlrGammaControlV1,
    /// How long each table is; 0 until the compositor says.
    size: u32,
    /// The compositor will not have them set: another program has them, or
    /// the output cannot.
    failed: bool,
}

/// The tables as they are now, for `msg dump`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GammaInfo {
    /// The compositor has the protocol.
    pub offered: bool,
    /// For each output taken: its tables' length (0 while unknown), and
    /// whether the compositor refused it.
    pub outputs: Vec<(u32, bool)>,
    /// Tables sent so far.
    pub sets: u64,
}

/// Which output a control is of: its protocol id.
pub struct GammaOf(u32);

/// The three tables one after another, each `size` long: a straight line
/// from nothing to `white`'s share of that colour.
pub fn tables(size: usize, white: [f32; 3]) -> Vec<u16> {
    let last = size.saturating_sub(1).max(1) as f64;
    white
        .iter()
        .flat_map(|share| {
            let share = f64::from(share.clamp(0.0, 1.0));
            (0..size).map(move |at| (at as f64 / last * share * 65535.0).round() as u16)
        })
        .collect()
}

impl Gamma {
    pub fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>) -> Self {
        Self {
            manager: globals.bind(qh, 1..=1, Silent).ok(),
            outputs: Vec::new(),
            white: None,
            held: Vec::new(),
            sets: 0,
        }
    }

    /// An output came, changed or went.
    pub(crate) fn output<S: Shell>(&mut self, wl: &WlOutput, gone: bool, qh: &QueueHandle<App<S>>) {
        let id = wl.id().protocol_id();
        let known = self.outputs.iter().position(|output| output == wl);
        match (known, gone) {
            (Some(at), true) => {
                self.outputs.remove(at);
                self.drop_held(id);
            }
            (None, false) => {
                self.outputs.push(wl.clone());
                if self.white.is_some() {
                    self.take(wl, qh);
                }
            }
            _ => {}
        }
    }

    fn set<S: Shell>(&mut self, white: Option<[f32; 3]>, qh: &QueueHandle<App<S>>) {
        if white.is_none() {
            for held in self.held.drain(..) {
                held.control.destroy();
            }
        }
        self.white = white;
        let Some(white) = white else { return };
        for output in self.outputs.clone() {
            let id = output.id().protocol_id();
            if !self.held.iter().any(|held| held.output == id) {
                self.take(&output, qh);
            }
        }
        for at in 0..self.held.len() {
            self.send(at, white);
        }
    }

    fn take<S: Shell>(&mut self, output: &WlOutput, qh: &QueueHandle<App<S>>) {
        let Some(manager) = &self.manager else { return };
        let id = output.id().protocol_id();
        self.held.push(Held {
            output: id,
            control: manager.get_gamma_control(output, qh, GammaOf(id)),
            size: 0,
            failed: false,
        });
    }

    fn drop_held(&mut self, output: u32) {
        if let Some(at) = self.held.iter().position(|held| held.output == output) {
            self.held.remove(at).control.destroy();
        }
    }

    /// The tables for `white` to the output held at `at`, once its size is
    /// known: in a file of memory, as the protocol takes them.
    fn send(&mut self, at: usize, white: [f32; 3]) {
        let held = &self.held[at];
        if held.failed || held.size == 0 {
            return;
        }
        let bytes: Vec<u8> = tables(held.size as usize, white)
            .into_iter()
            .flat_map(u16::to_ne_bytes)
            .collect();
        let sent = rustix::fs::memfd_create("yokoso-gamma", rustix::fs::MemfdFlags::CLOEXEC)
            .map_err(std::io::Error::from)
            .and_then(|fd| {
                let mut file = std::fs::File::from(fd);
                file.write_all(&bytes)?;
                file.rewind()?;
                held.control.set_gamma(file.as_fd());
                Ok(())
            });
        match sent {
            Ok(()) => self.sets += 1,
            Err(error) => tracing::warn!(%error, "gamma"),
        }
    }

    fn sized(&mut self, output: u32, size: u32) {
        if let Some(at) = self.held.iter().position(|held| held.output == output) {
            self.held[at].size = size;
            if let Some(white) = self.white {
                self.send(at, white);
            }
        }
    }

    fn failed(&mut self, output: u32) {
        if let Some(held) = self.held.iter_mut().find(|held| held.output == output) {
            tracing::info!(output, "gamma not to be set here");
            held.failed = true;
        }
    }

    fn info(&self) -> GammaInfo {
        GammaInfo {
            offered: self.manager.is_some(),
            outputs: self.held.iter().map(|held| (held.size, held.failed)).collect(),
            sets: self.sets,
        }
    }
}

impl<S: Shell> Ui<S> {
    /// Every output keeps `white`'s share of red, green and blue from now
    /// on, 1 for all of a colour; None gives the outputs back, as they were.
    pub fn set_gamma(&mut self, white: Option<[f32; 3]>) {
        let qh = self.qh.clone();
        self.gamma.set(white, &qh);
    }

    /// Whether the compositor lets the outputs' colours be set at all.
    pub fn gamma_offered(&self) -> bool {
        self.gamma.manager.is_some()
    }

    pub fn gamma_info(&self) -> GammaInfo {
        self.gamma.info()
    }
}

impl<S: Shell> Dispatch2<ZwlrGammaControlManagerV1, App<S>> for Silent {
    fn event(
        &self,
        _: &mut App<S>,
        _: &ZwlrGammaControlManagerV1,
        _: <ZwlrGammaControlManagerV1 as Proxy>::Event,
        _: &Connection,
        _: &QueueHandle<App<S>>,
    ) {
    }
}

impl<S: Shell> Dispatch2<ZwlrGammaControlV1, App<S>> for GammaOf {
    fn event(
        &self,
        app: &mut App<S>,
        _: &ZwlrGammaControlV1,
        event: zwlr_gamma_control_v1::Event,
        _: &Connection,
        _: &QueueHandle<App<S>>,
    ) {
        match event {
            zwlr_gamma_control_v1::Event::GammaSize { size } => app.ui.gamma.sized(self.0, size),
            zwlr_gamma_control_v1::Event::Failed => app.ui.gamma.failed(self.0),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::tables;

    #[test]
    fn all_of_every_colour_is_a_straight_line_to_the_top() {
        let all = tables(256, [1.0, 1.0, 1.0]);
        assert_eq!(all.len(), 768);
        for colour in all.chunks(256) {
            assert_eq!(colour[0], 0);
            assert_eq!(colour[255], 65535);
            assert_eq!(colour[128], (128.0_f64 / 255.0 * 65535.0).round() as u16);
        }
    }

    #[test]
    fn a_share_of_a_colour_ends_lower_and_never_falls() {
        let warm = tables(1024, [1.0, 0.8, 0.5]);
        let (red, rest) = warm.split_at(1024);
        let (green, blue) = rest.split_at(1024);
        assert_eq!(red[1023], 65535);
        assert_eq!(green[1023], (0.8_f64 * 65535.0).round() as u16);
        assert_eq!(blue[1023], (0.5_f64 * 65535.0).round() as u16);
        for colour in [red, green, blue] {
            assert!(colour.windows(2).all(|pair| pair[0] <= pair[1]));
        }
    }

    #[test]
    fn a_table_of_one_or_none_is_still_whole() {
        assert_eq!(tables(0, [1.0; 3]).len(), 0);
        assert_eq!(tables(1, [1.0; 3]), vec![0, 0, 0]);
    }
}
