//! A serial port of the PC as a device of the session (UART-4), over pseudo-terminals: listed, bound to a role, recorded, and
//! recorded on once it is plugged in again (REC-19).

use crate::Bench;
use crate::hub::role;
use crate::record::{record, sources, tracks};
use crate::resume::{stands, until};
use rustix::termios::ttyname;
use serial2::SerialPort;
use std::io;
use std::sync::{Arc, Mutex};
use sw_api::Scopewright as _;
use sw_api_types::TapeRun;
use sw_capture_api::{Capture as _, RecordOntoOwned, RecordSpecOwned};
use sw_devices_api::{DeviceState, Hub as _, SerialPortsOwned};
use sw_serial::{PcPort, PortSystem, SerialPorts, UsbPort};
use sw_session_api::InputState;

/// The role a serial port gets by itself.
const ROLE: &str = "serial0";

/// The ports of a PC that a test plugs.
#[derive(Clone, Default)]
struct Plugged(Arc<Mutex<Vec<PcPort>>>);

impl PortSystem for Plugged {
    fn ports(&mut self) -> io::Result<Vec<PcPort>> {
        Ok(self.0.lock().expect("no test thread panicked").clone())
    }
}

/// Plugs in the adapter as a new pseudo-terminal the system calls `name`: its far end, and its near one held open.
fn plug(plugged: &Plugged, name: &str) -> (SerialPort, SerialPort) {
    let (far, near) = SerialPort::pair().expect("the system has pseudo-terminals");
    let path = ttyname(&near, Vec::new()).expect("a pseudo-terminal has a name");
    let usb = UsbPort {
        vid: 0x0403,
        pid: 0x6001,
        maker: Some("FTDI".to_owned()),
        product: Some("TTL232R".to_owned()),
        serial: Some("A1B2".to_owned()),
        place: "3-1.2".to_owned(),
        interface: Some(0),
    };
    let port = PcPort {
        name: name.to_owned(),
        path: path.into_string().expect("a plain name").into(),
        usb: Some(usb),
        driver: None,
    };
    *plugged.0.lock().expect("no test thread panicked") = vec![port];
    (far, near)
}

/// How many chunks the tape of `at` holds.
fn chunks(bench: &Bench, at: TapeRun) -> usize {
    tracks(bench, at).iter().map(Vec::len).sum()
}

#[tokio::test]
async fn a_recorded_serial_port_goes_on_once_it_is_plugged_in_again() {
    let bench = Bench::new();
    let plugged = Plugged::default();
    let ends = plug(&plugged, "ttyUSB0");
    let ports = Arc::new(SerialPorts::new(bench.hub.clone(), plugged.clone()));
    ports.relist();
    bench.commands.use_hub(ports.clone());
    let (hub, cx) = (bench.served.hub(), Bench::person());
    assert_eq!(hub.sources(&cx).await.expect("told").serial, SerialPortsOwned::Listed);
    let listed = hub.devices(&cx).await.expect("listed");
    let port = listed.iter().find(|device| device.product.as_str() == "FTDI TTL232R").expect("the port is listed");
    assert_eq!(port.state, DeviceState::Present, "listed, not opened");
    assert_eq!(port.role, Some(role(ROLE)), "named by what it is");
    hub.connect(&cx, role(ROLE)).await.expect("bound");

    let spec = RecordSpecOwned {
        sources: Some(sources(ROLE, &["uart.rx"])),
        onto: RecordOntoOwned::Gathering,
    };
    let tape = record(&bench, spec).await.expect("records");
    let source = sources(ROLE, &["uart.rx"]).remove(0);
    ends.0.write_all(b"boot").expect("written");
    until("what the board said", async || chunks(&bench, tape) == 1).await;

    drop(ends);
    plugged.0.lock().expect("no test thread panicked").clear();
    ports.relist();
    until("the input waits", async || stands(&bench, &source).await == Some(InputState::Waiting)).await;
    let ends = plug(&plugged, "ttyUSB3");
    ports.relist();
    until("it records again", async || stands(&bench, &source).await == Some(InputState::Recording)).await;
    ends.0.write_all(b"again").expect("written");
    until("what it said then", async || chunks(&bench, tape) == 2).await;
    bench.served.capture().stop(&cx, None).await.expect("stops");
}
