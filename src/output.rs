use std::env;
use std::fs::{self, OpenOptions};
use std::io::{self, BufWriter, IsTerminal, Write};
use std::path::Path;

use log_syntax::Record;

use crate::render;

pub trait Output: Send {
    fn write(&mut self, record: &Record) -> io::Result<()>;
    fn flush(&mut self) -> io::Result<()>;
}

#[derive(Debug)]
pub struct Text<W: Write> {
    out: BufWriter<W>,
    color: bool,
}

impl<W: Write> Text<W> {
    pub fn new(out: W, color: bool) -> Text<W> {
        Text {
            out: BufWriter::new(out),
            color,
        }
    }
}

impl Text<io::Stdout> {
    pub fn stdout() -> Text<io::Stdout> {
        let out = io::stdout();
        let color = color(out.is_terminal());
        Text::new(out, color)
    }
}

impl Text<io::Stderr> {
    pub fn stderr() -> Text<io::Stderr> {
        let out = io::stderr();
        let color = color(out.is_terminal());
        Text::new(out, color)
    }
}

impl Text<fs::File> {
    pub fn append(path: impl AsRef<Path>) -> io::Result<Text<fs::File>> {
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Text::new(file, false))
    }
}

impl<W: Write + Send> Output for Text<W> {
    fn write(&mut self, record: &Record) -> io::Result<()> {
        render(record, self.color, &mut self.out)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

fn color(terminal: bool) -> bool {
    if env::var_os("FORCE_COLOR").is_some_and(|v| v != "0") {
        return true;
    }
    if env::var_os("NO_COLOR").is_some_and(|v| !v.is_empty()) {
        return false;
    }
    terminal
}
