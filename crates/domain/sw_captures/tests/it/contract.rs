//! Both readers keep the contract of readers of files.

use crate::made::{ANALOG_CSV, DIGITAL_CSV, analog, analog_runs, digital_runs, session};
use crate::recorded::module;
use eventfull_table_host::FeedLink;
use eventfull_table_testkit::{Sample, check_recordings};
use sw_captures::{SALEAE, SIGROK};

#[test]
fn the_readers_keep_the_contract_with_whole_and_damaged_files() {
    let [session, digital, analog, runs] = [
        session(),
        digital_runs(&[(0, 1e6, (0.0, 4e-6), &[1e-6]), (1, 1e6, (1e-3, 1.002e-3), &[])]),
        analog(0.0, 1_000_000, 1, &[1.0, 2.5, -3.0]),
        analog_runs(&[(0.0, &[1.0]), (1.0, &[2.0])]),
    ];
    let sample = |reader, name, bytes| Sample { reader, name, bytes };
    let files = [
        sample(SIGROK, "a.sr", &session),
        sample(SALEAE, "digital_0.bin", &digital),
        sample(SALEAE, "digital.csv", DIGITAL_CSV.as_bytes()),
        sample(SALEAE, "analog_0.bin", &analog),
        sample(SALEAE, "analog_1.bin", &runs),
        sample(SALEAE, "analog.csv", ANALOG_CSV.as_bytes()),
    ];
    let module = module();
    let link = FeedLink::in_app(|request, carrier| module.attach(request, carrier));
    check_recordings(&module, link, &files, &[]);
}
