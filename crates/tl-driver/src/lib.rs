//! Browser driver port and its CDP, WebDriver and fake adapters.

pub mod agent;
pub mod cdp;
pub mod detect;
#[cfg(feature = "fake")]
pub mod fake;
pub mod launch;
pub mod port;
pub mod webdriver;

// skeleton: removed when launch.rs uses them
use tempfile as _;
#[cfg(windows)]
use win32job as _;
#[cfg(test)]
mod tests {
    #[test]
    fn crate_links() {}
}
