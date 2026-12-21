use super::message_creator::write_submessages_into_transport;
use crate::{
    rtps::{
        cache_change::{CacheChangeParameters, CacheChangeRead},
        types::{ReliabilityKind, SequenceNumber},
    },
    rtps_messages::{
        submessage_elements::{FragmentNumberSet, SequenceNumberSet},
        submessages::{
            ack_nack::AckNackSubmessage, data_frag::DataFragSubmessage,
            info_destination::InfoDestinationSubmessage, nack_frag::NackFragSubmessage,
        },
        types::{Count, Time},
    },
    transport::{
        interface::{RtpsParticipant, Write},
        types::{EntityId, Guid, Locator},
    },
};
use alloc::{sync::Arc, vec::Vec};

use core::cmp::max;

/// Maximum number of sequence numbers above `available_changes_max` tracked in the
/// out-of-order window. Matches the 256-bit capacity of an RTPS `SequenceNumberSet`.
pub const MAX_OUT_OF_ORDER_WINDOW: i64 = 256;

/// Sliding 256-bit window tracking contiguous and out-of-order RECEIVED / IRRELEVANT
/// sequence numbers from a remote writer.
///
/// Every sequence number `<= available_changes_max` is received, irrelevant, or lost.
/// Bit `i` (`0..256`) of `bitmap` represents `available_changes_max + 1 + i`.
/// Invariant: bit `0` is always `0` at rest because contiguous runs immediately
/// advance `available_changes_max`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct ReceivedWindow {
    available_changes_max: SequenceNumber,
    bitmap: [u64; 4],
}

impl ReceivedWindow {
    fn available_changes_max(&self) -> SequenceNumber {
        self.available_changes_max
    }

    fn offset(&self, sn: SequenceNumber) -> Option<usize> {
        if sn <= self.available_changes_max {
            return None;
        }
        let offset = sn
            .saturating_sub(self.available_changes_max)
            .saturating_sub(1);
        (offset < MAX_OUT_OF_ORDER_WINDOW).then_some(offset as usize)
    }

    fn is_bit_set(&self, offset: usize) -> bool {
        (self.bitmap[offset / 64] & (1u64 << (offset % 64))) != 0
    }

    fn shift_right(&mut self, shift: u64) {
        if shift == 0 {
            return;
        }
        if shift >= MAX_OUT_OF_ORDER_WINDOW as u64 {
            self.bitmap = [0; 4];
            return;
        }
        let word_shift = (shift / 64) as usize;
        let bit_shift = (shift % 64) as u32;
        let mut next = [0u64; 4];
        for (i, slot) in next.iter_mut().enumerate().take(4 - word_shift) {
            *slot = self.bitmap[i + word_shift] >> bit_shift;
            if bit_shift > 0 && i + word_shift + 1 < 4 {
                *slot |= self.bitmap[i + word_shift + 1] << (64 - bit_shift);
            }
        }
        self.bitmap = next;
    }

    fn advance_contiguous(&mut self) {
        let mut count = 0u64;
        for &word in &self.bitmap {
            let ones = word.trailing_ones() as u64;
            count += ones;
            if ones < 64 {
                break;
            }
        }
        if count > 0 {
            self.available_changes_max += count as i64;
            self.shift_right(count);
        }
    }

    /// Marks `sn` as received/irrelevant if it lies within the out-of-order window.
    /// Returns `true` if `sn` was within the window.
    fn insert(&mut self, sn: SequenceNumber) -> bool {
        let Some(offset) = self.offset(sn) else {
            return false;
        };
        self.bitmap[offset / 64] |= 1u64 << (offset % 64);
        if offset == 0 {
            self.advance_contiguous();
        }
        true
    }

    /// Returns `true` if `sn` is `<= available_changes_max` or already marked in the window.
    fn contains(&self, sn: SequenceNumber) -> bool {
        if sn <= self.available_changes_max {
            return true;
        }
        self.offset(sn)
            .is_some_and(|offset| self.is_bit_set(offset))
    }

    /// Returns `true` if `sn` lies within the out-of-order window and is not yet marked.
    fn can_accept(&self, sn: SequenceNumber) -> bool {
        self.offset(sn)
            .is_some_and(|offset| !self.is_bit_set(offset))
    }

    /// Advances `available_changes_max` to at least `new_floor`, shifting the bitmap
    /// and draining any contiguous buffered entries above it. Returns `true` if it advanced.
    fn advance_floor(&mut self, new_floor: SequenceNumber) -> bool {
        if new_floor <= self.available_changes_max {
            return false;
        }
        let shift = (new_floor - self.available_changes_max) as u64;
        self.available_changes_max = new_floor;
        self.shift_right(shift);
        self.advance_contiguous();
        true
    }
}

fn total_fragments_expected(data_frag_submessage: &DataFragSubmessage) -> u32 {
    let data_size = data_frag_submessage.data_size();
    let fragment_size = data_frag_submessage.fragment_size() as u32;
    let total_fragments_correction = if data_size.is_multiple_of(fragment_size) {
        0
    } else {
        1
    };
    data_size / fragment_size + total_fragments_correction
}

#[derive(Debug, PartialEq, Eq)]
pub struct RtpsWriterProxy {
    remote_writer_guid: Guid,
    unicast_locator_list: Vec<Locator>,
    multicast_locator_list: Vec<Locator>,
    remote_group_entity_id: EntityId,
    first_available_seq_num: SequenceNumber,
    last_available_seq_num: SequenceNumber,
    highest_received_sn: SequenceNumber,
    received_window: ReceivedWindow,
    must_send_acknacks: bool,
    last_received_heartbeat_count: Count,
    last_received_heartbeat_frag_count: Count,
    acknack_count: Count,
    nack_frag_count: Count,
    frag_buffer: Vec<DataFragSubmessage>,
    reliability: ReliabilityKind,
}

impl RtpsWriterProxy {
    pub fn new(
        remote_writer_guid: Guid,
        unicast_locator_list: &[Locator],
        multicast_locator_list: &[Locator],
        remote_group_entity_id: EntityId,
        reliability: ReliabilityKind,
    ) -> Self {
        Self {
            remote_writer_guid,
            unicast_locator_list: unicast_locator_list.to_vec(),
            multicast_locator_list: multicast_locator_list.to_vec(),
            remote_group_entity_id,
            first_available_seq_num: 1,
            last_available_seq_num: 0,
            highest_received_sn: 0,
            received_window: ReceivedWindow::default(),
            must_send_acknacks: false,
            last_received_heartbeat_count: 0,
            last_received_heartbeat_frag_count: 0,
            acknack_count: 0,
            nack_frag_count: 0,
            frag_buffer: Vec::new(),
            reliability,
        }
    }

    pub fn push_data_frag(&mut self, submessage: DataFragSubmessage) {
        if !self.frag_buffer.iter().any(|f| {
            f.writer_sn() == submessage.writer_sn()
                && f.fragment_starting_num() == submessage.fragment_starting_num()
        }) {
            self.frag_buffer.push(submessage);
        }
    }

    pub fn delete_data_fragments(&mut self, sequence_number: SequenceNumber) {
        self.frag_buffer.retain(|f| f.writer_sn() > sequence_number);
    }

    pub fn reconstruct_data_from_frag(
        &mut self,
        seq_num: SequenceNumber,
        source_timestamp: Option<Time>,
    ) -> Option<CacheChangeRead> {
        let frag_submessage = self.frag_buffer.iter().find(|f| f.writer_sn() == seq_num)?;
        let total_fragments_expected = total_fragments_expected(frag_submessage);

        let total_fragments: u32 = self
            .frag_buffer
            .iter()
            .filter(|f| f.writer_sn() == seq_num)
            .map(|f| f.fragments_in_submessage() as u32)
            .sum();

        if total_fragments == total_fragments_expected {
            let mut matching_frags: Vec<&DataFragSubmessage> = self
                .frag_buffer
                .iter()
                .filter(|f| f.writer_sn() == seq_num)
                .collect();
            matching_frags.sort_unstable_by_key(|f| f.fragment_starting_num());

            let mut data = Vec::with_capacity(frag_submessage.data_size() as usize);
            for frag in &matching_frags {
                data.extend_from_slice(frag.serialized_payload().as_ref());
            }

            let first_frag = matching_frags.first().copied()?;
            let CacheChangeParameters {
                change_kind,
                instance_handle,
                coherent_set,
                group_coherent_set,
                group_seq_num,
                writer_group_info,
            } = (&first_frag.inline_qos()).try_into().ok()?;

            self.frag_buffer.retain(|f| f.writer_sn() != seq_num);

            Some(CacheChangeRead {
                kind: change_kind,
                writer_guid: self.remote_writer_guid,
                source_timestamp: source_timestamp.map(Into::into),
                instance_handle,
                sequence_number: seq_num,
                data_value: Arc::from(data),
                coherent_set,
                group_coherent_set,
                group_seq_num,
                writer_group_info,
            })
        } else {
            None
        }
    }

    pub fn remote_writer_guid(&self) -> Guid {
        self.remote_writer_guid
    }

    pub fn remote_group_entity_id(&self) -> EntityId {
        self.remote_group_entity_id
    }

    pub fn unicast_locator_list(&self) -> &[Locator] {
        self.unicast_locator_list.as_ref()
    }

    pub fn reliability(&self) -> ReliabilityKind {
        self.reliability
    }

    fn cleanup_frag_buffer(&mut self) {
        if self.frag_buffer.is_empty() {
            return;
        }
        let window = self.received_window;
        self.frag_buffer
            .retain(|f| window.can_accept(f.writer_sn()));
    }

    fn mark_received_or_irrelevant(&mut self, a_seq_num: SequenceNumber) {
        if self.received_window.insert(a_seq_num) && a_seq_num > self.highest_received_sn {
            self.highest_received_sn = a_seq_num;
        }
    }

    pub fn is_change_received(&self, a_seq_num: SequenceNumber) -> bool {
        self.received_window.contains(a_seq_num)
    }

    pub fn can_accept_change(&self, a_seq_num: SequenceNumber) -> bool {
        self.received_window.can_accept(a_seq_num)
    }

    pub fn available_changes_max(&self) -> SequenceNumber {
        // The condition to make any CacheChange 'a_change' available for 'access' by the DDS DataReader is that there are no changes
        // from the RTPS Writer with SequenceNumber_t smaller than or equal to a_change.sequenceNumber that have status MISSING or UNKNOWN.
        self.received_window.available_changes_max()
    }

    pub fn irrelevant_change_set(&mut self, a_seq_num: SequenceNumber) {
        // This operation modifies the status of a ChangeFromWriter to indicate that the CacheChange with the
        // SequenceNumber_t 'a_seq_num' is irrelevant to the RTPS Reader. Logical action in the virtual machine:
        // FIND change FROM this.changes_from_writer SUCH-THAT
        // (change.sequenceNumber == a_seq_num);
        // change.status := RECEIVED; change.is_relevant := FALSE;
        self.mark_received_or_irrelevant(a_seq_num);
        self.cleanup_frag_buffer();
    }

    pub fn lost_changes_update(&mut self, first_available_seq_num: SequenceNumber) {
        // FOREACH change IN this.changes_from_writer
        // SUCH-THAT ( change.status == UNKNOWN OR change.status == MISSING
        // AND seq_num < first_available_seq_num ) DO {
        // change.status := LOST;
        // }
        if first_available_seq_num > self.first_available_seq_num {
            self.first_available_seq_num = first_available_seq_num;
        }
        if self
            .received_window
            .advance_floor(first_available_seq_num.saturating_sub(1))
        {
            self.cleanup_frag_buffer();
        }
    }

    pub fn missing_changes(&self) -> impl Iterator<Item = SequenceNumber> {
        // The changes with status 'MISSING' represent the set of changes available in the HistoryCache of the RTPS Writer
        // represented by the RTPS WriterProxy that have not been received by the RTPS Reader.
        // return { change IN this.changes_from_writer SUCH-THAT change.status == MISSING};

        // The highest sequence number of all present
        let highest_number = max(self.last_available_seq_num, self.highest_received_sn);

        // Changes <= available_changes_max are RECEIVED, IRRELEVANT, or LOST.
        // In between available_changes_max + 1 and highest_number, every change not marked in received_window is MISSING.
        let window = self.received_window;
        let first_missing_change = window.available_changes_max() + 1;
        (first_missing_change..=highest_number).filter(move |&sn| !window.contains(sn))
    }

    pub fn missing_changes_update(&mut self, last_available_seq_num: SequenceNumber) {
        // FOREACH change IN this.changes_from_writer
        // SUCH-THAT ( change.status == UNKNOWN
        // AND seq_num <= last_available_seq_num ) DO {
        // change.status := MISSING;
        // }
        self.last_available_seq_num = last_available_seq_num;
    }

    pub fn received_change_set(&mut self, a_seq_num: SequenceNumber) {
        // FIND change FROM this.changes_from_writer
        //     SUCH-THAT change.sequenceNumber == a_seq_num;
        // change.status := RECEIVED
        self.mark_received_or_irrelevant(a_seq_num);

        // Clean up fragments that are no longer needed (<= available_changes_max or already received)
        self.cleanup_frag_buffer();
    }

    pub fn set_must_send_acknacks(&mut self, must_send_acknacks: bool) {
        self.must_send_acknacks = must_send_acknacks;
    }

    pub fn must_send_acknacks(&self) -> bool {
        self.must_send_acknacks
    }

    pub fn last_received_heartbeat_count(&self) -> Count {
        self.last_received_heartbeat_count
    }

    pub fn set_last_received_heartbeat_count(&mut self, last_received_heartbeat_count: Count) {
        self.last_received_heartbeat_count = last_received_heartbeat_count;
    }

    pub fn last_received_heartbeat_frag_count(&self) -> Count {
        self.last_received_heartbeat_frag_count
    }

    pub fn set_last_received_heartbeat_frag_count(
        &mut self,
        last_received_heartbeat_frag_count: Count,
    ) {
        self.last_received_heartbeat_frag_count = last_received_heartbeat_frag_count;
    }

    pub fn acknack_count(&self) -> Count {
        self.acknack_count
    }

    pub fn increment_acknack_count(&mut self) {
        self.acknack_count = self.acknack_count.wrapping_add(1);
    }

    pub fn increment_nack_frag_count(&mut self) {
        self.nack_frag_count = self.nack_frag_count.wrapping_add(1);
    }

    pub fn write_message(&mut self, reader_guid: &Guid, transport: &mut impl RtpsParticipant) {
        if self.must_send_acknacks() {
            self.set_must_send_acknacks(false);
            self.increment_acknack_count();

            let info_dst_submessage =
                InfoDestinationSubmessage::new(self.remote_writer_guid().prefix());

            let base = self.available_changes_max() + 1;
            let window_end = base.saturating_add(MAX_OUT_OF_ORDER_WINDOW);

            // We report missing changes excluding those where we have received at least one fragment
            let missing_changes = self
                .missing_changes()
                .take_while(|&sn| sn < window_end)
                .filter(|x| !self.frag_buffer.iter().any(|f| &f.writer_sn() == x));
            let acknack_submessage = AckNackSubmessage::new(
                true,
                reader_guid.entity_id(),
                self.remote_writer_guid().entity_id(),
                SequenceNumberSet::new(base, missing_changes),
                self.acknack_count(),
            );

            let missing_change_fragments_seq_num = self
                .missing_changes()
                .take_while(|&sn| sn < window_end)
                .find(|s| self.frag_buffer.iter().any(|x| &x.writer_sn() == s));

            if let Some(missing_change_fragments_seq_num) = missing_change_fragments_seq_num {
                let frag = self
                    .frag_buffer
                    .iter()
                    .find(|x| x.writer_sn() == missing_change_fragments_seq_num)
                    .expect("Must exist");
                let total_fragments_expected =
                    frag.data_size().div_ceil(frag.fragment_size() as u32);
                let mut missing_fragments_iter = (1..=total_fragments_expected)
                    .filter(|frag_num| {
                        !self.frag_buffer.iter().any(|f| {
                            f.writer_sn() == missing_change_fragments_seq_num
                                && &f.fragment_starting_num() == frag_num
                        })
                    })
                    .peekable();

                let base = *missing_fragments_iter
                    .peek()
                    .expect("At least a fragment must be missing");
                let fragment_number_state = FragmentNumberSet::new(base, missing_fragments_iter);
                self.increment_nack_frag_count();
                let nack_frag_submessage = NackFragSubmessage::new(
                    reader_guid.entity_id(),
                    self.remote_writer_guid().entity_id(),
                    missing_change_fragments_seq_num,
                    fragment_number_state,
                    self.nack_frag_count,
                );

                let mut writer = transport.writer(self.unicast_locator_list());
                write_submessages_into_transport(
                    &[
                        &info_dst_submessage,
                        &acknack_submessage,
                        &nack_frag_submessage,
                    ],
                    reader_guid.prefix(),
                    &mut writer,
                );
                writer.flush();
            } else {
                let mut writer = transport.writer(self.unicast_locator_list());
                write_submessages_into_transport(
                    &[&info_dst_submessage, &acknack_submessage],
                    reader_guid.prefix(),
                    &mut writer,
                );
                writer.flush();
            }
        }
    }

    pub fn is_historical_data_received(&self) -> bool {
        let at_least_one_heartbeat_received = self.last_received_heartbeat_count > 0;
        at_least_one_heartbeat_received && self.missing_changes().count() == 0
    }
}
