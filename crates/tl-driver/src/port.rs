//! The `BrowserDriver` port (CA-§3.1). One action per call, no polling, every call returns at
//! `cx.deadline` or on `cx.cancel`.
