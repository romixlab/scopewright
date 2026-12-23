//! The BQ769x2's map against the tables of the BQ76952 Technical Reference Manual, SLUUBY2B (revised May 2022). The
//! tables here were taken from the manual's text by a script, not from the map.

use sw_regmap::{Access, BQ769X2, Command, Register, Value, Width};

/// Table 12-1, pages 91 to 93: address, name, then units, type and access with full access. A type is `H` for bits and
/// `I` for a signed number, with its bytes.
const DIRECT_COMMANDS: &[(u8, &str, &str)] = &[
    (0x00, "Control Status", "Hex H2 R/W"),
    (0x02, "Safety Alert A", "Hex H1 R"),
    (0x03, "Safety Status A", "Hex H1 R"),
    (0x04, "Safety Alert B", "Hex H1 R"),
    (0x05, "Safety Status B", "Hex H1 R"),
    (0x06, "Safety Alert C", "Hex H1 R"),
    (0x07, "Safety Status C", "Hex H1 R"),
    (0x0a, "PF Alert A", "Hex H1 R"),
    (0x0b, "PF Status A", "Hex H1 R"),
    (0x0c, "PF Alert B", "Hex H1 R"),
    (0x0d, "PF Status B", "Hex H1 R"),
    (0x0e, "PF Alert C", "Hex H1 R"),
    (0x0f, "PF Status C", "Hex H1 R"),
    (0x10, "PF Alert D", "Hex H1 R"),
    (0x11, "PF Status D", "Hex H1 R"),
    (0x12, "Battery Status", "Hex H2 R"),
    (0x14, "Cell 1 Voltage", "mV I2 R"),
    (0x16, "Cell 2 Voltage", "mV I2 R"),
    (0x18, "Cell 3 Voltage", "mV I2 R"),
    (0x1a, "Cell 4 Voltage", "mV I2 R"),
    (0x1c, "Cell 5 Voltage", "mV I2 R"),
    (0x1e, "Cell 6 Voltage", "mV I2 R"),
    (0x20, "Cell 7 Voltage", "mV I2 R"),
    (0x22, "Cell 8 Voltage", "mV I2 R"),
    (0x24, "Cell 9 Voltage", "mV I2 R"),
    (0x26, "Cell 10 Voltage", "mV I2 R"),
    (0x28, "Cell 11 Voltage", "mV I2 R"),
    (0x2a, "Cell 12 Voltage", "mV I2 R"),
    (0x2c, "Cell 13 Voltage", "mV I2 R"),
    (0x2e, "Cell 14 Voltage", "mV I2 R"),
    (0x30, "Cell 15 Voltage", "mV I2 R"),
    (0x32, "Cell 16 Voltage", "mV I2 R"),
    (0x34, "Stack Voltage", "userV I2 R"),
    (0x36, "PACK Pin Voltage", "userV I2 R"),
    (0x38, "LD Pin Voltage", "userV I2 R"),
    (0x3a, "CC2 Current", "userA I2 R"),
    (0x62, "Alarm Status", "Hex H2 R/W"),
    (0x64, "Alarm Raw Status", "Hex H2 R"),
    (0x66, "Alarm Enable", "Hex H2 R/W"),
    (0x68, "Int Temperature", "0.1 K I2 R"),
    (0x6a, "CFETOFF Temperature", "0.1 K I2 R"),
    (0x6c, "DFETOFF Temperature", "0.1 K I2 R"),
    (0x6e, "ALERT Temperature", "0.1 K I2 R"),
    (0x70, "TS1 Temperature", "0.1 K I2 R"),
    (0x72, "TS2 Temperature", "0.1 K I2 R"),
    (0x74, "TS3 Temperature", "0.1 K I2 R"),
    (0x76, "HDQ Temperature", "0.1 K I2 R"),
    (0x78, "DCHG Temperature", "0.1 K I2 R"),
    (0x7a, "DDSG Temperature", "0.1 K I2 R"),
    (0x7f, "FET Status", "Hex H1 R"),
];

/// The bit rows of chapter 12.2, pages 93 to 106, from the highest bit down; `-` is a reserved bit, RSVD_0.
const BITS: &[(&str, &str)] = &[
    ("Control Status", "- - - - - - - - - - - - - DEEPSLEEP LD_TIMEOUT LD_ON"),
    ("Safety Alert A", "SCD OCD2 OCD1 OCC COV CUV - -"),
    ("Safety Status A", "SCD OCD2 OCD1 OCC COV CUV - -"),
    ("Safety Alert B", "OTF OTINT OTD OTC - UTINT UTD UTC"),
    ("Safety Status B", "OTF OTINT OTD OTC - UTINT UTD UTC"),
    ("Safety Alert C", "OCD3 SCDL OCDL COVL PTOS - - -"),
    ("Safety Status C", "OCD3 SCDL OCDL COVL - PTO HWDF -"),
    ("PF Alert A", "CUDEP SOTF - SOT SOCD SOCC SOV SUV"),
    ("PF Status A", "CUDEP SOTF - SOT SOCD SOCC SOV SUV"),
    ("PF Alert B", "SCDL - - VIMA VIMR 2LVL DFETF CFETF"),
    ("PF Status B", "SCDL - - VIMA VIMR 2LVL DFETF CFETF"),
    ("PF Alert C", "- HWMX VSSF VREF LFOF - - -"),
    ("PF Status C", "CMDF HWMX VSSF VREF LFOF IRMF DRMF OTPF"),
    ("PF Alert D", "- - - - - - - TOSF"),
    ("PF Status D", "- - - - - - - TOSF"),
    (
        "Battery Status",
        "SLEEP - SD_CMD PF SS FUSE SEC1 SEC0 OTPB OTPW COW_CHK WD POR SLEEP_EN PCHG_MODE CFGUPDATE",
    ),
    (
        "Alarm Status",
        "SSBC SSA PF MSK_SFALERT MSK_PFALERT INITSTART INITCOMP - FULLSCAN XCHG XDSG SHUTV FUSE CB ADSCAN WAKE",
    ),
    (
        "Alarm Raw Status",
        "SSBC SSA PF MSK_SFALERT MSK_PFALERT INITSTART INITCOMP - FULLSCAN XCHG XDSG SHUTV FUSE CB ADSCAN WAKE",
    ),
    (
        "Alarm Enable",
        "SSBC SSA PF MSK_SFALERT MSK_PFALERT INITSTART INITCOMP - FULLSCAN XCHG XDSG SHUTV FUSE CB ADSCAN WAKE",
    ),
    ("FET Status", "- ALRT_PIN DDSG_PIN DCHG_PIN PDSG_FET DSG_FET PCHG_FET CHG_FET"),
];

/// Table 12-22, pages 106 to 108: the subcommands without data.
const COMMAND_ONLY: &str = "000e EXIT_DEEPSLEEP, 000f DEEPSLEEP, 0010 SHUTDOWN, 0012 RESET, 001c PDSGTEST, 001d FUSE_TOGGLE, \
    001e PCHGTEST, 001f CHGTEST, 0020 DSGTEST, 0022 FET_ENABLE, 0024 PF_ENABLE, 0030 SEAL, \
    0082 RESET_PASSQ, 008a PTO_RECOVER, 0090 SET_CFGUPDATE, 0092 EXIT_CFGUPDATE, 0093 DSG_PDSG_OFF, \
    0094 CHG_PCHG_OFF, 0095 ALL_FETS_OFF, 0096 ALL_FETS_ON, 0099 SLEEP_ENABLE, 009a SLEEP_DISABLE, \
    009b OCDL_RECOVER, 009c SCDL_RECOVER, 009d LOAD_DETECT_RESTART, 009e LOAD_DETECT_ON, \
    009f LOAD_DETECT_OFF, 2800 CFETOFF_LO, 2801 DFETOFF_LO, 2802 ALERT_LO, 2806 HDQ_LO, 2807 DCHG_LO, \
    2808 DDSG_LO, 2810 CFETOFF_HI, 2811 DFETOFF_HI, 2812 ALERT_HI, 2816 HDQ_HI, 2817 DCHG_HI, \
    2818 DDSG_HI, 2857 PF_FORCE_A, 29a3 PF_FORCE_B, 29bc SWAP_COMM_MODE, 29e7 SWAP_TO_I2C, \
    7c35 SWAP_TO_SPI, 7c40 SWAP_TO_HDQ";

/// Table 12-23, pages 108 to 117: the subcommands with data.
const WITH_DATA: &str = "0001 DEVICE_NUMBER, 0002 FW_VERSION, 0003 HW_VERSION, 0004 IROM_SIG, 0005 STATIC_CFG_SIG, \
    0007 PREV_MACWRITE, 0009 DROM_SIG, 0035 SECURITY_KEYS, 0053 SAVED_PF_STATUS, \
    0057 MANUFACTURINGSTATUS, 0070 MANU_DATA, 0071 DASTATUS1, 0072 DASTATUS2, 0073 DASTATUS3, \
    0074 DASTATUS4, 0075 DASTATUS5, 0076 DASTATUS6, 0077 DASTATUS7, 0080 CUV_SNAPSHOT, 0081 COV_SNAPSHOT, \
    0083 CB_ACTIVE_CELLS, 0084 CB_SET_LVL, 0085 CBSTATUS1, 0086 CBSTATUS2, 0087 CBSTATUS3, \
    0097 FET_CONTROL, 0098 REG12_CONTROL, 00a0 OTP_WR_CHECK, 00a1 OTP_WRITE, f081 READ_CAL1, \
    f090 CAL_CUV, f091 CAL_COV";

/// The BQ769x2's register at `address`.
fn register(address: u8) -> &'static Register {
    BQ769X2.register(address).expect("the map has it")
}

/// The units, type and access of `register`, as Table 12-1 writes them.
fn row(register: &Register) -> String {
    let (unit, letter) = match &register.value {
        Value::Bits(_) => ("Hex", 'H'),
        Value::Number(scale) => {
            assert!(scale.signed, "{}", register.name);
            let unit = match (scale.unit, scale.times, scale.plus, scale.decimals) {
                ("V", 1, 0, 3) => "mV",
                ("°C", 10, -27_315, 2) => "0.1 K",
                (chosen @ ("userV" | "userA"), 1, 0, 0) => chosen,
                other => panic!("{}: {other:?}", register.name),
            };
            (unit, 'I')
        }
    };
    let bytes = register.width.takes();
    let access = if register.access == Access::Read { "R" } else { "R/W" };
    format!("{unit} {letter}{bytes} {access}")
}

/// The bits of `register` as the manual draws them.
fn bit_row(register: &Register) -> String {
    let count = match register.width {
        Width::Byte => 8,
        Width::Word => 16,
    };
    let names = (0..count).rev().map(|bit| {
        let field = register.fields().iter().find(|field| (field.low..=field.high).contains(&bit));
        match field {
            None => "-".to_owned(),
            Some(field) if field.is_one_bit() => field.name.to_owned(),
            Some(field) => format!("{}{}", field.name, bit - field.low),
        }
    });
    names.collect::<Vec<_>>().join(" ")
}

#[test]
fn the_registers_are_those_of_table_12_1() {
    for (address, name, manual) in DIRECT_COMMANDS {
        let register = register(*address);
        assert_eq!(register.name, *name);
        // section 12.2.1: "it is not recommended for customers to write to it"
        let expected = if *address == 0 { "Hex H2 R" } else { *manual };
        assert_eq!(row(register), expected, "{name}");
    }
    assert_eq!(BQ769X2.registers.len(), DIRECT_COMMANDS.len());
}

#[test]
fn every_bit_is_where_chapter_12_2_draws_it() {
    for (name, manual) in BITS {
        let register = BQ769X2.registers.iter().find(|register| register.name == *name).expect("in the map");
        assert_eq!(bit_row(register), *manual, "{name}");
    }
    let with_bits = BQ769X2.registers.iter().filter(|register| !register.fields().is_empty());
    assert_eq!(with_bits.count(), BITS.len());
}

#[test]
fn the_subcommands_are_those_of_tables_12_22_and_12_23() {
    let mut manual: Vec<&str> = COMMAND_ONLY.split(", ").chain(WITH_DATA.split(", ")).collect();
    manual.sort_unstable();
    let line = |command: &Command| format!("{:04x} {}", command.number, command.name);
    let map: Vec<String> = BQ769X2.commands.iter().map(line).collect();
    assert_eq!(map, manual);
}

#[test]
fn the_address_is_the_one_of_section_9_2() {
    // page 74: "set by default as 0x10 (write), 0x11 (read)"
    assert_eq!(BQ769X2.address, 0x10 >> 1);
}

#[test]
fn a_cell_reads_the_voltages_of_section_4_1() {
    // page 17: the range is -0.2 V to 5.5 V; a cell above it may read -6.06 V. Low byte first, section 3.3.2
    let cell = register(0x14);
    let text = |millivolts: i16| cell.text(cell.from_bus(&millivolts.to_le_bytes()).expect("two bytes"));
    assert_eq!(text(5500), "5.500 V");
    assert_eq!(text(-200), "-0.200 V");
    assert_eq!(text(-6060), "-6.060 V");
}

#[test]
fn a_current_spans_the_range_of_section_4_3() {
    // page 20: -32768 to +32767 userA
    let current = register(0x3a);
    assert_eq!(current.text(0x8000), "-32768 userA");
    assert_eq!(current.text(0x7fff), "32767 userA");
}

#[test]
fn the_security_state_reads_as_table_12_17_says() {
    let sec = register(0x12).fields().iter().find(|field| field.name == "SEC").expect("a field");
    let said = [0x0000, 0x0100, 0x0200, 0x0300].map(|raw| sec.value_text(raw));
    assert_eq!(said, ["not initialized", "FULLACCESS", "UNSEALED", "SEALED"]);
}

#[test]
fn bit_8_of_the_alarm_registers_is_reserved() {
    // section 3.1, page 14: bits denoted RSVD_0 should only be written as 0
    assert_eq!(register(0x62).known_bits(), 0xfeff);
    assert_eq!(register(0x66).known_bits(), 0xfeff);
    assert_eq!(register(0x66).text(0x0102), "ADSCAN, reserved bits 0x0100");
}
