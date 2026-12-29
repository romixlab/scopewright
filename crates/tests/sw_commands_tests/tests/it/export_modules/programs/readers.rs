//! A program of readers for the tests of the programs in one list (DATA-14): it reads files whose bytes are counts. A
//! browser starts no programs, so there it does nothing.

#[cfg(not(target_arch = "wasm32"))]
mod program {
    use eventfull_reader_module::api::{
        FileHeadOwned, PartOwned, PartShapeOwned, ReaderInfoOwned, RequestOwned, RestOwned, SignatureOwned, Sure,
    };
    use eventfull_reader_module::tables::{CellsOwned, ColumnOwned, KindOwned, Role, Stored, ValuesOwned};
    use eventfull_reader_module::{Desk, Module, Reader, Result, Work, only};

    /// The bytes such a file starts with.
    const MAGIC: &[u8] = b"TEST";
    /// The most bytes of a file it reads.
    const SIZE_MAX: u64 = 1 << 20;

    /// Reads files of counts, a byte each, after [MAGIC].
    struct Counts;

    impl Reader for Counts {
        fn info(&self) -> ReaderInfoOwned {
            ReaderInfoOwned {
                id: "counts".to_owned(),
                label: "Test counts".to_owned(),
                about: "For the tests.".to_owned(),
                extensions: vec!["tst".to_owned()],
                signatures: vec![SignatureOwned { at: 0, bytes: MAGIC.to_vec() }],
                settings: vec![],
            }
        }

        fn recognise(&self, file: &FileHeadOwned) -> Option<(Sure, String)> {
            file.head.starts_with(MAGIC).then(|| (Sure::Sure, "The file starts with TEST.".to_owned()))
        }

        fn read(&self, _request: RequestOwned, mut desk: Desk) -> Work<Result<RestOwned>> {
            Box::pin(async move {
                let file = desk.all(SIZE_MAX).await?;
                let counts = file.strip_prefix(MAGIC).unwrap_or(&file).to_vec();
                let column = ColumnOwned {
                    name: "counts".to_owned(),
                    unit: String::new(),
                    role: Role::Measured,
                    kind: KindOwned::Number { stored: Stored::U8 },
                };
                let rows = Some(counts.len() as u64);
                let found = only(PartOwned {
                    name: "Counts".to_owned(),
                    conditions: vec![],
                    shape: PartShapeOwned::Table { columns: vec![column], rows },
                });
                for part in desk.choose(found).await.parts {
                    let cells = CellsOwned { missing: vec![], values: ValuesOwned::U8(counts.clone()) };
                    desk.give(part, vec![cells]).await;
                }
                Ok(RestOwned::default())
            })
        }
    }

    pub(crate) fn module() -> Module {
        Module::new("tech.vhrd.test-readers", "Test readers", "1.0.0", "MIT").reader(Counts)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eventfull_table_program::run_readers(program::module())
}

#[cfg(target_arch = "wasm32")]
fn main() {}
