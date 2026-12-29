//! OxidGene desktop application.
//!
//! Embeds an Axum server on `127.0.0.1` (random port) backed by SQLite,
//! then opens a Dioxus desktop WebView with the shared `oxidgene-ui`
//! frontend. The server answers only requests carrying a token generated at
//! launch and known to this process alone.
//!
//! Every file it writes goes to one of four directories, by kind, resolved
//! once by `oxidgene_service::app_dirs::AppDirs` (the XDG Base Directory
//! convention on Linux, the platform's equivalents elsewhere):
//!
//! - **data** (`~/.local/share/oxidgene`): `oxidgene.db` and `media/`, the
//!   user's genealogy. There is no separate projection cache: the
//!   denormalized person projections live in the same SQLite file
//!   (`person_denorm`), written as part of each mutation.
//! - **config** (`~/.config/oxidgene`): `themes/`, the custom themes the
//!   user writes by hand.
//! - **state** (`~/.local/state/oxidgene`): `webview/`, the window's web
//!   profile — cookies, local storage holding the UI preferences such as the
//!   language, media keys. Not a cache: clearing it resets the preferences.
//! - **cache** (`~/.cache/oxidgene`): the working directory of jobs and
//!   staged inputs (`jobs/`, `staging/`, see `oxidgene_service::workdir`), and
//!   WebKitGTK's HTTP cache.
//!
//! The WebView data directory (`Config::with_data_directory`, set to the
//! state directory's `webview/`) is honored very differently per platform —
//! wry only forwards it to the OS webview engine on some of them:
//!
//! - **Windows (WebView2):** fully honored. Cookies, cache, IndexedDB, and
//!   WebView2's HSTS-equivalent network security state all live under
//!   `webview/`.
//! - **Linux/BSD (WebKitGTK):** wry hands it to the `WebsiteDataManager` as
//!   its `base-data-directory` and sets no `base-cache-directory`. Everything
//!   derived from the former — local storage, IndexedDB, media keys, the
//!   general `storage/`, and the cookie file wry places there — lands under
//!   `webview/`. The disk cache and `CacheStorage` follow the unset cache
//!   base to WebKit's default, `$XDG_CACHE_HOME/<prgname>`; the HSTS store
//!   (`hsts-storage.sqlite`) also ignores the data base and falls back to
//!   `$XDG_DATA_HOME/<prgname>/`, the only file of the web profile that does
//!   not follow `webview/`. `prgname` is set by GTK from the binary name
//!   (`oxidgene-desktop`); we override it to `oxidgene` at startup so those
//!   fallbacks land in the application's own directories. Neither dioxus
//!   nor wry lets the application set the HSTS directory itself, and it is a
//!   disposable cache of servers' HTTPS policies.
//! - **macOS/iOS (WKWebView):** *not* honored at all — wry's `WebContext`
//!   is a no-op stub on this backend (see `wry::web_context`), so cookies,
//!   DOM storage, and HSTS are all managed by WebKit's own
//!   `WKWebsiteDataStore::defaultDataStore()`, entirely outside
//!   `webview/`. WebKit namespaces that store by the bundle's
//!   `CFBundleIdentifier`, `io.github.trois-six.oxidgene` in the released
//!   `OxidGene.app` (`scripts/macos-app.sh`); a bare binary run from
//!   `target/` has none, so its store is not the application's. wry's
//!   `with_data_store_identifier` (macOS >= 14) is the closest available
//!   knob, though it's an opaque store ID rather than a directory.

#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod archives;
mod geneanet;
mod geneanet_sync;
mod languages;
mod mcp;
mod media_assets;
mod pdfjs_assets;
mod printing;
mod themes;

use std::net::SocketAddr;
use std::sync::{Arc, Mutex};

use dioxus::desktop::tao::event::Event;
use dioxus::desktop::{Config, WindowBuilder, icon_from_memory};
use oxidgene_api::access::{AllowedHosts, LocalToken, allowed_hosts, require_local_token};
use oxidgene_api::startup::with_health_check;
use oxidgene_api::{AppState, build_router, request_context};
#[cfg(feature = "telemetry")]
use oxidgene_observability::{
    LogFormat, TelemetryGuard, init, init_to_stderr, make_http_span, on_http_response,
};
use oxidgene_service::app_dirs::AppDirs;
use oxidgene_service::backup::{DatabaseHealth, SnapshotPolicy};
use oxidgene_service::startup::{ReferenceWarmup, open_local_database, spawn_background_worker};
use oxidgene_service::tree_cache::{CacheSettings, DEFAULT_IDLE};
use oxidgene_service::workdir::WorkDir;
use oxidgene_ui::api::ApiClient;
use oxidgene_ui::assistant::AssistantLauncher;
use oxidgene_ui::database_check::{DatabaseCheck, DatabaseCheckBridge};
use oxidgene_ui::theme::CustomThemeLoader;
use tokio::net::TcpListener;
#[cfg(feature = "telemetry")]
use tower_http::trace::TraceLayer;
use tracing::{error, info, warn};

const ICON_PNG: &[u8] = include_bytes!("../../../assets/desktop/icon.png");

#[cfg(any(
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
))]
type WindowGeometry = (i32, i32, u32, u32, i32);

#[cfg(any(
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
))]
fn window_geometry_changed(
    last_geometry: &std::cell::Cell<Option<WindowGeometry>>,
    geometry: WindowGeometry,
) -> bool {
    last_geometry.replace(Some(geometry)) != Some(geometry)
}

#[cfg(any(
    target_os = "linux",
    target_os = "dragonfly",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd"
))]
fn suppress_duplicate_configure_events(
    window: std::sync::Arc<dioxus::desktop::tao::window::Window>,
) {
    use std::cell::Cell;

    use dioxus::desktop::tao::platform::unix::WindowExtUnix;
    use gtk::prelude::*;

    let last_geometry = Cell::new(None);
    window.gtk_window().connect_event(move |window, event| {
        if let Some(event) = event.downcast_ref::<gtk::gdk::EventConfigure>() {
            let (x, y) = event.position();
            let (width, height) = event.size();
            let geometry = (x, y, width, height, window.scale_factor());

            if !window_geometry_changed(&last_geometry, geometry) {
                return glib::Propagation::Stop;
            }
        }

        glib::Propagation::Proceed
    });
}

/// The whole command line: a subcommand and a few flags, read by hand.
///
/// A derive-based parser links its entire help-rendering and error-reporting
/// machinery into a binary that opens a window; for a single boolean it was
/// the largest dependency in the app that no feature needed. `--help` is
/// answered here rather than dropped, because a binary on a `$PATH` that
/// ignores it is rude.
struct Cli {
    /// `mcp` as the first argument: serve MCP over stdio instead of opening
    /// the window.
    mcp: bool,
    /// `--allow-writes` after `mcp`: offer the assistant the write tools as
    /// well. Off unless asked for (`docs/mcp.md` §7.1).
    allow_writes: bool,
    /// Enable developer-oriented logs for OxidGene crates.
    #[cfg(feature = "telemetry")]
    debug: bool,
    /// Tracing filter, overriding `OXIDGENE_LOG_LEVEL`.
    #[cfg(feature = "telemetry")]
    log_level: Option<String>,
    /// Console log format, overriding `OXIDGENE_LOG_FORMAT`.
    #[cfg(feature = "telemetry")]
    log_format: Option<LogFormat>,
}

/// The value after a flag that takes one, or the end of the process.
#[cfg(feature = "telemetry")]
fn flag_value(args: &mut impl Iterator<Item = std::ffi::OsString>, flag: &str) -> String {
    args.next()
        .and_then(|value| value.into_string().ok())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| {
            eprintln!("oxidgene-desktop: {flag} requires a value");
            std::process::exit(2);
        })
}

impl Cli {
    fn parse() -> Self {
        #[cfg(feature = "telemetry")]
        let mut debug = false;
        #[cfg(feature = "telemetry")]
        let mut log_level = None;
        #[cfg(feature = "telemetry")]
        let mut log_format = None;
        let mut allow_writes = false;
        let mut args = std::env::args_os().skip(1).peekable();
        let mcp = args.next_if(|arg| arg == "mcp").is_some();
        // A loop rather than a `for`: `--log-level` consumes the argument
        // after it.
        #[cfg_attr(
            not(feature = "telemetry"),
            expect(
                clippy::while_let_on_iterator,
                reason = "no flag consumes a value without telemetry"
            )
        )]
        while let Some(arg) = args.next() {
            match arg.to_str() {
                Some("--allow-writes") if mcp => allow_writes = true,
                #[cfg(feature = "telemetry")]
                Some("--debug") => debug = true,
                #[cfg(feature = "telemetry")]
                Some("--log-level") => log_level = Some(flag_value(&mut args, "--log-level")),
                #[cfg(feature = "telemetry")]
                Some("--log-format") => {
                    log_format = Some(
                        flag_value(&mut args, "--log-format")
                            .parse()
                            .unwrap_or_else(|_| {
                                eprintln!("oxidgene-desktop: --log-format must be text or json");
                                std::process::exit(2);
                            }),
                    );
                }
                Some("-h" | "--help") => {
                    #[cfg(feature = "telemetry")]
                    println!(
                        "oxidgene-desktop — OxidGene desktop genealogy app\n\
                         \n\
                         Usage: oxidgene-desktop [mcp [--allow-writes]] [--debug] [--log-level FILTER] [--log-format FORMAT]\n\
                         \n\
                         Commands:\n    \
                             mcp          Serve the trees to an MCP client over stdio, read-only\n\
                         \n\
                         Options:\n    \
                             --allow-writes  With mcp: let the client change the trees too\n    \
                             --debug      Enable debug logs for OxidGene crates\n    \
                             --log-level FILTER  Override OXIDGENE_LOG_LEVEL\n    \
                             --log-format FORMAT  text or json; overrides OXIDGENE_LOG_FORMAT\n    \
                             -h, --help   Show this message\n    \
                             -V, --version  Show the version\n"
                    );
                    #[cfg(not(feature = "telemetry"))]
                    println!(
                        "oxidgene-desktop — OxidGene desktop genealogy app\n\
                         \n\
                         Usage: oxidgene-desktop [mcp [--allow-writes]]\n\
                         \n\
                         Commands:\n    \
                             mcp          Serve the trees to an MCP client over stdio, read-only\n\
                         \n\
                         Options:\n    \
                             --allow-writes  With mcp: let the client change the trees too\n    \
                             -h, --help   Show this message\n    \
                             -V, --version  Show the version\n"
                    );
                    std::process::exit(0);
                }
                Some("-V" | "--version") => {
                    println!("oxidgene-desktop {}", env!("CARGO_PKG_VERSION"));
                    std::process::exit(0);
                }
                _ => {
                    eprintln!(
                        "oxidgene-desktop: unrecognised argument '{}'",
                        arg.to_string_lossy()
                    );
                    eprintln!("Try 'oxidgene-desktop --help'.");
                    std::process::exit(2);
                }
            }
        }
        Self {
            mcp,
            allow_writes,
            #[cfg(feature = "telemetry")]
            debug,
            #[cfg(feature = "telemetry")]
            log_level,
            #[cfg(feature = "telemetry")]
            log_format,
        }
    }
}

fn main() {
    // First, so that every buffer after it is allocated under the setting:
    // see `oxidgene_service::memory`.
    oxidgene_service::memory::tune();

    // A panic that ends the application says so in a dialog of the
    // operating system (docs/cross-cutting.md §6.5).
    oxidgene_ui::crash::install_native_hook();

    // A release build is a GUI program with no console of its own: attach to
    // the console of the process that started it, if any, so what it prints
    // reaches that terminal.
    #[cfg(all(windows, not(debug_assertions)))]
    // SAFETY: `AttachConsole` takes a process id by value and touches no
    // memory Rust owns; a failure (no parent console) is only reported
    // through its return value, which is deliberately ignored.
    unsafe {
        use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole};
        AttachConsole(ATTACH_PARENT_PROCESS);
    }

    // WebKitGTK's WebsiteDataManager derives some default paths (e.g. HSTS
    // storage) from GLib's prgname rather than our configured data
    // directory. GTK would otherwise set it to the binary name
    // (`oxidgene-desktop`); pin it to `oxidgene` before any GTK/WebKit
    // initialization so those fallbacks stay under the same directory.
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    glib::set_prgname(Some("oxidgene"));

    let cli = Cli::parse();

    // ── Initialize observability ─────────────────────────────────────
    #[cfg(feature = "telemetry")]
    let telemetry = Arc::new(Mutex::new(Some(init_telemetry(&cli))));

    // ── Resolve the application's directories ────────────────────────
    let app_dirs = app_dirs_or_exit();

    if cli.mcp {
        let access = if cli.allow_writes {
            oxidgene_api::mcp::Access::ReadWrite
        } else {
            oxidgene_api::mcp::Access::ReadOnly
        };
        let status = mcp::run(&app_dirs.database(), access);
        #[cfg(feature = "telemetry")]
        shutdown_telemetry(&telemetry);
        std::process::exit(status);
    }

    prepare_dirs_or_exit(&app_dirs);

    let db_path = app_dirs.database();
    let media_root = app_dirs.media();
    let snapshots = app_dirs.snapshots();
    let work_dir = WorkDir::new(app_dirs.work());
    let server_work_dir = work_dir.clone();
    let database_url = format!("sqlite://{}?mode=rwc", db_path.display());
    info!("Using local SQLite database");

    // ── Start embedded Axum server in a background tokio runtime ─────
    // Only this process may call the embedded server: see `oxidgene_api::access`.
    let token = LocalToken::generate();
    let server_token = token.clone();
    let (tx, rx) = std::sync::mpsc::channel::<(u16, DatabaseHealth)>();
    let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();

    // Wrap shutdown_tx so it can be captured by the Dioxus event handler closure.
    let shutdown_tx = Arc::new(Mutex::new(Some(shutdown_tx)));

    let server_thread = std::thread::spawn(move || {
        let rt = tokio::runtime::Runtime::new().expect("failed to create tokio runtime");
        rt.block_on(async move {
            let reference_warmup = ReferenceWarmup::start();
            let local =
                open_local_database(&database_url, &db_path, SnapshotPolicy::daily(snapshots))
                    .await;

            // Same platform data directory the web server defaults to, so a
            // desktop tree exported and re-imported on the server finds its
            // files in the expected place. The worker's maintenance passes,
            // the first at start, sweep what a crashed run left in the
            // working directory.
            // One person works on one tree at a time: what is kept in memory
            // for a tree goes as soon as another is opened.
            let health = local.health.clone();
            let state = AppState::new(local.connections, media_root)
                .with_database_health(local.health)
                .with_work_dir(server_work_dir)
                .with_cache(CacheSettings::one_tree(cache_idle()))
                // The disk is the user's: no quota, and an archive of any
                // size is read where it lies.
                .with_intake_limits(oxidgene_service::limits::IntakeLimits::local())
                .with_local_file_access();
            // This process is the only worker of its SQLite database. An
            // import still running when the window closes is interrupted at
            // once and starts again at the next launch, rather than keep
            // the application from closing.
            let worker =
                spawn_background_worker(&state, true, "desktop", std::time::Duration::ZERO).await;
            // Outside the token and host checks, so a refused request still
            // carries its route, and a panic anywhere below answers the
            // standard envelope. The client dials `127.0.0.1`, so loopback
            // names are the only hosts this server answers under.
            let api_router = request_context::wrap(allowed_hosts(
                require_local_token(build_router(state), server_token),
                AllowedHosts::loopback(),
            ));
            // The window does not wait for the reference tables: its first
            // pages read none, and a lookup made meanwhile waits for them.
            tokio::spawn(reference_warmup.finish());

            #[cfg(feature = "telemetry")]
            let api_router = api_router.layer(
                TraceLayer::new_for_http()
                    .make_span_with(make_http_span)
                    .on_response(on_http_response),
            );
            // `/healthz` stays outside the trace layer: a probe is not an
            // operation worth a span or a metric point.
            let app = with_health_check(api_router);

            // Bind to random port on loopback
            let addr = SocketAddr::from(([127, 0, 0, 1], 0));
            let listener = TcpListener::bind(addr).await.unwrap_or_else(|_| {
                error!(error = "listener_bind", "Failed to bind TCP listener");
                std::process::exit(1);
            });

            let local_addr = listener.local_addr().expect("failed to get local address");
            info!(%local_addr, "Embedded API server listening");

            // Send the port back to the main thread, with what the window
            // tells of the file's check.
            tx.send((local_addr.port(), health))
                .expect("failed to send port to main thread");

            // Serve with graceful shutdown.
            let shutdown = async {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {
                        info!("Ctrl+C received, shutting down…");
                    }
                    _ = shutdown_rx => {
                        info!("Window closed, shutting down server…");
                    }
                }
            };

            axum::serve(listener, app)
                .with_graceful_shutdown(shutdown)
                .await
                .unwrap_or_else(|_| {
                    error!(error = "server_runtime", "Server error");
                });
            worker.stop().await;
        });
    });

    let (api_client, health) = api_client_when_ready(&rx, &token);

    // ── Launch Dioxus desktop window ─────────────────────────────────
    // Dioxus `launch()` returns `-> !` (never returns), so we use a custom
    // event handler to intercept `Event::LoopDestroyed` and shut the embedded
    // server down cleanly before the process exits. Nothing needs flushing:
    // person projections live in SQLite, written as part of each mutation.
    let shutdown_tx_for_handler = Arc::clone(&shutdown_tx);
    let server_thread_for_handler = Arc::new(Mutex::new(Some(server_thread)));
    #[cfg(feature = "telemetry")]
    let telemetry_for_handler = Arc::clone(&telemetry);

    // The Geneanet import wizard's login step needs a second browser window on
    // geneanet.org, which only the event loop can create — so the bridge the
    // UI talks to and the handler that services it are installed together.
    let (geneanet_bridge, mut geneanet_handler) = geneanet::install(
        work_dir,
        app_dirs.geneanet_webview(),
        app_dirs.geneanet_backups(),
    );
    let (archive_viewer, mut archive_viewer_handler) =
        archives::install(app_dirs.archives_webview());
    let theme_loader =
        CustomThemeLoader::new(themes::DesktopThemeSource::install(&app_dirs.themes()));
    let language_loader = oxidgene_ui::i18n::CustomLanguageLoader::new(
        languages::DesktopLanguageSource::install(&app_dirs.languages()),
    );
    let cfg = window_config(&app_dirs.webview());
    let mut launch = dioxus::LaunchBuilder::new()
        .with_context(api_client)
        .with_context(geneanet_bridge)
        .with_context(archive_viewer)
        .with_context(printing::bridge())
        .with_context(DatabaseCheckBridge::new(Arc::new(HealthCheck(health))))
        .with_context(theme_loader)
        .with_context(language_loader);
    // App Settings shows MCP clients the command that runs this very binary
    // with `mcp`. Without a resolvable path the page falls back to its note
    // rather than printing a command that would not run.
    if let Some(executable) = std::env::current_exe()
        .ok()
        .and_then(|path| path.into_os_string().into_string().ok())
    {
        launch = launch.with_context(AssistantLauncher { executable });
    }
    launch
        .with_cfg(cfg.with_custom_event_handler(move |event, target| {
            geneanet_handler(event, target);
            archive_viewer_handler(event, target);

            if let Event::LoopDestroyed = event {
                info!("Window closing, shutting the embedded server down…");
                // Take the sender (only fires once).
                if let Some(sender) = shutdown_tx_for_handler.lock().unwrap().take() {
                    let _ = sender.send(());
                }
                if let Some(server_thread) = server_thread_for_handler.lock().unwrap().take() {
                    let _ = server_thread.join();
                }
                #[cfg(feature = "telemetry")]
                shutdown_telemetry(&telemetry_for_handler);
            }
        }))
        .launch(media_assets::DesktopApp);
}

/// The application's directories, or the end of the process when the
/// platform knows no home for them.
fn app_dirs_or_exit() -> AppDirs {
    AppDirs::resolve().unwrap_or_else(|| {
        error!(
            error = "data_directory",
            "Could not determine the user's directories"
        );
        std::process::exit(1);
    })
}

/// Create the application's directories for the user alone and close the
/// existing ones to every other account (`AppDirs::make_private`). The
/// process ends without the data directory, which the database opens in;
/// another one that cannot be prepared is reported, and whatever writes
/// there says so in its turn.
fn prepare_dirs_or_exit(app_dirs: &AppDirs) {
    for (directory, made) in app_dirs.make_private() {
        let Err(failure) = made else { continue };
        if directory == app_dirs.data {
            exit_without_data_dir(&failure);
        }
        warn!(
            error = "application_directory",
            error.kind = %failure.kind(),
            "Failed to prepare an application directory for its user alone"
        );
    }
}

/// End the process: the data directory could not be prepared. The kind of
/// the failure is logged, never the path, which names the user.
fn exit_without_data_dir(failure: &std::io::Error) -> ! {
    error!(
        error = "data_directory",
        error.kind = %failure.kind(),
        "Failed to prepare the data directory"
    );
    std::process::exit(1)
}

/// The window's view of the check of the database file run at start
/// (docs/architecture.md §8.4).
struct HealthCheck(DatabaseHealth);

impl DatabaseCheck for HealthCheck {
    fn dangling(&self) -> std::pin::Pin<Box<dyn Future<Output = usize> + Send>> {
        let health = self.0.clone();
        Box::pin(async move { health.checked().await })
    }
}

/// Wait for the embedded server to report its port, then build the client
/// the UI shares to call it; with it, the health of the file it serves.
fn api_client_when_ready(
    ready: &std::sync::mpsc::Receiver<(u16, DatabaseHealth)>,
    token: &LocalToken,
) -> (ApiClient, DatabaseHealth) {
    // Wait for the server to be ready
    let (port, health) = ready
        .recv()
        .expect("failed to receive port from server thread");
    let api_url = format!("http://127.0.0.1:{port}");
    info!(%api_url, "API server ready");

    // Create the API client that will be shared with the UI
    // Pictures are served from the window's own origin rather than encoded
    // into every payload — see `media_assets`.
    let client = ApiClient::new(&api_url)
        .with_auth_token(token.as_str())
        .with_image_host(media_assets::host());
    (client, health)
}

/// How long the tree cache keeps a tree no request uses: the seconds
/// `OXIDGENE_CACHE_IDLE_SECS` names, as on the server, or its default.
fn cache_idle() -> std::time::Duration {
    std::env::var("OXIDGENE_CACHE_IDLE_SECS")
        .ok()
        .and_then(|value| value.parse().ok())
        .map_or(DEFAULT_IDLE, std::time::Duration::from_secs)
}

/// Start logging and tracing with the filter the command line or the
/// environment asks for, exiting if that fails.
#[cfg(feature = "telemetry")]
fn init_telemetry(cli: &Cli) -> TelemetryGuard {
    let filter = cli
        .log_level
        .clone()
        .or_else(|| std::env::var("OXIDGENE_LOG_LEVEL").ok())
        .unwrap_or_else(|| {
            if cli.debug {
                "info,oxidgene_ui=debug,oxidgene_api=debug,oxidgene_service=debug,oxidgene_db=debug"
                    .to_string()
            } else {
                "info".to_string()
            }
        });
    let log_format = cli.log_format.unwrap_or_else(|| {
        std::env::var("OXIDGENE_LOG_FORMAT")
            .ok()
            .filter(|value| !value.is_empty())
            .map_or(Ok(LogFormat::Text), |value| value.parse())
            .unwrap_or_else(|_| {
                eprintln!("Invalid OXIDGENE_LOG_FORMAT: expected text or json");
                std::process::exit(1);
            })
    });
    // An MCP session owns standard output for its protocol, so its logs go to
    // standard error.
    let init = if cli.mcp { init_to_stderr } else { init };
    init(
        "oxidgene-desktop",
        env!("CARGO_PKG_VERSION"),
        &filter,
        log_format,
    )
    .unwrap_or_else(|_| {
        eprintln!("Failed to initialize observability");
        std::process::exit(1);
    })
}

/// Flush and stop telemetry, once: later calls find nothing left to stop.
#[cfg(feature = "telemetry")]
fn shutdown_telemetry(telemetry: &Mutex<Option<TelemetryGuard>>) {
    if let Some(telemetry) = telemetry.lock().unwrap().take() {
        telemetry.shutdown();
    }
}

/// The Content-Security-Policy of the main window's page.
///
/// It loads no plugin and resolves no URL against a `<base>` some markup
/// could slip in. Scripts and styles stay as the Dioxus runtime needs them:
/// it evaluates scripts and writes styles at run time. Images and media
/// come from the application's own origin — `dioxus:` on WebKit,
/// `http://dioxus.index.html` on WebView2 —, from `data:` and `blob:`
/// (inline pictures, the gallery's PDF previews) and from `https:` origins:
/// a medium held only as a URL is drawn from its own, which the interface
/// lets through host by host and never for a private or local address
/// (`docs/cross-cutting.md` §7.2). Plain `http:` is refused but for images
/// of the one archive portal the catalogue lists as answering over `http`
/// only; the `remote_pictures` guard keeps that list and the catalogue's
/// the same.
const WINDOW_POLICY: &str = "object-src 'none'; base-uri 'none'; \
     img-src 'self' dioxus: http://dioxus.index.html data: blob: https: \
     http://anom.archivesnationales.culture.gouv.fr; \
     media-src 'self' dioxus: http://dioxus.index.html data: blob: https:";

/// The main window's configuration: its title, size and icon, and the
/// webview's data directory, `webview_dir`.
fn window_config(webview_dir: &std::path::Path) -> Config {
    let mut cfg = Config::new()
        // The policy above, and no referrer for what the page requests:
        // a remote picture's host is not told which page drew it.
        .with_custom_head(format!(
            r#"<meta http-equiv="Content-Security-Policy" content="{WINDOW_POLICY}"><meta name="referrer" content="no-referrer">"#
        ))
        .with_data_directory(webview_dir)
        .with_menu(None::<dioxus::desktop::muda::Menu>)
        .with_window(
            WindowBuilder::new()
                .with_title("OxidGene")
                .with_inner_size(dioxus::desktop::LogicalSize::new(1280.0, 800.0)),
        );
    #[cfg(any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    ))]
    {
        // GTK emits the generic `event` signal before the specialized
        // `configure-event` consumed by Tao, so duplicates never reach
        // Dioxus's WebView::set_bounds path.
        cfg = cfg.with_on_window(|window, _| suppress_duplicate_configure_events(window));
    }
    if let Ok(icon) = icon_from_memory(ICON_PNG) {
        cfg = cfg.with_icon(icon);
    }
    cfg
}

#[cfg(all(
    test,
    any(
        target_os = "linux",
        target_os = "dragonfly",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd"
    )
))]
mod tests {
    use std::cell::Cell;

    use super::window_geometry_changed;

    #[test]
    fn configure_events_pass_only_when_geometry_changes() {
        let last_geometry = Cell::new(None);

        assert!(window_geometry_changed(
            &last_geometry,
            (0, 0, 1280, 800, 1)
        ));
        assert!(!window_geometry_changed(
            &last_geometry,
            (0, 0, 1280, 800, 1)
        ));
        assert!(window_geometry_changed(
            &last_geometry,
            (0, 0, 1200, 800, 1)
        ));
        assert!(window_geometry_changed(
            &last_geometry,
            (20, 30, 1200, 800, 1)
        ));
        assert!(window_geometry_changed(
            &last_geometry,
            (20, 30, 1200, 800, 2)
        ));
    }
}
