//! The one place web requests are set up, so place search and the
//! Geofabrik downloads behave alike.
//!
//! Certificates are checked against the operating system's trust store
//! rather than a list built into the app. Behind a corporate proxy that
//! inspects HTTPS, the proxy signs each site with the company's own root
//! certificate, which the company installs on its computers but which no
//! built-in list contains. On Windows the proxy set in the system settings
//! is used too, as well as any `HTTPS_PROXY` in the environment.

use std::time::Duration;

use ureq::tls::{RootCerts, TlsConfig};

/// An agent that sends `user_agent`, trusts what the operating system
/// trusts, and gives up on a stalled connection rather than hanging.
pub fn agent(user_agent: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(user_agent)
        .tls_config(
            TlsConfig::builder()
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_per_read(Some(Duration::from_secs(60)))
        // Geofabrik redirects downloads to its mirrors.
        .max_redirects(5)
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    /// Needs the network: checks that the operating system's trust store
    /// accepts a real site, so search works with the platform verifier.
    #[test]
    #[ignore]
    fn reaches_a_site_through_the_platform_verifier() {
        let response = super::agent("artmapper-test")
            .head("https://download.geofabrik.de/index-v1.json")
            .call()
            .expect("the request should succeed");
        assert!(response.status().is_success());
    }
}
