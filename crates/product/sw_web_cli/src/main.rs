//! `sw-web`: makes the folder of the web build and serves it.

use clap::{CommandFactory as _, Parser, Subcommand};
use std::net::SocketAddr;
use std::path::Path;
use std::process::ExitCode;
use sw_web_cli::{API_PATHS, Error, Manifest, Packed, START_PAGE, Server, pack};

const EXAMPLES: &str = "Examples:
  sw-web build                       target/web, its files, sizes and hashes
  sw-web serve 10.156.97.2:8000      serve target/web on that address alone";

const BUILD_EXAMPLES: &str = "Examples:
  sw-web build                       from the root of the repository, or `just web`";

const SERVE_EXAMPLES: &str = "Examples:
  sw-web serve 10.156.97.2:8000      to the PCs that reach this address
  sw-web serve 127.0.0.1:8000        to this PC alone";

/// Makes the folder of Scopewright's web build and serves it.
#[derive(Parser)]
#[command(name = "sw-web", version = vc_build::version!(), after_help = EXAMPLES)]
struct Cli {
    #[command(flatten)]
    color: vc_ui::ColorFlag,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Build the app for browsers into target/web, with a manifest of its files
    #[command(after_help = BUILD_EXAMPLES)]
    Build,
    /// Serve target/web to browsers on one address, until Ctrl+C
    #[command(after_help = SERVE_EXAMPLES)]
    Serve {
        /// The address of this PC to serve on, such as 10.156.97.2:8000
        address: SocketAddr,
    },
}

fn main() -> ExitCode {
    vc_complete::complete(Cli::command);
    let cli: Cli = vc_ui::parse();
    cli.color.apply();
    let done = match cli.command {
        Command::Build => pack(Path::new(".")).map(|manifest| print(&manifest)),
        Command::Serve { address } => serve(address),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", vc_ui::error_line("sw-web", &error, vc_ui::Paint::stderr()));
            ExitCode::FAILURE
        }
    }
}

fn print(manifest: &Manifest) {
    println!("target/web: Scopewright {}", manifest.version);
    println!("{:>12} {:>12} {:>12}  {:<16}  file", "bytes", "gzip", "brotli", "sha256");
    for file in &manifest.files {
        let hash = file.sha256.get(..16).unwrap_or(&file.sha256);
        let packed = |packed: &Option<Packed>| packed.as_ref().map_or_else(|| "-".to_owned(), |file| file.bytes.to_string());
        println!("{:>12} {:>12} {:>12}  {hash}  {}", file.bytes, packed(&file.gzip), packed(&file.brotli), file.path);
    }
}

fn serve(address: SocketAddr) -> Result<(), Error> {
    let folder = Path::new("target/web");
    let start = folder.join(START_PAGE);
    if let Err(error) = std::fs::metadata(&start) {
        eprintln!("`just web` makes the folder");
        return Err(Error::File(start, error));
    }
    let server = Server::start(address, folder)?;
    println!("the app: http://{}/run/", server.address());
    for api in API_PATHS {
        println!("for a device's page: http://{}/ui/{api}/scopewright.js", server.address());
    }
    server.wait();
    Ok(())
}
