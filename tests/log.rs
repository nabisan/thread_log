use std::io;
use std::num::NonZero;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::thread;

use log_syntax::{Level, Record, debug, error, info, warn};
use thread_log::{Log, Output, Text};
use time_ns::{FixedClock, Span, Time};

#[derive(Clone, Default)]
struct Shared(Arc<Mutex<Vec<u8>>>);

impl Shared {
    fn text(&self) -> String {
        String::from_utf8(self.0.lock().unwrap().clone()).unwrap()
    }
}

impl io::Write for Shared {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn capacity(n: usize) -> NonZero<usize> {
    NonZero::new(n).unwrap()
}

fn text_log(clock: &Arc<FixedClock>, out: &Shared, n: usize) -> Log<Arc<FixedClock>> {
    let text = Text::new(out.clone(), false);
    Log::new(
        Arc::clone(clock),
        Level::Info,
        capacity(n),
        vec![Box::new(text)],
        |e| panic!("{e}"),
    )
    .unwrap()
}

#[test]
fn lines_come_out_in_order_with_the_clock_time() {
    let clock = Arc::new(FixedClock::new(Time::EPOCH));
    let out = Shared::default();
    let log = text_log(&clock, &out, 16);
    info!(log, "start", venue = "IEX");
    clock.advance(Span::seconds(1));
    debug!(log, "hidden");
    log.set_level(Level::Debug);
    debug!(log, "shown", n = 2_u8);
    warn!(log, "slow", late = Span::milliseconds(5));
    log.flush();
    assert_eq!(
        out.text(),
        "1970-01-01T00:00:00.000000000Z [INFO] log: start venue=IEX\n\
         1970-01-01T00:00:01.000000000Z [DEBUG] log: shown n=2\n\
         1970-01-01T00:00:01.000000000Z [WARN] log: slow late=5000000ns\n"
    );
}

#[test]
fn dropping_the_log_writes_everything() {
    let clock = Arc::new(FixedClock::new(Time::EPOCH));
    let out = Shared::default();
    let log = text_log(&clock, &out, 1024);
    for i in 0..500 {
        info!(log, "n", i);
    }
    drop(log);
    assert_eq!(out.text().lines().count(), 500);
}

struct Gate {
    text: Text<Shared>,
    entered: Option<mpsc::Sender<()>>,
    release: mpsc::Receiver<()>,
}

impl Output for Gate {
    fn write(&mut self, record: &Record) -> io::Result<()> {
        if let Some(entered) = self.entered.take() {
            entered.send(()).unwrap();
            self.release.recv().unwrap();
        }
        self.text.write(record)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.text.flush()
    }
}

#[test]
fn a_full_queue_drops_counts_and_reports() {
    let out = Shared::default();
    let (entered, wait_entered) = mpsc::channel();
    let (release, gate) = mpsc::channel();
    let output = Gate {
        text: Text::new(out.clone(), false),
        entered: Some(entered),
        release: gate,
    };
    let clock = Arc::new(FixedClock::new(Time::EPOCH));
    let log = Log::new(
        Arc::clone(&clock),
        Level::Info,
        capacity(1),
        vec![Box::new(output)],
        |e| panic!("{e}"),
    )
    .unwrap();
    info!(log, "first");
    wait_entered.recv().unwrap();
    info!(log, "queued");
    for i in 0..5 {
        info!(log, "lost", i);
    }
    clock.advance(Span::seconds(2));
    info!(log, "lost too");
    release.send(()).unwrap();
    log.flush();
    assert_eq!(
        out.text(),
        "1970-01-01T00:00:00.000000000Z [INFO] log: first\n\
         1970-01-01T00:00:00.000000000Z [WARN] thread_log: lines dropped count=6\n\
         1970-01-01T00:00:00.000000000Z [INFO] log: queued\n"
    );
}

struct Failing {
    text: Text<Shared>,
}

impl Output for Failing {
    fn write(&mut self, record: &Record) -> io::Result<()> {
        if record.site().message == "bad" {
            return Err(io::Error::other("disk full"));
        }
        self.text.write(record)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.text.flush()
    }
}

#[test]
fn output_errors_go_to_on_error_and_logging_carries_on() {
    let out = Shared::default();
    let errors = Arc::new(AtomicUsize::new(0));
    let seen = Arc::clone(&errors);
    let output = Failing {
        text: Text::new(out.clone(), false),
    };
    let log = Log::new(
        FixedClock::new(Time::EPOCH),
        Level::Info,
        capacity(8),
        vec![Box::new(output)],
        move |e| {
            assert_eq!(e.to_string(), "disk full");
            seen.fetch_add(1, Ordering::Relaxed);
        },
    )
    .unwrap();
    info!(log, "good");
    error!(log, "bad");
    info!(log, "good again");
    log.flush();
    assert_eq!(errors.load(Ordering::Relaxed), 1);
    assert_eq!(out.text().lines().count(), 2);
}

#[test]
fn every_thread_keeps_its_order() {
    let out = Shared::default();
    let clock = Arc::new(FixedClock::new(Time::EPOCH));
    let log = Arc::new(text_log(&clock, &out, 8192));
    let workers: Vec<_> = (0..4_u8)
        .map(|t| {
            let log = Arc::clone(&log);
            thread::spawn(move || {
                for i in 0..1000_u32 {
                    info!(log, "w", t, i);
                }
            })
        })
        .collect();
    for w in workers {
        w.join().unwrap();
    }
    log.flush();
    let mut next = [0_u32; 4];
    for line in out.text().lines() {
        let fields: Vec<&str> = line.rsplitn(3, ' ').collect();
        let i: u32 = fields[0].strip_prefix("i=").unwrap().parse().unwrap();
        let t: usize = fields[1].strip_prefix("t=").unwrap().parse().unwrap();
        assert_eq!(i, next[t]);
        next[t] += 1;
    }
    assert_eq!(next, [1000; 4]);
}

struct Broken;

impl Output for Broken {
    fn write(&mut self, _: &Record) -> io::Result<()> {
        panic!("output broke");
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
#[should_panic(expected = "output broke")]
fn a_dead_writer_never_panics_the_caller_but_surfaces_at_drop() {
    let log = Log::new(
        FixedClock::new(Time::EPOCH),
        Level::Info,
        capacity(4),
        vec![Box::new(Broken)],
        |_| {},
    )
    .unwrap();
    info!(log, "kills the writer");
    for i in 0..100 {
        info!(log, "after", i);
    }
    log.flush();
    drop(log);
}
