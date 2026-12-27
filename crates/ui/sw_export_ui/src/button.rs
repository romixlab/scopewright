//! The buttons of the export window.

/// What a button of the window answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Button {
    Copy,
    Keep,
    Export,
    Replace,
    OtherFile,
    Background,
    Stop,
    Close,
}
