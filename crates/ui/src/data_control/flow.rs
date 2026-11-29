//! A selection's bytes moved over the loop, a turn at a time: read from
//! its owner when the shell asks, or written to a program that asked for
//! ours. Nothing here waits; a pipe that stays quiet costs no wakeups.

use std::{
    cell::RefCell,
    fs::File,
    io::{PipeReader, PipeWriter},
    os::fd::OwnedFd,
    rc::Rc,
    time::Duration,
};

use smithay_client_toolkit::reexports::calloop::{
    Interest, LoopHandle, Mode, PostAction, RegistrationToken,
    generic::Generic,
    timer::{TimeoutAction, Timer},
};

use super::{
    Content, End, Event,
    pipe::{Reading, Writing},
};
use crate::app::{App, Shell};

/// A pipe for a selection's owner to write into: its reading end never
/// waited on.
pub(super) fn pipe() -> std::io::Result<(PipeReader, PipeWriter)> {
    let (reader, writer) = std::io::pipe()?;
    rustix::io::ioctl_fionbio(&reader, true)?;
    Ok((reader, writer))
}

/// A read under way: what has come, and the two sources that end it.
struct Pending {
    selection: u64,
    kind: String,
    reading: Reading,
    pipe: Option<RegistrationToken>,
    timer: Option<RegistrationToken>,
}

/// Reads `reader` as its owner writes, at most `limit` bytes, and tells the
/// shell what came: all of it, or what came within `timeout`. False where
/// the loop would not take it.
pub(super) fn read<S: Shell>(
    handle: &LoopHandle<'static, App<S>>,
    (selection, kind): (u64, String),
    reader: PipeReader,
    limit: usize,
    timeout: Duration,
) -> bool {
    let pending = Rc::new(RefCell::new(Some(Pending {
        selection,
        kind,
        reading: Reading::new(limit),
        pipe: None,
        timer: None,
    })));
    let shared = pending.clone();
    let source = Generic::new(reader, Interest::READ, Mode::Level);
    let pipe = handle.insert_source(source, move |_, reader, app| {
        let end = match shared.borrow_mut().as_mut() {
            // SAFETY: the pipe is read, never closed or replaced, here.
            Some(pending) => pending.reading.pump(unsafe { reader.get_mut() }),
            None => return Ok(PostAction::Remove),
        };
        let Some(end) = end else {
            return Ok(PostAction::Continue);
        };
        if let Some(pending) = shared.borrow_mut().take() {
            if let Some(timer) = pending.timer {
                app.ui.handle.remove(timer);
            }
            tell(app, pending, end);
        }
        Ok(PostAction::Remove)
    });
    let Ok(pipe) = pipe else { return false };
    let shared = pending.clone();
    let timer = handle.insert_source(Timer::from_duration(timeout), move |_, _, app| {
        if let Some(pending) = shared.borrow_mut().take() {
            if let Some(pipe) = pending.pipe {
                app.ui.handle.remove(pipe);
            }
            tell(app, pending, End::Late);
        }
        TimeoutAction::Drop
    });
    if let Some(pending) = pending.borrow_mut().as_mut() {
        pending.pipe = Some(pipe);
        pending.timer = timer.ok();
    }
    true
}

fn tell<S: Shell>(app: &mut App<S>, pending: Pending, end: End) {
    let content = Content {
        selection: pending.selection,
        kind: pending.kind,
        data: pending.reading.into_data(),
        end,
    };
    app.shell.clipboard(&mut app.ui, Event::Content(content));
}

/// Writes `bytes` into `fd` as its reader takes them: a reader that stops
/// taking costs nothing until it is gone.
pub(super) fn write<S: Shell>(handle: &LoopHandle<'static, App<S>>, fd: OwnedFd, bytes: Rc<[u8]>) {
    if rustix::io::ioctl_fionbio(&fd, true).is_err() {
        return;
    }
    let mut writing = Writing::new(bytes);
    let source = Generic::new(File::from(fd), Interest::WRITE, Mode::Level);
    let _ = handle.insert_source(source, move |_, file, _| {
        // SAFETY: the file is written, never closed or replaced, here.
        Ok(if writing.pump(unsafe { file.get_mut() }) {
            PostAction::Remove
        } else {
            PostAction::Continue
        })
    });
}
