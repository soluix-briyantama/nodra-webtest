//! W3C WebDriver adapter for Firefox (`geckodriver`) and Safari (`safaridriver`) (E04-S06).
//! Uses a minimal loopback-only (`127.0.0.1`) HTTP/1.1 client over `tokio::net::TcpStream`

#[cfg(feature = "webdriver")]
pub mod driver;
#[cfg(feature = "webdriver")]
pub mod http;
#[cfg(feature = "webdriver")]
pub mod launch;

#[cfg(feature = "webdriver")]
pub use driver::WebDriverDriver;
#[cfg(feature = "webdriver")]
pub use launch::{detect_webdriver_binary, WebDriverProcess};
