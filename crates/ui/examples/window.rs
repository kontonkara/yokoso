//! The stand's window: an application's, for what a test needs one for,
//! and the way an application already running is brought to the front.
//! Started as NAME, it opens a plain window with NAME its app id. Started
//! as NAME again while that one runs, it hands it the activation token of
//! its own environment and ends, as a second start of an application with
//! one window does; the one running asks the compositor to bring its
//! window to the front by that token, and writes down what it was handed,
//! a line each.
//!
//!   window NAME

use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::{UnixListener, UnixStream},
};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState},
    delegate_registry,
    dispatch2::Dispatch2,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{EventLoop, channel},
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, Proxy, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_output, wl_shm, wl_surface},
        },
        protocols::xdg::activation::v1::client::xdg_activation_v1::XdgActivationV1,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    shell::{
        WaylandSurface,
        xdg::{
            XdgShell,
            window::{Window, WindowConfigure, WindowDecorations, WindowHandler},
        },
    },
    shm::{
        Shm, ShmHandler,
        slot::{Buffer, SlotPool},
    },
};

/// Its size until the compositor says another.
const SIZE: (u32, u32) = (400, 300);

struct Client {
    registry: RegistryState,
    outputs: OutputState,
    shm: Shm,
    pool: SlotPool,
    buffer: Option<Buffer>,
    window: Window,
    activation: Option<XdgActivationV1>,
    closed: bool,
}

/// For the activation global: it has no events.
struct Quiet;

impl Client {
    /// One color all over, at the size configured.
    fn draw(&mut self, width: u32, height: u32) -> Result<(), String> {
        let (buffer, canvas) = self
            .pool
            .create_buffer(width as i32, height as i32, width as i32 * 4, wl_shm::Format::Xrgb8888)
            .map_err(|error| error.to_string())?;
        for pixel in canvas.as_chunks_mut::<4>().0 {
            *pixel = [0x80, 0x60, 0x30, 0xff];
        }
        let surface = self.window.wl_surface();
        buffer.attach_to(surface).map_err(|error| error.to_string())?;
        surface.damage_buffer(0, 0, width as i32, height as i32);
        self.window.commit();
        // The one shown before is let go only now.
        self.buffer = Some(buffer);
        Ok(())
    }

    /// The window brought to the front by `token`, if the compositor
    /// takes it.
    fn activate(&self, token: &str) {
        println!("token {token}");
        if let Some(activation) = &self.activation
            && !token.is_empty()
        {
            activation.activate(token.to_owned(), self.window.wl_surface());
        }
    }
}

fn main() -> Result<(), String> {
    let name = std::env::args().nth(1).ok_or("usage: window NAME")?;
    let run = std::env::var_os("XDG_RUNTIME_DIR").ok_or("XDG_RUNTIME_DIR is not set")?;
    let path = std::path::Path::new(&run).join(format!("stand-window-{name}.sock"));
    let token = std::env::var("XDG_ACTIVATION_TOKEN").unwrap_or_default();
    // One runs as NAME already: it is handed the token, and that is all.
    if let Ok(mut running) = UnixStream::connect(&path) {
        return writeln!(running, "{token}").map_err(|error| error.to_string());
    }
    let _ = std::fs::remove_file(&path);
    let listener = UnixListener::bind(&path).map_err(|error| format!("{}: {error}", path.display()))?;

    let connection = Connection::connect_to_env().map_err(|error| error.to_string())?;
    let (globals, queue) = registry_queue_init::<Client>(&connection).map_err(|error| error.to_string())?;
    let qh = queue.handle();
    let mut event_loop: EventLoop<Client> = EventLoop::try_new().map_err(|error| error.to_string())?;
    WaylandSource::new(connection.clone(), queue)
        .insert(event_loop.handle())
        .map_err(|error| error.to_string())?;
    let compositor = CompositorState::bind(&globals, &qh).map_err(|error| error.to_string())?;
    let xdg = XdgShell::bind(&globals, &qh).map_err(|error| error.to_string())?;
    let shm = Shm::bind(&globals, &qh).map_err(|error| error.to_string())?;
    let window = xdg.create_window(compositor.create_surface(&qh), WindowDecorations::RequestServer, &qh);
    window.set_title(name.clone());
    window.set_app_id(name);
    window.commit();
    let mut client = Client {
        registry: RegistryState::new(&globals),
        outputs: OutputState::new(&globals, &qh),
        pool: SlotPool::new((SIZE.0 * SIZE.1 * 4) as usize, &shm).map_err(|error| error.to_string())?,
        shm,
        buffer: None,
        window,
        activation: globals.bind(&qh, 1..=1, Quiet).ok(),
        closed: false,
    };

    // Tokens handed over, read on a thread of their own.
    let (tokens, handed) = channel::channel::<String>();
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let mut line = String::new();
            if BufReader::new(stream).read_line(&mut line).is_ok() && tokens.send(line.trim().to_owned()).is_err() {
                return;
            }
        }
    });
    event_loop
        .handle()
        .insert_source(handed, |event, (), client| {
            if let channel::Event::Msg(token) = event {
                client.activate(&token);
            }
        })
        .map_err(|error| error.to_string())?;

    while !client.closed {
        event_loop
            .dispatch(None, &mut client)
            .map_err(|error| error.to_string())?;
    }
    let _ = std::fs::remove_file(&path);
    Ok(())
}

impl WindowHandler for Client {
    fn request_close(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window) {
        self.closed = true;
    }

    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &Window, configure: WindowConfigure, _: u32) {
        let (width, height) = configure.new_size;
        let size = (
            width.map_or(SIZE.0, |width| width.get()),
            height.map_or(SIZE.1, |height| height.get()),
        );
        if let Err(error) = self.draw(size.0, size.1) {
            eprintln!("window: {error}");
            self.closed = true;
        }
    }
}

impl CompositorHandler for Client {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: i32) {}

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for Client {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.outputs
    }

    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}

    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl ShmHandler for Client {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

impl ProvidesRegistryState for Client {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry
    }
    registry_handlers![OutputState];
}

impl Dispatch2<XdgActivationV1, Client> for Quiet {
    fn event(
        &self,
        _: &mut Client,
        _: &XdgActivationV1,
        _: <XdgActivationV1 as Proxy>::Event,
        _: &Connection,
        _: &QueueHandle<Client>,
    ) {
    }
}

delegate_registry!(Client);
smithay_client_toolkit::delegate_dispatch2!(Client);
