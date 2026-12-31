//! Why the program could not do its own part; what an agent did wrong is a result, not an error.

use core::error::Error;

/// What failed, with its cause.
#[derive(Debug)]
pub struct Failed {
    what: String,
    source: Option<Box<dyn Error + Send + Sync>>,
}

impl Failed {
    /// `what` failed, for no other error.
    pub fn new(what: impl Into<String>) -> Self {
        Self { what: what.into(), source: None }
    }

    /// `what` failed because of `source`; for `map_err`.
    pub fn at<E: Error + Send + Sync + 'static>(what: impl Into<String>) -> impl FnOnce(E) -> Self {
        let what = what.into();
        move |source| Self { what, source: Some(Box::new(source)) }
    }
}

impl core::fmt::Display for Failed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match &self.source {
            Some(source) => write!(f, "{}: {source}", self.what),
            None => f.write_str(&self.what),
        }
    }
}

impl Error for Failed {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        self.source.as_ref().map(|source| -> &(dyn Error + 'static) { source.as_ref() })
    }
}
