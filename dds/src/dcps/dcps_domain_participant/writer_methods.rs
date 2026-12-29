use alloc::{string::String, vec::Vec};

use crate::{
    builtin_topics::SubscriptionBuiltinTopicData,
    dcps::{
        channels::oneshot::{OneshotReceiver, OneshotSender, oneshot},
        dcps_domain_participant::{
            communication_methods::write_stateful_writer_messages_secure,
            crypto_methods::CryptoHandles, data_writer_entity::serialize,
            participant_entity::DcpsDomainParticipant,
            user_defined_data_writer::PendingWriteSample,
        },
        listeners::data_writer_listener::DcpsDataWriterListener,
        status_mask::StatusMask,
        xtypes_glue::key_and_instance_handle::{
            KeyHolderData, KeyHolderType, get_instance_handle_from_dynamic_data_and_key_holder,
            get_instance_handle_from_key_holder_data,
            get_md5_key_hash_from_dynamic_data_and_key_holder,
            get_md5_key_hash_from_key_holder_data,
        },
    },
    infrastructure::{
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::{DataWriterQos, QosKind},
        qos_policy::{
            HistoryQosPolicyKind, PresentationQosPolicyAccessScopeKind, ReliabilityQosPolicyKind,
        },
        status::{OfferedDeadlineMissedStatus, PublicationMatchedStatus, StatusKind},
        time::{DurationKind, Time},
    },
    rtps::types::TopicKind,
    runtime::Spawner,
    security::plugins::{access_control::AccessControl, cryptographic::Cryptographic},
    xtypes::dynamic_type::DynamicData,
};

impl DcpsDomainParticipant {
    #[tracing::instrument(skip(self))]
    pub fn get_publication_matched_status(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
    ) -> DdsResult<PublicationMatchedStatus> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        let status = data_writer.publication_matched_status.get();

        data_writer
            .status_condition
            .remove_communication_state(StatusKind::PublicationMatched);
        Ok(status)
    }

    #[tracing::instrument(skip(self, dcps_listener, spawner))]
    pub fn set_listener_data_writer(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        dcps_listener: Option<DcpsDataWriterListener>,
        listener_mask: StatusMask,
        spawner: &impl Spawner,
    ) -> DdsResult<()> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Ok(());
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Ok(());
        };

        let listener_sender = dcps_listener.map(|l| l.spawn(spawner));
        data_writer.listener_sender = listener_sender;
        data_writer.listener_mask = listener_mask;

        Ok(())
    }

    #[tracing::instrument(skip(self))]
    pub fn get_data_writer_qos(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
    ) -> DdsResult<DataWriterQos> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok(data_writer.qos.clone())
    }

    #[tracing::instrument(skip(self))]
    pub fn get_matched_subscriptions(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
    ) -> DdsResult<Vec<InstanceHandle>> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        Ok(data_writer
            .matched_subscription_list
            .iter()
            .map(|x| InstanceHandle::new(x.key().value))
            .collect())
    }

    #[tracing::instrument(skip(self))]
    pub fn get_matched_subscription_data(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        subscription_handle: &InstanceHandle,
    ) -> DdsResult<SubscriptionBuiltinTopicData> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        data_writer
            .matched_subscription_list
            .iter()
            .find(|x| subscription_handle.as_ref() == &x.key().value)
            .ok_or(DdsError::BadParameter)
            .cloned()
    }

    #[tracing::instrument(skip(self))]
    pub fn register_instance(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        dynamic_data: &DynamicData<'static>,
        timestamp: Time,
    ) -> DdsResult<Option<InstanceHandle>> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let topic = self
            .domain_participant
            .locally_created_topic_list
            .iter()
            .find(|x| x.topic_name == data_writer.topic_name)
            .expect("Writer topic must exist");
        let type_support = self
            .domain_participant
            .type_register
            .get_dynamic_type(&topic.type_information.complete.typeid_with_size.type_id)
            .expect("Type must exist in type_register");

        data_writer.register_w_timestamp(dynamic_data, &type_support, timestamp)
    }

    #[tracing::instrument(skip(self, transport_participant, crypto_plugin, crypto_handles))]
    #[expect(clippy::too_many_arguments)]
    pub fn unregister_instance<Crypto: crate::security::plugins::cryptographic::Cryptographic>(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        dynamic_data: &DynamicData<'static>,
        timestamp: Time,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &CryptoHandles<Crypto>,
    ) -> DdsResult<()> {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let topic = self
            .domain_participant
            .locally_created_topic_list
            .iter()
            .find(|x| x.topic_name == data_writer.topic_name)
            .expect("Writer topic must exist");
        let type_support = self
            .domain_participant
            .type_register
            .get_dynamic_type(&topic.type_information.complete.typeid_with_size.type_id)
            .expect("Type must exist in type_register");

        if TopicKind::from(&type_support) == TopicKind::NoKey {
            return Err(DdsError::IllegalOperation);
        }

        let key_holder_type = KeyHolderType::new(&dynamic_data.r#type());
        let key_holder_data = KeyHolderData::from_dynamic_data(dynamic_data, &key_holder_type)?;
        let instance_handle = get_instance_handle_from_key_holder_data(&key_holder_data)?;
        let serialized_key = serialize(
            key_holder_data.as_dynamic_data(),
            &data_writer.qos.representation,
        )?;

        let (group_coherent_set, group_seq_num) = if publisher.qos.presentation.access_scope
            == PresentationQosPolicyAccessScopeKind::Group
        {
            publisher.group_seq_num += 1;
            if publisher.coherent_changes_depth > 0
                && publisher.qos.presentation.coherent_access
                && publisher.group_coherent_set.is_none()
            {
                publisher.group_coherent_set = Some(publisher.group_seq_num);
            }
            (publisher.group_coherent_set, Some(publisher.group_seq_num))
        } else {
            (None, None)
        };

        let res = data_writer.unregister_w_timestamp(
            instance_handle,
            serialized_key,
            timestamp,
            group_coherent_set,
            group_seq_num,
        );
        if res.is_ok() {
            if data_writer
                .security_config
                .as_ref()
                .is_some_and(|c| c.is_key_protected)
            {
                let md5_key_hash = get_md5_key_hash_from_key_holder_data(&key_holder_data)?;
                if let Some(change) = data_writer.changes_mut().last_mut() {
                    change.inline_qos.instance_handle = Some(md5_key_hash);
                }
            }
            let (is_payload_protected, is_submessage_protected) = data_writer
                .security_config
                .as_ref()
                .map_or((false, false), |c| {
                    (c.is_payload_protected, c.is_submessage_protected)
                });
            write_stateful_writer_messages_secure(
                &mut data_writer.writer,
                is_payload_protected,
                is_submessage_protected,
                now,
                transport_participant,
                crypto_plugin,
                crypto_handles,
                participant_config,
            );
            data_writer.prune_obsolete_changes();
        }
        res
    }

    #[tracing::instrument(skip(self))]
    pub fn lookup_instance(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        dynamic_data: &DynamicData<'static>,
    ) -> DdsResult<Option<InstanceHandle>> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        if !data_writer.enabled {
            return Err(DdsError::NotEnabled);
        }

        let instance_handle = match get_instance_handle_from_dynamic_data_and_key_holder(
            dynamic_data,
            &data_writer.key_holder_type,
        ) {
            Ok(k) => k,
            Err(e) => {
                return Err(e.into());
            }
        };

        Ok(data_writer
            .registered_instance_info
            .iter()
            .any(|x| x.instance_handle == instance_handle)
            .then_some(instance_handle))
    }

    #[tracing::instrument(skip(self, transport_participant, crypto_plugin, crypto_handles))]
    #[expect(clippy::too_many_arguments)]
    pub fn write_w_timestamp<Crypto: crate::security::plugins::cryptographic::Cryptographic>(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        dynamic_data: &DynamicData<'static>,
        timestamp: Time,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &CryptoHandles<Crypto>,
    ) -> DdsResult<Option<OneshotReceiver<DdsResult<()>>>> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        if !data_writer.enabled {
            return Err(DdsError::NotEnabled);
        }

        let serialized_data = serialize(dynamic_data, &data_writer.qos.representation)?;

        let instance_handle = get_instance_handle_from_dynamic_data_and_key_holder(
            dynamic_data,
            &data_writer.key_holder_type,
        )?;

        if let HistoryQosPolicyKind::KeepLast(depth) = data_writer.qos.history.kind {
            if data_writer.qos.reliability.kind == ReliabilityQosPolicyKind::Reliable {
                let smallest_seq_num_instance = data_writer
                    .registered_instance_info
                    .iter()
                    .find(|x| x.instance_handle == instance_handle)
                    .and_then(|s| {
                        if s.samples.len() == depth as usize {
                            s.samples.front().copied()
                        } else {
                            None
                        }
                    });

                if let Some(smallest_seq_num_instance) = smallest_seq_num_instance {
                    if !data_writer
                        .transport_writer
                        .is_change_acknowledged(smallest_seq_num_instance)
                    {
                        if data_writer.pending_write_sample.is_some() {
                            return Err(DdsError::Error(String::from(
                                "Another writer already waiting for acknowledgements.",
                            )));
                        }
                        let expiration_time = match data_writer.qos.reliability.max_blocking_time {
                            DurationKind::Finite(t) => Some(now + t),
                            DurationKind::Infinite => None,
                        };
                        let (reply_sender, reply_receiver) = oneshot();
                        data_writer.pending_write_sample = Some(PendingWriteSample {
                            dynamic_data: dynamic_data.clone(),
                            timestamp,
                            reply_sender,
                            expiration_time,
                        });
                        return Ok(Some(reply_receiver));
                    }
                }
            }
        }

        let (group_coherent_set, group_seq_num) = if publisher.qos.presentation.access_scope
            == PresentationQosPolicyAccessScopeKind::Group
        {
            publisher.group_seq_num += 1;
            if publisher.coherent_changes_depth > 0
                && publisher.qos.presentation.coherent_access
                && publisher.group_coherent_set.is_none()
            {
                publisher.group_coherent_set = Some(publisher.group_seq_num);
            }
            (publisher.group_coherent_set, Some(publisher.group_seq_num))
        } else {
            (None, None)
        };

        data_writer.write_w_timestamp(
            instance_handle,
            serialized_data,
            timestamp,
            now,
            group_coherent_set,
            group_seq_num,
        )?;
        if !data_writer.key_holder_type.is_empty()
            && data_writer
                .security_config
                .as_ref()
                .is_some_and(|c| c.is_key_protected)
        {
            let md5_key_hash = get_md5_key_hash_from_dynamic_data_and_key_holder(
                dynamic_data,
                &data_writer.key_holder_type,
            )?;
            if let Some(change) = data_writer.changes_mut().last_mut() {
                change.inline_qos.instance_handle = Some(md5_key_hash);
            }
        }

        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        let (is_payload_protected, is_submessage_protected) = data_writer
            .security_config
            .as_ref()
            .map_or((false, false), |c| {
                (c.is_payload_protected, c.is_submessage_protected)
            });
        write_stateful_writer_messages_secure(
            &mut data_writer.writer,
            is_payload_protected,
            is_submessage_protected,
            now,
            transport_participant,
            crypto_plugin,
            crypto_handles,
            participant_config,
        );
        data_writer.prune_obsolete_changes();

        Ok(None)
    }

    #[tracing::instrument(skip(self, transport_participant, crypto_plugin, crypto_handles))]
    #[expect(clippy::too_many_arguments)]
    pub fn dispose_w_timestamp<Crypto: crate::security::plugins::cryptographic::Cryptographic>(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        dynamic_data: &DynamicData<'static>,
        timestamp: Time,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &CryptoHandles<Crypto>,
    ) -> DdsResult<()> {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let topic = self
            .domain_participant
            .locally_created_topic_list
            .iter()
            .find(|x| x.topic_name == data_writer.topic_name)
            .expect("Writer topic must exist");
        let type_support = self
            .domain_participant
            .type_register
            .get_dynamic_type(&topic.type_information.complete.typeid_with_size.type_id)
            .expect("Type must exist in type_register");

        if TopicKind::from(&type_support) == TopicKind::NoKey {
            return Err(DdsError::IllegalOperation);
        }

        let key_holder_type = KeyHolderType::new(&dynamic_data.r#type());
        let key_holder_data = KeyHolderData::from_dynamic_data(dynamic_data, &key_holder_type)?;
        let instance_handle = get_instance_handle_from_key_holder_data(&key_holder_data)?;
        let serialized_key = serialize(
            key_holder_data.as_dynamic_data(),
            &data_writer.qos.representation,
        )?;

        let (group_coherent_set, group_seq_num) = if publisher.qos.presentation.access_scope
            == PresentationQosPolicyAccessScopeKind::Group
        {
            publisher.group_seq_num += 1;
            if publisher.coherent_changes_depth > 0
                && publisher.qos.presentation.coherent_access
                && publisher.group_coherent_set.is_none()
            {
                publisher.group_coherent_set = Some(publisher.group_seq_num);
            }
            (publisher.group_coherent_set, Some(publisher.group_seq_num))
        } else {
            (None, None)
        };

        let res = data_writer.dispose_w_timestamp(
            instance_handle,
            serialized_key,
            timestamp,
            group_coherent_set,
            group_seq_num,
        );
        if res.is_ok() {
            if data_writer
                .security_config
                .as_ref()
                .is_some_and(|c| c.is_key_protected)
            {
                let md5_key_hash = get_md5_key_hash_from_key_holder_data(&key_holder_data)?;
                if let Some(change) = data_writer.changes_mut().last_mut() {
                    change.inline_qos.instance_handle = Some(md5_key_hash);
                }
            }
            let (is_payload_protected, is_submessage_protected) = data_writer
                .security_config
                .as_ref()
                .map_or((false, false), |c| {
                    (c.is_payload_protected, c.is_submessage_protected)
                });
            write_stateful_writer_messages_secure(
                &mut data_writer.writer,
                is_payload_protected,
                is_submessage_protected,
                now,
                transport_participant,
                crypto_plugin,
                crypto_handles,
                participant_config,
            );
            data_writer.prune_obsolete_changes();
        }
        res
    }

    #[tracing::instrument(skip(self))]
    pub fn get_offered_deadline_missed_status(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
    ) -> DdsResult<OfferedDeadlineMissedStatus> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok(data_writer.get_offered_deadline_missed_status())
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(
        self,
        transport_participant,
        access_control_plugin,
        permissions_handle,
        remote_handles,
        crypto_plugin,
        crypto_handles
    ))]
    pub fn enable_data_writer<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        access_control_plugin: Option<&mut Access>,
        permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &[crate::dcps::dcps_domain_participant::security_methods::RemoteParticipantSecurityHandles<Auth, Access>],
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> DdsResult<()> {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        if !data_writer.enabled {
            data_writer.enabled = true;

            self.announce_data_writer(
                publisher_handle,
                data_writer_handle,
                now,
                enable_type_information,
                transport_participant,
            );
            self.process_discovered_readers(
                now,
                transport_participant,
                access_control_plugin,
                permissions_handle,
                remote_handles,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
            );

            if let Some(publisher) = self
                .domain_participant
                .user_defined_publisher_list
                .iter_mut()
                .find(|x| &x.instance_handle == publisher_handle)
            {
                if let Some(data_writer) = publisher
                    .data_writer_list
                    .iter_mut()
                    .find(|x| &x.instance_handle == data_writer_handle)
                {
                    let participant_config = self
                        .security_info
                        .as_ref()
                        .map(|s| &s.participant_security_config);
                    let (is_payload_protected, is_submessage_protected) = data_writer
                        .security_config
                        .as_ref()
                        .map_or((false, false), |c| {
                            (c.is_payload_protected, c.is_submessage_protected)
                        });
                    write_stateful_writer_messages_secure(
                        &mut data_writer.writer,
                        is_payload_protected,
                        is_submessage_protected,
                        now,
                        transport_participant,
                        crypto_plugin,
                        crypto_handles,
                        participant_config,
                    );
                }
            }
        }
        Ok(())
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(
        self,
        transport_participant,
        access_control_plugin,
        permissions_handle,
        remote_handles,
        crypto_plugin,
        crypto_handles
    ))]
    pub fn set_data_writer_qos<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        qos: QosKind<DataWriterQos>,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut access_control_plugin: Option<&mut Access>,
        permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &[crate::dcps::dcps_domain_participant::security_methods::RemoteParticipantSecurityHandles<Auth, Access>],
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> DdsResult<()> {
        let domain_id = self.domain_participant.domain_id;
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let qos = match qos {
            QosKind::Default => publisher.default_datawriter_qos.clone(),
            QosKind::Specific(q) => q,
        };
        let partition = publisher.qos.partition.clone();
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        qos.is_consistent()?;
        if data_writer.enabled {
            data_writer.qos.check_immutability(&qos)?;
        }
        if let (Some(ac), Some(perm_handle)) =
            (access_control_plugin.as_deref_mut(), permissions_handle)
        {
            ac.check_create_datawriter(
                perm_handle,
                domain_id,
                &data_writer.topic_name,
                &qos,
                &partition,
                &qos.data_tags,
            )
            .map_err(|_| DdsError::NotAllowedBySecurity)?;
        }
        data_writer.qos = qos;

        if data_writer.enabled {
            self.announce_data_writer(
                publisher_handle,
                data_writer_handle,
                now,
                enable_type_information,
                transport_participant,
            );
            if let (Some(ac), Some(local_perm)) = (access_control_plugin, permissions_handle) {
                let local_prefix = crate::transport::types::Guid::from(<[u8; 16]>::from(
                    self.domain_participant.instance_handle,
                ))
                .prefix();
                let participant_instance_handle = self.domain_participant.instance_handle;
                let locally_created_topic_list =
                    &self.domain_participant.locally_created_topic_list;
                if let Some(publisher) = self
                    .domain_participant
                    .user_defined_publisher_list
                    .iter_mut()
                    .find(|x| &x.instance_handle == publisher_handle)
                {
                    let publisher_qos = publisher.qos.clone();
                    if let Some(data_writer) = publisher
                        .data_writer_list
                        .iter_mut()
                        .find(|x| &x.instance_handle == data_writer_handle)
                    {
                        let topic = locally_created_topic_list
                            .iter()
                            .find(|t| t.topic_name == data_writer.topic_name);
                        let is_read_protected = data_writer
                            .security_config
                            .as_ref()
                            .map(|c| c.parent.is_read_protected)
                            .or_else(|| {
                                topic
                                    .and_then(|t| t.security_config.as_ref())
                                    .map(|c| c.is_read_protected)
                            })
                            .unwrap_or(false);
                        if is_read_protected {
                            if let Some(topic) = topic {
                                let local_pub =
                                    crate::builtin_topics::PublicationBuiltinTopicData {
                                        key: crate::builtin_topics::BuiltInTopicKey {
                                            value: data_writer.transport_writer.guid().into(),
                                        },
                                        participant_key: crate::builtin_topics::BuiltInTopicKey {
                                            value: participant_instance_handle.into(),
                                        },
                                        topic_name: String::from(data_writer.topic_name.as_ref())
                                            .into(),
                                        type_name: String::from(topic.type_name.as_ref()).into(),
                                        type_information: None,
                                        durability: data_writer.qos.durability.clone(),
                                        deadline: data_writer.qos.deadline.clone(),
                                        latency_budget: data_writer.qos.latency_budget.clone(),
                                        liveliness: data_writer.qos.liveliness.clone(),
                                        reliability: data_writer.qos.reliability.clone(),
                                        lifespan: data_writer.qos.lifespan.clone(),
                                        user_data: data_writer.qos.user_data.clone(),
                                        ownership: data_writer.qos.ownership.clone(),
                                        ownership_strength: data_writer
                                            .qos
                                            .ownership_strength
                                            .clone(),
                                        destination_order: data_writer
                                            .qos
                                            .destination_order
                                            .clone(),
                                        presentation: publisher_qos.presentation.clone(),
                                        partition: publisher_qos.partition.clone(),
                                        topic_data: topic.qos.topic_data.clone(),
                                        group_data: publisher_qos.group_data.clone(),
                                        representation: data_writer.qos.representation.clone(),
                                        protection_info: data_writer
                                            .security_config
                                            .as_ref()
                                            .map(Into::into)
                                            .unwrap_or_default(),
                                        symmetric_cipher: data_writer
                                            .security_config
                                            .as_ref()
                                            .map(|c| c.algorithm_info.symmetric_cipher)
                                            .unwrap_or_default(),
                                    };
                                let mut to_unmatch = alloc::vec::Vec::new();
                                for sub in &data_writer.matched_subscription_list {
                                    let remote_guid =
                                        crate::transport::types::Guid::from(sub.key().value);
                                    if remote_guid.prefix() == local_prefix {
                                        continue;
                                    }
                                    let allowed = remote_handles
                                        .iter()
                                        .find(|r| r.guid_prefix == remote_guid.prefix())
                                        .and_then(|r| r.remote_permissions_handle.as_ref())
                                        .is_some_and(|remote_perm| {
                                            ac.check_local_datawriter_match(
                                                local_perm,
                                                remote_perm,
                                                &local_pub,
                                                sub,
                                            )
                                            .is_ok()
                                        });
                                    if !allowed {
                                        to_unmatch.push(InstanceHandle::new(sub.key().value));
                                    }
                                }
                                let local_writer_guid = data_writer.transport_writer.guid();
                                for handle in to_unmatch {
                                    data_writer.remove_matched_subscription(&handle);
                                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                                        Self::unregister_matched_user_datareader_crypto(
                                            Some(local_writer_guid),
                                            crate::transport::types::Guid::from(<[u8; 16]>::from(
                                                handle,
                                            )),
                                            crypto,
                                            crypto_handles,
                                        );
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
        Ok(())
    }

    // This is a slighlty special function in the send that the answer is sent from
    // here directly because the reply sender is used as the notification mechanism
    // to notify the caller that all the changes are acknowledged.
    #[tracing::instrument(skip(self, notify_sender))]
    pub fn notify_acknowledgments(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        notify_sender: OneshotSender<DdsResult<()>>,
    ) {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return notify_sender.send(Err(DdsError::AlreadyDeleted));
        };

        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return notify_sender.send(Err(DdsError::AlreadyDeleted));
        };

        if data_writer
            .transport_writer
            .is_change_acknowledged(data_writer.last_change_sequence_number)
        {
            notify_sender.send(Ok(()));
        } else {
            data_writer
                .wait_for_acknowledgments_notification
                .push(notify_sender);
        }
    }

    pub fn process_pending_write_samples<
        Crypto: crate::security::plugins::cryptographic::Cryptographic,
    >(
        &mut self,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &CryptoHandles<Crypto>,
    ) {
        let participant_config = self
            .security_info
            .as_ref()
            .map(|s| &s.participant_security_config);
        for publisher in &mut self.domain_participant.user_defined_publisher_list {
            for data_writer in &mut publisher.data_writer_list {
                if let Some(pending) = &data_writer.pending_write_sample {
                    if !data_writer.enabled {
                        continue;
                    }
                    let Ok(instance_handle) = get_instance_handle_from_dynamic_data_and_key_holder(
                        &pending.dynamic_data,
                        &data_writer.key_holder_type,
                    ) else {
                        continue;
                    };

                    let can_write = if let HistoryQosPolicyKind::KeepLast(depth) =
                        data_writer.qos.history.kind
                    {
                        let smallest_seq_num_instance = data_writer
                            .registered_instance_info
                            .iter()
                            .find(|x| x.instance_handle == instance_handle)
                            .and_then(|s| {
                                if s.samples.len() == depth as usize {
                                    s.samples.front().copied()
                                } else {
                                    None
                                }
                            });

                        if let Some(smallest_seq_num_instance) = smallest_seq_num_instance {
                            !(data_writer.qos.reliability.kind
                                == ReliabilityQosPolicyKind::Reliable)
                                || data_writer
                                    .transport_writer
                                    .is_change_acknowledged(smallest_seq_num_instance)
                        } else {
                            true
                        }
                    } else {
                        true
                    };

                    if can_write {
                        let pending = data_writer.pending_write_sample.take().unwrap();
                        let serialized_data =
                            match serialize(&pending.dynamic_data, &data_writer.qos.representation)
                            {
                                Ok(s) => s,
                                Err(e) => {
                                    pending.reply_sender.send(Err(e));
                                    continue;
                                }
                            };

                        let (group_coherent_set, group_seq_num) =
                            if publisher.qos.presentation.access_scope
                                == PresentationQosPolicyAccessScopeKind::Group
                            {
                                publisher.group_seq_num += 1;
                                if publisher.coherent_changes_depth > 0
                                    && publisher.qos.presentation.coherent_access
                                    && publisher.group_coherent_set.is_none()
                                {
                                    publisher.group_coherent_set = Some(publisher.group_seq_num);
                                }
                                (publisher.group_coherent_set, Some(publisher.group_seq_num))
                            } else {
                                (None, None)
                            };

                        let write_result = data_writer.write_w_timestamp(
                            instance_handle,
                            serialized_data,
                            pending.timestamp,
                            now,
                            group_coherent_set,
                            group_seq_num,
                        );
                        if write_result.is_err() {
                            pending.reply_sender.send(write_result);
                        } else {
                            pending.reply_sender.send(Ok(()));
                            let (is_payload_protected, is_submessage_protected) = data_writer
                                .security_config
                                .as_ref()
                                .map_or((false, false), |c| {
                                    (c.is_payload_protected, c.is_submessage_protected)
                                });
                            write_stateful_writer_messages_secure(
                                &mut data_writer.writer,
                                is_payload_protected,
                                is_submessage_protected,
                                now,
                                transport_participant,
                                crypto_plugin.as_deref_mut(),
                                crypto_handles,
                                participant_config,
                            );
                            data_writer.prune_obsolete_changes();
                        }
                    }
                }
            }
        }
    }
}
