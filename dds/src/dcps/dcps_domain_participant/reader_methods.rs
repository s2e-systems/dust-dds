use alloc::{string::String, vec::Vec};

use crate::{
    builtin_topics::{
        DCPS_PARTICIPANT, DCPS_PARTICIPANTS_SECURE, DCPS_PUBLICATION, DCPS_PUBLICATIONS_SECURE,
        DCPS_SUBSCRIPTION, DCPS_SUBSCRIPTIONS_SECURE, DCPS_TOPIC, PublicationBuiltinTopicData,
    },
    dcps::{
        channels::oneshot::OneshotSender,
        data_representation_builtin_endpoints::{
            discovered_reader_data::{DiscoveredReaderData, DiscoveredReaderDataSecure},
            discovered_topic_data::DiscoveredTopicData,
            discovered_writer_data::{DiscoveredWriterData, DiscoveredWriterDataSecure},
            spdp_discovered_participant_data::{
                SpdpDiscoveredParticipantData, SpdpDiscoveredParticipantDataSecure,
            },
        },
        dcps_domain_participant::{
            crypto_methods::CryptoHandles, data_reader_entity::SampleList,
            participant_entity::DcpsDomainParticipant, topic_entity::get_topic_type_support,
        },
        listeners::data_reader_listener::DcpsDataReaderListener,
        status_mask::StatusMask,
    },
    infrastructure::{
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::{DataReaderQos, QosKind},
        qos_policy::DurabilityQosPolicyKind,
        sample_info::{InstanceStateMask, SampleStateMask, ViewStateMask},
        status::{StatusKind, SubscriptionMatchedStatus},
        time::Time,
    },
    runtime::Spawner,
    security::plugins::{access_control::AccessControl, cryptographic::Cryptographic},
    xtypes::{
        deserializer::deserialize_top_level_type,
        dynamic_type::{DynamicData, DynamicType},
        type_support::TypeSupport,
    },
};

pub fn deserialize_topic_type(
    topic_name: &str,
    type_support: DynamicType<'static>,
    data: &[u8],
) -> Option<DynamicData<'static>> {
    match topic_name {
        DCPS_PARTICIPANT => SpdpDiscoveredParticipantData::from_bytes(data)
            .map(|x| x.dds_participant_data.create_dynamic_sample())
            .ok(),
        DCPS_PARTICIPANTS_SECURE => SpdpDiscoveredParticipantDataSecure::from_bytes(data)
            .map(|x| x.dds_participant_data.create_dynamic_sample())
            .ok(),
        DCPS_PUBLICATION => DiscoveredWriterData::from_bytes(data)
            .map(|x| x.dds_publication_data.create_dynamic_sample())
            .ok(),
        DCPS_PUBLICATIONS_SECURE => DiscoveredWriterDataSecure::from_bytes(data)
            .map(|x| x.dds_publication_data.create_dynamic_sample())
            .ok(),
        DCPS_SUBSCRIPTION => DiscoveredReaderData::from_bytes(data)
            .map(|x| x.dds_subscription_data.create_dynamic_sample())
            .ok(),
        DCPS_SUBSCRIPTIONS_SECURE => DiscoveredReaderDataSecure::from_bytes(data)
            .map(|x| x.dds_subscription_data.create_dynamic_sample())
            .ok(),
        DCPS_TOPIC => DiscoveredTopicData::from_bytes(data)
            .map(|x| x.topic_builtin_topic_data.create_dynamic_sample())
            .ok(),
        _ => deserialize_top_level_type(type_support, data).ok(),
    }
}

impl DcpsDomainParticipant {
    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(self))]
    pub fn read(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
    ) -> DdsResult<(DynamicType<'static>, SampleList)> {
        let (sample_list, topic_name) =
            if subscriber_handle == &self.domain_participant.instance_handle {
                self.domain_participant.builtin_subscriber.read(
                    data_reader_handle,
                    max_samples,
                    sample_state_mask,
                    view_state_mask,
                    instance_state_mask,
                    specific_instance_handle,
                )?
            } else {
                let subscriber = self
                    .domain_participant
                    .user_defined_subscriber_list
                    .iter_mut()
                    .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle);
                let Some(subscriber) = subscriber else {
                    return Err(DdsError::AlreadyDeleted);
                };
                subscriber.read(
                    data_reader_handle,
                    max_samples,
                    sample_state_mask,
                    view_state_mask,
                    instance_state_mask,
                    specific_instance_handle,
                )?
            };

        let Some(type_support) = get_topic_type_support(
            topic_name.as_ref(),
            &self.domain_participant.content_filtered_topic_list,
            &self.domain_participant.locally_created_topic_list,
            &self.domain_participant.type_register,
        ) else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok((type_support, sample_list))
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(self))]
    pub fn take(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        max_samples: i32,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
        specific_instance_handle: &Option<InstanceHandle>,
    ) -> DdsResult<(DynamicType<'static>, SampleList)> {
        let (sample_list, topic_name) =
            if subscriber_handle == &self.domain_participant.instance_handle {
                self.domain_participant.builtin_subscriber.take(
                    data_reader_handle,
                    max_samples,
                    sample_state_mask,
                    view_state_mask,
                    instance_state_mask,
                    specific_instance_handle,
                )?
            } else {
                let subscriber = self
                    .domain_participant
                    .user_defined_subscriber_list
                    .iter_mut()
                    .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle);
                let Some(subscriber) = subscriber else {
                    return Err(DdsError::AlreadyDeleted);
                };
                subscriber.take(
                    data_reader_handle,
                    max_samples,
                    sample_state_mask,
                    view_state_mask,
                    instance_state_mask,
                    specific_instance_handle,
                )?
            };

        let Some(type_support) = get_topic_type_support(
            topic_name.as_ref(),
            &self.domain_participant.content_filtered_topic_list,
            &self.domain_participant.locally_created_topic_list,
            &self.domain_participant.type_register,
        ) else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok((type_support, sample_list))
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(self))]
    pub fn read_next_instance(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        max_samples: i32,
        previous_handle: &Option<InstanceHandle>,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
    ) -> DdsResult<(DynamicType<'static>, SampleList)> {
        let subscriber = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle);
        let Some(subscriber) = subscriber else {
            return Err(DdsError::AlreadyDeleted);
        };
        let (sample_list, topic_name) = subscriber.read_next_instance(
            data_reader_handle,
            max_samples,
            previous_handle,
            sample_state_mask,
            view_state_mask,
            instance_state_mask,
        )?;

        let Some(type_support) = get_topic_type_support(
            topic_name.as_ref(),
            &self.domain_participant.content_filtered_topic_list,
            &self.domain_participant.locally_created_topic_list,
            &self.domain_participant.type_register,
        ) else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok((type_support, sample_list))
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(self))]
    pub fn take_next_instance(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        max_samples: i32,
        previous_handle: &Option<InstanceHandle>,
        sample_state_mask: SampleStateMask,
        view_state_mask: ViewStateMask,
        instance_state_mask: InstanceStateMask,
    ) -> DdsResult<(DynamicType<'static>, SampleList)> {
        let subscriber = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle);
        let Some(subscriber) = subscriber else {
            return Err(DdsError::AlreadyDeleted);
        };
        let (sample_list, topic_name) = subscriber.take_next_instance(
            data_reader_handle,
            max_samples,
            previous_handle,
            sample_state_mask,
            view_state_mask,
            instance_state_mask,
        )?;

        let Some(type_support) = get_topic_type_support(
            topic_name.as_ref(),
            &self.domain_participant.content_filtered_topic_list,
            &self.domain_participant.locally_created_topic_list,
            &self.domain_participant.type_register,
        ) else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok((type_support, sample_list))
    }

    #[tracing::instrument(skip(self))]
    pub fn get_subscription_matched_status(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
    ) -> DdsResult<SubscriptionMatchedStatus> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let status = data_reader.get_subscription_matched_status();
        data_reader
            .status_condition
            .remove_communication_state(StatusKind::SubscriptionMatched);
        Ok(status)
    }

    #[tracing::instrument(skip(self))]
    pub fn get_matched_publication_data(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        publication_handle: &InstanceHandle,
    ) -> DdsResult<PublicationBuiltinTopicData> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        if !data_reader.enabled {
            return Err(DdsError::NotEnabled);
        }

        data_reader
            .matched_publication_list
            .iter()
            .find(|x| &x.key().value == publication_handle.as_ref())
            .cloned()
            .ok_or(DdsError::BadParameter)
    }

    #[tracing::instrument(skip(self))]
    pub fn get_matched_publications(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
    ) -> DdsResult<Vec<InstanceHandle>> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        Ok(data_reader.get_matched_publications())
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
    pub fn set_data_reader_qos<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        qos: QosKind<DataReaderQos>,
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
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let qos = match qos {
            QosKind::Default => subscriber.default_data_reader_qos.clone(),
            QosKind::Specific(q) => q,
        };
        let partition = subscriber.subscriber_entity.qos.partition.clone();
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };

        qos.is_consistent()?;
        if data_reader.enabled {
            data_reader.qos.check_immutability(&qos)?
        }

        if let (Some(ac), Some(perm_handle)) =
            (access_control_plugin.as_deref_mut(), permissions_handle)
        {
            let actual_topic_name = self
                .domain_participant
                .content_filtered_topic_list
                .iter()
                .find(|x| x.topic_name == data_reader.topic_name)
                .map(|x| x.related_topic_name.clone())
                .unwrap_or_else(|| data_reader.topic_name.clone());
            ac.check_create_datareader(
                perm_handle,
                domain_id,
                &actual_topic_name,
                &qos,
                &partition,
                &qos.data_tags,
            )
            .map_err(|_| DdsError::NotAllowedBySecurity)?;
        }

        data_reader.qos = qos;

        if data_reader.enabled {
            self.announce_data_reader(
                subscriber_handle,
                data_reader_handle,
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
                let content_filtered_topic_list =
                    &self.domain_participant.content_filtered_topic_list;
                let locally_created_topic_list =
                    &self.domain_participant.locally_created_topic_list;
                if let Some(subscriber) = self
                    .domain_participant
                    .user_defined_subscriber_list
                    .iter_mut()
                    .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
                {
                    let subscriber_qos = subscriber.subscriber_entity.qos.clone();
                    if let Some(data_reader) = subscriber
                        .data_reader_list
                        .iter_mut()
                        .find(|x| &x.instance_handle == data_reader_handle)
                    {
                        let actual_topic_name = content_filtered_topic_list
                            .iter()
                            .find(|x| x.topic_name == data_reader.topic_name)
                            .map(|x| x.related_topic_name.clone())
                            .unwrap_or_else(|| data_reader.topic_name.clone());
                        let topic = locally_created_topic_list
                            .iter()
                            .find(|t| t.topic_name == actual_topic_name);
                        let is_write_protected = data_reader
                            .security_config
                            .as_ref()
                            .map(|c| c.parent.is_write_protected)
                            .or_else(|| {
                                topic
                                    .and_then(|t| t.security_config.as_ref())
                                    .map(|c| c.is_write_protected)
                            })
                            .unwrap_or(false);
                        if is_write_protected {
                            if let Some(topic) = topic {
                                let local_sub =
                                    crate::builtin_topics::SubscriptionBuiltinTopicData {
                                        key: crate::builtin_topics::BuiltInTopicKey {
                                            value: data_reader.transport_reader.guid().into(),
                                        },
                                        participant_key: crate::builtin_topics::BuiltInTopicKey {
                                            value: participant_instance_handle.into(),
                                        },
                                        topic_name: String::from(topic.topic_name.as_ref()).into(),
                                        type_name: String::from(topic.type_name.as_ref()).into(),
                                        type_information: None,
                                        durability: data_reader.qos.durability.clone(),
                                        deadline: data_reader.qos.deadline.clone(),
                                        latency_budget: data_reader.qos.latency_budget.clone(),
                                        liveliness: data_reader.qos.liveliness.clone(),
                                        reliability: data_reader.qos.reliability.clone(),
                                        ownership: data_reader.qos.ownership.clone(),
                                        destination_order: data_reader
                                            .qos
                                            .destination_order
                                            .clone(),
                                        user_data: data_reader.qos.user_data.clone(),
                                        time_based_filter: data_reader
                                            .qos
                                            .time_based_filter
                                            .clone(),
                                        presentation: subscriber_qos.presentation.clone(),
                                        partition: subscriber_qos.partition.clone(),
                                        topic_data: topic.qos.topic_data.clone(),
                                        group_data: subscriber_qos.group_data.clone(),
                                        representation: data_reader.qos.representation.clone(),
                                        type_consistency: data_reader.qos.type_consistency.clone(),
                                        protection_info: data_reader
                                            .security_config
                                            .as_ref()
                                            .map(Into::into)
                                            .unwrap_or_default(),
                                        symmetric_cipher: data_reader
                                            .security_config
                                            .as_ref()
                                            .map(|c| c.algorithm_info.symmetric_cipher)
                                            .unwrap_or_default(),
                                    };
                                let mut to_unmatch = alloc::vec::Vec::new();
                                for pub_data in &data_reader.matched_publication_list {
                                    let remote_guid =
                                        crate::transport::types::Guid::from(pub_data.key().value);
                                    if remote_guid.prefix() == local_prefix {
                                        continue;
                                    }
                                    let allowed = remote_handles
                                        .iter()
                                        .find(|r| r.guid_prefix == remote_guid.prefix())
                                        .and_then(|r| r.remote_permissions_handle.as_ref())
                                        .is_some_and(|remote_perm| {
                                            ac.check_local_datareader_match(
                                                local_perm,
                                                remote_perm,
                                                &local_sub,
                                                pub_data,
                                            )
                                            .is_ok()
                                        });
                                    if !allowed {
                                        to_unmatch.push(InstanceHandle::new(pub_data.key().value));
                                    }
                                }
                                let local_reader_guid = data_reader.transport_reader.guid();
                                for handle in to_unmatch {
                                    data_reader.remove_matched_publication(&handle, now);
                                    if let Some(crypto) = crypto_plugin.as_deref_mut() {
                                        Self::unregister_matched_user_datawriter_crypto(
                                            Some(local_reader_guid),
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

    #[tracing::instrument(skip(self))]
    pub fn get_data_reader_qos(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
    ) -> DdsResult<DataReaderQos> {
        if subscriber_handle == &self.domain_participant.instance_handle {
            self.domain_participant
                .builtin_subscriber
                .get_data_reader_qos(data_reader_handle)
        } else {
            let Some(subscriber) = self
                .domain_participant
                .user_defined_subscriber_list
                .iter_mut()
                .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
            else {
                return Err(DdsError::AlreadyDeleted);
            };

            let Some(data_reader) = subscriber
                .data_reader_list
                .iter_mut()
                .find(|x| &x.instance_handle == data_reader_handle)
            else {
                return Err(DdsError::AlreadyDeleted);
            };
            Ok(data_reader.qos.clone())
        }
    }

    #[tracing::instrument(skip(self, dcps_listener, spawner))]
    pub fn set_data_reader_listener(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        dcps_listener: Option<DcpsDataReaderListener>,
        listener_mask: StatusMask,
        spawner: &impl Spawner,
    ) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let listener_sender = dcps_listener.map(|l| l.spawn(spawner));
        data_reader.listener_sender = listener_sender;
        data_reader.listener_mask = listener_mask;
        Ok(())
    }

    #[tracing::instrument(skip(self, notify_sender))]
    pub fn notify_historical_data(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        notify_sender: OneshotSender<DdsResult<()>>,
    ) {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return notify_sender.send(Err(DdsError::AlreadyDeleted));
        };

        let Some(data_reader) = subscriber
            .data_reader_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return notify_sender.send(Err(DdsError::AlreadyDeleted));
        };
        if !data_reader.enabled {
            return notify_sender.send(Err(DdsError::NotEnabled));
        }

        match data_reader.qos.durability.kind {
            DurabilityQosPolicyKind::Volatile => {
                return notify_sender.send(Err(DdsError::IllegalOperation));
            }
            DurabilityQosPolicyKind::TransientLocal
            | DurabilityQosPolicyKind::Transient
            | DurabilityQosPolicyKind::Persistent => (),
        }

        if data_reader.transport_reader.is_historical_data_received() {
            notify_sender.send(Ok(()));
        } else {
            data_reader
                .wait_for_historical_data_notification
                .push(notify_sender);
        }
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
    pub fn enable_data_reader<
        Auth: crate::security::plugins::authentication::Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    >(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        access_control_plugin: Option<&mut Access>,
        permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &[crate::dcps::dcps_domain_participant::security_methods::RemoteParticipantSecurityHandles<Auth, Access>],
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut CryptoHandles<Crypto>,
    ) -> DdsResult<()> {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter_mut()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return Err(DdsError::AlreadyDeleted);
        };
        if !data_reader.enabled {
            data_reader.enabled = true;

            self.announce_data_reader(
                subscriber_handle,
                data_reader_handle,
                now,
                enable_type_information,
                transport_participant,
            );
            self.process_discovered_writers(
                now,
                transport_participant,
                access_control_plugin,
                permissions_handle,
                remote_handles,
                crypto_plugin,
                crypto_handles,
            );
        }
        Ok(())
    }
}
