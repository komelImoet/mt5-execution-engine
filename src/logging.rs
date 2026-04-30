use std::io;
use std::path::PathBuf;

use tracing::Level;
use tracing_subscriber::{EnvFilter, Layer, fmt, layer::SubscriberExt, util::SubscriberInitExt};

/// Initialise structured logging based on configuration.
pub fn init_logging(level: &str, json_format: bool, log_dir: &str) -> anyhow::Result<()> {
    let filter = EnvFilter::try_from_default_env()
        .or_else(|_| -> Result<EnvFilter, anyhow::Error> {
            let level: Level = level.parse().unwrap_or(Level::INFO);
            Ok(EnvFilter::new(format!(
                "mt5_execution_engine={level},tokio=warn,hyper=warn"
            )))
        })?;

    // Decide output: file + stdout or stdout only.
    let (file_layer, _guard): (Option<Box<dyn Layer<_> + Send + Sync>>, Option<_>) =
        if log_dir.is_empty() {
            (None, None)
        } else {
            let dir = PathBuf::from(log_dir);
            std::fs::create_dir_all(&dir).ok();

            let file_appender = tracing_appender::rolling::daily(&dir, "mt5-engine.log");
            let (non_blocking, g) = tracing_appender::non_blocking(file_appender);

            let layer = fmt::layer()
                .with_writer(non_blocking)
                .with_ansi(false)
                .with_target(true)
                .boxed();

            (Some(layer), Some(g))
        };

    // Stdout layer
    let stdout_layer: Box<dyn Layer<_> + Send + Sync> = fmt::layer()
        .with_writer(io::stdout)
        .with_target(true)
        .boxed();

    let subscriber = tracing_subscriber::registry()
        .with(filter)
        .with(stdout_layer);

    if let Some(fl) = file_layer {
        let subscriber = subscriber.with(fl);
        subscriber.init();
    } else {
        subscriber.init();
    }

    // Store the guard so the file appender doesn't drop.
    if let Some(g) = _guard {
        Box::leak(Box::new(g));
    }

    Ok(())
}
