//! What happens goes to the log of Cloudflare as JSON, where it can be searched by its fields.

use std::io::{self, Write};

use ::tracing::{Level, Metadata};
use tracing_subscriber::fmt::MakeWriter;
use worker::{console_error, console_log, console_warn};

struct Console;

/// One line of the log.
struct Line {
    level: Level,
    text: Vec<u8>,
}

impl Write for Line {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.text.extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        let text = String::from_utf8_lossy(&self.text);
        let text = text.trim_end();
        match self.level {
            Level::ERROR => console_error!("{text}"),
            Level::WARN => console_warn!("{text}"),
            _ => console_log!("{text}"),
        }
    }
}

impl MakeWriter<'_> for Console {
    type Writer = Line;

    fn make_writer(&self) -> Line {
        Line {
            level: Level::INFO,
            text: vec![],
        }
    }

    fn make_writer_for(&self, about: &Metadata<'_>) -> Line {
        Line {
            level: *about.level(),
            text: vec![],
        }
    }
}

pub fn start() {
    // Without the time, which Cloudflare writes and does not tell here.
    let log = tracing_subscriber::fmt()
        .json()
        .flatten_event(true)
        .without_time()
        .with_max_level(Level::INFO)
        .with_writer(Console)
        .finish();
    // It fails only when there is already one.
    let _ = ::tracing::subscriber::set_global_default(log);
}
