use super::{
    behavior_types::Duration, message_creator::write_submessages_into_transport,
    reader_proxy::RtpsReaderProxy,
};
use crate::{
    infrastructure::time::Time,
    rtps::{
        cache_change::CacheChangeWrite,
        types::{ChangeKind, DurabilityKind, ReaderProxy, ReliabilityKind, SequenceNumber},
    },
    rtps_messages::{
        submessage_elements::SequenceNumberSet,
        submessages::{
            ack_nack::AckNackSubmessage, gap::GapSubmessage,
            info_destination::InfoDestinationSubmessage, info_timestamp::InfoTimestampSubmessage,
            nack_frag::NackFragSubmessage,
        },
    },
    transport::{
        interface::{RtpsParticipant, Write},
        types::{ENTITYID_UNKNOWN, EntityId, Guid, GuidPrefix},
    },
};
use alloc::vec::Vec;

pub struct RtpsStatefulWriter {
    guid: Guid,
    changes: Vec<CacheChangeWrite>,
    last_added_sequence_number: SequenceNumber,
    matched_readers: Vec<RtpsReaderProxy>,
    heartbeat_period: Duration,
    data_max_size_serialized: usize,
}

impl RtpsStatefulWriter {
    pub fn new(guid: Guid, data_max_size_serialized: usize) -> Self {
        Self {
            guid,
            changes: Vec::new(),
            last_added_sequence_number: 0,
            matched_readers: Vec::new(),
            heartbeat_period: Duration::from_millis(200),
            data_max_size_serialized,
        }
    }

    pub fn guid(&self) -> Guid {
        self.guid
    }

    pub fn data_max_size_serialized(&self) -> usize {
        self.data_max_size_serialized
    }

    pub fn add_change(&mut self, cache_change: CacheChangeWrite) {
        self.last_added_sequence_number = self
            .last_added_sequence_number
            .max(cache_change.sequence_number);
        self.changes.push(cache_change);
    }

    pub fn remove_change(&mut self, sequence_number: SequenceNumber) {
        self.changes
            .retain(|cc| cc.sequence_number != sequence_number);
    }

    pub fn is_change_acknowledged(&self, sequence_number: SequenceNumber) -> bool {
        !self
            .matched_readers
            .iter()
            .filter(|rp| rp.reliability() == ReliabilityKind::Reliable)
            .any(|rp| rp.unacked_changes(Some(sequence_number)))
    }

    pub fn time_until_next_heartbeat(
        &self,
        now: crate::infrastructure::time::Time,
    ) -> Option<crate::infrastructure::time::Duration> {
        if self.changes.is_empty() || self.matched_readers.is_empty() {
            return None;
        }
        let seq_num_max = self.changes.last()?.sequence_number;
        let mut min_time: Option<crate::infrastructure::time::Duration> = None;
        for rp in &self.matched_readers {
            if rp.reliability() == ReliabilityKind::Reliable
                && seq_num_max > rp.highest_acked_seq_num()
            {
                if let Some(d) =
                    rp.time_until_heartbeat(now, self.heartbeat_period.into(), Some(seq_num_max))
                {
                    min_time = Some(min_time.map_or(d, |min| min.min(d)));
                }
            }
        }
        min_time
    }

    pub fn add_matched_reader(&mut self, reader_proxy: ReaderProxy) {
        let first_relevant_sample_seq_num = match reader_proxy.durability_kind {
            DurabilityKind::Volatile => self.last_added_sequence_number + 1,
            DurabilityKind::TransientLocal
            | DurabilityKind::Transient
            | DurabilityKind::Persistent => 1,
        };
        let highest_sent_seq_num = match reader_proxy.reliability_kind {
            ReliabilityKind::BestEffort => 0,
            ReliabilityKind::Reliable => self.last_added_sequence_number,
        };
        let rtps_reader_proxy = RtpsReaderProxy::new(
            reader_proxy.remote_reader_guid,
            reader_proxy.remote_group_entity_id,
            &reader_proxy.unicast_locator_list,
            &reader_proxy.multicast_locator_list,
            reader_proxy.expects_inline_qos,
            true,
            reader_proxy.reliability_kind,
            first_relevant_sample_seq_num,
            reader_proxy.durability_kind,
            highest_sent_seq_num,
        );
        if let Some(rp) = self
            .matched_readers
            .iter_mut()
            .find(|rp| rp.remote_reader_guid() == reader_proxy.remote_reader_guid)
        {
            *rp = rtps_reader_proxy;
        } else {
            self.matched_readers.push(rtps_reader_proxy);
        }
    }

    pub fn delete_matched_reader(&mut self, reader_guid: Guid) {
        self.matched_readers
            .retain(|reader_proxy| reader_proxy.remote_reader_guid() != reader_guid);
    }

    pub fn write_message(&mut self, transport_participant: &mut impl RtpsParticipant, now: Time) {
        if self.changes.is_empty() || self.matched_readers.is_empty() {
            return;
        }
        for reader_proxy in &mut self.matched_readers {
            reader_proxy.write_message(
                self.guid.entity_id(),
                &self.changes,
                self.data_max_size_serialized,
                self.heartbeat_period,
                transport_participant,
                now,
                self.guid.prefix(),
            )
        }
    }

    /// Process the received AckNack RTPS submessage. This method return an Option indicating the sequence number of the acknowledged change
    /// or None if no change has been acknowledged.
    pub fn on_acknack_submessage_received(
        &mut self,
        acknack_submessage: &AckNackSubmessage,
        source_guid_prefix: GuidPrefix,
    ) -> Option<SequenceNumber> {
        if &self.guid.entity_id() == acknack_submessage.writer_id() {
            let reader_guid = Guid::new(source_guid_prefix, *acknack_submessage.reader_id());

            if let Some(reader_proxy) = self
                .matched_readers
                .iter_mut()
                .find(|x| x.remote_reader_guid() == reader_guid)
            {
                if reader_proxy.reliability() == ReliabilityKind::Reliable
                    && acknack_submessage.count() > reader_proxy.last_received_acknack_count()
                {
                    let acked_changes = acknack_submessage.reader_sn_state().base() - 1;
                    reader_proxy.acked_changes_set(acked_changes);
                    reader_proxy.requested_changes_set(acknack_submessage.reader_sn_state().set());

                    reader_proxy.set_last_received_acknack_count(acknack_submessage.count());

                    let is_preemptive = acknack_submessage.reader_sn_state().base() <= 0
                        || (acknack_submessage.reader_sn_state().base() == 1
                            && reader_proxy.highest_acked_seq_num() == 0
                            && acknack_submessage.reader_sn_state().set().next().is_none());
                    if is_preemptive {
                        reader_proxy.heartbeat_machine().reset_heartbeat_time();
                    }

                    return Some(acked_changes);
                }
            }
        }
        None
    }

    pub fn on_nack_frag_submessage_received(
        &mut self,
        nackfrag_submessage: &NackFragSubmessage,
        source_guid_prefix: GuidPrefix,
    ) {
        let reader_guid = Guid::new(source_guid_prefix, nackfrag_submessage.reader_id());

        if let Some(reader_proxy) = self
            .matched_readers
            .iter_mut()
            .find(|x| x.remote_reader_guid() == reader_guid)
        {
            if reader_proxy.reliability() == ReliabilityKind::Reliable
                && nackfrag_submessage.count() > reader_proxy.last_received_nack_frag_count()
            {
                reader_proxy.set_last_received_nack_frag_count(nackfrag_submessage.count());
                let change_seq_num = nackfrag_submessage.writer_sn();
                let frag_iter =
                    core::iter::once(nackfrag_submessage.fragment_number_state().base())
                        .chain(nackfrag_submessage.fragment_number_state().set());
                reader_proxy.requested_fragments_set(change_seq_num, frag_iter);
            }
        }
    }

    pub fn changes(&self) -> &[CacheChangeWrite] {
        &self.changes
    }

    pub fn changes_mut(&mut self) -> &mut Vec<CacheChangeWrite> {
        &mut self.changes
    }
}

impl RtpsReaderProxy {
    #[allow(clippy::too_many_arguments)]
    fn write_message(
        &mut self,
        writer_id: EntityId,
        changes: &[CacheChangeWrite],
        data_max_size_serialized: usize,
        heartbeat_period: Duration,
        transport: &mut impl RtpsParticipant,
        now: Time,
        guid_prefix: GuidPrefix,
    ) {
        match self.reliability() {
            ReliabilityKind::BestEffort => self.write_message_best_effort(
                writer_id,
                changes,
                data_max_size_serialized,
                transport,
                guid_prefix,
            ),
            ReliabilityKind::Reliable => self.write_message_reliable(
                writer_id,
                changes,
                data_max_size_serialized,
                heartbeat_period,
                transport,
                now,
                guid_prefix,
            ),
        }
    }

    fn write_message_best_effort(
        &mut self,
        writer_id: EntityId,
        changes: &[CacheChangeWrite],
        data_max_size_serialized: usize,
        transport_participant: &mut impl RtpsParticipant,
        guid_prefix: GuidPrefix,
    ) {
        // a_change_seq_num := the_reader_proxy.next_unsent_change();
        // a_change := the_writer.writer_cache.get_change(a_change_seq_num );
        // if ( DDS_FILTER(the_reader_proxy, a_change) ) {
        //      DATA = new DATA(a_change);
        //      IF (the_reader_proxy.expectsInlineQos) {
        //          DATA.inlineQos := the_rtps_writer.related_dds_writer.qos;
        //          DATA.inlineQos += a_change.inlineQos;
        //      }
        //      DATA.readerId := the_reader_proxy.remoteReaderGuid.entityId;
        //      send DATA;
        // }
        // the_reader_proxy.highest_sent_seq_num := a_change_seq_num;
        while let Some(next_unsent_change_seq_num) = self.next_unsent_change(changes) {
            if let Some(cache_change) = changes.iter().find(|cc| {
                cc.sequence_number == next_unsent_change_seq_num
                    && next_unsent_change_seq_num >= self.first_relevant_sample_seq_num()
            }) {
                let number_of_fragments = cache_change
                    .data_value
                    .len()
                    .div_ceil(data_max_size_serialized);

                let info_dst = InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());

                let info_timestamp =
                    InfoTimestampSubmessage::new(false, cache_change.source_timestamp.into());
                // Either send a DATAFRAG submessages or send a single DATA submessage
                if number_of_fragments > 1 {
                    for fragment_number in 0..number_of_fragments {
                        let reader_id = self.remote_reader_guid().entity_id();

                        let data_frag = cache_change.as_data_frag_submessage(
                            reader_id,
                            writer_id,
                            data_max_size_serialized,
                            fragment_number,
                        );
                        let mut writer = transport_participant.writer(self.unicast_locator_list());
                        write_submessages_into_transport(
                            &[&info_dst, &info_timestamp, &data_frag],
                            guid_prefix,
                            &mut writer,
                        );
                        writer.flush();
                    }
                } else {
                    let data_submessage = cache_change
                        .as_data_submessage(self.remote_reader_guid().entity_id(), writer_id);

                    let mut writer = transport_participant.writer(self.unicast_locator_list());
                    write_submessages_into_transport(
                        &[&info_dst, &info_timestamp, &data_submessage],
                        guid_prefix,
                        &mut writer,
                    );
                    writer.flush();
                }
            }

            self.set_highest_sent_seq_num(next_unsent_change_seq_num);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn write_message_reliable(
        &mut self,
        writer_id: EntityId,
        changes: &[CacheChangeWrite],
        data_max_size_serialized: usize,
        heartbeat_period: Duration,
        transport_participant: &mut impl RtpsParticipant,
        now: Time,
        guid_prefix: GuidPrefix,
    ) {
        let seq_num_min = changes.first().map(|cc| cc.sequence_number);
        let seq_num_max = changes.last().map(|cc| cc.sequence_number);
        // Top part of the state machine - Figure 8.19 RTPS standard
        if self.unsent_changes(changes) {
            while let Some(next_unsent_change_seq_num) = self.next_unsent_change(changes) {
                if next_unsent_change_seq_num > self.highest_sent_seq_num() + 1 {
                    let gap_start_sequence_number = self.highest_sent_seq_num() + 1;
                    let gap_end_sequence_number = next_unsent_change_seq_num - 1;
                    let gap_submessage = GapSubmessage::new(
                        self.remote_reader_guid().entity_id(),
                        writer_id,
                        gap_start_sequence_number,
                        SequenceNumberSet::new(gap_end_sequence_number + 1, []),
                    );
                    let info_dst =
                        InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());
                    {
                        let mut writer = transport_participant.writer(self.unicast_locator_list());
                        write_submessages_into_transport(
                            &[&info_dst, &gap_submessage],
                            guid_prefix,
                            &mut writer,
                        );
                        writer.flush();
                    }
                    self.set_highest_sent_seq_num(gap_end_sequence_number);
                }

                if let Some(cache_change) = changes.iter().find(|cc| {
                    cc.sequence_number == next_unsent_change_seq_num
                        && next_unsent_change_seq_num >= self.first_relevant_sample_seq_num()
                }) {
                    let number_of_fragments = cache_change
                        .data_value
                        .len()
                        .div_ceil(data_max_size_serialized);

                    // Either send a DATAFRAG submessages or send a single DATA submessage
                    if number_of_fragments > 1 && cache_change.inline_qos.kind == ChangeKind::Alive
                    {
                        for fragment_number in 0..number_of_fragments {
                            let reader_id = self.remote_reader_guid().entity_id();
                            let data_frag = cache_change.as_data_frag_submessage(
                                reader_id,
                                writer_id,
                                data_max_size_serialized,
                                fragment_number,
                            );

                            let info_dst =
                                InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());
                            let info_timestamp = InfoTimestampSubmessage::new(
                                false,
                                cache_change.source_timestamp.into(),
                            );

                            let heartbeat = if fragment_number == number_of_fragments - 1 {
                                let first_sn = seq_num_min
                                    .unwrap_or(1)
                                    .max(self.first_relevant_sample_seq_num());
                                let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
                                Some(self.heartbeat_machine().generate_new_heartbeat(
                                    writer_id, first_sn, last_sn, now, false,
                                ))
                            } else {
                                None
                            };
                            let mut writer =
                                transport_participant.writer(self.unicast_locator_list());
                            if let Some(heartbeat) = &heartbeat {
                                write_submessages_into_transport(
                                    &[&info_dst, &info_timestamp, &data_frag, heartbeat],
                                    guid_prefix,
                                    &mut writer,
                                );
                            } else {
                                write_submessages_into_transport(
                                    &[&info_dst, &info_timestamp, &data_frag],
                                    guid_prefix,
                                    &mut writer,
                                );
                            }
                            writer.flush();
                        }
                    } else {
                        let info_dst =
                            InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());

                        let info_timestamp = InfoTimestampSubmessage::new(
                            false,
                            cache_change.source_timestamp.into(),
                        );

                        let data_submessage = cache_change
                            .as_data_submessage(self.remote_reader_guid().entity_id(), writer_id);

                        let first_sn = seq_num_min
                            .unwrap_or(1)
                            .max(self.first_relevant_sample_seq_num());
                        let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
                        let heartbeat = self
                            .heartbeat_machine()
                            .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false);

                        let mut writer = transport_participant.writer(self.unicast_locator_list());
                        write_submessages_into_transport(
                            &[&info_dst, &info_timestamp, &data_submessage, &heartbeat],
                            guid_prefix,
                            &mut writer,
                        );
                        writer.flush();
                    }
                } else {
                    let info_dst =
                        InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());

                    let gap_submessage = GapSubmessage::new(
                        ENTITYID_UNKNOWN,
                        writer_id,
                        next_unsent_change_seq_num,
                        SequenceNumberSet::new(next_unsent_change_seq_num + 1, []),
                    );

                    let mut writer = transport_participant.writer(self.unicast_locator_list());
                    write_submessages_into_transport(
                        &[&info_dst, &gap_submessage],
                        guid_prefix,
                        &mut writer,
                    );
                    writer.flush();
                }

                self.set_highest_sent_seq_num(next_unsent_change_seq_num);
            }
        } else if !self.unacked_changes(seq_num_max) {
            // Idle
        } else if self
            .heartbeat_machine()
            .is_time_for_heartbeat(now, heartbeat_period.into())
        {
            let first_sn = seq_num_min
                .unwrap_or(1)
                .max(self.first_relevant_sample_seq_num());
            let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
            let heartbeat_submessage = self
                .heartbeat_machine()
                .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false);

            let info_dst = InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());

            let mut writer = transport_participant.writer(self.unicast_locator_list());
            write_submessages_into_transport(
                &[&info_dst, &heartbeat_submessage],
                guid_prefix,
                &mut writer,
            );
            writer.flush();
        }

        // Middle-part of the state-machine - Figure 8.19 RTPS standard
        if !self.requested_changes().is_empty() {
            while let Some(next_requested_change_seq_num) = self.next_requested_change() {
                // "a_change.status := UNDERWAY;" should be done by next_requested_change() as
                // it's not done here to avoid the change being a mutable reference
                // Also the post-condition:
                // a_change BELONGS-TO the_reader_proxy.requested_changes() ) == FALSE
                // should be full-filled by next_requested_change()
                if let Some(cache_change) = changes.iter().find(|cc| {
                    cc.sequence_number == next_requested_change_seq_num
                        && next_requested_change_seq_num >= self.first_relevant_sample_seq_num()
                }) {
                    let number_of_fragments = cache_change
                        .data_value
                        .len()
                        .div_ceil(data_max_size_serialized);

                    // Either send a DATAFRAG submessages or send a single DATA submessage
                    if number_of_fragments > 1 && cache_change.inline_qos.kind == ChangeKind::Alive
                    {
                        for fragment_number in 0..number_of_fragments {
                            let reader_id = self.remote_reader_guid().entity_id();
                            let data_frag = cache_change.as_data_frag_submessage(
                                reader_id,
                                writer_id,
                                data_max_size_serialized,
                                fragment_number,
                            );

                            let info_dst =
                                InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());
                            let info_timestamp = InfoTimestampSubmessage::new(
                                false,
                                cache_change.source_timestamp.into(),
                            );
                            let heartbeat = if fragment_number == number_of_fragments - 1 {
                                let first_sn = seq_num_min
                                    .unwrap_or(1)
                                    .max(self.first_relevant_sample_seq_num());
                                let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
                                Some(self.heartbeat_machine().generate_new_heartbeat(
                                    writer_id, first_sn, last_sn, now, false,
                                ))
                            } else {
                                None
                            };
                            let mut writer =
                                transport_participant.writer(self.unicast_locator_list());
                            if let Some(heartbeat) = &heartbeat {
                                write_submessages_into_transport(
                                    &[&info_dst, &info_timestamp, &data_frag, heartbeat],
                                    guid_prefix,
                                    &mut writer,
                                );
                            } else {
                                write_submessages_into_transport(
                                    &[&info_dst, &info_timestamp, &data_frag],
                                    guid_prefix,
                                    &mut writer,
                                );
                            }
                            writer.flush();
                        }
                    } else {
                        let info_dst =
                            InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());

                        let info_timestamp = InfoTimestampSubmessage::new(
                            false,
                            cache_change.source_timestamp.into(),
                        );

                        let data_submessage = cache_change
                            .as_data_submessage(self.remote_reader_guid().entity_id(), writer_id);

                        let first_sn = seq_num_min
                            .unwrap_or(1)
                            .max(self.first_relevant_sample_seq_num());
                        let last_sn = seq_num_max.unwrap_or(0).max(first_sn - 1);
                        let heartbeat = self
                            .heartbeat_machine()
                            .generate_new_heartbeat(writer_id, first_sn, last_sn, now, false);

                        let mut writer = transport_participant.writer(self.unicast_locator_list());
                        write_submessages_into_transport(
                            &[&info_dst, &info_timestamp, &data_submessage, &heartbeat],
                            guid_prefix,
                            &mut writer,
                        );
                        writer.flush();
                    }
                } else {
                    let info_dst =
                        InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());

                    let gap_submessage = GapSubmessage::new(
                        ENTITYID_UNKNOWN,
                        writer_id,
                        next_requested_change_seq_num,
                        SequenceNumberSet::new(next_requested_change_seq_num + 1, []),
                    );

                    let mut writer = transport_participant.writer(self.unicast_locator_list());
                    write_submessages_into_transport(
                        &[&info_dst, &gap_submessage],
                        guid_prefix,
                        &mut writer,
                    );
                    writer.flush();
                }
            }
        }

        if !self.requested_fragments().is_empty() {
            while let Some((change_seq_num, request_fragment_number)) =
                self.next_requested_fragment()
            {
                if let Some(cache_change) = changes.iter().find(|cc| {
                    cc.sequence_number == change_seq_num
                        && change_seq_num >= self.first_relevant_sample_seq_num()
                }) {
                    let number_of_fragments = cache_change
                        .data_value
                        .len()
                        .div_ceil(data_max_size_serialized);
                    let request_fragment_number = request_fragment_number as usize;
                    if (1..=number_of_fragments).contains(&request_fragment_number)
                        && cache_change.inline_qos.kind == ChangeKind::Alive
                    {
                        let reader_id = self.remote_reader_guid().entity_id();
                        let data_frag = cache_change.as_data_frag_submessage(
                            reader_id,
                            writer_id,
                            data_max_size_serialized,
                            request_fragment_number - 1,
                        );

                        let info_dst =
                            InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());
                        let info_timestamp = InfoTimestampSubmessage::new(
                            false,
                            cache_change.source_timestamp.into(),
                        );

                        let mut writer = transport_participant.writer(self.unicast_locator_list());
                        write_submessages_into_transport(
                            &[&info_dst, &info_timestamp, &data_frag],
                            guid_prefix,
                            &mut writer,
                        );
                        writer.flush();
                    }
                } else {
                    let info_dst =
                        InfoDestinationSubmessage::new(self.remote_reader_guid().prefix());
                    let gap_submessage = GapSubmessage::new(
                        ENTITYID_UNKNOWN,
                        writer_id,
                        change_seq_num,
                        SequenceNumberSet::new(change_seq_num + 1, []),
                    );

                    let mut writer = transport_participant.writer(self.unicast_locator_list());
                    write_submessages_into_transport(
                        &[&info_dst, &gap_submessage],
                        guid_prefix,
                        &mut writer,
                    );
                    writer.flush();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use crate::{
        infrastructure::time::Time,
        rtps_messages::{
            overall_structure::{RtpsMessageRead, RtpsSubmessageReadKind},
            submessage_elements::{FragmentNumberSet, ParameterListWrite},
        },
        transport::{
            interface::{RtpsParticipant, Write},
            types::Locator,
        },
    };

    use super::*;

    #[derive(Debug, PartialEq, Eq)]
    enum RecordedSubmessage {
        DataFrag,
        Data,
        Gap,
        Heartbeat,
        Other,
    }

    struct MockTransportWriter<'a> {
        submessages: &'a Mutex<Vec<RecordedSubmessage>>,
        buffer: Vec<u8>,
    }

    impl<'a> Write for MockTransportWriter<'a> {
        fn write(&mut self, buf: &[u8]) {
            self.buffer.extend_from_slice(buf);
        }
        fn flush(&mut self) {
            if self.buffer.is_empty() {
                return;
            }
            let message = RtpsMessageRead::try_from(self.buffer.as_slice()).unwrap();
            for submessage in message.submessages() {
                let rec = match submessage {
                    RtpsSubmessageReadKind::DataFrag(_) => RecordedSubmessage::DataFrag,
                    RtpsSubmessageReadKind::Data(_) => RecordedSubmessage::Data,
                    RtpsSubmessageReadKind::Gap(_) => RecordedSubmessage::Gap,
                    RtpsSubmessageReadKind::Heartbeat(_) => RecordedSubmessage::Heartbeat,
                    _ => RecordedSubmessage::Other,
                };
                self.submessages.lock().unwrap().push(rec);
            }
            self.buffer.clear();
        }
    }

    #[derive(Default)]
    struct MockTransport {
        submessages: Mutex<Vec<RecordedSubmessage>>,
    }

    impl RtpsParticipant for MockTransport {
        type Writer<'a> = MockTransportWriter<'a>;

        fn guid(&self) -> Guid {
            Guid::new([1; 12], ENTITYID_UNKNOWN)
        }

        fn default_unicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn metatraffic_unicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn metatraffic_multicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn default_multicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn fragment_size(&self) -> usize {
            500
        }

        fn writer<'a>(&'a mut self, _locator: &'a [Locator]) -> Self::Writer<'a> {
            MockTransportWriter {
                submessages: &self.submessages,
                buffer: Vec::new(),
            }
        }

        async fn read(&mut self) -> &[u8] {
            &[]
        }
    }

    #[test]
    fn test_all_fragments_sent() {
        let data_max_size_serialized = 500;
        let guid = Guid::new([1; 12], EntityId::new([1; 3], 1));
        let mut writer = RtpsStatefulWriter::new(guid, data_max_size_serialized);

        let remote_reader_guid = Guid::new([2; 12], EntityId::new([2; 3], 2));
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::Volatile,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });

        let mut transport = MockTransport::default();
        writer.add_change(CacheChangeWrite {
            writer_guid: guid,
            sequence_number: 1,
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            source_timestamp: Time::new(0, 0).into(),
            data_value: vec![8; 1300].into(),
        });
        writer.write_message(&mut transport, Time::new(1, 0));
        let total_fragments_sent = transport
            .submessages
            .lock()
            .unwrap()
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::DataFrag))
            .count();
        assert_eq!(total_fragments_sent, 3);
    }

    #[test]
    fn test_single_fragment_sent_after_acknack_frag() {
        let data_max_size_serialized = 500;
        let writer_id = EntityId::new([1; 3], 1);
        let guid = Guid::new([1; 12], writer_id);
        let mut writer = RtpsStatefulWriter::new(guid, data_max_size_serialized);

        let remote_reader_id = EntityId::new([2; 3], 2);
        let remote_reader_guid_prefix = [2; 12];
        let remote_reader_guid = Guid::new(remote_reader_guid_prefix, remote_reader_id);
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::Volatile,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });
        let mut transport = MockTransport::default();
        writer.add_change(CacheChangeWrite {
            writer_guid: guid,
            sequence_number: 1,
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            source_timestamp: Time::new(0, 0).into(),
            data_value: vec![8; 1300].into(),
        });
        writer.write_message(&mut transport, Time::new(1, 0));

        let nackfrag_submessage = NackFragSubmessage::new(
            remote_reader_id,
            writer_id,
            1,
            FragmentNumberSet::new(1, []),
            1,
        );
        let mut nack_response_transport = MockTransport::default();
        writer.on_nack_frag_submessage_received(&nackfrag_submessage, remote_reader_guid_prefix);
        writer.write_message(&mut nack_response_transport, Time::new(1, 0));

        let total_fragments_sent = nack_response_transport
            .submessages
            .lock()
            .unwrap()
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::DataFrag))
            .count();
        assert_eq!(total_fragments_sent, 1);
    }

    #[test]
    fn test_best_effort_reader_no_gap_submessage_on_non_contiguous_sequence_numbers() {
        let data_max_size_serialized = 500;
        let writer_id = EntityId::new([1; 3], 1);
        let guid = Guid::new([1; 12], writer_id);
        let mut writer = RtpsStatefulWriter::new(guid, data_max_size_serialized);

        let remote_reader_id = EntityId::new([2; 3], 2);
        let remote_reader_guid = Guid::new([2; 12], remote_reader_id);
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::BestEffort,
            durability_kind: DurabilityKind::Volatile,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });

        // Add non-contiguous sequence numbers (e.g. 2 and 5)
        writer.add_change(CacheChangeWrite {
            writer_guid: guid,
            sequence_number: 2,
            source_timestamp: Time::new(0, 0).into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            data_value: vec![1, 2, 3].into(),
        });
        writer.add_change(CacheChangeWrite {
            writer_guid: guid,
            sequence_number: 5,
            source_timestamp: Time::new(0, 0).into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            data_value: vec![4, 5, 6].into(),
        });

        let mut transport = MockTransport::default();

        writer.write_message(&mut transport, Time::new(1, 0));

        let submsgs = transport.submessages.lock().unwrap();
        let gap_count = submsgs
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::Gap))
            .count();
        let data_count = submsgs
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::Data))
            .count();

        assert_eq!(
            gap_count, 0,
            "Best-effort reader proxy should not receive any GAP submessages"
        );
        assert_eq!(data_count, 2);
    }

    #[test]
    fn test_reliable_reader_receives_heartbeat_first_for_historical_data() {
        let data_max_size_serialized = 500;
        let writer_id = EntityId::new([1; 3], 1);
        let guid = Guid::new([1; 12], writer_id);
        let mut writer = RtpsStatefulWriter::new(guid, data_max_size_serialized);

        // Add historical data before reader matches
        writer.add_change(CacheChangeWrite {
            writer_guid: guid,
            sequence_number: 1,
            source_timestamp: Time::new(0, 0).into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            data_value: vec![1, 2, 3].into(),
        });

        // Now match a Reliable reader
        let remote_reader_id = EntityId::new([2; 3], 2);
        let remote_reader_guid_prefix = [2; 12];
        let remote_reader_guid = Guid::new(remote_reader_guid_prefix, remote_reader_id);
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::TransientLocal,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });

        let mut transport = MockTransport::default();

        // write_message should send HEARTBEAT, not DATA
        writer.write_message(&mut transport, Time::new(1, 0));

        let submsgs = transport.submessages.lock().unwrap();
        let heartbeat_count = submsgs
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::Heartbeat))
            .count();
        let data_count = submsgs
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::Data))
            .count();

        assert_eq!(heartbeat_count, 1);
        assert_eq!(data_count, 0);
        drop(submsgs);

        // Simulate receiving an AckNack requesting sequence number 1
        let acknack_submessage = AckNackSubmessage::new(
            true,
            remote_reader_id,
            writer_id,
            SequenceNumberSet::new(1, [1]),
            1,
        );
        let mut ack_response_transport = MockTransport::default();
        writer.on_acknack_submessage_received(&acknack_submessage, remote_reader_guid_prefix);
        writer.write_message(&mut ack_response_transport, Time::new(1, 0));

        // Now DATA should have been sent in response to the AckNack
        let ack_submsgs = ack_response_transport.submessages.lock().unwrap();
        let ack_data_count = ack_submsgs
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::Data))
            .count();
        assert_eq!(ack_data_count, 1);
    }

    #[test]
    fn test_best_effort_reader_receives_historical_data_immediately() {
        let data_max_size_serialized = 500;
        let writer_id = EntityId::new([1; 3], 1);
        let guid = Guid::new([1; 12], writer_id);
        let mut writer = RtpsStatefulWriter::new(guid, data_max_size_serialized);

        // Add historical data before reader matches
        writer.add_change(CacheChangeWrite {
            writer_guid: guid,
            sequence_number: 1,
            source_timestamp: Time::new(0, 0).into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: Some([10; 16]),
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            data_value: vec![1, 2, 3].into(),
        });

        // Match a BestEffort reader
        let remote_reader_id = EntityId::new([2; 3], 2);
        let remote_reader_guid = Guid::new([2; 12], remote_reader_id);
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::BestEffort,
            durability_kind: DurabilityKind::TransientLocal,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });

        let mut transport = MockTransport::default();

        // write_message should send DATA immediately for BestEffort
        writer.write_message(&mut transport, Time::new(1, 0));

        let submsgs = transport.submessages.lock().unwrap();
        let data_count = submsgs
            .iter()
            .filter(|s| matches!(s, RecordedSubmessage::Data))
            .count();
        assert_eq!(data_count, 1);
    }

    #[test]
    fn late_joining_volatile_reliable_reader_does_not_block_prejoin_changes() {
        let writer_guid = Guid::new([1; 12], EntityId::new([1; 3], 1));
        let mut writer = RtpsStatefulWriter::new(writer_guid, 500);
        writer.add_change(CacheChangeWrite {
            writer_guid,
            sequence_number: 1,
            source_timestamp: Time::new(0, 0).into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: None,
                original_writer_info: None,
                coherent_set: None,
                group_coherent_set: None,
                group_seq_num: None,
                writer_group_info: None,
            },
            data_value: vec![1, 2, 3].into(),
        });

        let volatile_reader = Guid::new([2; 12], EntityId::new([2; 3], 2));
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid: volatile_reader,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::Volatile,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });

        assert!(writer.is_change_acknowledged(1));
        assert!(!writer.is_change_acknowledged(2));

        // Idle volatile reader should not trigger periodic heartbeats for pre-join samples.
        let mut transport = MockTransport::default();
        writer.write_message(&mut transport, Time::new(1, 0));
        assert!(transport.submessages.lock().unwrap().is_empty());

        // TransientLocal reader still requires acknowledgment of historical sample 1.
        let transient_reader = Guid::new([3; 12], EntityId::new([3; 3], 3));
        writer.add_matched_reader(ReaderProxy {
            remote_reader_guid: transient_reader,
            remote_group_entity_id: ENTITYID_UNKNOWN,
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::TransientLocal,
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        });
        assert!(!writer.is_change_acknowledged(1));
    }

    #[test]
    fn reader_proxy_clamps_zero_first_relevant_seq_num_to_zero_acked() {
        let proxy = RtpsReaderProxy::new(
            Guid::new([4; 12], EntityId::new([4; 3], 4)),
            ENTITYID_UNKNOWN,
            &[],
            &[],
            false,
            true,
            ReliabilityKind::Reliable,
            0,
            DurabilityKind::Volatile,
            0,
        );
        assert!(!proxy.unacked_changes(Some(0)));
        assert!(proxy.unacked_changes(Some(1)));
    }
}
