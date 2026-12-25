//! Where the application keeps its files on this machine, by kind, following
//! the XDG Base Directory convention.
//!
//! Every directory a process derives from the user's home goes through
//! [`AppDirs`]; no other module asks the platform where to write.
//!
//! | Kind | Linux default | Holds |
//! |---|---|---|
//! | data | `$XDG_DATA_HOME/oxidgene` (`~/.local/share/oxidgene`) | the database and the media: the user's genealogy |
//! | config | `$XDG_CONFIG_HOME/oxidgene` (`~/.config/oxidgene`) | personal theme and locale JSON documents |
//! | state | `$XDG_STATE_HOME/oxidgene` (`~/.local/state/oxidgene`) | the desktop window's web profile: cookies, local storage; the database's snapshots |
//! | cache | `$XDG_CACHE_HOME/oxidgene` (`~/.cache/oxidgene`) | disposable work: job scratch, staged inputs, the web cache |
//!
//! The `dirs` crate reads the `XDG_*` variables and falls back to their
//! defaults, and gives the platform's equivalents on macOS and Windows. Those
//! platforms have no state directory; state then goes to the local data
//! directory, which they keep apart from roaming data.
//!
//! The desktop makes the four its user's alone ([`AppDirs::make_private`]):
//! they hold a family's genealogy, the portals' cookies and the documents
//! being imported, on a machine other accounts may share.

use std::path::{Path, PathBuf};

/// The name of the application's directory in each base directory.
const APPLICATION: &str = "oxidgene";

/// The application's directories, one per kind of file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppDirs {
    /// The user's genealogy: irreplaceable.
    pub data: PathBuf,
    /// What the user configures or writes by hand.
    pub config: PathBuf,
    /// What the application remembers between runs and can rebuild only at
    /// the user's cost: a sign-in, a chosen language.
    pub state: PathBuf,
    /// What can be deleted at any time the application is not running.
    pub cache: PathBuf,
}

impl AppDirs {
    /// The directories of the current user, or `None` when the platform
    /// knows no home for them.
    #[must_use]
    pub fn resolve() -> Option<Self> {
        Some(Self::from_bases(
            dirs::data_dir()?,
            dirs::config_dir()?,
            state_base(dirs::state_dir(), dirs::data_local_dir())?,
            dirs::cache_dir()?,
        ))
    }

    /// The application's directories within these base directories.
    #[must_use]
    pub fn from_bases(data: PathBuf, config: PathBuf, state: PathBuf, cache: PathBuf) -> Self {
        Self {
            data: data.join(APPLICATION),
            config: config.join(APPLICATION),
            state: state.join(APPLICATION),
            cache: cache.join(APPLICATION),
        }
    }

    /// The SQLite database.
    #[must_use]
    pub fn database(&self) -> PathBuf {
        self.data.join("oxidgene.db")
    }

    /// The media store's root.
    #[must_use]
    pub fn media(&self) -> PathBuf {
        self.data.join("media")
    }

    /// The folder of custom themes.
    #[must_use]
    pub fn themes(&self) -> PathBuf {
        self.config.join("themes")
    }

    #[must_use]
    pub fn languages(&self) -> PathBuf {
        self.config.join("languages")
    }

    /// The desktop window's web profile.
    #[must_use]
    pub fn webview(&self) -> PathBuf {
        self.state.join("webview")
    }

    /// The archive window's web profile, apart from the application's: the
    /// portals' cookies, which spare the reader a reuse licence and an
    /// anti-bot challenge at every opening.
    #[must_use]
    pub fn archives_webview(&self) -> PathBuf {
        self.state.join("archives-webview")
    }

    /// What each replacement of a Geneanet tree kept: the tree before it,
    /// and the file sent.
    #[must_use]
    pub fn geneanet_backups(&self) -> PathBuf {
        self.data.join("geneanet-backups")
    }

    /// The Geneanet window's web profile, apart from the application's: its
    /// sign-in, kept until Geneanet ends it or the tree is unlinked.
    #[must_use]
    pub fn geneanet_webview(&self) -> PathBuf {
        self.state.join("geneanet-webview")
    }

    /// The snapshots of the database (see [`crate::backup`]): apart from
    /// the data directory, so that what removes or fills one leaves the
    /// other.
    #[must_use]
    pub fn snapshots(&self) -> PathBuf {
        self.state.join("snapshots")
    }

    /// The root of the disposable working files (see [`crate::workdir`]).
    #[must_use]
    pub fn work(&self) -> &Path {
        &self.cache
    }

    /// Create the four directories for their user alone, and close those
    /// that exist to everybody else: mode `0700` on Unix, whatever the
    /// process's umask or an earlier version left. Everything beneath them
    /// — the database, the media, the web profiles, the working files — is
    /// then out of the other accounts' reach, whatever its own mode.
    ///
    /// Windows needs nothing: a profile's application-data directories are
    /// the user's by the access list they inherit.
    ///
    /// Each directory answers for itself, in the order data, config, state,
    /// cache: the application cannot run without its data, and can without
    /// a configuration directory it may not write.
    pub fn make_private(&self) -> [(&Path, std::io::Result<()>); 4] {
        [&self.data, &self.config, &self.state, &self.cache]
            .map(|directory| (directory.as_path(), make_private(directory)))
    }
}

/// Create `directory`, with the parents it lacks, for its user alone, or
/// close it to everybody else when it exists.
#[cfg(unix)]
fn make_private(directory: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};

    /// Read, write and search for the owner; nothing for anybody else.
    const OWNER_ONLY: u32 = 0o700;
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(OWNER_ONLY)
        .create(directory)?;
    // The builder's mode is for what it creates: a directory that existed
    // keeps the one it had.
    std::fs::set_permissions(directory, std::fs::Permissions::from_mode(OWNER_ONLY))
}

/// Create `directory` with the parents it lacks: the platform's
/// application-data directories are already the user's alone.
#[cfg(not(unix))]
fn make_private(directory: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(directory)
}

/// The base directory of state: the platform's, or its local data directory
/// where it has none (macOS, Windows).
fn state_base(state: Option<PathBuf>, data_local: Option<PathBuf>) -> Option<PathBuf> {
    state.or(data_local)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_kind_gets_the_applications_directory_in_its_base() {
        let dirs = AppDirs::from_bases("/d".into(), "/c".into(), "/s".into(), "/k".into());
        assert_eq!(dirs.database(), Path::new("/d/oxidgene/oxidgene.db"));
        assert_eq!(dirs.media(), Path::new("/d/oxidgene/media"));
        assert_eq!(dirs.themes(), Path::new("/c/oxidgene/themes"));
        assert_eq!(dirs.languages(), Path::new("/c/oxidgene/languages"));
        assert_eq!(dirs.webview(), Path::new("/s/oxidgene/webview"));
        assert_eq!(
            dirs.archives_webview(),
            Path::new("/s/oxidgene/archives-webview")
        );
        assert_eq!(
            dirs.geneanet_webview(),
            Path::new("/s/oxidgene/geneanet-webview")
        );
        assert_eq!(dirs.snapshots(), Path::new("/s/oxidgene/snapshots"));
        assert_eq!(dirs.work(), Path::new("/k/oxidgene"));
    }

    /// A directory another account could read, as an earlier version or a
    /// permissive umask left it, is closed; a missing one is created closed.
    #[cfg(unix)]
    #[test]
    fn the_directories_are_their_users_alone() {
        use std::os::unix::fs::PermissionsExt as _;

        let root = tempfile::tempdir().expect("a directory for the bases");
        let base = |name: &str| root.path().join(name);
        let dirs = AppDirs::from_bases(base("data"), base("config"), base("state"), base("cache"));
        std::fs::create_dir_all(dirs.media()).expect("an existing data directory");
        for open in [&dirs.data, &dirs.media()] {
            std::fs::set_permissions(open, std::fs::Permissions::from_mode(0o755))
                .expect("opened to everybody");
        }

        for (directory, made) in dirs.make_private() {
            made.unwrap_or_else(|error| panic!("{}: {error}", directory.display()));
        }

        let mode = |path: &Path| {
            std::fs::metadata(path)
                .expect("the directory exists")
                .permissions()
                .mode()
                & 0o777
        };
        for directory in [&dirs.data, &dirs.config, &dirs.state, &dirs.cache] {
            assert_eq!(mode(directory), 0o700, "{}", directory.display());
        }
        // What lies beneath keeps its mode: the closed parent covers it.
        assert_eq!(mode(&dirs.media()), 0o755);
    }

    #[test]
    fn state_falls_back_to_local_data_where_the_platform_has_none() {
        let local = PathBuf::from("/local");
        assert_eq!(
            state_base(Some("/state".into()), Some(local.clone())),
            Some(PathBuf::from("/state"))
        );
        assert_eq!(state_base(None, Some(local.clone())), Some(local));
        assert_eq!(state_base(None, None), None);
    }

    /// The variables and their defaults, read from the environment as the
    /// applications read them. The environment is the process's: nextest,
    /// which runs the suites, gives each test a process of its own.
    #[cfg(target_os = "linux")]
    #[test]
    fn the_xdg_variables_choose_the_directories_and_home_gives_the_defaults() {
        const VARIABLES: [&str; 5] = [
            "HOME",
            "XDG_DATA_HOME",
            "XDG_CONFIG_HOME",
            "XDG_STATE_HOME",
            "XDG_CACHE_HOME",
        ];
        let saved: Vec<_> = VARIABLES.iter().map(std::env::var_os).collect();
        let root = tempfile::tempdir().expect("a directory for the bases");
        let base = |name: &str| root.path().join(name);
        let set = |name: &str, value: Option<&Path>| {
            // SAFETY: the test runs alone in its process (see above), on
            // one thread, and restores the variables.
            unsafe {
                match value {
                    Some(value) => std::env::set_var(name, value),
                    None => std::env::remove_var(name),
                }
            }
        };

        set("HOME", Some(&base("home")));
        for (variable, name) in [
            ("XDG_DATA_HOME", "data"),
            ("XDG_CONFIG_HOME", "config"),
            ("XDG_STATE_HOME", "state"),
            ("XDG_CACHE_HOME", "cache"),
        ] {
            set(variable, Some(&base(name)));
        }
        let chosen = AppDirs::resolve();

        for variable in &VARIABLES[1..] {
            set(variable, None);
        }
        let defaults = AppDirs::resolve();

        for (variable, value) in VARIABLES.iter().zip(&saved) {
            set(variable, value.as_deref().map(Path::new));
        }

        assert_eq!(
            chosen,
            Some(AppDirs::from_bases(
                base("data"),
                base("config"),
                base("state"),
                base("cache"),
            ))
        );
        let home = base("home");
        assert_eq!(
            defaults,
            Some(AppDirs::from_bases(
                home.join(".local/share"),
                home.join(".config"),
                home.join(".local/state"),
                home.join(".cache"),
            ))
        );
    }
}
