use unifs_types::ChangeRecordHeader;

use crate::error::Error;

pub trait ProjectionPort {
    fn apply_record(&mut self, record: &ChangeRecordHeader) -> Result<(), Error>;

    fn rebuild(&mut self) -> Result<(), Error>;
}

pub fn apply_winner(
    port: &mut dyn ProjectionPort,
    record: &ChangeRecordHeader,
) -> Result<(), Error> {
    port.apply_record(record)
}

pub fn rebuild_projection(port: &mut dyn ProjectionPort) -> Result<(), Error> {
    port.rebuild()
}
