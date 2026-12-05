use std::hint::black_box;
use std::io;
use std::num::NonZero;
use std::sync::mpsc;

use log_syntax::{Level, Record, debug, info};
use thread_log::{Log, Output, Text};
use time_ns::{Counter, FixedClock, Span, Time};

fn report(name: &str, span: Span, calls: u32) {
    let tenths = span.ns() * 10 / i64::from(calls);
    println!("{name:<34} {:>5}.{} ns/call", tenths / 10, tenths % 10);
}

fn timed(calls: u32, mut call: impl FnMut(u32)) -> Span {
    let start = Counter::now();
    for i in 0..calls {
        call(black_box(i));
    }
    start.elapsed()
}

fn log(capacity: usize, output: Box<dyn Output>) -> Log<FixedClock> {
    let capacity = NonZero::new(capacity).expect("capacity");
    Log::new(
        FixedClock::new(Time::EPOCH),
        Level::Info,
        capacity,
        vec![output],
        |e| panic!("{e}"),
    )
    .expect("spawn writer")
}

struct Stuck(mpsc::Receiver<()>);

impl Output for Stuck {
    fn write(&mut self, _: &Record) -> io::Result<()> {
        let _ = self.0.recv();
        Ok(())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn main() {
    const CALLS: u32 = 50_000;
    let sink = log(65_536, Box::new(Text::new(io::sink(), false)));
    report(
        "disabled",
        timed(1_000_000, |i| debug!(sink, "tick", i)),
        1_000_000,
    );
    let start = Counter::now();
    let enqueue = timed(CALLS, |i| {
        info!(sink, "tick", i, px = 101.25, venue = "IEX");
    });
    sink.flush();
    report("enabled, caller side", enqueue, CALLS);
    report("enabled, rendered and written", start.elapsed(), CALLS);

    let (release, gate) = mpsc::channel();
    let full = log(1, Box::new(Stuck(gate)));
    info!(full, "occupies the writer");
    info!(full, "fills the queue");
    report(
        "queue full, dropped",
        timed(1_000_000, |i| {
            info!(full, "tick", i, px = 101.25, venue = "IEX");
        }),
        1_000_000,
    );
    drop(release);
}
