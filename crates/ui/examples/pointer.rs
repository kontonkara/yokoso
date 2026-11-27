//! The stand's pointer, for what a click can't do: a button held down
//! across moves, as a drag. Each word is a step, one after another:
//!
//!   to X Y    the pointer to X Y, in the compositor's logical pixels
//!   down      the left button pressed
//!   up        and let go
//!   wait MS   a pause
//!
//!   pointer to 100 200 down to 140 260 to 300 260 up

use std::time::{Duration, Instant};

use wayland_client::{
    Connection, Dispatch, QueueHandle,
    protocol::{wl_pointer::ButtonState, wl_registry, wl_seat::WlSeat},
};
use wayland_protocols_wlr::virtual_pointer::v1::client::{
    zwlr_virtual_pointer_manager_v1::ZwlrVirtualPointerManagerV1, zwlr_virtual_pointer_v1::ZwlrVirtualPointerV1,
};

const BTN_LEFT: u32 = 0x110;

#[derive(Default)]
struct Found {
    manager: Option<ZwlrVirtualPointerManagerV1>,
    seat: Option<WlSeat>,
}

impl Dispatch<wl_registry::WlRegistry, ()> for Found {
    fn event(
        found: &mut Self,
        registry: &wl_registry::WlRegistry,
        event: wl_registry::Event,
        (): &(),
        _: &Connection,
        queue: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global { name, interface, .. } = event {
            match interface.as_str() {
                "zwlr_virtual_pointer_manager_v1" => found.manager = Some(registry.bind(name, 1, queue, ())),
                "wl_seat" if found.seat.is_none() => found.seat = Some(registry.bind(name, 1, queue, ())),
                _ => {}
            }
        }
    }
}

wayland_client::delegate_noop!(Found: ignore ZwlrVirtualPointerManagerV1);
wayland_client::delegate_noop!(Found: ignore ZwlrVirtualPointerV1);
wayland_client::delegate_noop!(Found: ignore WlSeat);

fn main() -> Result<(), String> {
    let connection = Connection::connect_to_env().map_err(|error| error.to_string())?;
    let mut queue = connection.new_event_queue();
    let handle = queue.handle();
    connection.display().get_registry(&handle, ());
    let mut found = Found::default();
    queue.roundtrip(&mut found).map_err(|error| error.to_string())?;
    let manager = found.manager.take().ok_or("no virtual pointers here")?;
    let pointer = manager.create_virtual_pointer(found.seat.as_ref(), &handle, ());
    let start = Instant::now();
    let time = || start.elapsed().as_millis() as u32;
    let mut at: Option<(f64, f64)> = None;
    let words: Vec<String> = std::env::args().skip(1).collect();
    let mut words = words.iter();
    while let Some(word) = words.next() {
        let mut number = || -> Result<f64, String> {
            words
                .next()
                .and_then(|word| word.parse().ok())
                .ok_or_else(|| format!("{word} wants a number"))
        };
        match word.as_str() {
            "to" => {
                let (x, y) = (number()?, number()?);
                // From the top left corner the first time, as the pointer may
                // be anywhere; then from where it was.
                let (from_x, from_y) = at.unwrap_or_else(|| {
                    pointer.motion(time(), -3000.0, -3000.0);
                    pointer.frame();
                    (0.0, 0.0)
                });
                pointer.motion(time(), x - from_x, y - from_y);
                pointer.frame();
                at = Some((x, y));
            }
            "down" | "up" => {
                let state = if word == "down" {
                    ButtonState::Pressed
                } else {
                    ButtonState::Released
                };
                pointer.button(time(), BTN_LEFT, state);
                pointer.frame();
            }
            "wait" => {
                connection.flush().map_err(|error| error.to_string())?;
                std::thread::sleep(Duration::from_millis(number()? as u64));
            }
            other => return Err(format!("no step {other}: to X Y, down, up, wait MS")),
        }
        connection.flush().map_err(|error| error.to_string())?;
        // Each step apart, as a hand makes them.
        std::thread::sleep(Duration::from_millis(30));
    }
    pointer.destroy();
    queue.roundtrip(&mut found).map_err(|error| error.to_string())?;
    Ok(())
}
