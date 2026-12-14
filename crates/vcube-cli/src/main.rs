//! `vcube`: VirtualCUBE on the command line. Every command is a call to the engine
//! (`vcubed`), which this starts when it does not run.

#[cfg(not(unix))]
fn main() {
    eprintln!("vcube runs on Linux only");
    std::process::exit(1);
}

#[cfg(unix)]
mod cli;

#[cfg(unix)]
fn main() {
    // Output piped into `head` ends quietly when it closes, as for any Unix tool.
    // SAFETY: restores the default action before any thread starts.
    unsafe { libc::signal(libc::SIGPIPE, libc::SIG_DFL) };
    std::process::exit(cli::main());
}
