//! A program of steps for the tests of the programs in one list (DATA-14): one step works, one never answers, one crashes.
//! A browser starts no programs, so there it does nothing.

#[cfg(not(target_arch = "wasm32"))]
mod program {
    use eventfull_step_module::api::{
        FindingsOwned, InputInfoOwned, OutputColumnOwned, OutputOwned, PlanOwned, Relation, RequestOwned, RoleNeeded, Rows, StepInfoOwned,
    };
    use eventfull_step_module::module_api::{NeedsOwned, PermissionKindOwned, PermissionOwned};
    use eventfull_step_module::tables::{CellsOwned, ColumnAt, Place};
    use eventfull_step_module::{Desk, Module, Result, Step, Work, column, need, unfit};

    /// The exit code of the crash.
    const CRASHED: i32 = 70;
    /// The column of counts.
    const COUNTS: ColumnAt = ColumnAt { table: 0, column: 0 };

    /// What a step does when it is asked whether it can work.
    #[derive(Debug, Clone, Copy)]
    enum Does {
        /// Nothing wrong: it doubles the counts.
        Double,
        /// Never answers.
        Stuck,
        /// Ends the program, with a last word on standard error.
        Crash,
    }

    impl Step for Does {
        fn info(&self) -> StepInfoOwned {
            let id = match self {
                Self::Double => "double",
                Self::Stuck => "stuck",
                Self::Crash => "crash",
            };
            StepInfoOwned {
                id: id.to_owned(),
                label: format!("Test {id}"),
                about: "For the tests.".to_owned(),
                menu: "Test".to_owned(),
                settings: vec![],
                inputs: vec![InputInfoOwned {
                    label: "Curve".to_owned(),
                    tables_min: 1,
                    tables_max: 1,
                    needs: vec![need("Counts", RoleNeeded::Measured)],
                }],
                drawn: vec![],
            }
        }

        fn check(&self, request: &RequestOwned) -> Result<PlanOwned> {
            match self {
                Self::Double => {}
                Self::Stuck => loop {
                    std::thread::park();
                },
                Self::Crash => {
                    eprintln!("the last word of the step");
                    std::process::exit(CRASHED);
                }
            }
            let counts = column(request, COUNTS)?.clone();
            let doubled = OutputColumnOwned { column: counts, relation: Relation::Replaces(COUNTS) };
            let table = OutputOwned {
                name: "Doubled".to_owned(),
                rows: Rows::Of { table: 0 },
                columns: vec![doubled],
                conditions: vec![],
            };
            Ok(PlanOwned { tables: vec![table], notes: vec![] })
        }

        fn run(&self, _request: RequestOwned, mut desk: Desk) -> Work<Result<FindingsOwned>> {
            Box::pin(async move {
                while let Some(block) = desk.next().await {
                    let counts = block.columns.first().and_then(CellsOwned::as_numbers);
                    let counts = counts.ok_or_else(|| unfit(Place::Column(COUNTS), "The counts are no numbers."))?;
                    desk.give(0, vec![CellsOwned::numbers(counts.iter().map(|count| count * 2.0).collect())]).await;
                }
                Ok(FindingsOwned::default())
            })
        }
    }

    pub(crate) fn module() -> Module {
        // only what a module asks for can be granted
        let network = PermissionOwned {
            kind: PermissionKindOwned::Network,
            required: false,
            reason: "For the tests of programs with the network.".to_owned(),
        };
        Module::new("tech.vhrd.test-steps", "Test steps", "1.0.0", "MIT")
            .needs(NeedsOwned { permissions: vec![network], ..NeedsOwned::default() })
            .step(Does::Double)
            .step(Does::Stuck)
            .step(Does::Crash)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eventfull_table_program::run_steps(program::module())
}

#[cfg(target_arch = "wasm32")]
fn main() {}
