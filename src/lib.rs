#![forbid(unsafe_code)]

mod output;
mod render;

use std::fmt;
use std::io;
use std::num::NonZero;
use std::panic;
use std::sync::Arc;
use std::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender};
use std::thread::{self, JoinHandle};

use log_syntax::{Level, Record, Site, Value};
use time_ns::{Clock, Time, WallClock};

pub use output::{Output, Text};
pub use render::render;

enum Message {
    Record(Record),
    Flush { time: Time, done: SyncSender<()> },
}

pub struct Log<C: Clock = WallClock> {
    level: AtomicU8,
    clock: C,
    sender: Option<SyncSender<Message>>,
    dropped: Arc<AtomicU64>,
    writer: Option<JoinHandle<()>>,
}

impl<C: Clock> Log<C> {
    pub fn new(
        clock: C,
        level: Level,
        capacity: NonZero<usize>,
        outputs: Vec<Box<dyn Output>>,
        on_error: impl FnMut(&io::Error) + Send + 'static,
    ) -> io::Result<Log<C>> {
        let (sender, receiver) = mpsc::sync_channel(capacity.get());
        let dropped = Arc::new(AtomicU64::new(0));
        let writer = Writer {
            receiver,
            outputs,
            on_error: Box::new(on_error),
            dropped: Arc::clone(&dropped),
        };
        let writer = thread::Builder::new()
            .name("thread_log".into())
            .spawn(move || writer.run())?;
        Ok(Log {
            level: AtomicU8::new(level as u8),
            clock,
            sender: Some(sender),
            dropped,
            writer: Some(writer),
        })
    }

    pub fn set_level(&self, level: Level) {
        self.level.store(level as u8, Ordering::Relaxed);
    }

    pub fn flush(&self) {
        let (done, wait) = mpsc::sync_channel(1);
        let time = self.clock.now();
        if self.sender().send(Message::Flush { time, done }).is_ok() {
            let _ = wait.recv();
        }
    }

    fn sender(&self) -> &SyncSender<Message> {
        self.sender.as_ref().expect("the sender lives until drop")
    }
}

impl<C: Clock> log_syntax::Log for Log<C> {
    fn would_log(&self, level: Level) -> bool {
        level as u8 >= self.level.load(Ordering::Relaxed)
    }

    fn now(&self) -> Time {
        self.clock.now()
    }

    fn write(&self, record: Record) {
        if self.sender().try_send(Message::Record(record)).is_err() {
            self.dropped.fetch_add(1, Ordering::Relaxed);
        }
    }
}

impl<C: Clock> Drop for Log<C> {
    fn drop(&mut self) {
        self.flush();
        drop(self.sender.take());
        if let Some(writer) = self.writer.take()
            && let Err(panic) = writer.join()
            && !thread::panicking()
        {
            panic::resume_unwind(panic);
        }
    }
}

impl<C: Clock> fmt::Debug for Log<C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Log")
            .field("level", &self.level.load(Ordering::Relaxed))
            .field("dropped", &self.dropped.load(Ordering::Relaxed))
            .finish_non_exhaustive()
    }
}

static DROPPED: Site = Site {
    level: Level::Warn,
    message: "lines dropped",
    names: &["count"],
    file: file!(),
    line: line!(),
    module: module_path!(),
};

struct Writer {
    receiver: Receiver<Message>,
    outputs: Vec<Box<dyn Output>>,
    on_error: Box<dyn FnMut(&io::Error) + Send>,
    dropped: Arc<AtomicU64>,
}

impl Writer {
    fn run(mut self) {
        while let Ok(message) = self.receiver.recv() {
            self.handle(message);
            while let Ok(message) = self.receiver.try_recv() {
                self.handle(message);
            }
            self.flush();
        }
        self.flush();
    }

    fn handle(&mut self, message: Message) {
        match message {
            Message::Record(record) => {
                self.report_dropped(record.time());
                self.write(&record);
            }
            Message::Flush { time, done } => {
                self.report_dropped(time);
                self.flush();
                let _ = done.send(());
            }
        }
    }

    fn report_dropped(&mut self, time: Time) {
        let count = self.dropped.swap(0, Ordering::Relaxed);
        if count > 0 {
            let mut record = Record::new(&DROPPED, time);
            record.put(Value::U64(count));
            self.write(&record);
        }
    }

    fn write(&mut self, record: &Record) {
        for output in &mut self.outputs {
            if let Err(e) = output.write(record) {
                (self.on_error)(&e);
            }
        }
    }

    fn flush(&mut self) {
        for output in &mut self.outputs {
            if let Err(e) = output.flush() {
                (self.on_error)(&e);
            }
        }
    }
}
