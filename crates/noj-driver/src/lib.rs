//! Browser driver port and its CDP, WebDriver and fake adapters.

pub mod agent;
pub mod cdp;
pub mod detect;
#[cfg(feature = "fake")]
pub mod fake;
pub mod launch;
pub mod port;
pub mod recorder;
pub mod video;
pub mod webdriver;

#[cfg(test)]
mod tests {
    #[test]
    fn crate_links() {}
}
