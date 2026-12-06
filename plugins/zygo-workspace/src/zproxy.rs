//! The proxy status of a member session (`zygo_proxy::client`, PH-23): the reply fields that the drain reads, from
//! the core client (`sessions.proxy-status` in the component).

pub mod client {
    use std::path::{Path, PathBuf};
    use std::time::Duration;

    use serde::Deserialize;

    /// The fields of the proxy's `GET …/status` reply that the drain reads (`zygo_proxy::client::SessionStatus`).
    #[derive(Debug, Clone, Default, PartialEq, Deserialize)]
    pub struct SessionStatus {
        #[serde(default)]
        pub requests_in_flight: Option<u64>,
        #[serde(default)]
        pub last_request_end: Option<String>,
    }

    /// The bound of a status read when the caller sets none (`zygo_proxy::client::SessionClient`).
    const DEFAULT_TIMEOUT: Duration = Duration::from_secs(2);

    /// The status client of one session folder.
    #[derive(Debug, Clone)]
    pub struct SessionClient {
        dir: PathBuf,
        timeout: Duration,
    }

    impl SessionClient {
        /// The client of the session folder `dir` (`<sessions>/<id>`).
        pub fn from_session_dir(dir: &Path) -> Result<SessionClient, String> {
            Ok(SessionClient { dir: dir.to_path_buf(), timeout: DEFAULT_TIMEOUT })
        }

        pub fn timeout(mut self, d: Duration) -> SessionClient {
            self.timeout = d;
            self
        }

        /// The status of the session: the core client (`sessions.proxy-status` in the component).
        pub fn status(&self) -> Result<SessionStatus, String> {
            let text = crate::zcore::session_dir::proxy_status(&self.dir, self.timeout)?;
            serde_json::from_str(&text).map_err(|e| e.to_string())
        }
    }
}
