//! A program of analyses for the tests of programs over tracks (DEC-7): one works, one never answers, one crashes, one sends
//! too much. A browser starts no programs, so there it does nothing.

#[cfg(not(target_arch = "wasm32"))]
mod program {
    use core::marker::PhantomData;
    use eventfull_pipeline::{Info, Module, NoSettings, Outputs, Pipeline, Planning, Port, Result, Samples, Tracks};
    use eventfull_step_module::module_api::{NeedsOwned, PermissionKindOwned, PermissionOwned};
    use sw_program_testkit::{SAMPLES, Scale, info, plan};

    /// The exit code of the crash.
    const CRASHED: i32 = 70;
    /// How many samples the flood sends for each batch: 4 MB, which the contract lets through.
    const FLOOD: usize = 1_000_000;

    /// What a bad analysis does with its first samples.
    trait Does: Send + 'static {
        /// The id of the analysis.
        const ID: &'static str;

        fn it(samples: &Samples<'_>, out: &mut Outputs) -> Result<()>;
    }

    /// Never answers.
    struct Stuck;

    impl Does for Stuck {
        const ID: &'static str = "stuck";

        fn it(_: &Samples<'_>, _: &mut Outputs) -> Result<()> {
            loop {
                std::thread::park();
            }
        }
    }

    /// Ends the program, with a last word on standard error.
    struct Crash;

    impl Does for Crash {
        const ID: &'static str = "crash";

        fn it(_: &Samples<'_>, _: &mut Outputs) -> Result<()> {
            eprintln!("the last word of the analysis");
            std::process::exit(CRASHED)
        }
    }

    /// Sends far more than it got.
    struct Flood;

    impl Does for Flood {
        const ID: &'static str = "flood";

        fn it(samples: &Samples<'_>, out: &mut Outputs) -> Result<()> {
            out.samples(SAMPLES, samples.tick(0)?, &vec![1.0_f32; FLOOD])
        }
    }

    /// An analysis that does what `D` does.
    struct Bad<D>(PhantomData<D>);

    impl<D: Does> Pipeline for Bad<D> {
        type Settings = NoSettings;

        fn info() -> Info {
            info(D::ID)
        }

        fn plan(_settings: &NoSettings, tracks: &Tracks, planning: &mut Planning) -> Result<()> {
            plan(tracks, planning)
        }

        fn start(_settings: NoSettings, _tracks: &Tracks) -> Result<Self> {
            Ok(Self(PhantomData))
        }

        fn samples(&mut self, _from: Port, samples: Samples<'_>, out: &mut Outputs) -> Result<()> {
            D::it(&samples, out)
        }
    }

    pub(crate) fn module() -> Module {
        // only what a module asks for can be granted
        let network = PermissionOwned {
            kind: PermissionKindOwned::Network,
            required: false,
            reason: "For the tests of programs with the network.".to_owned(),
        };
        Module::new("tech.vhrd.test-tracks", "Test tracks", "1.0.0", "MIT")
            .needs(NeedsOwned { permissions: vec![network], ..NeedsOwned::default() })
            .pipeline::<Scale>()
            .pipeline::<Bad<Stuck>>()
            .pipeline::<Bad<Crash>>()
            .pipeline::<Bad<Flood>>()
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() -> std::process::ExitCode {
    eventfull_pipeline_program::run(program::module())
}

#[cfg(target_arch = "wasm32")]
fn main() {}
