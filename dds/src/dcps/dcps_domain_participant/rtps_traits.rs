use crate::{
    rtps::{
        stateful_writer::RtpsStatefulWriter, stateless_writer::RtpsStatelessWriter,
        types::SequenceNumber,
    },
    transport::types::Guid,
};

pub trait RtpsWriter {
    fn guid(&self) -> Guid;
    fn is_change_acknowledged(&self, sequence_number: SequenceNumber) -> bool;
}

impl RtpsWriter for RtpsStatefulWriter {
    fn guid(&self) -> Guid {
        self.guid()
    }

    fn is_change_acknowledged(&self, sequence_number: SequenceNumber) -> bool {
        self.is_change_acknowledged(sequence_number)
    }
}

impl RtpsWriter for RtpsStatelessWriter {
    fn guid(&self) -> Guid {
        self.guid()
    }

    fn is_change_acknowledged(&self, _sequence_number: SequenceNumber) -> bool {
        true
    }
}
