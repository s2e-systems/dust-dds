use super::writer_proxy::RtpsWriterProxy;
use crate::{
    rtps::{
        cache_change::CacheChangeRead,
        types::{ReliabilityKind, SequenceNumber, WriterProxy},
    },
    transport::types::Guid,
};
use alloc::vec::Vec;

pub struct RtpsStatefulReader {
    guid: Guid,
    matched_writers: Vec<RtpsWriterProxy>,
    reliability: ReliabilityKind,
}

impl RtpsStatefulReader {
    pub const fn new(guid: Guid, reliability: ReliabilityKind) -> Self {
        Self {
            guid,
            matched_writers: Vec::new(),
            reliability,
        }
    }

    pub const fn guid(&self) -> Guid {
        self.guid
    }

    pub fn is_change_available(&self, change: &CacheChangeRead) -> bool {
        self.matched_writers
            .iter()
            .find(|wp| wp.remote_writer_guid() == change.writer_guid)
            .is_none_or(|wp| change.sequence_number <= wp.available_changes_max())
    }

    /// Adds or replaces a matched writer proxy. Returns the previous
    /// `available_changes_max` if an existing proxy was replaced.
    #[must_use]
    pub fn add_matched_writer(&mut self, writer_proxy: &WriterProxy) -> Option<SequenceNumber> {
        let rtps_writer_proxy = RtpsWriterProxy::new(
            writer_proxy.remote_writer_guid,
            &writer_proxy.unicast_locator_list,
            &writer_proxy.multicast_locator_list,
            writer_proxy.remote_group_entity_id,
            writer_proxy.reliability_kind,
        );
        if let Some(wp) = self
            .matched_writers
            .iter_mut()
            .find(|wp| wp.remote_writer_guid() == writer_proxy.remote_writer_guid)
        {
            let avail = wp.available_changes_max();
            *wp = rtps_writer_proxy;
            Some(avail)
        } else {
            self.matched_writers.push(rtps_writer_proxy);
            None
        }
    }

    /// Removes a matched writer proxy. Returns its `available_changes_max`
    /// if a proxy was removed.
    #[must_use]
    pub fn delete_matched_writer(&mut self, writer_guid: Guid) -> Option<SequenceNumber> {
        let avail = self
            .matched_writer(writer_guid)
            .map(|wp| wp.available_changes_max());
        self.matched_writers
            .retain(|writer_proxy| writer_proxy.remote_writer_guid() != writer_guid);
        avail
    }

    pub fn matched_writer_lookup(&mut self, a_writer_guid: Guid) -> Option<&mut RtpsWriterProxy> {
        self.matched_writers
            .iter_mut()
            .find(|x| x.remote_writer_guid() == a_writer_guid)
    }

    pub fn matched_writers(&self) -> &[RtpsWriterProxy] {
        &self.matched_writers
    }

    pub fn matched_writers_mut(&mut self) -> &mut [RtpsWriterProxy] {
        &mut self.matched_writers
    }

    pub fn matched_writer(&self, a_writer_guid: Guid) -> Option<&RtpsWriterProxy> {
        self.matched_writers
            .iter()
            .find(|x| x.remote_writer_guid() == a_writer_guid)
    }

    pub fn reliability(&self) -> ReliabilityKind {
        self.reliability
    }
}

// The methods in this impl block are not defined by the standard
impl RtpsStatefulReader {
    pub fn is_historical_data_received(&self) -> bool {
        !self
            .matched_writers
            .iter()
            .any(|p| !p.is_historical_data_received())
    }
}
