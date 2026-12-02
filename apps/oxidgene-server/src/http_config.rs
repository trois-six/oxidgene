//! The settings only the HTTP server reads, from the sources the shared
//! configuration (`oxidgene_config`) reads: environment variables prefixed
//! with `OXIDGENE_` and the optional `oxidgene.toml`.
//!
//! | Variable                         | Default                                    | Description                 |
//! |----------------------------------|--------------------------------------------|-----------------------------|
//! | `OXIDGENE_HOST`                  | `127.0.0.1`                                | Bind address                |
//! | `OXIDGENE_PORT`                  | `8080`                                     | Bind port                   |
//! | `OXIDGENE_CORS_ORIGIN`           | `http://127.0.0.1:8081`                    | Allowed CORS origin         |
//! | `OXIDGENE_ALLOWED_HOSTS`         | unset                                      | More `Host` names to answer |
//! | `OXIDGENE_TRUSTED_PROXIES`       | unset                                      | Reverse proxies believed on the client's address |
//! | `OXIDGENE_GRAPHIQL`              | `false`                                    | Serve GraphiQL at `GET /graphql`, in the `none` mode |
//! | `OXIDGENE_EXPOSE_WITHOUT_AUTH`   | `false`                                    | Let the `none` mode listen beyond loopback |
//!
//! The server answers only requests whose `Host` is a loopback name, the
//! host of `OXIDGENE_CORS_ORIGIN` (of `OXIDGENE_PUBLIC_URL` in the `oidc`
//! mode), or one of the comma-separated `OXIDGENE_ALLOWED_HOSTS` (see
//! `oxidgene_api::access::allowed_hosts`).
//!
//! The rate limits per address count a request under the address of its
//! connection, unless that is one of the comma-separated addresses or CIDR
//! ranges of `OXIDGENE_TRUSTED_PROXIES`: a reverse proxy, whose
//! `X-Forwarded-For` then names the client (see
//! `oxidgene_api::auth::client`). Behind a proxy that is not named, every
//! visitor counts as one.

use oxidgene_api::access::AllowedHosts;
use oxidgene_api::auth::client::{InvalidTrustedProxies, TrustedProxies};
use serde::Deserialize;

/// The HTTP server's own settings; the ones it shares with the worker are
/// `oxidgene_config::WebConfig`'s.
#[derive(Debug, Clone, Deserialize)]
pub struct HttpConfig {
    /// Bind address (default: loopback only).
    #[serde(default = "default_host")]
    pub host: String,

    /// Bind port (default: `8080`).
    #[serde(default = "default_port")]
    pub port: u16,

    /// Allowed CORS origin (default: `http://127.0.0.1:8081`).
    #[serde(default = "default_cors_origin")]
    pub cors_origin: String,

    /// Further host names the API answers under, comma-separated, beyond
    /// the loopback names and the host of [`Self::cors_origin`].
    #[serde(default)]
    pub allowed_hosts: String,

    /// The reverse proxies in front of the server, as comma-separated
    /// addresses and CIDR ranges: the only peers whose `X-Forwarded-For`
    /// names the client the rate limits count.
    #[serde(default)]
    pub trusted_proxies: String,

    /// Whether `GET /graphql` serves GraphiQL (default: off). The page loads
    /// its scripts from a public CDN, so it is a development convenience,
    /// and never served in the `oidc` mode.
    #[serde(default)]
    pub graphiql: bool,

    /// Acknowledges that the `none` mode listens on an address other than
    /// loopback, where whoever reaches the port owns every tree: without
    /// it the server refuses to start so (docs/authentication.md §2).
    #[serde(default)]
    pub expose_without_auth: bool,
}

fn default_host() -> String {
    "127.0.0.1".to_string()
}

fn default_port() -> u16 {
    8080
}

fn default_cors_origin() -> String {
    "http://127.0.0.1:8081".to_string()
}

impl HttpConfig {
    /// Load the settings from the optional `oxidgene.toml` file and the
    /// environment variables prefixed with `OXIDGENE_`.
    pub fn load() -> Result<Self, config::ConfigError> {
        oxidgene_config::load()
    }

    /// The host names the API answers under: loopback, the frontend's
    /// origin's host — the public URL in `oidc`, the CORS origin otherwise —
    /// and [`Self::allowed_hosts`].
    pub fn allowed_hosts(&self, public_origin: Option<&str>) -> AllowedHosts {
        AllowedHosts::new(
            std::iter::once(public_origin.unwrap_or(&self.cors_origin))
                .chain(self.allowed_hosts.split(',')),
        )
    }

    /// Whether the server, bound to [`Self::host`], would answer callers
    /// other than this machine's: the host is, or resolves to, an address
    /// that is not loopback. A host that does not resolve answers nobody;
    /// binding it reports that.
    pub async fn listens_beyond_loopback(&self) -> bool {
        tokio::net::lookup_host((self.host.as_str(), self.port))
            .await
            .is_ok_and(|mut addresses| addresses.any(|address| !address.ip().is_loopback()))
    }

    /// The reverse proxies `OXIDGENE_TRUSTED_PROXIES` names.
    ///
    /// # Errors
    ///
    /// When an entry is neither an address nor a CIDR range.
    pub fn trusted_proxies(&self) -> Result<TrustedProxies, InvalidTrustedProxies> {
        TrustedProxies::parse(&self.trusted_proxies)
    }
}

#[cfg(test)]
mod tests {
    use config::Config;

    use super::*;

    #[test]
    fn network_defaults_do_not_expose_the_unauthenticated_backend() {
        assert_eq!(default_host(), "127.0.0.1");
        assert_eq!(default_cors_origin(), "http://127.0.0.1:8081");
    }

    /// What the `none` mode may not do unasked: answer another machine.
    #[tokio::test]
    async fn only_a_loopback_host_keeps_the_server_to_this_machine() {
        let listening_on = |host: &str| {
            Config::builder()
                .set_override("host", host)
                .and_then(|builder| builder.build())
                .and_then(Config::try_deserialize::<HttpConfig>)
                .expect("a configuration")
        };
        for local in ["127.0.0.1", "::1", "localhost"] {
            assert!(
                !listening_on(local).listens_beyond_loopback().await,
                "{local}"
            );
        }
        for exposed in ["0.0.0.0", "::", "192.0.2.10"] {
            assert!(
                listening_on(exposed).listens_beyond_loopback().await,
                "{exposed}"
            );
        }
        assert!(!listening_on("127.0.0.1").expose_without_auth);
    }

    #[test]
    fn graphiql_is_off_unless_asked_for() {
        let config: HttpConfig = Config::builder()
            .build()
            .and_then(Config::try_deserialize)
            .expect("every field has a default");
        assert!(!config.graphiql);
    }
}
