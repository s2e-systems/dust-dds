use crate::{
    builtin_topics::PublicationBuiltinTopicData,
    dcps::infrastructure::sample_info::Sample,
    infrastructure::{
        error::{DdsError, DdsResult},
        instance::{HANDLE_NIL, InstanceHandle},
        qos::DataReaderQos,
        qos_policy::{
            DestinationOrderQosPolicyKind, HistoryQosPolicyKind, OwnershipQosPolicyKind,
            PresentationQosPolicy, PresentationQosPolicyAccessScopeKind,
        },
        sample_info::{
            InstanceStateKind, InstanceStateMask, SampleInfo, SampleStateKind, SampleStateMask,
            ViewStateKind, ViewStateMask,
        },
        status::SampleRejectedStatusKind,
        time::{Duration, DurationKind, TIME_INVALID_NSEC, TIME_INVALID_SEC, Time},
    },
    rtps::{
        cache_change::CacheChangeRead,
        stateful_reader::RtpsStatefulReader,
        stateless_reader::RtpsStatelessReader,
        types::{ChangeKind, ReliabilityKind, WriterProxy},
    },
    rtps_messages::{
        submessages::{data::DataSubmessage, data_frag::DataFragSubmessage},
        types::Time as RtpsTime,
    },
    transport::types::{ENTITYID_UNKNOWN, Guid, GuidPrefix},
    xtypes::{dynamic_type::DynamicType, type_support::TypeSupport},
};
use alloc::{string::ToString, sync::Arc, vec::Vec};

/// A collection of raw samples which can be either a single sample or multiple samples.
#[derive(Debug, PartialEq)]
pub enum RawSampleCollection {
    /// A single sample.
    Single((Arc<[u8]>, SampleInfo)),
    /// Multiple samples.
    Multiple(Vec<(Arc<[u8]>, SampleInfo)>),
}

impl RawSampleCollection {
    /// Returns the number of samples in the collection.
    pub fn len(&self) -> usize {
        match self {
            Self::Single(_) => 1,
            Self::Multiple(v) => v.len(),
        }
    }

    /// Returns true if the collection contains no samples.
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Single(_) => false,
            Self::Multiple(v) => v.is_empty(),
        }
    }

    /// Extracts a single sample from the collection.
    pub fn into_single(self) -> Option<(Arc<[u8]>, SampleInfo)> {
        match self {
            Self::Single(sample) => Some(sample),
            Self::Multiple(mut vec) => vec.pop(),
        }
    }

    /// Maps the raw samples in this collection to typed samples.
    pub fn map_to_samples<Foo: TypeSupport>(
        self,
        topic_name: &str,
        type_support: DynamicType<'static>,
    ) -> Vec<Sample<Foo>> {
        match self {
            Self::Single((data, sample_info)) => {
                let sample = Sample::from_bytes(topic_name, type_support, data, sample_info);
                alloc::vec![sample]
            }
            Self::Multiple(list) => list
                .into_iter()
                .map(|(data, sample_info)| {
                    Sample::from_bytes(topic_name, type_support, data, sample_info)
                })
                .collect(),
        }
    }
}

/// An iterator over the samples in a [`RawSampleCollection`].
pub enum RawSampleCollectionIntoIter {
    /// Iterator over a single sample.
    Single(core::option::IntoIter<(Arc<[u8]>, SampleInfo)>),
    /// Iterator over multiple samples.
    Multiple(alloc::vec::IntoIter<(Arc<[u8]>, SampleInfo)>),
}

impl Iterator for RawSampleCollectionIntoIter {
    type Item = (Arc<[u8]>, SampleInfo);

    fn next(&mut self) -> Option<Self::Item> {
        match self {
            Self::Single(iter) => iter.next(),
            Self::Multiple(iter) => iter.next(),
        }
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        match self {
            Self::Single(iter) => iter.size_hint(),
            Self::Multiple(iter) => iter.size_hint(),
        }
    }
}

impl ExactSizeIterator for RawSampleCollectionIntoIter {}

impl IntoIterator for RawSampleCollection {
    type Item = (Arc<[u8]>, SampleInfo);
    type IntoIter = RawSampleCollectionIntoIter;

    fn into_iter(self) -> Self::IntoIter {
        match self {
            Self::Single(item) => RawSampleCollectionIntoIter::Single(Some(item).into_iter()),
            Self::Multiple(vec) => RawSampleCollectionIntoIter::Multiple(vec.into_iter()),
        }
    }
}

pub type SampleList = RawSampleCollection;

pub enum AddChangeResult {
    Added,
    NotAdded,
    Rejected(InstanceHandle, SampleRejectedStatusKind),
}

pub struct InstanceState {
    handle: InstanceHandle,
    last_accepted_source_timestamp: Option<Time>,
    view_state: ViewStateKind,
    instance_state: InstanceStateKind,
    most_recent_disposed_generation_count: i32,
    most_recent_no_writers_generation_count: i32,
    last_received_time_stamp: Time,
    registered_writers: Vec<[u8; 16]>,
}

impl InstanceState {
    pub fn new(handle: InstanceHandle) -> Self {
        Self {
            handle,
            last_accepted_source_timestamp: None,
            view_state: ViewStateKind::New,
            instance_state: InstanceStateKind::Alive,
            most_recent_disposed_generation_count: 0,
            most_recent_no_writers_generation_count: 0,
            last_received_time_stamp: Time::new(TIME_INVALID_SEC, TIME_INVALID_NSEC),
            registered_writers: Vec::new(),
        }
    }

    pub fn update_state(
        &mut self,
        change_kind: ChangeKind,
        writer_guid: [u8; 16],
        now: Option<Time>,
        source_timestamp: Option<Time>,
    ) {
        match change_kind {
            ChangeKind::Alive | ChangeKind::AliveFiltered => {
                if !self.registered_writers.contains(&writer_guid) {
                    self.registered_writers.push(writer_guid);
                }
                match self.instance_state {
                    InstanceStateKind::Alive => (),
                    InstanceStateKind::NotAliveDisposed => {
                        self.instance_state = InstanceStateKind::Alive;
                        self.most_recent_disposed_generation_count += 1;
                    }
                    InstanceStateKind::NotAliveNoWriters => {
                        self.instance_state = InstanceStateKind::Alive;
                        self.most_recent_no_writers_generation_count += 1;
                    }
                }
            }
            ChangeKind::NotAliveDisposed => {
                self.instance_state = InstanceStateKind::NotAliveDisposed;
            }
            ChangeKind::NotAliveUnregistered => {
                self.registered_writers.retain(|x| x != &writer_guid);
                if self.registered_writers.is_empty()
                    && self.instance_state == InstanceStateKind::Alive
                {
                    self.instance_state = InstanceStateKind::NotAliveNoWriters;
                }
            }
            ChangeKind::NotAliveDisposedUnregistered => {
                self.registered_writers.retain(|x| x != &writer_guid);
                if self.instance_state == InstanceStateKind::Alive {
                    if self.registered_writers.is_empty() {
                        self.instance_state = InstanceStateKind::NotAliveNoWriters;
                    } else {
                        self.instance_state = InstanceStateKind::NotAliveDisposed;
                    }
                }
            }
        }

        match self.view_state {
            ViewStateKind::New => (),
            ViewStateKind::NotNew => {
                if matches!(
                    change_kind,
                    ChangeKind::NotAliveDisposed
                        | ChangeKind::NotAliveUnregistered
                        | ChangeKind::NotAliveDisposedUnregistered
                ) {
                    self.view_state = ViewStateKind::New;
                }
            }
        }
        if let Some(t) = now {
            self.last_received_time_stamp = t;
        }
        if let Some(t) = source_timestamp {
            self.last_accepted_source_timestamp = Some(t);
        }
    }

    pub fn mark_viewed(&mut self) {
        self.view_state = ViewStateKind::NotNew;
    }

    pub fn remove_writer(&mut self, writer_guid: &[u8; 16]) {
        self.registered_writers.retain(|x| x != writer_guid);
        if self.registered_writers.is_empty() && self.instance_state == InstanceStateKind::Alive {
            self.instance_state = InstanceStateKind::NotAliveNoWriters;
            self.view_state = ViewStateKind::New;
        }
    }

    pub fn has_registered_writer(&self, writer_guid: &[u8; 16]) -> bool {
        self.registered_writers.contains(writer_guid)
    }

    pub fn handle(&self) -> &InstanceHandle {
        &self.handle
    }

    pub fn last_received_time_stamp(&self) -> Time {
        self.last_received_time_stamp
    }

    pub fn update_last_received_time_stamp(&mut self, time: Time) {
        self.last_received_time_stamp = time;
    }
}

#[derive(Debug)]
pub struct ReaderSample {
    pub kind: ChangeKind,
    pub writer_guid: [u8; 16],
    pub instance_handle: InstanceHandle,
    pub source_timestamp: Option<Time>,
    pub reception_timestamp: Time,
    pub data_value: Arc<[u8]>,
    pub sample_state: SampleStateKind,
    pub disposed_generation_count: i32,
    pub no_writers_generation_count: i32,
}

pub struct InstanceOwnership {
    pub instance_handle: InstanceHandle,
    pub owner_handle: [u8; 16],
    pub last_received_time: Time,
}

pub struct DataReaderEntity<T> {
    pub instance_handle: InstanceHandle,
    pub sample_list: Vec<ReaderSample>,
    pub qos: DataReaderQos,
    pub topic_name: Arc<str>,
    pub matched_publication_list: Vec<PublicationBuiltinTopicData>,
    pub enabled: bool,
    pub instances: Vec<InstanceState>,
    pub instance_ownership: Vec<InstanceOwnership>,
    pub transport_reader: T,
    /// History cache of changes received by this reader (including out-of-order changes
    /// buffered above a writer proxy's `available_changes_max`).
    pub changes: Vec<CacheChangeRead>,
}

impl DataReaderEntity<RtpsStatelessReader> {
    #[tracing::instrument(skip(self))]
    pub fn on_data_submessage(
        &mut self,
        data_submessage: &DataSubmessage<'_>,
        source_guid_prefix: GuidPrefix,
        source_timestamp: Option<RtpsTime>,
    ) {
        let guid = self.transport_reader.guid();
        if data_submessage.reader_id() == ENTITYID_UNKNOWN
            || data_submessage.reader_id() == guid.entity_id()
        {
            if let Ok(change) = CacheChangeRead::try_from_data_submessage(
                data_submessage,
                source_guid_prefix,
                source_timestamp,
            ) {
                tracing::trace!(guid=?guid, "Change pushed into history cache");
                self.changes.push(change);
            }
        }
    }
}

impl DataReaderEntity<RtpsStatefulReader> {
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
        if let Some(avail) = self.transport_reader.add_matched_writer(writer_proxy) {
            let guid = writer_proxy.remote_writer_guid;
            self.changes
                .retain(|c| c.writer_guid != guid || c.sequence_number <= avail);
        }
    }

    pub fn delete_matched_writer(&mut self, writer_guid: Guid) {
        if let Some(avail) = self.transport_reader.delete_matched_writer(writer_guid) {
            self.changes
                .retain(|c| c.writer_guid != writer_guid || c.sequence_number <= avail);
        }
    }

    pub fn has_available_changes(&self) -> bool {
        self.changes
            .iter()
            .any(|c| self.transport_reader.is_change_available(c))
    }

    pub fn available_changes(&self) -> impl Iterator<Item = &CacheChangeRead> {
        self.changes
            .iter()
            .filter(|c| self.transport_reader.is_change_available(c))
    }

    pub fn available_changes_from(&self, start: usize) -> impl Iterator<Item = &CacheChangeRead> {
        self.changes
            .get(start..)
            .unwrap_or(&[])
            .iter()
            .filter(|c| self.transport_reader.is_change_available(c))
    }

    pub fn changes_len(&self) -> usize {
        self.changes.len()
    }

    pub fn get_available_change(&self, index: usize) -> Option<&CacheChangeRead> {
        let change = self.changes.get(index)?;
        self.transport_reader
            .is_change_available(change)
            .then_some(change)
    }

    pub fn remove_change(&mut self, index: usize) -> CacheChangeRead {
        self.changes.remove(index)
    }

    pub fn pop_available_change(&mut self) -> Option<CacheChangeRead> {
        let pos = self
            .changes
            .iter()
            .position(|c| self.transport_reader.is_change_available(c))?;
        Some(self.changes.remove(pos))
    }

    pub fn clear_available_changes(&mut self) {
        let transport_reader = &self.transport_reader;
        self.changes
            .retain(|c| !transport_reader.is_change_available(c));
    }

    pub fn retain_available_changes<F>(&mut self, mut f: F)
    where
        F: FnMut(&CacheChangeRead) -> bool,
    {
        let transport_reader = &self.transport_reader;
        self.changes
            .retain(|c| !transport_reader.is_change_available(c) || f(c));
    }

    pub fn on_data_submessage(
        &mut self,
        data_submessage: &DataSubmessage<'_>,
        source_guid_prefix: GuidPrefix,
        source_timestamp: Option<RtpsTime>,
    ) {
        let writer_guid = Guid::new(source_guid_prefix, data_submessage.writer_id());
        let sequence_number = data_submessage.writer_sn();
        let reliability = self.transport_reader.reliability();
        if let Some(writer_proxy) = self.transport_reader.matched_writer_lookup(writer_guid) {
            match reliability {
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
        source_timestamp: Option<RtpsTime>,
    ) {
        let writer_guid = Guid::new(source_guid_prefix, data_frag_submessage.writer_id());
        let sequence_number = data_frag_submessage.writer_sn();
        let reliability = self.transport_reader.reliability();
        if let Some(writer_proxy) = self.transport_reader.matched_writer_lookup(writer_guid) {
            let accepted = match reliability {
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
                    if reliability == ReliabilityKind::BestEffort
                        && sequence_number > writer_proxy.available_changes_max() + 1
                    {
                        writer_proxy.lost_changes_update(sequence_number);
                    }
                    writer_proxy.received_change_set(sequence_number);
                    Self::insert_change(&mut self.changes, change);
                }
            }
        }
    }
}

impl<T> DataReaderEntity<T> {
    pub fn new(
        instance_handle: InstanceHandle,
        qos: DataReaderQos,
        topic_name: Arc<str>,
        transport_reader: T,
    ) -> Self {
        Self {
            instance_handle,
            sample_list: Vec::new(),
            qos,
            topic_name,
            matched_publication_list: Vec::new(),
            enabled: false,
            instances: Vec::new(),
            instance_ownership: Vec::new(),
            transport_reader,
            changes: Vec::new(),
        }
    }

    pub fn remove_stale_samples(&mut self, now: Time) {
        self.sample_list.retain(|sample| {
            let timestamp = sample
                .source_timestamp
                .unwrap_or(sample.reception_timestamp);
            if let Some(matched_publication) = self
                .matched_publication_list
                .iter()
                .find(|x| x.key().value == sample.writer_guid)
            {
                if let DurationKind::Finite(lifespan_duration) =
                    matched_publication.lifespan().duration
                {
                    if now >= timestamp + lifespan_duration {
                        return false;
                    }
                }
            }
            true
        });
    }

    #[expect(clippy::too_many_arguments)]
    pub fn create_sample_collection(
        &mut self,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
        take: bool,
        presentation: &PresentationQosPolicy,
    ) -> DdsResult<SampleList> {
        if self.sample_list.is_empty() || max_samples <= 0 {
            return Err(DdsError::NoData);
        }

        if let Some(h) = specific_instance_handle {
            if !self.instances.iter().any(|x| x.handle() == h) {
                return Err(DdsError::BadParameter);
            }
        };

        #[derive(Clone, Copy)]
        struct InstanceInCollection {
            handle: InstanceHandle,
            instance_index: usize,
            most_recent_sample_absolute_generation_rank: i32,
            sample_rank_counter: i32,
        }

        const DEFAULT_INSTANCE_IN_COLLECTION: InstanceInCollection = InstanceInCollection {
            handle: HANDLE_NIL,
            instance_index: 0,
            most_recent_sample_absolute_generation_rank: 0,
            sample_rank_counter: 0,
        };

        struct InstancesTracker {
            stack: [InstanceInCollection; 4],
            heap: Vec<InstanceInCollection>,
            len: usize,
        }

        impl InstancesTracker {
            fn new() -> Self {
                Self {
                    stack: [DEFAULT_INSTANCE_IN_COLLECTION; 4],
                    heap: Vec::new(),
                    len: 0,
                }
            }

            fn as_slice(&self) -> &[InstanceInCollection] {
                if self.len <= 4 {
                    &self.stack[..self.len]
                } else {
                    &self.heap
                }
            }

            fn as_slice_mut(&mut self) -> &mut [InstanceInCollection] {
                if self.len <= 4 {
                    &mut self.stack[..self.len]
                } else {
                    &mut self.heap
                }
            }

            fn get_or_insert_mut(
                &mut self,
                handle: InstanceHandle,
                instance_index: usize,
            ) -> &mut InstanceInCollection {
                if self.len <= 4 {
                    if let Some(pos) = self.stack[..self.len]
                        .iter()
                        .position(|x| x.handle == handle)
                    {
                        return &mut self.stack[pos];
                    }
                    if self.len < 4 {
                        let idx = self.len;
                        self.stack[idx] = InstanceInCollection {
                            handle,
                            instance_index,
                            most_recent_sample_absolute_generation_rank: 0,
                            sample_rank_counter: 0,
                        };
                        self.len += 1;
                        return &mut self.stack[idx];
                    }
                    self.heap.extend_from_slice(&self.stack);
                    self.heap.push(InstanceInCollection {
                        handle,
                        instance_index,
                        most_recent_sample_absolute_generation_rank: 0,
                        sample_rank_counter: 0,
                    });
                    self.len = self.heap.len();
                    self.heap.last_mut().unwrap()
                } else {
                    if let Some(pos) = self.heap.iter().position(|x| x.handle == handle) {
                        return &mut self.heap[pos];
                    }
                    self.heap.push(InstanceInCollection {
                        handle,
                        instance_index,
                        most_recent_sample_absolute_generation_rank: 0,
                        sample_rank_counter: 0,
                    });
                    self.len = self.heap.len();
                    self.heap.last_mut().unwrap()
                }
            }
        }

        #[expect(clippy::too_many_arguments)]
        fn match_sample<'a>(
            cache_change: &ReaderSample,
            specific_instance_handle: &Option<InstanceHandle>,
            instances: &'a [InstanceState],
            match_all_sample_states: bool,
            sample_state_mask: SampleStateMask,
            match_all_view_states: bool,
            view_state_mask: ViewStateMask,
            match_all_instance_states: bool,
            instance_state_mask: InstanceStateMask,
        ) -> Option<(usize, &'a InstanceState)> {
            if let Some(h) = specific_instance_handle {
                if &cache_change.instance_handle != h {
                    return None;
                }
            }

            let (instance_idx, instance) =
                if instances.len() == 1 && instances[0].handle == cache_change.instance_handle {
                    (0, &instances[0])
                } else {
                    instances
                        .iter()
                        .enumerate()
                        .find(|(_, x)| x.handle == cache_change.instance_handle)?
                };

            if (!match_all_sample_states && !sample_state_mask.contains(cache_change.sample_state))
                || (!match_all_view_states && !view_state_mask.contains(instance.view_state))
                || (!match_all_instance_states
                    && !instance_state_mask.contains(instance.instance_state))
            {
                return None;
            }

            Some((instance_idx, instance))
        }

        fn create_sample_info(
            cache_change: &ReaderSample,
            instance: &InstanceState,
        ) -> (Arc<[u8]>, SampleInfo, i32) {
            let absolute_generation_rank = (instance.most_recent_disposed_generation_count
                + instance.most_recent_no_writers_generation_count)
                - (cache_change.disposed_generation_count
                    + cache_change.no_writers_generation_count);

            let (data, valid_data) = match cache_change.kind {
                ChangeKind::Alive | ChangeKind::AliveFiltered => {
                    (cache_change.data_value.clone(), true)
                }
                ChangeKind::NotAliveDisposed
                | ChangeKind::NotAliveUnregistered
                | ChangeKind::NotAliveDisposedUnregistered => {
                    (cache_change.data_value.clone(), false)
                }
            };

            let sample_info = SampleInfo {
                sample_state: cache_change.sample_state,
                view_state: instance.view_state,
                instance_state: instance.instance_state,
                disposed_generation_count: cache_change.disposed_generation_count,
                no_writers_generation_count: cache_change.no_writers_generation_count,
                sample_rank: 0,     // To be filled up after collection is created
                generation_rank: 0, // To be filled up after collection is created
                absolute_generation_rank,
                source_timestamp: cache_change.source_timestamp,
                instance_handle: cache_change.instance_handle,
                publication_handle: InstanceHandle::new(cache_change.writer_guid),
                valid_data,
            };

            (data, sample_info, absolute_generation_rank)
        }

        let match_all_sample_states = sample_state_mask == SampleStateMask::ANY;
        let match_all_view_states = view_state_mask == ViewStateMask::ANY;
        let match_all_instance_states = instance_state_mask == InstanceStateMask::ANY;

        if max_samples == 1 || self.sample_list.len() == 1 {
            if !take {
                for cache_change in &mut self.sample_list {
                    if let Some((instance_idx, _)) = match_sample(
                        cache_change,
                        specific_instance_handle,
                        &self.instances,
                        match_all_sample_states,
                        sample_state_mask,
                        match_all_view_states,
                        view_state_mask,
                        match_all_instance_states,
                        instance_state_mask,
                    ) {
                        let (data, mut sample_info, _) =
                            create_sample_info(cache_change, &self.instances[instance_idx]);
                        sample_info.sample_rank = 0;
                        sample_info.generation_rank = 0;
                        self.instances[instance_idx].mark_viewed();
                        cache_change.sample_state = SampleStateKind::Read;
                        return Ok(RawSampleCollection::Single((data, sample_info)));
                    }
                }
                return Err(DdsError::NoData);
            } else {
                let mut found_idx = None;
                for (idx, cache_change) in self.sample_list.iter().enumerate() {
                    if let Some((instance_idx, _)) = match_sample(
                        cache_change,
                        specific_instance_handle,
                        &self.instances,
                        match_all_sample_states,
                        sample_state_mask,
                        match_all_view_states,
                        view_state_mask,
                        match_all_instance_states,
                        instance_state_mask,
                    ) {
                        found_idx = Some((idx, instance_idx));
                        break;
                    }
                }
                if let Some((idx, instance_idx)) = found_idx {
                    let cache_change = self.sample_list.remove(idx);
                    let (data, mut sample_info, _) =
                        create_sample_info(&cache_change, &self.instances[instance_idx]);
                    sample_info.sample_rank = 0;
                    sample_info.generation_rank = 0;
                    self.instances[instance_idx].mark_viewed();
                    return Ok(RawSampleCollection::Single((data, sample_info)));
                } else {
                    return Err(DdsError::NoData);
                }
            }
        }

        let estimated_capacity = (max_samples as usize).min(self.sample_list.len());
        let mut samples = Vec::with_capacity(estimated_capacity);
        let mut instances_in_collection = InstancesTracker::new();

        let ordered_by_instance = specific_instance_handle.is_none()
            && self.instances.len() > 1
            && !(presentation.ordered_access
                && presentation.access_scope >= PresentationQosPolicyAccessScopeKind::Topic);

        if !take {
            if !ordered_by_instance {
                for cache_change in &mut self.sample_list {
                    if samples.len() as i32 == max_samples {
                        break;
                    }

                    if let Some((instance_idx, instance)) = match_sample(
                        cache_change,
                        specific_instance_handle,
                        &self.instances,
                        match_all_sample_states,
                        sample_state_mask,
                        match_all_view_states,
                        view_state_mask,
                        match_all_instance_states,
                        instance_state_mask,
                    ) {
                        let (data, sample_info, absolute_generation_rank) =
                            create_sample_info(cache_change, instance);

                        if self.instances.len() > 1 {
                            let inst_in_coll = instances_in_collection
                                .get_or_insert_mut(cache_change.instance_handle, instance_idx);
                            inst_in_coll.most_recent_sample_absolute_generation_rank =
                                absolute_generation_rank;
                        }

                        samples.push((data, sample_info));
                        cache_change.sample_state = SampleStateKind::Read;
                    }
                }
            } else {
                let mut instance_order = Vec::new();
                for cache_change in &self.sample_list {
                    if !instance_order.contains(&cache_change.instance_handle) {
                        instance_order.push(cache_change.instance_handle);
                    }
                }

                'read_outer: for target_handle in instance_order {
                    for cache_change in &mut self.sample_list {
                        if samples.len() as i32 == max_samples {
                            break 'read_outer;
                        }

                        if cache_change.instance_handle == target_handle {
                            if let Some((instance_idx, instance)) = match_sample(
                                cache_change,
                                specific_instance_handle,
                                &self.instances,
                                match_all_sample_states,
                                sample_state_mask,
                                match_all_view_states,
                                view_state_mask,
                                match_all_instance_states,
                                instance_state_mask,
                            ) {
                                let (data, sample_info, absolute_generation_rank) =
                                    create_sample_info(cache_change, instance);

                                let inst_in_coll = instances_in_collection
                                    .get_or_insert_mut(cache_change.instance_handle, instance_idx);
                                inst_in_coll.most_recent_sample_absolute_generation_rank =
                                    absolute_generation_rank;

                                samples.push((data, sample_info));
                                cache_change.sample_state = SampleStateKind::Read;
                            }
                        }
                    }
                }
            }
        } else if !ordered_by_instance {
            self.sample_list.retain_mut(|cache_change| {
                if samples.len() as i32 == max_samples {
                    return true;
                }

                if let Some((instance_idx, instance)) = match_sample(
                    cache_change,
                    specific_instance_handle,
                    &self.instances,
                    match_all_sample_states,
                    sample_state_mask,
                    match_all_view_states,
                    view_state_mask,
                    match_all_instance_states,
                    instance_state_mask,
                ) {
                    let (data, sample_info, absolute_generation_rank) =
                        create_sample_info(cache_change, instance);

                    if self.instances.len() > 1 {
                        let inst_in_coll = instances_in_collection
                            .get_or_insert_mut(cache_change.instance_handle, instance_idx);
                        inst_in_coll.most_recent_sample_absolute_generation_rank =
                            absolute_generation_rank;
                    }

                    samples.push((data, sample_info));
                    false
                } else {
                    true
                }
            });
        } else {
            let mut instance_order = Vec::new();
            for cache_change in &self.sample_list {
                if !instance_order.contains(&cache_change.instance_handle) {
                    instance_order.push(cache_change.instance_handle);
                }
            }

            let mut taken_indices = Vec::new();
            'take_outer: for target_handle in instance_order {
                for (idx, cache_change) in self.sample_list.iter().enumerate() {
                    if cache_change.instance_handle == target_handle
                        && match_sample(
                            cache_change,
                            specific_instance_handle,
                            &self.instances,
                            match_all_sample_states,
                            sample_state_mask,
                            match_all_view_states,
                            view_state_mask,
                            match_all_instance_states,
                            instance_state_mask,
                        )
                        .is_some()
                    {
                        taken_indices.push(idx);
                        if taken_indices.len() as i32 == max_samples {
                            break 'take_outer;
                        }
                    }
                }
            }

            for &idx in &taken_indices {
                let cache_change = &self.sample_list[idx];
                let (instance_idx, instance) = match_sample(
                    cache_change,
                    specific_instance_handle,
                    &self.instances,
                    match_all_sample_states,
                    sample_state_mask,
                    match_all_view_states,
                    view_state_mask,
                    match_all_instance_states,
                    instance_state_mask,
                )
                .unwrap();
                let (data, sample_info, absolute_generation_rank) =
                    create_sample_info(cache_change, instance);
                let inst_in_coll = instances_in_collection
                    .get_or_insert_mut(cache_change.instance_handle, instance_idx);
                inst_in_coll.most_recent_sample_absolute_generation_rank = absolute_generation_rank;
                samples.push((data, sample_info));
            }

            let mut taken_set = alloc::vec![false; self.sample_list.len()];
            for &idx in &taken_indices {
                taken_set[idx] = true;
            }
            let mut i = 0;
            self.sample_list.retain(|_| {
                let keep = !taken_set[i];
                i += 1;
                keep
            });
        }

        if samples.is_empty() {
            Err(DdsError::NoData)
        } else {
            // After the collection is created, update relative generation rank and sample rank in a single reverse pass
            if self.instances.len() == 1 {
                let most_recent_rank = samples.last().unwrap().1.absolute_generation_rank;
                for (i, (_, sample_info)) in samples.iter_mut().rev().enumerate() {
                    sample_info.generation_rank =
                        sample_info.absolute_generation_rank - most_recent_rank;
                    sample_info.sample_rank = i as i32;
                }
                self.instances[0].mark_viewed();
            } else if instances_in_collection.len == 1 {
                let inst = &instances_in_collection.as_slice()[0];
                let most_recent_rank = inst.most_recent_sample_absolute_generation_rank;
                for (i, (_, sample_info)) in samples.iter_mut().rev().enumerate() {
                    sample_info.generation_rank =
                        sample_info.absolute_generation_rank - most_recent_rank;
                    sample_info.sample_rank = i as i32;
                }
                self.instances[inst.instance_index].mark_viewed();
            } else {
                for (_, sample_info) in samples.iter_mut().rev() {
                    let instance_in_coll = instances_in_collection
                        .as_slice_mut()
                        .iter_mut()
                        .find(|x| x.handle == sample_info.instance_handle)
                        .expect("Instance handle must exist on collection");

                    sample_info.generation_rank = sample_info.absolute_generation_rank
                        - instance_in_coll.most_recent_sample_absolute_generation_rank;

                    sample_info.sample_rank = instance_in_coll.sample_rank_counter;
                    instance_in_coll.sample_rank_counter += 1;
                }

                for inst in instances_in_collection.as_slice() {
                    self.instances[inst.instance_index].mark_viewed();
                }
            }

            if samples.len() == 1 {
                Ok(RawSampleCollection::Single(samples.pop().unwrap()))
            } else {
                Ok(RawSampleCollection::Multiple(samples))
            }
        }
    }

    pub fn next_instance(
        &mut self,
        previous_handle: &Option<InstanceHandle>,
    ) -> Option<InstanceHandle> {
        match previous_handle {
            Some(p) => self
                .instances
                .iter()
                .map(|x| x.handle())
                .filter(|&h| h > p)
                .min()
                .cloned(),
            None => self.instances.iter().map(|x| x.handle()).min().cloned(),
        }
    }

    pub fn has_instance(&self, instance_handle: &InstanceHandle) -> bool {
        self.instances.iter().any(|x| x.handle() == instance_handle)
    }

    #[tracing::instrument(skip(self))]
    pub fn add_reader_change(
        &mut self,
        writer_guid: Guid,
        data_value: Arc<[u8]>,
        change_kind: ChangeKind,
        change_instance_handle: [u8; 16],
        change_source_timestamp: Option<Time>,
        reception_timestamp: Time,
    ) -> DdsResult<AddChangeResult> {
        let instance_handle = InstanceHandle::new(change_instance_handle);

        if matches!(
            change_kind,
            ChangeKind::NotAliveDisposed
                | ChangeKind::NotAliveUnregistered
                | ChangeKind::NotAliveDisposedUnregistered
        ) && !self
            .instances
            .iter()
            .any(|x| x.handle() == &instance_handle)
        {
            return Err(DdsError::Error(
                "Received message changing state of unknown instance".to_string(),
            ));
        }

        // data_reader exclusive access if the writer is not allowed to write the sample do an early return
        if self.qos.ownership.kind == OwnershipQosPolicyKind::Exclusive {
            // Get the InstanceHandle of the data writer owning this instance
            if let Some(instance_owner) = self
                .instance_ownership
                .iter()
                .find(|x| x.instance_handle == instance_handle)
            {
                let instance_writer = InstanceHandle::new(writer_guid.into());
                let Some(sample_owner) = self
                    .matched_publication_list
                    .iter()
                    .find(|x| x.key().value == instance_owner.owner_handle.as_ref())
                else {
                    return Ok(AddChangeResult::NotAdded);
                };
                let Some(sample_writer) = self
                    .matched_publication_list
                    .iter()
                    .find(|x| &x.key().value == instance_writer.as_ref())
                else {
                    return Ok(AddChangeResult::NotAdded);
                };
                if instance_owner.owner_handle != writer_guid
                    && sample_writer.ownership_strength().value
                        <= sample_owner.ownership_strength().value
                {
                    return Ok(AddChangeResult::NotAdded);
                }
            }
        }

        let is_sample_of_interest_based_on_time = {
            if self.qos.time_based_filter.minimum_separation
                > DurationKind::Finite(Duration::new(0, 0))
            {
                if let Some(instance) = self.instances.iter().find(|x| x.handle == instance_handle)
                {
                    if let Some(last_accepted_time) = instance.last_accepted_source_timestamp {
                        if let Some(sample_source_time) = change_source_timestamp {
                            if sample_source_time >= last_accepted_time {
                                let sample_separation = sample_source_time - last_accepted_time;
                                DurationKind::Finite(sample_separation)
                                    >= self.qos.time_based_filter.minimum_separation
                            } else {
                                false
                            }
                        } else {
                            true
                        }
                    } else {
                        true
                    }
                } else {
                    true
                }
            } else {
                true
            }
        };

        if !is_sample_of_interest_based_on_time {
            return Ok(AddChangeResult::NotAdded);
        }

        let is_max_samples_limit_reached = {
            let total_samples = self
                .sample_list
                .iter()
                .filter(|cc| cc.kind == ChangeKind::Alive)
                .count();

            total_samples == self.qos.resource_limits.max_samples
        };
        let is_max_instances_limit_reached = {
            let mut instance_handle_list = Vec::new();
            for sample_handle in self.sample_list.iter().map(|x| x.instance_handle) {
                if !instance_handle_list.contains(&sample_handle) {
                    instance_handle_list.push(sample_handle);
                }
            }

            if instance_handle_list.contains(&instance_handle) {
                false
            } else {
                instance_handle_list.len() == self.qos.resource_limits.max_instances
            }
        };
        let is_max_samples_per_instance_limit_reached = {
            let total_samples_of_instance = self
                .sample_list
                .iter()
                .filter(|cc| cc.instance_handle == instance_handle)
                .count();

            total_samples_of_instance == self.qos.resource_limits.max_samples_per_instance
        };
        if is_max_samples_limit_reached {
            return Ok(AddChangeResult::Rejected(
                instance_handle,
                SampleRejectedStatusKind::RejectedBySamplesLimit,
            ));
        } else if is_max_instances_limit_reached {
            return Ok(AddChangeResult::Rejected(
                instance_handle,
                SampleRejectedStatusKind::RejectedByInstancesLimit,
            ));
        } else if is_max_samples_per_instance_limit_reached {
            return Ok(AddChangeResult::Rejected(
                instance_handle,
                SampleRejectedStatusKind::RejectedBySamplesPerInstanceLimit,
            ));
        }
        let num_alive_samples_of_instance = self
            .sample_list
            .iter()
            .filter(|cc| cc.instance_handle == instance_handle && cc.kind == ChangeKind::Alive)
            .count() as u32;

        if let HistoryQosPolicyKind::KeepLast(depth) = self.qos.history.kind {
            if depth == num_alive_samples_of_instance {
                let index_sample_to_remove = self
                    .sample_list
                    .iter()
                    .position(|cc| {
                        cc.instance_handle == instance_handle && cc.kind == ChangeKind::Alive
                    })
                    .expect("Samples must exist");
                self.sample_list.remove(index_sample_to_remove);
            }
        }

        let (disposed_generation_count, no_writers_generation_count) = match change_kind {
            ChangeKind::Alive | ChangeKind::AliveFiltered => {
                match self
                    .instances
                    .iter_mut()
                    .find(|x| x.handle() == &instance_handle)
                {
                    Some(x) => {
                        x.update_state(
                            change_kind,
                            writer_guid.into(),
                            Some(reception_timestamp),
                            change_source_timestamp,
                        );
                        (
                            x.most_recent_disposed_generation_count,
                            x.most_recent_no_writers_generation_count,
                        )
                    }
                    None => {
                        let mut s = InstanceState::new(instance_handle);
                        s.update_state(
                            change_kind,
                            writer_guid.into(),
                            Some(reception_timestamp),
                            change_source_timestamp,
                        );
                        let counts = (
                            s.most_recent_disposed_generation_count,
                            s.most_recent_no_writers_generation_count,
                        );
                        self.instances.push(s);
                        counts
                    }
                }
            }
            ChangeKind::NotAliveDisposed
            | ChangeKind::NotAliveUnregistered
            | ChangeKind::NotAliveDisposedUnregistered => {
                let instance = self
                    .instances
                    .iter_mut()
                    .find(|x| x.handle() == &instance_handle)
                    .expect("Instance must exist");
                instance.update_state(
                    change_kind,
                    writer_guid.into(),
                    Some(reception_timestamp),
                    change_source_timestamp,
                );
                (
                    instance.most_recent_disposed_generation_count,
                    instance.most_recent_no_writers_generation_count,
                )
            }
        };

        let sample = ReaderSample {
            kind: change_kind,
            writer_guid: writer_guid.into(),
            instance_handle,
            source_timestamp: change_source_timestamp,
            reception_timestamp,
            data_value,
            sample_state: SampleStateKind::NotRead,
            disposed_generation_count,
            no_writers_generation_count,
        };
        tracing::debug!(cache_change = ?sample, "Adding change to data reader history cache");

        match self.qos.destination_order.kind {
            DestinationOrderQosPolicyKind::BySourceTimestamp => {
                // Insert the element at the place where the first source timestamp is bigger than the currently received one
                let insert_position = self
                    .sample_list
                    .iter()
                    .position(|x| x.source_timestamp > sample.source_timestamp)
                    .unwrap_or(0);
                self.sample_list.insert(insert_position, sample);
            }
            DestinationOrderQosPolicyKind::ByReceptionTimestamp => self.sample_list.push(sample),
        }

        if self.qos.ownership.kind == OwnershipQosPolicyKind::Exclusive {
            if matches!(
                change_kind,
                ChangeKind::NotAliveDisposed
                    | ChangeKind::NotAliveUnregistered
                    | ChangeKind::NotAliveDisposedUnregistered
            ) {
                if let Some(i) = self
                    .instance_ownership
                    .iter()
                    .position(|x| x.instance_handle == instance_handle)
                {
                    self.instance_ownership.remove(i);
                }
            } else {
                match self
                    .instance_ownership
                    .iter_mut()
                    .find(|x| x.instance_handle == instance_handle)
                {
                    Some(x) => {
                        x.owner_handle = writer_guid.into();
                        if x.last_received_time < reception_timestamp {
                            x.last_received_time = reception_timestamp;
                        }
                    }
                    None => self.instance_ownership.push(InstanceOwnership {
                        instance_handle,
                        last_received_time: reception_timestamp,
                        owner_handle: writer_guid.into(),
                    }),
                }
            }
        }
        Ok(AddChangeResult::Added)
    }

    pub fn get_matched_publications(&self) -> Vec<InstanceHandle> {
        self.matched_publication_list
            .iter()
            .map(|x| InstanceHandle::new(x.key().value))
            .collect()
    }

    pub fn read(
        &mut self,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
        presentation: &PresentationQosPolicy,
    ) -> DdsResult<SampleList> {
        if !self.enabled {
            return Err(DdsError::NotEnabled);
        }

        self.create_sample_collection(
            max_samples,
            sample_state_mask,
            view_state_mask,
            instance_state_mask,
            specific_instance_handle,
            false,
            presentation,
        )
    }

    pub fn take(
        &mut self,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
        presentation: &PresentationQosPolicy,
    ) -> DdsResult<SampleList> {
        if !self.enabled {
            return Err(DdsError::NotEnabled);
        }

        self.create_sample_collection(
            max_samples,
            sample_state_mask,
            view_state_mask,
            instance_state_mask,
            specific_instance_handle,
            true,
            presentation,
        )
    }
}
