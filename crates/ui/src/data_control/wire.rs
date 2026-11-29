//! The two protocols that give a program the clipboard: the same objects
//! and the same events under two names. Each is wrapped so that the rest
//! speaks to either alike, and what they say goes to the same few places.

use std::{os::fd::AsFd, sync::Arc};

use smithay_client_toolkit::{
    dispatch2::Dispatch2,
    reexports::{
        client::{Connection, Proxy, QueueHandle, backend::ObjectData, globals::GlobalList, protocol::wl_seat::WlSeat},
        protocols::ext::data_control::v1::client::{
            ext_data_control_device_v1::{self, ExtDataControlDeviceV1},
            ext_data_control_manager_v1::ExtDataControlManagerV1,
            ext_data_control_offer_v1::{self, ExtDataControlOfferV1},
            ext_data_control_source_v1::{self, ExtDataControlSourceV1},
        },
        protocols_wlr::data_control::v1::client::{
            zwlr_data_control_device_v1::{self, ZwlrDataControlDeviceV1},
            zwlr_data_control_manager_v1::ZwlrDataControlManagerV1,
            zwlr_data_control_offer_v1::{self, ZwlrDataControlOfferV1},
            zwlr_data_control_source_v1::{self, ZwlrDataControlSourceV1},
        },
    },
};

use crate::app::{App, Shell};

/// The global that hands out the rest.
pub(super) enum Manager {
    Ext(ExtDataControlManagerV1),
    Wlr(ZwlrDataControlManagerV1),
}

/// One seat's clipboard: it says what the selection is.
pub(super) enum Device {
    Ext(ExtDataControlDeviceV1),
    Wlr(ZwlrDataControlDeviceV1),
}

/// What some program offers: the selection, once the device says so.
#[derive(PartialEq)]
pub(super) enum Offer {
    Ext(ExtDataControlOfferV1),
    Wlr(ZwlrDataControlOfferV1),
}

/// What we put on the clipboard: it is asked for its bytes.
#[derive(PartialEq)]
pub(super) enum Source {
    Ext(ExtDataControlSourceV1),
    Wlr(ZwlrDataControlSourceV1),
}

/// The same done to whichever of the two protocols `$value` is of.
macro_rules! either {
    ($kind:ident, $value:expr, $inner:ident => $does:expr) => {
        match $value {
            $kind::Ext($inner) => $does,
            $kind::Wlr($inner) => $does,
        }
    };
}

impl Manager {
    /// The newer protocol where the compositor has it, else the older one.
    pub fn bind<S: Shell>(globals: &GlobalList, qh: &QueueHandle<App<S>>) -> Option<Self> {
        if let Ok(manager) = globals.bind(qh, 1..=1, Heard) {
            return Some(Self::Ext(manager));
        }
        // Its first version: the second adds the primary selection, which
        // is not watched, and would wake us whenever text is marked.
        globals.bind(qh, 1..=1, Heard).ok().map(Self::Wlr)
    }

    /// The protocol's name, for the log.
    pub fn name(&self) -> &'static str {
        match self {
            Self::Ext(_) => "ext-data-control-v1",
            Self::Wlr(_) => "wlr-data-control-unstable-v1",
        }
    }

    pub fn device<S: Shell>(&self, seat: &WlSeat, qh: &QueueHandle<App<S>>) -> Device {
        match self {
            Self::Ext(manager) => Device::Ext(manager.get_data_device(seat, qh, Heard)),
            Self::Wlr(manager) => Device::Wlr(manager.get_data_device(seat, qh, Heard)),
        }
    }

    pub fn source<S: Shell>(&self, qh: &QueueHandle<App<S>>) -> Source {
        match self {
            Self::Ext(manager) => Source::Ext(manager.create_data_source(qh, Heard)),
            Self::Wlr(manager) => Source::Wlr(manager.create_data_source(qh, Heard)),
        }
    }
}

impl Device {
    /// Makes `source` the selection. A source of the other protocol cannot
    /// be, and is not.
    pub fn set_selection(&self, source: &Source) {
        match (self, source) {
            (Self::Ext(device), Source::Ext(source)) => device.set_selection(Some(source)),
            (Self::Wlr(device), Source::Wlr(source)) => device.set_selection(Some(source)),
            _ => {}
        }
    }

    pub fn destroy(&self) {
        either!(Self, self, device => device.destroy());
    }
}

impl Offer {
    /// Asks its owner to write it as `kind` into `fd`.
    pub fn receive(&self, kind: String, fd: impl AsFd) {
        either!(Self, self, offer => offer.receive(kind, fd.as_fd()));
    }

    pub fn destroy(&self) {
        either!(Self, self, offer => offer.destroy());
    }
}

impl Source {
    pub fn offer(&self, kind: String) {
        either!(Self, self, source => source.offer(kind));
    }

    pub fn destroy(&self) {
        either!(Self, self, source => source.destroy());
    }
}

/// What every object here is made with: its events go to the `App`.
struct Heard;

/// The events of one protocol's objects, each taken to where the rest
/// handles it.
macro_rules! heard {
    ($which:ident: $manager:ty, $device_events:ident :: $device:ident, $offer_events:ident :: $offer:ident, $source_events:ident :: $source:ident) => {
        impl<S: Shell> Dispatch2<$manager, App<S>> for Heard {
            fn event(
                &self,
                _: &mut App<S>,
                _: &$manager,
                _: <$manager as Proxy>::Event,
                _: &Connection,
                _: &QueueHandle<App<S>>,
            ) {
            }
        }

        impl<S: Shell> Dispatch2<$device, App<S>> for Heard {
            fn event(
                &self,
                app: &mut App<S>,
                _: &$device,
                event: $device_events::Event,
                _: &Connection,
                _: &QueueHandle<App<S>>,
            ) {
                match event {
                    $device_events::Event::DataOffer { id } => app.offer_introduced(Offer::$which(id)),
                    $device_events::Event::Selection { id } => app.offer_selected(id.map(Offer::$which)),
                    $device_events::Event::PrimarySelection { id: Some(id) } => app.offer_passed(Offer::$which(id)),
                    $device_events::Event::Finished => app.device_finished(),
                    _ => {}
                }
            }

            fn event_created_child(_: u16, qh: &QueueHandle<App<S>>) -> Arc<dyn ObjectData> {
                // Only one event brings an object with it: a new offer.
                qh.make_data::<$offer, _>(Heard)
            }
        }

        impl<S: Shell> Dispatch2<$offer, App<S>> for Heard {
            fn event(
                &self,
                app: &mut App<S>,
                offer: &$offer,
                event: $offer_events::Event,
                _: &Connection,
                _: &QueueHandle<App<S>>,
            ) {
                if let $offer_events::Event::Offer { mime_type } = event {
                    app.offer_kind(&Offer::$which(offer.clone()), mime_type);
                }
            }
        }

        impl<S: Shell> Dispatch2<$source, App<S>> for Heard {
            fn event(
                &self,
                app: &mut App<S>,
                source: &$source,
                event: $source_events::Event,
                _: &Connection,
                _: &QueueHandle<App<S>>,
            ) {
                match event {
                    $source_events::Event::Send { mime_type, fd } => {
                        app.source_asked(&Source::$which(source.clone()), mime_type, fd)
                    }
                    $source_events::Event::Cancelled => app.source_cancelled(Source::$which(source.clone())),
                    _ => {}
                }
            }
        }
    };
}

heard!(Ext: ExtDataControlManagerV1, ext_data_control_device_v1::ExtDataControlDeviceV1, ext_data_control_offer_v1::ExtDataControlOfferV1, ext_data_control_source_v1::ExtDataControlSourceV1);
heard!(Wlr: ZwlrDataControlManagerV1, zwlr_data_control_device_v1::ZwlrDataControlDeviceV1, zwlr_data_control_offer_v1::ZwlrDataControlOfferV1, zwlr_data_control_source_v1::ZwlrDataControlSourceV1);
