//! `sw-site`: makes the website's pages and serves them to look at.

use clap::{CommandFactory as _, Parser, Subcommand};
use std::net::SocketAddr;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use sw_site_cli::{Error, Site, Sources, build, read_release, read_web};
use sw_web_cli::{FileEntry, Server};

const EXAMPLES: &str = "Examples:
  sw-site build --release stable.json            target/site, and the size of each page
  sw-site serve 127.0.0.1:8000                   target/site, with the app of target/web under it";

const BUILD_EXAMPLES: &str = "Examples:
  sw-site build --release stable.json            from the root of the repository at the tag of the release
  sw-site build --release stable.json --preview  from any commit, marked as a preview";

const SERVE_EXAMPLES: &str = "Examples:
  sw-site serve 127.0.0.1:8000                   to this PC alone
  sw-site serve 10.156.97.2:8000                 to the PCs that reach this address";

/// Where the site is written.
const OUT: &str = "target/site";

/// Where `just web` writes the app.
const WEB: &str = "target/web";

/// Makes the pages of Scopewright's website and serves them to look at.
#[derive(Parser)]
#[command(name = "sw-site", version = vc_build::version!(), after_help = EXAMPLES)]
struct Cli {
    #[command(flatten)]
    color: vc_ui::ColorFlag,
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Make the pages from site/ into target/site, or say what is wrong with them
    #[command(after_help = BUILD_EXAMPLES)]
    Build {
        /// The manifest of the release to offer, with its signature beside it as FILE.minisig
        #[arg(long, value_name = "FILE", value_hint = clap::ValueHint::FilePath)]
        release: PathBuf,
        /// The manifest of the web build that is published with the pages, such as target/web/manifest.json
        #[arg(long, value_name = "FILE", value_hint = clap::ValueHint::FilePath)]
        web: Option<PathBuf>,
        /// Take a release of another version than these sources, and mark each page as a preview
        #[arg(long)]
        preview: bool,
    },
    /// Serve target/site, with target/web under it, to browsers on one address, until Ctrl+C
    #[command(after_help = SERVE_EXAMPLES)]
    Serve {
        /// The address of this PC to serve on, such as 127.0.0.1:8000
        address: SocketAddr,
    },
}

fn main() -> ExitCode {
    vc_complete::complete(Cli::command);
    let cli: Cli = vc_ui::parse();
    cli.color.apply();
    let done = match cli.command {
        Command::Build { release, web, preview } => make(&release, web.as_deref(), preview),
        Command::Serve { address } => serve(address),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", vc_ui::error_line("sw-site", &error, vc_ui::Paint::stderr()));
            if let Error::Problems(problems) = &error {
                problems.iter().for_each(|problem| eprintln!("  {}: {}", problem.at, problem.what));
            }
            ExitCode::FAILURE
        }
    }
}

fn make(release: &Path, web: Option<&Path>, is_preview: bool) -> Result<(), Error> {
    let root = Path::new(".");
    let web = web.map(read_web).transpose()?;
    let site = build(&Sources::read(root)?, &read_release(root, release)?, web.as_ref(), is_preview)?;
    let out = Path::new(OUT);
    if out.exists() {
        std::fs::remove_dir_all(out).map_err(|error| Error::File(out.to_owned(), error))?;
    }
    print(&site, &site.write(out)?);
    Ok(())
}

fn print(site: &Site, files: &[FileEntry]) {
    println!("{OUT}: {} files", files.len());
    println!("{:>12}  {:<16}  file", "bytes", "sha256");
    for file in files {
        println!("{:>12}  {}  {}", file.bytes, file.sha256.get(..16).unwrap_or(&file.sha256), file.path);
    }
    println!("\nA first visit, compressed:");
    println!("{:>12} {:>12} {:>12}  page", "code", "bytes", "pictures");
    for weight in &site.weights {
        let (code, total, pictures) = (weight.code.get(), weight.total.get(), weight.pictures.get());
        println!("{code:>12} {total:>12} {pictures:>12}  {}", weight.page);
    }
    println!("The pictures come only when a visitor scrolls to them.");
    if !site.missing.is_empty() {
        println!("\nMissing, as only the pointers of Git LFS are here: {}", site.missing.join(", "));
        println!("`git lfs pull` fetches them.");
    }
}

fn serve(address: SocketAddr) -> Result<(), Error> {
    let (site, web) = (Path::new(OUT), Path::new(WEB));
    if let Err(error) = std::fs::metadata(site.join("index.html")) {
        eprintln!("`just site-preview` makes the folder");
        return Err(Error::File(site.join("index.html"), error));
    }
    if !web.join(sw_web_cli::START_PAGE).exists() {
        eprintln!("{WEB} holds no app, so /run/ is missing: `just web` makes it");
    }
    let server = Server::over(address, &[site, web])?;
    println!("the website: http://{}/", server.address());
    server.wait();
    Ok(())
}
