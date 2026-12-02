//! OxidGene web background worker.

use std::sync::Arc;

use oxidgene_observability::init;
use oxidgene_server::config::ServerConfig;
use oxidgene_server::shutdown::shutdown_signal;
use oxidgene_service::profile::ProfileService;
use oxidgene_service::service::background_job::BackgroundJobWorker;
use oxidgene_service::startup::{DatabaseSettings, MailSetup, connect_and_migrate};
use tracing::{error, info};

#[tokio::main]
async fn main() {
    // First, so that every buffer after it is allocated under the setting:
    // see `oxidgene_service::memory`.
    oxidgene_service::memory::tune();

    let config = ServerConfig::load().unwrap_or_else(|_| {
        eprintln!("Failed to load configuration");
        std::process::exit(1);
    });
    let log_format = config.log_format().unwrap_or_else(|_| {
        eprintln!("Invalid OXIDGENE_LOG_FORMAT: expected text or json");
        std::process::exit(1);
    });
    let telemetry = init(
        "oxidgene-worker",
        env!("CARGO_PKG_VERSION"),
        &config.log_level,
        log_format,
    )
    .unwrap_or_else(|_| {
        eprintln!("Failed to initialize observability");
        std::process::exit(1);
    });

    let db = connect_and_migrate(
        &config.database_url,
        &config.database_settings(DatabaseSettings::worker()),
    )
    .await;
    // The reason names the missing setting, never its value.
    let media = config.media_store().unwrap_or_else(|reason| {
        error!(
            error = "media_storage_configuration",
            %reason,
            "Failed to configure media storage"
        );
        std::process::exit(1)
    });
    let profiles = Arc::new(ProfileService::new(db.clone()));
    let worker_id = format!("worker-{}", uuid::Uuid::now_v7());
    info!("Starting OxidGene background worker");
    // Its maintenance passes, the first at start, sweep what a crashed run
    // left in the working directory.
    // Its maintenance also deletes the access events past their retention.
    let auth = ServerConfig::load_auth().unwrap_or_else(|_| {
        error!(
            error = "auth_config_invalid",
            "Failed to load the authentication settings"
        );
        std::process::exit(1)
    });
    let retention = auth.access_log_retention().unwrap_or_else(|_| {
        error!(
            error = "auth_config_invalid",
            variable = "OXIDGENE_ACCESS_LOG_RETENTION",
            "Invalid access log retention"
        );
        std::process::exit(1)
    });
    // In `oidc`, with a relay, it sends OxidGene's mail
    // (docs/messaging.md §3.3); the `none` mode mails nothing.
    let mail = mail_setup(&auth);
    if let Some(mail) = &mail {
        mail.spawn_sender(db.clone());
    }
    // The bounds of the server that took the uploads: the same settings.
    let limits = config.intake_limits().unwrap_or_else(|variable| {
        tracing::error!(
            error = "intake_limits",
            variable,
            "Invalid size limit: expected a size such as 350M or 10G"
        );
        std::process::exit(1)
    });
    let worker = BackgroundJobWorker::new(db, profiles, media, worker_id)
        .with_work_dir(config.work_dir())
        .with_intake_limits(limits)
        .with_access_log_retention(retention)
        .with_mailing(mail.is_some());
    // On SIGTERM it claims no more job; the one it runs ends within the
    // grace period or goes back to the queue, uncounted.
    worker
        .run_until(shutdown_signal(), config.worker_shutdown_grace())
        .await;
    info!("Background worker shut down gracefully");
    telemetry.shutdown();
}

/// The relay this worker mails through, in `oidc` when one is configured.
/// An invalid setting ends the process with its category and variable,
/// never its value.
fn mail_setup(auth: &oxidgene_service::auth::AuthSettings) -> Option<MailSetup> {
    let settings = ServerConfig::load_mail().unwrap_or_else(|_| {
        error!(
            error = "mail_config_invalid",
            "Failed to load the mail settings"
        );
        std::process::exit(1)
    });
    MailSetup::resolve(auth, &settings)
}
