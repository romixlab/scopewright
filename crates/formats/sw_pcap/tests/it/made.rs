//! Captures written by the tests, in either byte order.

/// Writes numbers in one byte order.
#[derive(Clone, Copy)]
pub struct Order(pub bool);

impl Order {
    pub const BIG: Self = Self(true);
    pub const LITTLE: Self = Self(false);

    pub fn u16(self, value: u16) -> [u8; 2] {
        if self.0 { value.to_be_bytes() } else { value.to_le_bytes() }
    }

    pub fn u32(self, value: u32) -> [u8; 4] {
        if self.0 { value.to_be_bytes() } else { value.to_le_bytes() }
    }

    /// `values` one after another.
    pub fn all(self, values: &[u32]) -> Vec<u8> {
        values.iter().flat_map(|value| self.u32(*value)).collect()
    }

    /// The header of a pcap file with `magic` and packets of `link`.
    pub fn pcap(self, magic: u32, link: u32) -> Vec<u8> {
        let mut file = self.u32(magic).to_vec();
        file.extend(self.u16(2));
        file.extend(self.u16(4));
        file.extend(self.all(&[0, 0, 65_535, link]));
        file
    }

    /// A packet of a pcap file, `length` long on the wire.
    pub fn record(self, (seconds, fraction): (u32, u32), length: u32, data: &[u8]) -> Vec<u8> {
        let mut record = self.all(&[seconds, fraction, data.len() as u32, length]);
        record.extend(data);
        record
    }

    /// A block of a pcapng file.
    pub fn block(self, kind: u32, body: &[u8]) -> Vec<u8> {
        let body_len = body.len().next_multiple_of(4);
        let total = self.u32(body_len as u32 + 12);
        let mut block = [self.u32(kind), total].concat();
        block.extend(body);
        block.resize(8 + body_len, 0);
        block.extend(total);
        block
    }

    /// The block a section of version 1.0 begins with.
    pub fn section(self) -> Vec<u8> {
        self.section_of((1, 0))
    }

    /// The block a section of `version` begins with, major first.
    pub fn section_of(self, version: (u16, u16)) -> Vec<u8> {
        let mut body = self.u32(0x1a2b_3c4d).to_vec();
        body.extend(self.u16(version.0));
        body.extend(self.u16(version.1));
        // the section does not say how long it is
        body.extend(self.all(&[u32::MAX, u32::MAX]));
        self.block(0x0a0d_0d0a, &body)
    }

    /// The block of an interface of link type `link` that keeps `snap` bytes, with `options`.
    pub fn interface(self, link: u16, snap: u32, options: &[(u16, &[u8])]) -> Vec<u8> {
        let mut body = [self.u16(link), self.u16(0)].concat();
        body.extend(self.u32(snap));
        for (kind, value) in options {
            body.extend(self.u16(*kind));
            body.extend(self.u16(value.len() as u16));
            body.extend(*value);
            body.resize(body.len().next_multiple_of(4), 0);
        }
        body.extend(self.u32(0));
        self.block(1, &body)
    }

    /// The block of a packet, `length` long on the wire.
    pub fn packet(self, (interface, steps): (u32, u64), length: u32, data: &[u8]) -> Vec<u8> {
        let mut body = self.all(&[interface, (steps >> 32) as u32, steps as u32, data.len() as u32, length]);
        body.extend(data);
        self.block(6, &body)
    }

    /// The obsolete block of a packet, before which 7 were dropped.
    pub fn old_packet(self, (interface, steps): (u16, u64), length: u32, data: &[u8]) -> Vec<u8> {
        let mut body = [self.u16(interface), self.u16(7)].concat();
        body.extend(self.all(&[(steps >> 32) as u32, steps as u32, data.len() as u32, length]));
        body.extend(data);
        self.block(2, &body)
    }

    /// The block of a packet that says neither its time nor its interface.
    pub fn simple_packet(self, length: u32, data: &[u8]) -> Vec<u8> {
        let mut body = self.u32(length).to_vec();
        body.extend(data);
        self.block(3, &body)
    }
}
