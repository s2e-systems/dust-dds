use super::writer_proxy::RtpsWriterProxy;
use crate::{
    rtps::{
        cache_change::CacheChangeRead,
        types::{ReliabilityKind, WriterProxy},
    },
    rtps_messages::{
        submessages::{data::DataSubmessage, data_frag::DataFragSubmessage},
        types::Time,
    },
    transport::{
        interface::RtpsParticipant,
        types::{Guid, GuidPrefix},
    },
};
use alloc::vec::Vec;

pub struct RtpsStatefulReader {
    guid: Guid,
    /// History cache of changes received by this reader (including out-of-order changes
    /// buffered above a writer proxy's `available_changes_max`).
    changes: Vec<CacheChangeRead>,
    matched_writers: Vec<RtpsWriterProxy>,
    reliability: ReliabilityKind,
}

impl RtpsStatefulReader {
    pub const fn new(guid: Guid, reliability: ReliabilityKind) -> Self {
        Self {
            guid,
            changes: Vec::new(),
            matched_writers: Vec::new(),
            reliability,
        }
    }

    pub const fn guid(&self) -> Guid {
        self.guid
    }

    fn is_change_available(&self, change: &CacheChangeRead) -> bool {
        self.matched_writers
            .iter()
            .find(|wp| wp.remote_writer_guid() == change.writer_guid)
            .is_none_or(|wp| change.sequence_number <= wp.available_changes_max())
    }

    fn insert_change(changes: &mut Vec<CacheChangeRead>, change: CacheChangeRead) {
        if let Some(pos) = changes.iter().position(|c| {
            c.writer_guid == change.writer_guid && c.sequence_number > change.sequence_number
        }) {
            changes.insert(pos, change);
        } else {
            changes.push(change);
        }
    }

    pub fn add_matched_writer(&mut self, writer_proxy: &WriterProxy) {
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
            let guid = writer_proxy.remote_writer_guid;
            self.changes
                .retain(|c| c.writer_guid != guid || c.sequence_number <= avail);
            *wp = rtps_writer_proxy;
        } else {
            self.matched_writers.push(rtps_writer_proxy);
        }
    }

    pub fn delete_matched_writer(&mut self, writer_guid: Guid) {
        if let Some(wp) = self.matched_writer(writer_guid) {
            let avail = wp.available_changes_max();
            self.changes
                .retain(|c| c.writer_guid != writer_guid || c.sequence_number <= avail);
        }
        self.matched_writers
            .retain(|writer_proxy| writer_proxy.remote_writer_guid() != writer_guid)
    }

    pub fn has_available_changes(&self) -> bool {
        self.changes.iter().any(|c| self.is_change_available(c))
    }

    pub fn available_changes(&self) -> impl Iterator<Item = &CacheChangeRead> {
        self.changes.iter().filter(|c| self.is_change_available(c))
    }

    pub fn available_changes_from(&self, start: usize) -> impl Iterator<Item = &CacheChangeRead> {
        self.changes
            .get(start..)
            .unwrap_or(&[])
            .iter()
            .filter(|c| self.is_change_available(c))
    }

    pub fn changes_len(&self) -> usize {
        self.changes.len()
    }

    pub fn get_available_change(&self, index: usize) -> Option<&CacheChangeRead> {
        let change = self.changes.get(index)?;
        self.is_change_available(change).then_some(change)
    }

    pub fn remove_change(&mut self, index: usize) -> CacheChangeRead {
        self.changes.remove(index)
    }

    pub fn pop_available_change(&mut self) -> Option<CacheChangeRead> {
        let pos = self
            .changes
            .iter()
            .position(|c| self.is_change_available(c))?;
        Some(self.changes.remove(pos))
    }

    pub fn clear_available_changes(&mut self) {
        let matched_writers = &self.matched_writers;
        self.changes.retain(|c| {
            matched_writers
                .iter()
                .find(|wp| wp.remote_writer_guid() == c.writer_guid)
                .is_some_and(|wp| c.sequence_number > wp.available_changes_max())
        });
    }

    pub fn retain_available_changes<F>(&mut self, mut f: F)
    where
        F: FnMut(&CacheChangeRead) -> bool,
    {
        let matched_writers = &self.matched_writers;
        self.changes.retain(|c| {
            let is_available = matched_writers
                .iter()
                .find(|wp| wp.remote_writer_guid() == c.writer_guid)
                .is_none_or(|wp| c.sequence_number <= wp.available_changes_max());
            !is_available || f(c)
        });
    }

    pub fn matched_writer_lookup(&mut self, a_writer_guid: Guid) -> Option<&mut RtpsWriterProxy> {
        self.matched_writers
            .iter_mut()
            .find(|x| x.remote_writer_guid() == a_writer_guid)
    }

    pub fn matched_writers(&self) -> &[RtpsWriterProxy] {
        &self.matched_writers
    }

    pub fn matched_writer(&self, a_writer_guid: Guid) -> Option<&RtpsWriterProxy> {
        self.matched_writers
            .iter()
            .find(|x| x.remote_writer_guid() == a_writer_guid)
    }

    pub fn reliability(&self) -> ReliabilityKind {
        self.reliability
    }

    pub fn on_data_submessage(
        &mut self,
        data_submessage: &DataSubmessage<'_>,
        source_guid_prefix: GuidPrefix,
        source_timestamp: Option<Time>,
    ) {
        let writer_guid = Guid::new(source_guid_prefix, data_submessage.writer_id());
        let sequence_number = data_submessage.writer_sn();
        if let Some(writer_proxy) = self
            .matched_writers
            .iter_mut()
            .find(|x| x.remote_writer_guid() == writer_guid)
        {
            match self.reliability {
                ReliabilityKind::BestEffort => {
                    let expected_seq_num = writer_proxy.available_changes_max() + 1;
                    if sequence_number >= expected_seq_num {
                        if sequence_number > expected_seq_num {
                            writer_proxy.lost_changes_update(sequence_number);
                        }
                        writer_proxy.received_change_set(sequence_number);

                        if let Ok(change) = CacheChangeRead::try_from_data_submessage(
                            data_submessage,
                            source_guid_prefix,
                            source_timestamp,
                        ) {
                            Self::insert_change(&mut self.changes, change);
                        }
                    }
                }
                ReliabilityKind::Reliable => {
                    if writer_proxy.can_accept_change(sequence_number) {
                        writer_proxy.received_change_set(sequence_number);

                        if let Ok(change) = CacheChangeRead::try_from_data_submessage(
                            data_submessage,
                            source_guid_prefix,
                            source_timestamp,
                        ) {
                            Self::insert_change(&mut self.changes, change);
                        }
                    }
                }
            }
        }
    }

    pub fn on_data_frag_submessage(
        &mut self,
        data_frag_submessage: &DataFragSubmessage,
        source_guid_prefix: GuidPrefix,
        source_timestamp: Option<Time>,
    ) {
        let writer_guid = Guid::new(source_guid_prefix, data_frag_submessage.writer_id());
        let sequence_number = data_frag_submessage.writer_sn();
        if let Some(writer_proxy) = self
            .matched_writers
            .iter_mut()
            .find(|x| x.remote_writer_guid() == writer_guid)
        {
            let accepted = match self.reliability {
                ReliabilityKind::BestEffort => {
                    let expected_seq_num = writer_proxy.available_changes_max() + 1;
                    sequence_number >= expected_seq_num
                }
                ReliabilityKind::Reliable => writer_proxy.can_accept_change(sequence_number),
            };

            if accepted {
                writer_proxy.push_data_frag(data_frag_submessage.clone());

                if let Some(change) =
                    writer_proxy.reconstruct_data_from_frag(sequence_number, source_timestamp)
                {
                    if self.reliability == ReliabilityKind::BestEffort
                        && sequence_number > writer_proxy.available_changes_max() + 1
                    {
                        writer_proxy.lost_changes_update(sequence_number);
                    }
                    writer_proxy.received_change_set(sequence_number);
                    Self::insert_change(&mut self.changes, change);
                }
            }
        };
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

    pub fn write_message(&mut self, transport: &mut impl RtpsParticipant) {
        for writer_proxy in &mut self.matched_writers {
            writer_proxy.write_message(&self.guid, transport);
        }
    }
}
