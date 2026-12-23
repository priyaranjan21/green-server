//! An interactive login in a real terminal, so programs such as vim and top work.
use crate::{Error, Result};
use portable_pty::{ChildKiller, CommandBuilder, MasterPty, PtySize, native_pty_system};
use std::{
    io::{Read, Write},
    path::Path,
    sync::{Arc, Mutex, MutexGuard},
    time::Duration,
};

/// Receives terminal bytes. None means that the shell ended.
pub type ShellOutput = Box<dyn Fn(Option<&[u8]>) + Send>;

type Terminal = Arc<Mutex<Option<Box<dyn MasterPty + Send>>>>;

pub struct Shell {
    terminal: Terminal,
    input: Mutex<Box<dyn Write + Send>>,
    process: Mutex<Box<dyn ChildKiller + Send + Sync>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn failed(error: impl ToString) -> Error {
    Error::new("shell", "The terminal could not be used.", error)
}

fn size(cols: u16, rows: u16) -> PtySize {
    PtySize {
        cols: cols.max(1),
        rows: rows.max(1),
        pixel_width: 0,
        pixel_height: 0,
    }
}

impl Shell {
    pub(crate) fn open(
        program: &Path,
        arguments: &[String],
        cols: u16,
        rows: u16,
        output: ShellOutput,
    ) -> Result<Self> {
        let pair = native_pty_system()
            .openpty(size(cols, rows))
            .map_err(failed)?;
        let mut command = CommandBuilder::new(program);
        command.args(arguments);
        command.env("TERM", "xterm-256color");
        let mut child = pair.slave.spawn_command(command).map_err(failed)?;
        drop(pair.slave);
        #[cfg(windows)]
        if let Some(handle) = child.as_raw_handle()
            && let Err(error) = crate::helpers::adopt(handle)
        {
            let _ = child.kill();
            return Err(failed(error));
        }
        let process = child.clone_killer();
        let mut reader = pair.master.try_clone_reader().map_err(failed)?;
        let input = pair.master.take_writer().map_err(failed)?;
        let terminal: Terminal = Arc::new(Mutex::new(Some(pair.master)));
        let held = terminal.clone();
        std::thread::spawn(move || {
            let _ = child.wait();
            // Windows keeps the output open until the terminal itself is closed.
            std::thread::sleep(Duration::from_millis(200));
            drop(lock(&held).take());
        });
        std::thread::spawn(move || {
            let mut buffer = [0; 16 * 1024];
            while let Ok(count) = reader.read(&mut buffer) {
                if count == 0 {
                    break;
                }
                output(Some(&buffer[..count]));
            }
            output(None);
        });
        Ok(Self {
            terminal,
            input: Mutex::new(input),
            process: Mutex::new(process),
        })
    }

    pub fn write(&self, bytes: &[u8]) -> Result<()> {
        let mut input = lock(&self.input);
        input
            .write_all(bytes)
            .and_then(|()| input.flush())
            .map_err(failed)
    }

    pub fn resize(&self, cols: u16, rows: u16) -> Result<()> {
        match lock(&self.terminal).as_ref() {
            Some(terminal) => terminal.resize(size(cols, rows)).map_err(failed),
            None => Err(failed("the shell has ended")),
        }
    }

    pub fn close(&self) {
        let _ = lock(&self.process).kill();
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        self.close();
    }
}
