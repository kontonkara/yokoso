//! The control center's sound page, as the registry asks for it: the
//! mixer's page over what PipeWire said last. The shell hears PipeWire
//! already and hands the mixer on, so the page listens to nothing of its
//! own.

use std::cell::RefCell;

use serde_json::Value;
use yokoso_ui::{app::Ui, el::El};

use super::{
    super::{Bar, Msg as Sent, mixer},
    Page,
};
use crate::pw::mixer::Mix;

/// What the page keeps, as `bar.control.sound`.
#[derive(Default)]
pub struct State {
    /// Every device and stream, as PipeWire said them last.
    pub mix: Mix,
    /// The applications' icons read so far.
    icons: RefCell<mixer::Icons>,
}

/// What its controls send.
pub use mixer::Msg;

/// What its service sends from its thread: nothing.
pub enum Heard {}

/// `msg` as an element sends it.
pub fn say(msg: Msg) -> Sent {
    Sent::Control(super::Msg::Sound(msg))
}

/// The loudest an output may go, percent.
fn max(bar: &Bar) -> f32 {
    bar.config.bar.sound.max
}

fn view(bar: &Bar) -> El<Sent> {
    let state = &bar.control.sound;
    mixer::view(&state.mix, max(bar), &mut state.icons.borrow_mut(), say)
}

/// The mixer as JSON, for the dump and for `yokoso msg control sound state`.
pub fn dump(bar: &Bar) -> Value {
    mixer::state(&bar.control.sound.mix, max(bar))
}

/// The page.
pub fn page() -> Option<Page> {
    Some(Page {
        id: "sound",
        title: crate::lang::t(crate::lang::Phrase::Sound),
        view,
        tile: None,
        dump,
    })
}

/// Starts what it listens to: nothing of its own.
pub fn start(_ui: &mut Ui<Bar>, _bar: &mut Bar) {}

/// Takes in what its service said.
pub fn heard(_bar: &mut Bar, _ui: &mut Ui<Bar>, heard: Heard) {
    match heard {}
}

/// Does what its controls ask: asked of WirePlumber, shown once PipeWire
/// says it happened.
pub fn update(bar: &mut Bar, _ui: &mut Ui<Bar>, msg: &Msg) {
    if let Some(action) = mixer::update(&bar.control.sound.mix, max(bar), msg) {
        action.run();
    }
}

/// `yokoso msg control sound …`: the state, or something to do.
pub fn ask(bar: &Bar, words: &[String]) -> Result<Value, String> {
    mixer::ask(&bar.control.sound.mix, max(bar), words)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pw::mixer::Device;

    #[test]
    fn the_registry_has_the_page() {
        let mut bar = Bar::new(true, crate::config::Config::default());
        let page = super::super::page("sound").expect("the sound page");
        assert_eq!(page.title, "Sound");
        bar.control.sound.mix.outputs = vec![Device {
            id: 65,
            description: "Speakers".into(),
            default: true,
            ..Device::default()
        }];
        assert_eq!((page.dump)(&bar)["outputs"][0]["id"], 65);
        let _ = (page.view)(&bar);
    }
}
