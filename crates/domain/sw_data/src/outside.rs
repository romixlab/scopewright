//! Files of a project opened in another program of this PC (DATA-2).
//!
//! A project may come from a stranger, and the system picks the program by the end of the file's name. So only kinds that are
//! known to hold no program are opened, and only where the first bytes agree with the name. The program gets a copy in a folder
//! of this user alone, which nobody may write or run and which goes as the project closes.

#[cfg(not(target_arch = "wasm32"))]
mod copies;
#[cfg(not(target_arch = "wasm32"))]
pub use copies::{COPIES_MAX, Copies};

use ww_si::Bytes;

/// The ends of names that are opened, each with how the media type of its first bytes begins.
const OPENED: [(&[&str], &str); 9] = [
    (&["pdf"], "application/pdf"),
    (&["png", "jpg", "jpeg", "gif", "webp", "tif", "tiff"], "image/"),
    (&["txt", "md", "markdown", "csv", "tsv", "tab", "log", "dat", "asc", "ngs"], "text/"),
    (&["json"], "application/json"),
    (&["toml"], "application/toml"),
    (&["yaml", "yml"], "application/yaml"),
    (&["s1p", "s2p", "s3p", "s4p", "step", "stp", "kicad_sch", "kicad_pcb"], "text/plain"),
    (&["docx", "xlsx", "pptx", "odt", "ods", "odp"], "application/zip"),
    (
        &[
            "wav", "flac", "ogg", "oga", "opus", "mp3", "m4a", "mp4", "aif", "aiff", "aifc", "caf", "w64", "rf64",
        ],
        "application/octet-stream",
    ),
];

/// The largest file that is opened: the folder of its copy may lie in RAM.
const OPENED_MAX: Bytes<u64> = Bytes::new(1 << 30);

/// Why the file `name` of `size` is not opened in another program, for the person; `None` where it is. `media_type` is what
/// its first bytes say it is, as [media_type](crate::files::media_type) tells.
///
/// ```
/// use sw_data::outside::why_not;
/// use ww_si::Bytes;
///
/// assert_eq!(why_not("report.pdf", "application/pdf", Bytes::new(90_000)), None);
/// assert!(why_not("report.pdf.exe", "application/x-msdownload", Bytes::new(90_000)).is_some());
/// ```
#[must_use]
pub fn why_not(name: &str, media_type: &str, size: Bytes<u64>) -> Option<&'static str> {
    if PROGRAMS.contains(&media_type) {
        return Some("It is a program or a script. Take it out instead, and run it yourself if you trust it");
    }
    let ending = name.rsplit_once('.').map_or("", |(_, ending)| ending);
    let known = OPENED.iter().find(|(endings, _)| endings.iter().any(|known| ending.eq_ignore_ascii_case(known)));
    match known {
        None => Some("Its kind may hold a program, a script or a shortcut. Take it out instead"),
        Some((_, holds)) if !media_type.starts_with(holds) => Some("What it holds is not what its name says. Take it out instead"),
        Some(_) if size > OPENED_MAX => Some("It is larger than 1 GiB. Take it out instead"),
        Some(_) => None,
    }
}

/// What the first bytes of programs and scripts say.
const PROGRAMS: [&str; 3] = ["application/x-executable", "application/x-msdownload", "text/x-script"];
