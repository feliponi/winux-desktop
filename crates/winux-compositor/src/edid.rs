//! What a monitor says about itself.

/// From the first block, which every monitor has.
#[derive(Debug, PartialEq)]
pub struct Edid {
    /// Three letters, given to each company.
    pub maker: String,
    pub product: u16,
    /// Often missing, which is 0.
    pub serial: u32,
    /// For people, such as `MF27X3`.
    pub model: Option<String>,
}

impl Edid {
    pub fn parse(data: &[u8]) -> Option<Self> {
        let data = data.get(..128)?;
        if data[..8] != [0, 255, 255, 255, 255, 255, 255, 0] {
            return None;
        }
        let maker = u16::from_be_bytes([data[8], data[9]]);
        let letter = |shift: u16| char::from(b'@' + (maker >> shift & 31) as u8);
        // Four descriptions of 18 bytes. The one that starts like this is the name.
        let model = data[54..126].chunks_exact(18).find_map(|part| {
            let text = part.strip_prefix(&[0, 0, 0, 0xfc, 0])?;
            let text = text.iter().map(|&byte| char::from(byte)).filter(|it| !it.is_control());
            Some(text.collect::<String>().trim().to_string()).filter(|text| !text.is_empty())
        });
        Some(Self {
            maker: [letter(10), letter(5), letter(0)].iter().collect(),
            product: u16::from_le_bytes([data[10], data[11]]),
            serial: u32::from_le_bytes([data[12], data[13], data[14], data[15]]),
            model,
        })
    }

    /// The same for the same monitor, whichever socket it is plugged into.
    pub fn name(&self) -> String {
        match self.serial {
            0 => format!("{} {:04x}", self.maker, self.product),
            serial => format!("{} {:04x} {serial}", self.maker, self.product),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Edid;

    #[test]
    fn a_monitor_tells_its_name() {
        let mut data = vec![0; 128];
        data[..12].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0, 0x60, 0xa3, 0x24, 0x17]);
        data[72..85].copy_from_slice(b"\0\0\0\xfc\0MF27X3\n ");
        let edid = Edid::parse(&data).unwrap();
        assert_eq!((edid.name().as_str(), edid.model.as_deref()), ("XEC 1724", Some("MF27X3")));
        data[12] = 7;
        assert_eq!(Edid::parse(&data).unwrap().name(), "XEC 1724 7");
        assert_eq!(Edid::parse(&data[..100]), None);
        assert_eq!(Edid::parse(&[1; 128]), None);
    }
}
