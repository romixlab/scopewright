//! The list of the texts that agents on other PCs wrote any of, as the person sees and clears it (AI-32).
//!
//! A full list makes every script it does not name ask for each file outside the app's folders. Clearing it takes the mark
//! off every text written so far. What such an agent writes afterwards is marked as before, and a script that runs keeps
//! its mark until it ends.

use super::ScriptHost;
use super::texts::{self, Texts};
use sw_script::far::{FAR_MAX, FarTexts};
use sw_script::store::Store;
use sw_script_api::FarTextsInfo;
use sw_session_host::lock::locked;
use wire_weaver::call::Error;
use ww_si::Count;

impl Texts {
    fn far_info(&self) -> FarTextsInfo {
        FarTextsInfo {
            count: self.far.count(),
            count_max: Count::new(u32::try_from(FAR_MAX).unwrap_or(u32::MAX)),
            is_full: self.far.is_full(),
            is_unread: self.far.is_unread(),
        }
    }

    fn clear_far(&mut self) {
        (self.far, self.far_unsaved) = (FarTexts::default(), FarTexts::default());
        self.stores.values_mut().for_each(Store::forget_far);
    }
}

/// How full the list is.
pub(super) async fn info<H: ScriptHost>(host: &H) -> Result<FarTextsInfo, Error> {
    texts::read_lists(host).await?;
    Ok(locked(&host.scripting().texts).far_info())
}

/// Clears the list on the disk, then here. Where the disk refuses, it stays as it is in both.
pub(super) async fn clear<H: ScriptHost>(host: &H) -> Result<(), Error> {
    texts::read_lists(host).await?;
    #[cfg(not(target_arch = "wasm32"))]
    if let Some(library) = host.library().map(sw_script::library::Library::new) {
        let cleared = sw_session_host::host::blocking(&**host.tasks(), "far-scripts", move || library.clear_far()).await?;
        cleared.map_err(|error| Error::unavailable(format!("the list on this PC was not cleared: {error}")))?;
    }
    locked(&host.scripting().texts).clear_far();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::Texts;
    use sw_actors::FarText;
    use sw_script::far::FarTexts;
    use sw_script::known::TextHash;

    #[test]
    fn a_cleared_list_names_nothing_and_takes_new_texts() {
        let hash = TextHash::of("theirs");
        let mut texts = Texts::default();
        texts.far.join(FarTexts::parse(&format!("{}\nfull\n", hash.to_hex())));
        texts.far_unsaved.join(texts.far.clone());
        let full = texts.far_info();
        assert_eq!((full.count.get(), full.count_max.get(), full.is_full), (1, 32_768, true));
        texts.clear_far();
        let empty = texts.far_info();
        assert_eq!((empty.count.get(), empty.is_full, empty.is_unread), (0, false, false));
        assert_eq!(texts.far.of(hash), FarText::Absent);
        assert!(texts.far_unsaved.is_empty(), "the old texts are not written again");
        texts.far.add(hash, FarText::Unknown);
        assert_eq!(texts.far_info().count.get(), 1);
    }
}
