//! Headless command line entry point.
use std::process::ExitCode;

/// R11.3: exit code 3 = browser or infrastructure error. A browser still alive at exit is one.
pub(crate) fn final_code(code: u8, killed: usize) -> u8 {
    if killed > 0 && code == 0 {
        3
    } else {
        code
    }
}

// ponytail: the run command arrives with E10, this guard is its exit path
fn main() -> ExitCode {
    let killed = tl_driver::launch::kill_all();
    ExitCode::from(final_code(0, killed))
}

#[cfg(test)]
mod tests {
    use super::final_code;

    #[test]
    fn exit_code_table() {
        for (code, killed, want) in [(0, 0, 0), (0, 2, 3), (1, 2, 1), (2, 0, 2)] {
            assert_eq!(final_code(code, killed), want, "({code},{killed})");
        }
    }
}
