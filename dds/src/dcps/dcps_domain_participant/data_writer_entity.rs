use crate::{
    dcps::xtypes_glue::key_and_instance_handle::{
        KeyHolderData, KeyHolderType, get_instance_handle_from_key_holder_data,
    },
    infrastructure::{
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::DataWriterQos,
        qos_policy::{
            DataRepresentationQosPolicy, HistoryQosPolicyKind, Length, ReliabilityQosPolicyKind,
            XCDR_DATA_REPRESENTATION, XCDR2_DATA_REPRESENTATION,
        },
        status::OfferedIncompatibleQosStatus,
        time::{Duration, DurationKind, Time},
    },
    rtps::{
        cache_change::CacheChangeWrite,
        stateful_writer::RtpsStatefulWriter,
        types::{ChangeKind, OriginalWriterInfo, ReaderProxy, SequenceNumber, TopicKind},
    },
    rtps_messages::submessage_elements::ParameterListWrite,
    xtypes::{
        dynamic_type::{DynamicData, DynamicType},
        serializer::{serialize_cdr1_be, serialize_cdr1_le, serialize_cdr2_be, serialize_cdr2_le},
    },
};
use alloc::{collections::VecDeque, sync::Arc, vec::Vec};

use super::rtps_traits::RtpsWriter;

pub struct RegisteredInstanceInfo {
    pub instance_handle: InstanceHandle,
    pub last_write_time: Option<Time>,
    pub samples: VecDeque<i64>,
}

#[derive(Default)]
pub struct IncompatibleSubscriptions {
    pub incompatible_subscription_list: Vec<InstanceHandle>,
    pub offered_incompatible_qos_status: OfferedIncompatibleQosStatus,
}

pub struct DataWriterEntity<T> {
    pub instance_handle: InstanceHandle,
    pub transport_writer: T,
    pub changes: Vec<CacheChangeWrite>,
    pub topic_name: Arc<str>,
    pub enabled: bool,
    pub last_change_sequence_number: i64,
    pub qos: DataWriterQos,
    pub registered_instance_info: Vec<RegisteredInstanceInfo>,
    pub key_holder_type: KeyHolderType,
    pub is_in_coherent_set: bool,
    pub first_coherent_sequence_number: Option<SequenceNumber>,
}

impl<T> DataWriterEntity<T> {
    pub fn add_change(&mut self, cache_change: CacheChangeWrite) {
        self.last_change_sequence_number = self
            .last_change_sequence_number
            .max(cache_change.sequence_number);
        self.changes.push(cache_change);
    }

    pub fn changes(&self) -> &[CacheChangeWrite] {
        &self.changes
    }

    pub fn changes_mut(&mut self) -> &mut Vec<CacheChangeWrite> {
        &mut self.changes
    }
}

impl DataWriterEntity<RtpsStatefulWriter> {
    pub fn add_matched_reader(&mut self, reader_proxy: ReaderProxy) {
        self.transport_writer
            .add_matched_reader(reader_proxy, self.last_change_sequence_number);
    }

    pub fn time_until_next_heartbeat(&self, now: Time) -> Option<Duration> {
        self.transport_writer
            .time_until_next_heartbeat(&self.changes, now)
    }
}

impl<T: RtpsWriter> DataWriterEntity<T> {
    pub fn new(
        instance_handle: InstanceHandle,
        transport_writer: T,
        topic_name: Arc<str>,
        qos: DataWriterQos,
        key_holder_type: KeyHolderType,
    ) -> Self {
        Self {
            instance_handle,
            transport_writer,
            changes: Vec::new(),
            topic_name,
            enabled: false,
            last_change_sequence_number: 0,
            qos,
            registered_instance_info: Vec::new(),
            key_holder_type,
            is_in_coherent_set: false,
            first_coherent_sequence_number: None,
        }
    }

    /// For KEEP_ALL, drop from the per-instance bookkeeping the samples that have left
    /// the history: acknowledged and pruned, or expired. Without this a KEEP_ALL writer
    /// counted every sample it ever wrote against RESOURCE_LIMITS and failed with
    /// OutOfResources for good once it reached max_samples. A KEEP_LAST writer keeps
    /// counting the last samples of each instance, as its history holds them.
    fn forget_removed_samples(&mut self) {
        if self.qos.history.kind != HistoryQosPolicyKind::KeepAll {
            return;
        }
        let changes = &self.changes;
        for instance in &mut self.registered_instance_info {
            instance.samples.retain(|sn| {
                changes
                    .binary_search_by_key(sn, |c| c.sequence_number)
                    .is_ok()
            });
        }
    }

    /// Whether a write of `instance_handle` must wait for acknowledgments: the history
    /// is full, and acknowledgments can make room in it. A reliable KEEP_LAST writer
    /// waits when the oldest sample of the instance isn't acknowledged yet. A reliable
    /// KEEP_ALL writer waits when RESOURCE_LIMITS are reached while some sample isn't
    /// acknowledged (DDS 1.4 §2.2.3.18, up to max_blocking_time: §2.2.2.4.2.11);
    /// otherwise the write fails with OutOfResources.
    pub fn must_wait_for_acknowledgments(&mut self, instance_handle: InstanceHandle) -> bool {
        if self.qos.reliability.kind != ReliabilityQosPolicyKind::Reliable {
            return false;
        }
        self.forget_removed_samples();
        let instance_samples = self
            .registered_instance_info
            .iter()
            .find(|x| x.instance_handle == instance_handle)
            .map(|x| &x.samples);
        match self.qos.history.kind {
            HistoryQosPolicyKind::KeepLast(depth) => instance_samples
                .filter(|samples| samples.len() >= depth as usize)
                .and_then(|samples| samples.front())
                .is_some_and(|&oldest| !self.transport_writer.is_change_acknowledged(oldest)),
            HistoryQosPolicyKind::KeepAll => {
                let limits = &self.qos.resource_limits;
                let instance_full = match limits.max_samples_per_instance {
                    Length::Limited(max) => {
                        instance_samples.is_some_and(|samples| samples.len() >= max as usize)
                    }
                    Length::Unlimited => false,
                };
                let total_full = match limits.max_samples {
                    Length::Limited(max) => {
                        let total: usize = self
                            .registered_instance_info
                            .iter()
                            .map(|x| x.samples.len())
                            .sum();
                        total >= max as usize
                    }
                    Length::Unlimited => false,
                };
                (instance_full || total_full)
                    && self
                        .registered_instance_info
                        .iter()
                        .flat_map(|x| x.samples.iter())
                        .any(|&sn| !self.transport_writer.is_change_acknowledged(sn))
            }
        }
    }

    pub fn write_w_timestamp(
        &mut self,
        sample_instance_handle: InstanceHandle,
        serialized_data: Vec<u8>,
        sample_timestamp: Time,
        now: Time,
        group_coherent_set: Option<SequenceNumber>,
        group_seq_num: Option<SequenceNumber>,
    ) -> DdsResult<()> {
        self.forget_removed_samples();
        if !self
            .registered_instance_info
            .iter()
            .any(|x| x.instance_handle == sample_instance_handle)
        {
            if self.registered_instance_info.len() < self.qos.resource_limits.max_instances {
                self.registered_instance_info.push(RegisteredInstanceInfo {
                    instance_handle: sample_instance_handle,
                    last_write_time: None,
                    samples: VecDeque::new(),
                });
            } else {
                return Err(DdsError::OutOfResources);
            }
        }

        if let Length::Limited(max_samples_per_instance) =
            self.qos.resource_limits.max_samples_per_instance
        {
            // If the history Qos guarantess that the number of samples
            // is below the limit there is no need to check
            match self.qos.history.kind {
                HistoryQosPolicyKind::KeepLast(depth)
                    if depth as i32 <= max_samples_per_instance => {}
                _ => {
                    if let Some(s) = self
                        .registered_instance_info
                        .iter()
                        .find(|x| x.instance_handle == sample_instance_handle)
                    {
                        // Only Alive changes count towards the resource limits
                        if s.samples.len() >= max_samples_per_instance as usize {
                            return Err(DdsError::OutOfResources);
                        }
                    }
                }
            }
        }

        if let Length::Limited(max_samples) = self.qos.resource_limits.max_samples {
            let total_samples = self
                .registered_instance_info
                .iter()
                .fold(0, |acc, x| acc + x.samples.len());
            let will_evict = match self.qos.history.kind {
                HistoryQosPolicyKind::KeepLast(depth) => self
                    .registered_instance_info
                    .iter()
                    .find(|x| x.instance_handle == sample_instance_handle)
                    .and_then(|s| {
                        if s.samples.len() >= depth as usize {
                            s.samples.front().copied()
                        } else {
                            None
                        }
                    })
                    .is_some_and(|oldest_sn| {
                        self.qos.reliability.kind != ReliabilityQosPolicyKind::Reliable
                            || self.transport_writer.is_change_acknowledged(oldest_sn)
                    }),
                HistoryQosPolicyKind::KeepAll => false,
            };

            if total_samples.saturating_sub(usize::from(will_evict)) >= max_samples as usize {
                return Err(DdsError::OutOfResources);
            }
        }

        self.last_change_sequence_number += 1;
        let coherent_set = if self.is_in_coherent_set {
            if self.first_coherent_sequence_number.is_none() {
                self.first_coherent_sequence_number = Some(self.last_change_sequence_number);
            }
            self.first_coherent_sequence_number
        } else {
            None
        };

        let original_writer_info = Some(OriginalWriterInfo {
            original_writer_guid: self.transport_writer.guid(),
            original_writer_sn: group_seq_num.unwrap_or(self.last_change_sequence_number),
        });
        let change = CacheChangeWrite {
            writer_guid: self.transport_writer.guid(),
            sequence_number: self.last_change_sequence_number,
            source_timestamp: sample_timestamp.into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::Alive,
                instance_handle: if self.key_holder_type.is_empty() {
                    None
                } else {
                    Some(sample_instance_handle.into())
                },
                original_writer_info,
                coherent_set,
                group_coherent_set,
                group_seq_num,
                writer_group_info: None,
            },
            data_value: serialized_data.into(),
        };

        let instance_info = self
            .registered_instance_info
            .iter_mut()
            .find(|x| x.instance_handle == sample_instance_handle)
            .expect("Instance info must exist");

        match &mut instance_info.last_write_time {
            Some(last_write_time) => {
                if *last_write_time < sample_timestamp {
                    *last_write_time = sample_timestamp;
                }
            }
            None => {
                instance_info.last_write_time = Some(sample_timestamp);
            }
        }

        if let DurationKind::Finite(lifespan_duration) = self.qos.lifespan.duration {
            let duration_until_expired = sample_timestamp - now + lifespan_duration;
            if duration_until_expired <= Duration::new(0, 0) {
                return Ok(());
            }
        }

        if let HistoryQosPolicyKind::KeepLast(depth) = self.qos.history.kind {
            while instance_info.samples.len() >= depth as usize {
                let Some(&oldest_seq_num) = instance_info.samples.front() else {
                    break;
                };
                if self.qos.reliability.kind == ReliabilityQosPolicyKind::Reliable
                    && !self.transport_writer.is_change_acknowledged(oldest_seq_num)
                {
                    break;
                }
                instance_info.samples.pop_front();
                self.changes
                    .retain(|cc| cc.sequence_number != oldest_seq_num);
            }
        }

        instance_info.samples.push_back(change.sequence_number);

        self.add_change(change);

        Ok(())
    }

    pub fn dispose_w_timestamp(
        &mut self,
        instance_handle: InstanceHandle,
        serialized_key: Vec<u8>,
        timestamp: Time,
        group_coherent_set: Option<SequenceNumber>,
        group_seq_num: Option<SequenceNumber>,
    ) -> DdsResult<()> {
        if !self.enabled {
            return Err(DdsError::NotEnabled);
        }

        let Some(instance_info) = self
            .registered_instance_info
            .iter_mut()
            .find(|x| x.instance_handle == instance_handle)
        else {
            return Err(DdsError::BadParameter);
        };

        instance_info.last_write_time = None;

        self.last_change_sequence_number += 1;
        let coherent_set = if self.is_in_coherent_set {
            if self.first_coherent_sequence_number.is_none() {
                self.first_coherent_sequence_number = Some(self.last_change_sequence_number);
            }
            self.first_coherent_sequence_number
        } else {
            None
        };

        let original_writer_info = Some(OriginalWriterInfo {
            original_writer_guid: self.transport_writer.guid(),
            original_writer_sn: group_seq_num.unwrap_or(self.last_change_sequence_number),
        });

        let cache_change = CacheChangeWrite {
            writer_guid: self.transport_writer.guid(),
            sequence_number: self.last_change_sequence_number,
            source_timestamp: timestamp.into(),
            inline_qos: ParameterListWrite {
                kind: ChangeKind::NotAliveDisposed,
                instance_handle: Some(instance_handle.into()),
                original_writer_info,
                coherent_set,
                group_coherent_set,
                group_seq_num,
                writer_group_info: None,
            },
            data_value: serialized_key.into(),
        };
        self.add_change(cache_change);

        Ok(())
    }

    pub fn register_w_timestamp(
        &mut self,
        dynamic_data: &DynamicData<'static>,
        type_support: &DynamicType<'static>,
        timestamp: Time,
    ) -> DdsResult<Option<InstanceHandle>> {
        if !self.enabled {
            return Err(DdsError::NotEnabled);
        }

        let key_holder_type = KeyHolderType::new(&dynamic_data.r#type());
        let key_holder_data = KeyHolderData::from_dynamic_data(dynamic_data, &key_holder_type)?;

        if TopicKind::from(type_support) == TopicKind::NoKey {
            return Err(DdsError::IllegalOperation);
        }

        let instance_handle = get_instance_handle_from_key_holder_data(&key_holder_data)?;

        if let Some(instance_info) = self
            .registered_instance_info
            .iter_mut()
            .find(|x| x.instance_handle == instance_handle)
        {
            instance_info.last_write_time = Some(timestamp);
        } else if self.registered_instance_info.len() < self.qos.resource_limits.max_instances {
            self.registered_instance_info.push(RegisteredInstanceInfo {
                instance_handle,
                last_write_time: Some(timestamp),
                samples: VecDeque::new(),
            });
        } else {
            return Err(DdsError::OutOfResources);
        }

        Ok(Some(instance_handle))
    }

    pub fn unregister_w_timestamp(
        &mut self,
        instance_handle: InstanceHandle,
        serialized_key: Vec<u8>,
        timestamp: Time,
        group_coherent_set: Option<SequenceNumber>,
        group_seq_num: Option<SequenceNumber>,
    ) -> DdsResult<()> {
        if !self.enabled {
            return Err(DdsError::NotEnabled);
        }

        let Some(instance_idx) = self
            .registered_instance_info
            .iter()
            .position(|x| x.instance_handle == instance_handle)
        else {
            return Err(DdsError::BadParameter);
        };

        self.registered_instance_info.remove(instance_idx);

        self.last_change_sequence_number += 1;
        let coherent_set = if self.is_in_coherent_set {
            if self.first_coherent_sequence_number.is_none() {
                self.first_coherent_sequence_number = Some(self.last_change_sequence_number);
            }
            self.first_coherent_sequence_number
        } else {
            None
        };
        let kind = if self
            .qos
            .writer_data_lifecycle
            .autodispose_unregistered_instances
        {
            ChangeKind::NotAliveDisposedUnregistered
        } else {
            ChangeKind::NotAliveUnregistered
        };

        let original_writer_info = Some(OriginalWriterInfo {
            original_writer_guid: self.transport_writer.guid(),
            original_writer_sn: group_seq_num.unwrap_or(self.last_change_sequence_number),
        });

        let cache_change = CacheChangeWrite {
            writer_guid: self.transport_writer.guid(),
            sequence_number: self.last_change_sequence_number,
            source_timestamp: timestamp.into(),
            inline_qos: ParameterListWrite {
                kind,
                instance_handle: Some(instance_handle.into()),
                original_writer_info,
                coherent_set,
                group_coherent_set,
                group_seq_num,
                writer_group_info: None,
            },
            data_value: serialized_key.into(),
        };
        self.add_change(cache_change);
        Ok(())
    }
}

pub fn serialize<'a>(
    dynamic_data: &DynamicData<'a>,
    representation: &DataRepresentationQosPolicy,
) -> DdsResult<Vec<u8>> {
    Ok(
        if representation.value.is_empty() || representation.value[0] == XCDR_DATA_REPRESENTATION {
            if cfg!(target_endian = "big") {
                serialize_cdr1_be(dynamic_data)
            } else {
                serialize_cdr1_le(dynamic_data)
            }
        } else if representation.value[0] == XCDR2_DATA_REPRESENTATION {
            if cfg!(target_endian = "big") {
                serialize_cdr2_be(dynamic_data)
            } else {
                serialize_cdr2_le(dynamic_data)
            }
        } else {
            panic!("Invalid data representation")
        }?,
    )
}
