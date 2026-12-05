use std::io::{self, Write};

use log_syntax::{Level, Record, Value};

pub fn render(record: &Record, color: bool, out: &mut impl Write) -> io::Result<()> {
    let site = record.site();
    let level = site.level.as_str();
    if color {
        let paint = match site.level {
            Level::Debug => "\x1b[36m",
            Level::Info => "\x1b[32m",
            Level::Warn => "\x1b[33m",
            Level::Error => "\x1b[1;31m",
        };
        write!(
            out,
            "\x1b[1;97m{}\x1b[0m {paint}[{level}]\x1b[0m {}:",
            record.time(),
            site.module
        )?;
    } else {
        write!(out, "{} [{level}] {}:", record.time(), site.module)?;
    }
    if !site.message.is_empty() {
        out.write_all(b" ")?;
        escape(out, site.message, false)?;
    }
    for (name, value) in site.names.iter().zip(record.values()) {
        if let Value::None = value {
            continue;
        }
        write!(out, " {}=", name.strip_prefix("r#").unwrap_or(name))?;
        match value {
            Value::I64(v) => write!(out, "{v}")?,
            Value::U64(v) => write!(out, "{v}")?,
            Value::F32(v) => write!(out, "{v}")?,
            Value::F64(v) => write!(out, "{v}")?,
            Value::Bool(v) => write!(out, "{v}")?,
            Value::Char(v) => text(out, v.encode_utf8(&mut [0; 4]))?,
            Value::Str(v) => text(out, v)?,
            Value::Time(v) => write!(out, "{v}")?,
            Value::Span(v) => write!(out, "{}ns", v.ns())?,
            Value::Display(v) => text(out, &v.to_string())?,
            Value::None => {}
        }
    }
    if record.is_truncated() {
        out.write_all(b" [truncated]")?;
    }
    out.write_all(b"\n")
}

fn text(out: &mut impl Write, s: &str) -> io::Result<()> {
    let bare = !s.is_empty()
        && !s
            .chars()
            .any(|c| matches!(c, ' ' | '"' | '=' | '\\') || c.is_control());
    if bare {
        return out.write_all(s.as_bytes());
    }
    out.write_all(b"\"")?;
    escape(out, s, true)?;
    out.write_all(b"\"")
}

fn escape(out: &mut impl Write, s: &str, quoted: bool) -> io::Result<()> {
    let mut plain = 0;
    for (i, c) in s.char_indices() {
        let quote = quoted && matches!(c, '"' | '\\');
        if !quote && !c.is_control() {
            continue;
        }
        out.write_all(&s.as_bytes()[plain..i])?;
        plain = i + c.len_utf8();
        match c {
            '\n' => out.write_all(b"\\n")?,
            '\r' => out.write_all(b"\\r")?,
            '\t' => out.write_all(b"\\t")?,
            '"' | '\\' => write!(out, "\\{c}")?,
            c => write!(out, "\\u{{{:x}}}", u32::from(c))?,
        }
    }
    out.write_all(&s.as_bytes()[plain..])
}
