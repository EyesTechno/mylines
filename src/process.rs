//! Other programs that read a text and write another one.

use std::io::{self, Write};
use std::process::{Command, Output, Stdio};
use std::thread;

pub fn output_with_input(command: &mut Command, input: &[u8]) -> io::Result<Output> {
    let mut child = command.stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()?;
    let mut pipe = child.stdin.take().expect("the input is a pipe");
    thread::scope(|scope| {
        // From another thread, because the program may write before it has read everything. It may
        // also end without reading: then its own message says why.
        scope.spawn(move || pipe.write_all(input));
        child.wait_with_output()
    })
}
