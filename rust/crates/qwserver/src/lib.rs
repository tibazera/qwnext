//! The game server for playing on this computer: MVDSV, compiled into the program and run in a process of its own.
#![allow(unsafe_code)]

use std::ffi::{CString, c_char, c_int};
use std::io::BufRead;
use std::sync::mpsc::{TryRecvError, channel};

/// The commit of MVDSV that `mvdsv/` is a copy of.
pub const COMMIT: &str = include_str!("../mvdsv/COMMIT");

unsafe extern "C" {
    fn qwhost_start(argc: c_int, argv: *mut *mut c_char);
    fn qwhost_command(line: *const c_char);
    fn qwhost_frame();
}

/// What the command line has that no C text can hold.
#[derive(Debug)]
pub struct BadArgument(pub String);

impl std::fmt::Display for BadArgument {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "an argument of the server has a zero in it: {:?}",
            self.0
        )
    }
}

impl std::error::Error for BadArgument {}

/// Runs the server until the process ends. Each line of the standard input is a command of its console, and the end of the input
/// is `quit`: whoever started it is gone, in whatever way.
///
/// It takes the whole process: MVDSV keeps its state in globals and ends with `exit`. Call it from `main`, once.
pub fn run(args: Vec<String>) -> Result<std::convert::Infallible, BadArgument> {
    let mut argv = Vec::new();
    for arg in ["qwnext".to_owned()].into_iter().chain(args) {
        let text = CString::new(arg.clone()).map_err(|_| BadArgument(arg))?;
        argv.push(text.into_raw()); // the server keeps them for as long as it runs
    }
    let count = argv.len() as c_int;
    argv.push(std::ptr::null_mut());
    let argv = Box::leak(argv.into_boxed_slice());
    let (send, lines) = channel();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n').map_while(Result::ok) {
            if send.send(line).is_err() {
                return;
            }
        }
    });
    // SAFETY: `argv` has `count` texts that end in zero and a null after them, and none is ever freed. The functions of the
    // server are called from this thread only, `qwhost_start` first and once.
    unsafe { qwhost_start(count, argv.as_mut_ptr()) };
    let mut ends = false;
    loop {
        while !ends {
            let line = match lines.try_recv() {
                Ok(line) => line,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    ends = true;
                    b"quit".to_vec()
                }
            };
            if let Ok(line) = CString::new(line) {
                // SAFETY: a text that ends in zero, which the server copies; it was started, and this is its thread.
                unsafe { qwhost_command(line.as_ptr()) };
            }
        }
        // SAFETY: the server was started, and this is its thread.
        unsafe { qwhost_frame() };
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_server_as_the_cpp_client() {
        let cmake = include_str!("../../../../CMakeLists.txt");
        assert!(cmake.contains(&format!("mvdsv.git GIT_TAG {} ", super::COMMIT.trim())));
    }
}
