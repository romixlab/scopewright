//! Where the Log panels get a device's firmware file (LOG-1): this PC and the releases, or the files of a browser page.

use std::sync::Arc;
use sw_commands::PageFiles;
use sw_log_ui::pick::{Chosen, Picked, TITLE};
use sw_session_ui::{Ask, PickKind, Picker};

use super::App;

impl App {
    /// The Log panels look for firmware files on this PC and know the releases of Portwright. An app made for a test
    /// does not call this: it would read the person's folders.
    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn find_firmware_files(&self) {
        let released = sw_portwright_update::PortwrightFiles::new(env!("CARGO_PKG_VERSION"));
        sw_log_ui::sources::look_on_this_pc(&self.host.across, Arc::new(released));
    }

    /// The Log panels ask for a firmware file with `picker`, which puts what the person picked in `files`.
    pub(super) fn open_firmware_from(&self, picker: Arc<dyn Picker>, files: Arc<dyn PageFiles>) {
        sw_log_ui::pick::use_picker(&self.host.main, Arc::new(PagePicker { picker, files }));
    }
}

/// Asks for a firmware file as a browser page asks for any other.
struct PagePicker {
    picker: Arc<dyn Picker>,
    files: Arc<dyn PageFiles>,
}

impl sw_log_ui::pick::Picker for PagePicker {
    fn pick(&self) -> Picked {
        // any file: a firmware file of cargo has no extension
        let ask = Ask {
            kind: PickKind::File,
            title: TITLE.to_owned(),
            filters: Vec::new(),
        };
        let picked = self.picker.pick(ask, None);
        let files = Arc::clone(&self.files);
        Box::pin(async move {
            let Some(path) = picked.await?.into_iter().next() else {
                return Ok(None);
            };
            let name = path.to_string_lossy().into_owned();
            let bytes = files.take(&name).ok_or_else(|| format!("The page does not hold {name} any more."))?;
            Ok(Some(Chosen::Bytes { name, bytes }))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::{Arc, Ask, Chosen, PageFiles, PagePicker, Picker};
    use futures_lite::future::block_on;
    use std::path::PathBuf;
    use sw_api::sw_api_types::SessionId;
    use sw_commands::PageFile;
    use sw_log_ui::pick::Picker as _;
    use wire_weaver::call::BoxFuture;

    /// The person picks this file, and the page holds `app.elf` alone.
    struct Page(Option<&'static str>);

    impl Picker for Page {
        fn pick(&self, _ask: Ask, _from: Option<PathBuf>) -> BoxFuture<'static, Result<Vec<PathBuf>, String>> {
            let picked = self.0.map(PathBuf::from).into_iter().collect();
            Box::pin(async { Ok(picked) })
        }

        fn save(&self, _suggested: PathBuf) -> BoxFuture<'static, Result<Option<PathBuf>, String>> {
            Box::pin(async { Ok(None) })
        }
    }

    impl PageFiles for Page {
        fn take(&self, name: &str) -> Option<Arc<[u8]>> {
            (name == "app.elf").then(|| Arc::from(&b"elf"[..]))
        }

        fn give(&self, _name: &str, _bytes: Vec<u8>) -> Result<(), String> {
            Ok(())
        }

        fn writes(&self, _file: PageFile<'_>) -> bool {
            false
        }

        fn allow(&self, _file: PageFile<'_>, _ask: bool) -> BoxFuture<'static, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }

        fn write(&self, _file: PageFile<'_>, _bytes: Vec<u8>) -> BoxFuture<'static, Result<(), String>> {
            Box::pin(async { Ok(()) })
        }

        fn holder(&self, _name: &str) -> Option<SessionId> {
            None
        }

        fn keep(&self, _session: SessionId, _name: &str) {}

        fn forget(&self, _session: SessionId) {}
    }

    fn pick(file: Option<&'static str>) -> Result<Option<Chosen>, String> {
        let page = Arc::new(Page(file));
        block_on(PagePicker { picker: page.clone(), files: page }.pick())
    }

    #[test]
    fn a_page_gives_the_bytes_of_the_picked_file() {
        let Ok(Some(Chosen::Bytes { name, bytes })) = pick(Some("app.elf")) else {
            panic!("a file was picked")
        };
        assert_eq!((name.as_str(), &bytes[..]), ("app.elf", &b"elf"[..]));
        assert!(matches!(pick(None), Ok(None)), "the dialog was closed");
        assert!(pick(Some("gone.elf")).is_err_and(|why| why.contains("gone.elf")));
    }
}
