//! `scopewright-launch`: starts the current release of the install it belongs to.

fn main() -> std::process::ExitCode {
    sw_launch::LAUNCHER.main(|line| eprintln!("{line}"))
}
