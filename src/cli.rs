//! Command-line interface entry point.

/// Parses CLI arguments, dispatches the requested subcommand, and returns the process exit code.
#[allow(unused_variables)]
pub fn run_from_args<I, T>(args: I) -> i32
where
    I: IntoIterator<Item = T>,
    T: Into<std::ffi::OsString> + Clone,
{
    0
}
