use log_syntax::{Level, Record, Site, Value};
use thread_log::render;
use time_ns::{Span, Time};

const T: Time = Time::from_unix_ns(1_764_928_616_359_123_456);

fn line(site: &'static Site, values: &[Value<'_>], color: bool) -> String {
    let mut record = Record::new(site, T);
    for &v in values {
        record.put(v);
    }
    let mut out = Vec::new();
    render(&record, color, &mut out).unwrap();
    String::from_utf8(out).unwrap()
}

static FILL: Site = Site {
    level: Level::Info,
    message: "fill",
    names: &["qty", "px", "venue", "late", "at", "side", "ok", "gone"],
    file: "",
    line: 0,
    module: "plexus::feed",
};

#[test]
fn plain_line() {
    let values = [
        Value::U64(5),
        Value::F64(101.25),
        Value::Str("IEX"),
        Value::Span(Span::microseconds(3)),
        Value::Time(Time::EPOCH),
        Value::Char('B'),
        Value::Bool(true),
        Value::None,
    ];
    assert_eq!(
        line(&FILL, &values, false),
        "2025-12-05T09:56:56.359123456Z [INFO] plexus::feed: fill qty=5 px=101.25 venue=IEX \
         late=3000ns at=1970-01-01T00:00:00.000000000Z side=B ok=true\n"
    );
}

static BARE: Site = Site {
    level: Level::Error,
    message: "",
    names: &[],
    file: "",
    line: 0,
    module: "m",
};

#[test]
fn coloured_line() {
    assert_eq!(
        line(&BARE, &[], true),
        "\x1b[1;97m2025-12-05T09:56:56.359123456Z\x1b[0m \x1b[1;31m[ERROR]\x1b[0m m:\n"
    );
}

static TEXT: Site = Site {
    level: Level::Warn,
    message: "two\nlines",
    names: &["a", "b", "c", "d", "e", "r#type", "f"],
    file: "",
    line: 0,
    module: "m",
};

#[test]
fn values_are_quoted_and_escaped() {
    let values = [
        Value::Str(""),
        Value::Str("disk full"),
        Value::Str("k=v"),
        Value::Str("say \"hi\" \\"),
        Value::Str("a\tb\r\n\x1b"),
        Value::Str("limit"),
        Value::Char(' '),
    ];
    assert_eq!(
        line(&TEXT, &values, false),
        "2025-12-05T09:56:56.359123456Z [WARN] m: two\\nlines a=\"\" b=\"disk full\" c=\"k=v\" \
         d=\"say \\\"hi\\\" \\\\\" e=\"a\\tb\\r\\n\\u{1b}\" type=limit f=\" \"\n"
    );
}

static FLOATS: Site = Site {
    level: Level::Debug,
    message: "f",
    names: &["a", "b", "c", "d", "e"],
    file: "",
    line: 0,
    module: "m",
};

#[test]
fn floats_print_as_rust_does() {
    let values = [
        Value::F32(0.1),
        Value::F64(f64::NAN),
        Value::F64(f64::INFINITY),
        Value::F64(-0.0),
        Value::I64(i64::MIN),
    ];
    assert_eq!(
        line(&FLOATS, &values, false),
        "2025-12-05T09:56:56.359123456Z [DEBUG] m: f a=0.1 b=NaN c=inf d=-0 e=-9223372036854775808\n"
    );
}

static LONG: Site = Site {
    level: Level::Info,
    message: "long",
    names: &["s", "n"],
    file: "",
    line: 0,
    module: "m",
};

#[test]
fn a_truncated_record_says_so() {
    let s = "x".repeat(600);
    let out = line(&LONG, &[Value::Str(&s), Value::U64(1)], false);
    assert!(out.ends_with("x [truncated]\n"), "{out}");
    assert!(!out.contains(" n="));
}
