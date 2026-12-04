use crate::{
    builtin_topics::SubscriptionBuiltinTopicData,
    dcps::{
        channels::{mpsc::MpscSender, oneshot::OneshotSender},
        dcps_domain_participant::data_writer_entity::{
            DataWriterEntity, IncompatibleSubscriptions,
        },
        listeners::domain_participant_listener::ListenerMail,
        status_condition::DcpsStatusCondition,
        status_mask::StatusMask,
        xtypes_glue::key_and_instance_handle::KeyHolderType,
    },
    infrastructure::{
        error::DdsResult,
        instance::InstanceHandle,
        qos::DataWriterQos,
        qos_policy::{DurabilityQosPolicyKind, HistoryQosPolicyKind},
        status::{OfferedDeadlineMissedStatus, PublicationMatchedStatus, StatusKind},
        time::Time,
    },
    rtps::{stateful_writer::RtpsStatefulWriter, types::ChangeKind},
    xtypes::dynamic_type::DynamicData,
};
use alloc::{sync::Arc, vec::Vec};
use core::ops::{Deref, DerefMut};

pub struct PendingWriteSample {
    pub dynamic_data: DynamicData<'static>,
    pub timestamp: Time,
    pub reply_sender: OneshotSender<DdsResult<()>>,
    pub expiration_time: Option<Time>,
}

pub struct UserDefinedDataWriter {
    pub writer: DataWriterEntity<RtpsStatefulWriter>,
    pub listener_sender: Option<MpscSender<ListenerMail>>,
    pub listener_mask: StatusMask,
    pub status_condition: DcpsStatusCondition,
    pub matched_subscription_list: Vec<SubscriptionBuiltinTopicData>,
    pub publication_matched_status: PublicationMatchedStatus,
    pub incompatible_subscriptions: IncompatibleSubscriptions,
    pub offered_deadline_missed_status: OfferedDeadlineMissedStatus,
    /// Member used for notifying reliable writers which are waiting to send
    /// their samples without losing data
    pub acknowledgement_notification: Option<OneshotSender<()>>,
    /// Member used to notify the external user which called the
    /// wait_for_acknowledgments method
    pub wait_for_acknowledgments_notification: Vec<OneshotSender<DdsResult<()>>>,
    pub pending_write_sample: Option<PendingWriteSample>,
}

impl Deref for UserDefinedDataWriter {
    type Target = DataWriterEntity<RtpsStatefulWriter>;
    fn deref(&self) -> &Self::Target {
        &self.writer
    }
}

impl DerefMut for UserDefinedDataWriter {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.writer
    }
}

impl UserDefinedDataWriter {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        instance_handle: InstanceHandle,
        transport_writer: RtpsStatefulWriter,
        topic_name: Arc<str>,
        listener_sender: Option<MpscSender<ListenerMail>>,
        listener_mask: StatusMask,
        qos: DataWriterQos,
        key_holder_type: KeyHolderType,
    ) -> Self {
        Self {
            writer: DataWriterEntity::new(
                instance_handle,
                transport_writer,
                topic_name,
                qos,
                key_holder_type,
            ),
            listener_sender,
            listener_mask,
            status_condition: DcpsStatusCondition::default(),
            matched_subscription_list: Vec::new(),
            publication_matched_status: PublicationMatchedStatus::const_default(),
            incompatible_subscriptions: IncompatibleSubscriptions::default(),
            offered_deadline_missed_status: OfferedDeadlineMissedStatus::const_default(),
            acknowledgement_notification: None,
            wait_for_acknowledgments_notification: Vec::new(),
            pending_write_sample: None,
        }
    }

    pub fn remove_matched_subscription(&mut self, subscription_handle: &InstanceHandle) {
        let Some(i) = self
            .matched_subscription_list
            .iter()
            .position(|x| &x.key().value == subscription_handle.as_ref())
        else {
            return;
        };
        self.matched_subscription_list.remove(i);
        self.writer
            .transport_writer
            .delete_matched_reader((*subscription_handle.as_ref()).into());

        self.publication_matched_status.current_count = self.matched_subscription_list.len() as i32;
        self.publication_matched_status.current_count_change -= 1;
        self.status_condition
            .add_communication_state(StatusKind::PublicationMatched);

        self.complete_satisfied_acknowledgment_waits();
        self.prune_obsolete_changes();
    }

    pub fn remove_matched_subscriptions_by_prefix(&mut self, prefix: [u8; 12]) {
        let mut removed_count = 0i32;
        self.matched_subscription_list.retain(|subscription| {
            if subscription.key.value[..12] == prefix {
                self.writer
                    .transport_writer
                    .delete_matched_reader(subscription.key.value.into());
                removed_count += 1;
                false
            } else {
                true
            }
        });
        if removed_count == 0 {
            return;
        }

        self.publication_matched_status.current_count = self.matched_subscription_list.len() as i32;
        self.publication_matched_status.current_count_change -= removed_count;
        self.status_condition
            .add_communication_state(StatusKind::PublicationMatched);

        self.complete_satisfied_acknowledgment_waits();
        self.prune_obsolete_changes();
    }

    /// Prune RTPS writer cache changes that are no longer needed by matched
    /// readers or late-joining `TransientLocal` readers.
    pub fn prune_obsolete_changes(&mut self) {
        let is_volatile = self.writer.qos.durability.kind == DurabilityQosPolicyKind::Volatile;
        let keep_last_depth = match self.writer.qos.history.kind {
            HistoryQosPolicyKind::KeepLast(depth) => Some(depth as usize),
            HistoryQosPolicyKind::KeepAll => None,
        };
        let is_in_coherent_set = self.writer.is_in_coherent_set;
        let mut seen_instances: Vec<([u8; 16], usize)> = Vec::new();
        let mut to_remove = Vec::new();

        for change in self.writer.transport_writer.changes().iter().rev() {
            let in_active_coherent_set = is_in_coherent_set
                && (change.inline_qos.coherent_set.is_some()
                    || change.inline_qos.group_coherent_set.is_some());

            if in_active_coherent_set
                || !self
                    .writer
                    .transport_writer
                    .is_change_acknowledged(change.sequence_number)
            {
                if let Some(handle) = change.inline_qos.instance_handle {
                    let is_alive = matches!(
                        change.inline_qos.kind,
                        ChangeKind::Alive | ChangeKind::AliveFiltered
                    );
                    if let Some((_, alive_count)) =
                        seen_instances.iter_mut().find(|(h, _)| *h == handle)
                    {
                        if is_alive {
                            *alive_count += 1;
                        }
                    } else {
                        seen_instances.push((handle, usize::from(is_alive)));
                    }
                }
                continue;
            }

            if is_volatile {
                to_remove.push(change.sequence_number);
                continue;
            }

            let Some(handle) = change.inline_qos.instance_handle else {
                continue;
            };

            let entry = seen_instances.iter_mut().find(|(h, _)| *h == handle);
            match change.inline_qos.kind {
                ChangeKind::NotAliveUnregistered => {
                    to_remove.push(change.sequence_number);
                }
                ChangeKind::NotAliveDisposed | ChangeKind::NotAliveDisposedUnregistered => {
                    if entry.is_some() {
                        to_remove.push(change.sequence_number);
                    } else {
                        seen_instances.push((handle, 0));
                    }
                }
                ChangeKind::Alive | ChangeKind::AliveFiltered => {
                    let exceed_depth = match (keep_last_depth, &entry) {
                        (Some(depth), Some((_, alive_count))) => *alive_count >= depth,
                        _ => false,
                    };
                    if exceed_depth {
                        to_remove.push(change.sequence_number);
                    } else if let Some((_, alive_count)) = entry {
                        *alive_count += 1;
                    } else {
                        seen_instances.push((handle, 1));
                    }
                }
            }
        }

        if !to_remove.is_empty() {
            self.writer
                .transport_writer
                .changes_mut()
                .retain(|c| !to_remove.contains(&c.sequence_number));
        }
    }

    fn complete_satisfied_acknowledgment_waits(&mut self) {
        // Removed readers can no longer acknowledge changes. Complete pending
        // waits only when every remaining reliable reader has acknowledged.
        if self
            .writer
            .transport_writer
            .is_change_acknowledged(self.writer.last_change_sequence_number)
        {
            for notification in self.wait_for_acknowledgments_notification.drain(..) {
                notification.send(Ok(()));
            }
        }
    }

    pub fn get_offered_deadline_missed_status(&mut self) -> OfferedDeadlineMissedStatus {
        let status = self.offered_deadline_missed_status.clone();
        self.offered_deadline_missed_status.total_count_change = 0;
        self.status_condition
            .remove_communication_state(StatusKind::OfferedDeadlineMissed);

        status
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        infrastructure::qos_policy::{
            HistoryQosPolicy, Length, ReliabilityQosPolicy, ReliabilityQosPolicyKind,
            ResourceLimitsQosPolicy, WriterDataLifecycleQosPolicy,
        },
        rtps::types::{DurabilityKind, ReaderProxy, ReliabilityKind},
        rtps_messages::{
            submessage_elements::SequenceNumberSet, submessages::ack_nack::AckNackSubmessage,
        },
        transport::types::{EntityId, Guid, GuidPrefix},
        xtypes::type_support::TypeSupport,
    };

    fn make_test_writer(qos: DataWriterQos) -> UserDefinedDataWriter {
        let guid = Guid::new(GuidPrefix::default(), EntityId::new([0, 0, 1], 0x02));
        let mut writer = UserDefinedDataWriter::new(
            InstanceHandle::new([1; 16]),
            RtpsStatefulWriter::new(guid, usize::MAX),
            Arc::from("TestTopic"),
            None,
            StatusMask::default(),
            qos,
            KeyHolderType::new(&SubscriptionBuiltinTopicData::get_type()),
        );
        writer.writer.enabled = true;
        writer
    }

    #[test]
    fn volatile_prune_drops_all_acknowledged_changes() {
        let qos = DataWriterQos {
            history: HistoryQosPolicy {
                kind: HistoryQosPolicyKind::KeepLast(1),
            },
            durability: crate::infrastructure::qos_policy::DurabilityQosPolicy {
                kind: DurabilityQosPolicyKind::Volatile,
            },
            reliability: ReliabilityQosPolicy {
                kind: ReliabilityQosPolicyKind::Reliable,
                max_blocking_time: crate::infrastructure::time::DurationKind::Infinite,
            },
            ..Default::default()
        };
        let mut dw = make_test_writer(qos);
        let handle = InstanceHandle::new([2; 16]);
        let now = Time::new(1, 0);

        for _ in 0..50 {
            dw.writer
                .write_w_timestamp(handle, vec![1, 2, 3], now, now, None, None)
                .unwrap();
            dw.writer
                .dispose_w_timestamp(handle, vec![2], now, None, None)
                .unwrap();
            dw.prune_obsolete_changes();
        }
        assert_eq!(dw.writer.transport_writer.changes().len(), 0);

        // With an unacknowledged reliable reader, changes are retained until ACKed.
        let reader_guid = Guid::new([9; 12], EntityId::new([0, 0, 2], 0x07));
        dw.writer.transport_writer.add_matched_reader(ReaderProxy {
            remote_reader_guid: reader_guid,
            remote_group_entity_id: EntityId::default(),
            expects_inline_qos: false,
            unicast_locator_list: Vec::new(),
            multicast_locator_list: Vec::new(),
            reliability_kind: ReliabilityKind::Reliable,
            durability_kind: DurabilityKind::Volatile,
        });

        dw.writer
            .write_w_timestamp(handle, vec![1, 2, 3], now, now, None, None)
            .unwrap();
        dw.writer
            .dispose_w_timestamp(handle, vec![2], now, None, None)
            .unwrap();
        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.transport_writer.changes().len(), 2);

        let last_sn = dw.writer.last_change_sequence_number;
        let acknack = AckNackSubmessage::new(
            true,
            reader_guid.entity_id(),
            dw.writer.transport_writer.guid().entity_id(),
            SequenceNumberSet::new(last_sn + 1, []),
            1,
        );
        dw.writer
            .transport_writer
            .on_acknack_submessage_received(&acknack, reader_guid.prefix());
        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.transport_writer.changes().len(), 0);
    }

    #[test]
    fn transient_local_keep_last_bounds_dispose_and_unregister_changes() {
        let qos = DataWriterQos {
            history: HistoryQosPolicy {
                kind: HistoryQosPolicyKind::KeepLast(1),
            },
            durability: crate::infrastructure::qos_policy::DurabilityQosPolicy {
                kind: DurabilityQosPolicyKind::TransientLocal,
            },
            reliability: ReliabilityQosPolicy {
                kind: ReliabilityQosPolicyKind::Reliable,
                max_blocking_time: crate::infrastructure::time::DurationKind::Infinite,
            },
            resource_limits: ResourceLimitsQosPolicy {
                max_samples: Length::Limited(1),
                max_instances: Length::Limited(1),
                max_samples_per_instance: Length::Limited(1),
            },
            ..Default::default()
        };
        let mut dw = make_test_writer(qos);
        let handle = InstanceHandle::new([3; 16]);
        let now = Time::new(1, 0);

        // Repeated write + dispose
        for _ in 0..100 {
            if let Some(s) = dw
                .writer
                .registered_instance_info
                .iter_mut()
                .find(|x| x.instance_handle == handle)
            {
                if let Some(old_sn) = s.samples.pop_front() {
                    dw.writer.transport_writer.remove_change(old_sn);
                }
            }
            dw.writer
                .write_w_timestamp(handle, vec![1, 2, 3], now, now, None, None)
                .unwrap();
            dw.prune_obsolete_changes();
            dw.writer
                .dispose_w_timestamp(handle, vec![3], now, None, None)
                .unwrap();
            dw.prune_obsolete_changes();
        }
        assert_eq!(dw.writer.transport_writer.changes().len(), 2);
        assert_eq!(dw.writer.registered_instance_info.len(), 1);

        // Dispose-only
        for _ in 0..100 {
            dw.writer
                .dispose_w_timestamp(handle, vec![3], now, None, None)
                .unwrap();
            dw.prune_obsolete_changes();
        }
        assert_eq!(dw.writer.transport_writer.changes().len(), 2);

        // Unregister removes RegisteredInstanceInfo, freeing max_instances = 1
        dw.writer
            .unregister_w_timestamp(handle, vec![3], now, None, None)
            .unwrap();
        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.registered_instance_info.len(), 0);
        assert_eq!(dw.writer.transport_writer.changes().len(), 2);

        // A different key can now be written within max_instances = 1
        let other_handle = InstanceHandle::new([4; 16]);
        dw.writer
            .write_w_timestamp(other_handle, vec![4, 5, 6], now, now, None, None)
            .unwrap();
        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.registered_instance_info.len(), 1);

        // Unregister without autodispose drops NotAliveUnregistered immediately
        dw.writer.qos.writer_data_lifecycle = WriterDataLifecycleQosPolicy {
            autodispose_unregistered_instances: false,
        };
        dw.writer
            .unregister_w_timestamp(other_handle, vec![4], now, None, None)
            .unwrap();
        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.registered_instance_info.len(), 0);
        assert!(
            dw.writer
                .transport_writer
                .changes()
                .iter()
                .all(|c| c.inline_qos.kind != ChangeKind::NotAliveUnregistered)
        );
    }

    #[test]
    fn active_coherent_set_is_not_pruned() {
        let qos = DataWriterQos {
            history: HistoryQosPolicy {
                kind: HistoryQosPolicyKind::KeepLast(1),
            },
            durability: crate::infrastructure::qos_policy::DurabilityQosPolicy {
                kind: DurabilityQosPolicyKind::Volatile,
            },
            ..Default::default()
        };
        let mut dw = make_test_writer(qos);
        let handle = InstanceHandle::new([5; 16]);
        let now = Time::new(1, 0);

        dw.writer.is_in_coherent_set = true;
        dw.writer
            .write_w_timestamp(handle, vec![1], now, now, None, None)
            .unwrap();
        dw.writer
            .dispose_w_timestamp(handle, vec![5], now, None, None)
            .unwrap();
        dw.writer
            .unregister_w_timestamp(handle, vec![5], now, None, None)
            .unwrap();

        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.transport_writer.changes().len(), 3);

        dw.writer.is_in_coherent_set = false;
        dw.writer.first_coherent_sequence_number = None;
        dw.prune_obsolete_changes();
        assert_eq!(dw.writer.transport_writer.changes().len(), 0);
    }
}
