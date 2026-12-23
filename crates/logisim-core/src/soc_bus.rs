use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SocBusAccessWidth {
    Byte = 1,
    HalfWord = 2,
    Word = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum SocBusError {
    NoError = 0,
    NoResponse = 1,
    NoSlaves = 2,
    MultipleSlaves = 3,
    NonAtomicReadWrite = 4,
    NoSocBusConnected = 5,
    MisalignedAddress = 6,
    AccessTypeNotSupported = 7,
    ReadOnlyAccess = 8,
    WriteOnlyAccess = 9,
    RegisterDoesNotExist = 10,
}

impl SocBusError {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NoError => "No error",
            Self::NoResponse => "No slave responded to address",
            Self::NoSlaves => "No slaves connected to bus",
            Self::MultipleSlaves => "Multiple slaves responded to address",
            Self::NonAtomicReadWrite => "Simultaneous read and write without atomic flag",
            Self::NoSocBusConnected => "No SoC bus connected",
            Self::MisalignedAddress => "Misaligned address",
            Self::AccessTypeNotSupported => "Access type not supported",
            Self::ReadOnlyAccess => "Write to read-only register",
            Self::WriteOnlyAccess => "Read from write-only register",
            Self::RegisterDoesNotExist => "Register does not exist",
        }
    }
}

/// Bus transaction matching `com.cburch.logisim.soc.data.SocBusTransaction`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SocBusTransaction {
    pub address: u32,
    pub write_data: u32,
    pub read_data: u32,
    pub is_read: bool,
    pub is_write: bool,
    pub is_atomic: bool,
    pub access: SocBusAccessWidth,
    pub master: String,
    pub slave: String,
    pub error: SocBusError,
    pub hidden: bool,
}

impl SocBusTransaction {
    pub fn read(address: u32, access: SocBusAccessWidth, master: impl Into<String>) -> Self {
        Self {
            address,
            write_data: 0,
            read_data: 0,
            is_read: true,
            is_write: false,
            is_atomic: false,
            access,
            master: master.into(),
            slave: String::new(),
            error: SocBusError::NoError,
            hidden: false,
        }
    }

    pub fn write(
        address: u32,
        write_data: u32,
        access: SocBusAccessWidth,
        master: impl Into<String>,
    ) -> Self {
        Self {
            address,
            write_data,
            read_data: 0,
            is_read: false,
            is_write: true,
            is_atomic: false,
            access,
            master: master.into(),
            slave: String::new(),
            error: SocBusError::NoError,
            hidden: false,
        }
    }

    pub fn hidden(mut self) -> Self {
        self.hidden = true;
        self
    }

    #[inline]
    pub fn has_error(&self) -> bool {
        self.error != SocBusError::NoError
    }
}

/// Dispatcher interface allowing SoC masters (`Rv32im`, `Nios2`, `SocDma`) and ELF loader
/// to route transactions across `SocBus`es inside the active `CircuitState`.
pub trait SocBusDispatcher {
    fn dispatch_transaction(&mut self, bus_id: &str, trans: &mut SocBusTransaction);
}
