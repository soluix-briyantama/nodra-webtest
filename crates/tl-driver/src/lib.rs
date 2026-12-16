//! Browser driver port and its CDP, WebDriver and fake adapters.

pub mod cdp;
#[cfg(feature = "fake")]
pub mod fake;
pub mod port;
pub mod webdriver;
#[cfg(test)]
mod tests {
    #[test]
    fn crate_links() {}
}
