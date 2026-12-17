use crate::{
    rtps::{
        cache_change::CacheChangeWrite, stateful_writer::RtpsStatefulWriter,
        stateless_writer::RtpsStatelessWriter, types::SequenceNumber,
    },
    transport::types::Guid,
};

pub trait RtpsWriter {
    fn guid(&self) -> Guid;
    fn add_change(&mut self, cache_change: CacheChangeWrite);
    fn remove_change(&mut self, sequence_number: SequenceNumber);
    fn is_change_acknowledged(&self, sequence_number: SequenceNumber) -> bool;
}

impl RtpsWriter for RtpsStatefulWriter {
    fn guid(&self) -> Guid {
        self.guid()
    }

    fn add_change(&mut self, cache_change: CacheChangeWrite) {
        self.add_change(cache_change)
    }

    fn remove_change(&mut self, sequence_number: SequenceNumber) {
        self.remove_change(sequence_number)
    }

    fn is_change_acknowledged(&self, sequence_number: SequenceNumber) -> bool {
        self.is_change_acknowledged(sequence_number)
    }
}

impl RtpsWriter for RtpsStatelessWriter {
    fn guid(&self) -> Guid {
        self.guid()
    }

    fn add_change(&mut self, cache_change: CacheChangeWrite) {
        self.add_change(cache_change)
    }

    fn remove_change(&mut self, sequence_number: SequenceNumber) {
        self.remove_change(sequence_number)
    }

    fn is_change_acknowledged(&self, _sequence_number: SequenceNumber) -> bool {
        true
    }
}
