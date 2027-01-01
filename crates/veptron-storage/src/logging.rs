//! Structured `tracing` setup with size-bounded log rotation and secret redaction.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tracing_subscriber::layer::SubscriberExt as _;
use tracing_subscriber::util::SubscriberInitExt as _;
use tracing_subscriber::{fmt, EnvFilter};

const MAX_LOG_BYTES: u64 = 5 * 1024 * 1024; // 5 MiB rolling cap

#[derive(Clone)]
struct RollingLogWriter {
    path: PathBuf,
    inner: Arc<Mutex<fs::File>>,
}

impl RollingLogWriter {
    fn open(path: &Path) -> io::Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent)?;
            }
        }
        let file = OpenOptions::new().create(true).append(true).open(path)?;
        Ok(Self { path: path.to_path_buf(), inner: Arc::new(Mutex::new(file)) })
    }

    fn rotate_if_needed(&self, file: &mut fs::File) {
        if let Ok(meta) = file.metadata() {
            if meta.len() >= MAX_LOG_BYTES {
                let prev = self.path.with_extension("log.prev");
                let _ = fs::rename(&self.path, &prev);
                if let Ok(fresh) = OpenOptions::new().create(true).append(true).open(&self.path) {
                    *file = fresh;
                }
            }
        }
    }
}

impl Write for RollingLogWriter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if let Ok(mut guard) = self.inner.lock() {
            self.rotate_if_needed(&mut guard);
            guard.write(buf)
        } else {
            Ok(buf.len())
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        if let Ok(mut guard) = self.inner.lock() {
            guard.flush()
        } else {
            Ok(())
        }
    }
}

impl<'a> fmt::MakeWriter<'a> for RollingLogWriter {
    type Writer = Self;
    fn make_writer(&'a self) -> Self::Writer {
        self.clone()
    }
}

/// Initialize global `tracing` subscriber (stderr + optional 5 MiB rolling log file).
pub fn init_logging(log_file: Option<&Path>) {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("info,wgpu=warn,naga=warn,ort=warn"));

    let stderr_layer = fmt::layer().with_target(true).with_ansi(true);

    if let Some(path) = log_file {
        if let Ok(writer) = RollingLogWriter::open(path) {
            let file_layer = fmt::layer().with_target(true).with_ansi(false).with_writer(writer);
            let _ = tracing_subscriber::registry()
                .with(filter)
                .with(stderr_layer)
                .with(file_layer)
                .try_init();
            return;
        }
    }

    let _ = tracing_subscriber::registry().with(filter).with(stderr_layer).try_init();
}

/// Redact query-string tokens/keys (`key=`, `token=`, `api_key=`) before logging URLs.
#[must_use]
pub fn redact_url_secrets(url: &str) -> String {
    let Some((base, query)) = url.split_once('?') else {
        return url.to_owned();
    };
    let mut out = String::with_capacity(url.len());
    out.push_str(base);
    out.push('?');
    for (idx, part) in query.split('&').enumerate() {
        if idx > 0 {
            out.push('&');
        }
        if let Some((k, v)) = part.split_once('=') {
            let kl = k.to_ascii_lowercase();
            if kl.contains("key")
                || kl.contains("token")
                || kl.contains("secret")
                || kl.contains("pass")
            {
                out.push_str(k);
                out.push_str("=[REDACTED]");
            } else {
                out.push_str(k);
                out.push('=');
                out.push_str(v);
            }
        } else {
            out.push_str(part);
        }
    }
    out
}
