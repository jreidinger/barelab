use tracing_subscriber::layer::SubscriberExt;
use tracing_subscriber::util::SubscriberInitExt;

pub fn init_logging() {
    let journal_layer = tracing_journald::layer()
        .map(|layer| layer.with_syslog_identifier("barelab".to_string()))
        .ok();

    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));

    let registry = tracing_subscriber::registry().with(filter);

    if let Some(journal) = journal_layer {
        registry.with(journal).init();
    } else {
        registry.init();
    }

    tracing::info!("barelab logging initialized");
}
