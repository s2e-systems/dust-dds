use crate::{
    builtin_topics::{
        BuiltInTopicKey, ParticipantBuiltinTopicData, ParticipantBuiltinTopicDataSecure,
        PublicationBuiltinTopicData, PublicationBuiltinTopicDataSecure,
        SubscriptionBuiltinTopicData, SubscriptionBuiltinTopicDataSecure, TopicBuiltinTopicData,
    },
    dcps::{
        data_representation_builtin_endpoints::{
            discovered_reader_data::{
                DiscoveredReaderData, DiscoveredReaderDataSecure, ReaderProxy,
            },
            discovered_topic_data::DiscoveredTopicData,
            discovered_writer_data::{
                DiscoveredWriterData, DiscoveredWriterDataSecure, WriterProxy,
            },
            parameter_id_values::PID_ENDPOINT_GUID,
            rtps_data_representation_serialization::ParameterListSerializer,
            spdp_discovered_participant_data::{
                BuiltinEndpointQos, BuiltinEndpointSet, ParticipantProxy,
                SpdpDiscoveredParticipantData, SpdpDiscoveredParticipantDataSecure,
            },
            type_lookup::{
                RemoteExceptionCode, ReplyHeader, RequestHeader, SampleIdentity, TypeLookupCall,
                TypeLookupGetTypeDependenciesIn, TypeLookupGetTypeDependenciesOut,
                TypeLookupGetTypeDependenciesResult, TypeLookupGetTypesIn, TypeLookupGetTypesOut,
                TypeLookupGetTypesResult, TypeLookupReply, TypeLookupRequest, TypeLookupReturn,
            },
        },
        dcps_domain_participant::{
            builtin_constants::{
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_READER,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_WRITER,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_ANNOUNCER,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_DETECTOR,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_ANNOUNCER,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_DETECTOR,
                ENTITYID_SEDP_BUILTIN_TOPICS_ANNOUNCER, ENTITYID_SEDP_BUILTIN_TOPICS_DETECTOR,
                ENTITYID_TL_SVC_REPLY_READER, ENTITYID_TL_SVC_REPLY_WRITER,
                ENTITYID_TL_SVC_REQ_READER, ENTITYID_TL_SVC_REQ_WRITER,
            },
            data_reader_entity::DataReaderEntity,
            data_writer_entity::{DataWriterEntity, IncompatibleSubscriptions},
            participant_entity::{
                DcpsDomainParticipant, DcpsParticipantSecurityInfo, DiscoveredParticipantInfo,
                DomainParticipantEntity, RemoteAuthPhase, RemoteAuthState,
            },
            security_methods::RemoteParticipantSecurityHandles,
            user_defined_data_reader::UserDefinedDataReader,
            user_defined_data_writer::UserDefinedDataWriter,
        },
        listeners::domain_participant_listener::ListenerMail,
    },
    dds_async::{
        data_reader::DataReaderAsync, data_writer::DataWriterAsync,
        domain_participant::DomainParticipantAsync, publisher::PublisherAsync,
        subscriber::SubscriberAsync, topic::TopicAsync,
    },
    infrastructure::{
        error::DdsError,
        instance::InstanceHandle,
        qos::{DataWriterQos, PublisherQos, SubscriberQos},
        qos_policy::{
            DATA_REPRESENTATION_QOS_POLICY_ID, DEADLINE_QOS_POLICY_ID,
            DESTINATIONORDER_QOS_POLICY_ID, DURABILITY_QOS_POLICY_ID, DurabilityQosPolicyKind,
            LATENCYBUDGET_QOS_POLICY_ID, LIVELINESS_QOS_POLICY_ID, OWNERSHIP_QOS_POLICY_ID,
            PRESENTATION_QOS_POLICY_ID, PartitionQosPolicy, PresentationQosPolicy, QosPolicyId,
            RELIABILITY_QOS_POLICY_ID, ReliabilityQosPolicyKind,
            TypeConsistencyEnforcementQosPolicy, XCDR_DATA_REPRESENTATION,
            XCDR2_DATA_REPRESENTATION,
        },
        status::{
            InconsistentTopicStatus, OfferedDeadlineMissedStatus, OfferedIncompatibleQosStatus,
            PublicationMatchedStatus, QosPolicyCount, StatusKind,
        },
        time::{Duration, DurationKind, Time},
    },
    rtps::{
        self,
        stateful_reader::RtpsStatefulReader,
        stateful_writer::RtpsStatefulWriter,
        types::{DurabilityKind, PROTOCOLVERSION, ReliabilityKind, VENDOR_ID_S2E},
    },
    security::{
        builtin_constants::{
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
            ENTITYID_TL_SVC_REPLY_SECURE_READER, ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
            ENTITYID_TL_SVC_REQ_SECURE_READER, ENTITYID_TL_SVC_REQ_SECURE_WRITER,
        },
        plugins::{authentication::Authentication, cryptographic::Cryptographic},
        types::{
            BuiltinEndpointSetExt, PARTICIPANT_SECURITY_ATTRIBUTES_INFO_DEFAULT,
            ParticipantSecurityProtectionInfo,
        },
    },
    transport::types::{ENTITYID_UNKNOWN, EntityId, Guid, GuidPrefix},
    xtypes::{
        serializer::serialize_cdr2_le,
        type_object::{TypeIdentifier, TypeIdentifierTypeObjectPair, TypeObject},
        type_support::{_String, TypeSupport},
    },
};
use alloc::{
    format,
    string::{String, ToString},
    vec,
    vec::Vec,
};
use regex::Regex;

impl DcpsDomainParticipant {
    pub fn announce_participant_if_needed<Crypto: Cryptographic>(
        &mut self,
        now: Time,
        participant_announcement_interval: Duration,
        domain_tag: String,
        transport: &mut impl crate::transport::interface::RtpsParticipant,
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        if let Some(time_until) =
            self.time_until_participant_announcement(now, participant_announcement_interval)
        {
            if time_until == Duration::new(0, 0) {
                self.announce_participant(
                    now,
                    domain_tag,
                    transport,
                    crypto_plugin,
                    crypto_handles,
                );
            }
        }
    }

    #[tracing::instrument(skip(self, transport_participant, crypto_plugin, crypto_handles))]
    pub fn announce_participant<Crypto: Cryptographic>(
        &mut self,
        now: Time,
        domain_tag: String,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &super::crypto_methods::CryptoHandles<Crypto>,
    ) {
        if self.domain_participant.enabled {
            self.domain_participant.last_announcement_timestamp = Some(now);
            let builtin_topic_key = *self.domain_participant.instance_handle.as_ref();
            let guid = Guid::from(builtin_topic_key);
            let participant_builtin_topic_data = self.participant_builtin_topic_data();
            let mut builtin_endpoints_mask = BuiltinEndpointSet::default().0;
            if self.security_info.is_some() {
                builtin_endpoints_mask |=
                    BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER
                        | BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_READER
                        | BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER
                        | BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER
                        | BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER
                        | BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER
                        | BuiltinEndpointSet::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_WRITER
                        | BuiltinEndpointSet::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_READER
                        | BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER
                        | BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER
                        | BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_WRITER
                        | BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_READER;
            }
            let participant_proxy = ParticipantProxy {
                domain_id: Some(self.domain_participant.domain_id),
                domain_tag,
                protocol_version: PROTOCOLVERSION,
                guid_prefix: guid.prefix(),
                vendor_id: VENDOR_ID_S2E,
                expects_inline_qos: false,
                metatraffic_unicast_locator_list: transport_participant
                    .metatraffic_unicast_locator_list()
                    .to_vec(),
                metatraffic_multicast_locator_list: transport_participant
                    .metatraffic_multicast_locator_list()
                    .to_vec(),
                default_unicast_locator_list: transport_participant
                    .default_unicast_locator_list()
                    .to_vec(),
                default_multicast_locator_list: transport_participant
                    .default_multicast_locator_list()
                    .to_vec(),
                available_builtin_endpoints: BuiltinEndpointSet::new(builtin_endpoints_mask),
                manual_liveliness_count: 0,
                builtin_endpoint_qos: BuiltinEndpointQos::default(),
            };
            let spdp_discovered_participant_data = SpdpDiscoveredParticipantData {
                dds_participant_data: participant_builtin_topic_data.clone(),
                participant_proxy: participant_proxy.clone(),
                lease_duration: self.participant_lease_duration,
                discovered_participant_list: Vec::new(),
            };

            {
                let w = &mut self
                    .domain_participant
                    .builtin_publisher
                    .dcps_participant_writer;
                let timestamp = now;
                let sample_instance_handle = self.domain_participant.instance_handle;
                let serialized_data = spdp_discovered_participant_data.into_bytes();
                let sample_timestamp = timestamp;
                let now = timestamp;
                w.write_w_timestamp(
                    sample_instance_handle,
                    serialized_data,
                    sample_timestamp,
                    now,
                    None,
                    None,
                )
                .ok();
            }
            let participant_config = self
                .security_info
                .as_ref()
                .map(|s| &s.participant_security_config);
            super::communication_methods::write_stateless_writer_messages_secure(
                &mut self
                    .domain_participant
                    .builtin_publisher
                    .dcps_participant_writer,
                transport_participant,
                crypto_plugin.as_deref_mut(),
                crypto_handles,
                participant_config,
            );

            if let (Some(security_data), Some(secure_writer)) = (
                &self.security_info,
                &mut self
                    .domain_participant
                    .builtin_publisher
                    .dcps_participant_secure_writer,
            ) {
                let secure_data = SpdpDiscoveredParticipantDataSecure {
                    dds_participant_data: ParticipantBuiltinTopicDataSecure {
                        parent: participant_builtin_topic_data,
                        identity_status_token: security_data.identity_status_token.clone(),
                    },
                    participant_proxy,
                    lease_duration: self.participant_lease_duration,
                    discovered_participant_list: Vec::new(),
                };
                secure_writer
                    .write_w_timestamp(
                        self.domain_participant.instance_handle,
                        secure_data.into_bytes(),
                        now,
                        now,
                        None,
                        None,
                    )
                    .ok();
                super::communication_methods::write_stateful_writer_messages_secure(
                    secure_writer,
                    false,
                    security_data
                        .participant_security_config
                        .is_discovery_protected,
                    now,
                    transport_participant,
                    crypto_plugin,
                    crypto_handles,
                    Some(&security_data.participant_security_config),
                );
            }
        }
    }

    #[tracing::instrument(skip(self, transport_participant))]
    pub fn announce_deleted_participant(
        &mut self,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        if self.domain_participant.enabled {
            let timestamp = now;

            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_participant_writer;
            let builtin_topic_key = *self.domain_participant.instance_handle.as_ref();

            let topic_key_data = BuiltInTopicKey {
                value: builtin_topic_key,
            };
            let instance_handle = InstanceHandle::new(topic_key_data.value);
            let serialized_key = topic_key_data.into_bytes();

            dw.unregister_w_timestamp(
                instance_handle,
                serialized_key.clone(),
                timestamp,
                None,
                None,
            )
            .ok();
            super::communication_methods::write_stateless_writer_messages(
                &mut self
                    .domain_participant
                    .builtin_publisher
                    .dcps_participant_writer,
                transport_participant,
            );

            if let Some(secure_writer) = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_participant_secure_writer
            {
                secure_writer
                    .unregister_w_timestamp(instance_handle, serialized_key, timestamp, None, None)
                    .ok();
                super::communication_methods::write_stateful_writer_messages(
                    secure_writer,
                    timestamp,
                    transport_participant,
                );
            }
        }
    }

    pub fn notify_find_topic_senders(&mut self, now: Time) {
        let found_topics = self
            .domain_participant
            .find_topic_sender_list
            .extract_if(.., |x| {
                now > x.deadline
                    || self
                        .domain_participant
                        .discovered_topic_list
                        .iter()
                        .any(|t| t.name.value == x.topic_name)
                    || self
                        .domain_participant
                        .locally_created_topic_list
                        .iter()
                        .any(|t| t.topic_name.as_ref() == x.topic_name.as_str())
            })
            .collect::<Vec<_>>();
        for t in found_topics {
            if let Some(value) = self
                .domain_participant
                .find_topic(&t.topic_name, t.type_support)
            {
                t.reply_sender.send(Ok(value))
            } else if now > t.deadline {
                t.reply_sender.send(Err(DdsError::Timeout));
            }
        }
    }

    pub fn check_missed_reader_deadline_for_reader(
        &mut self,
        subscriber_handle: &InstanceHandle,
        reader_handle: &InstanceHandle,
        now: Time,
    ) {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter_mut()
            .find(|s| &s.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return;
        };
        let subscriber_handle = subscriber.subscriber_entity.instance_handle;
        let subscriber_listener_mask = subscriber.listener_mask;
        let subscriber_listener_sender = subscriber.listener_sender.clone();
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter_mut()
            .find(|r| &r.instance_handle == reader_handle)
        else {
            return;
        };
        if let DurationKind::Finite(deadline) = data_reader.qos.deadline.period {
            let mut missed_instances = Vec::new();
            for instance in data_reader.instances.iter_mut() {
                if now - instance.last_received_time_stamp() > deadline {
                    instance.update_last_received_time_stamp(
                        instance.last_received_time_stamp() + deadline,
                    );
                    missed_instances.push(*instance.handle());
                }
            }
            for change_instance_handle in missed_instances {
                data_reader
                    .instance_ownership
                    .retain(|x| x.instance_handle != change_instance_handle);

                data_reader.requested_deadline_missed_status.total_count += 1;
                data_reader
                    .requested_deadline_missed_status
                    .total_count_change += 1;
                data_reader
                    .requested_deadline_missed_status
                    .last_instance_handle = change_instance_handle;

                let the_participant = DomainParticipantAsync::new(
                    self.dcps_sender.clone(),
                    self.domain_participant.domain_id,
                    self.domain_participant.instance_handle,
                );
                let the_subscriber =
                    SubscriberAsync::new(subscriber_handle, the_participant.clone());

                let type_name = if let Some(content_filtered_topic) = self
                    .domain_participant
                    .content_filtered_topic_list
                    .iter()
                    .find(|t| t.topic_name == data_reader.topic_name)
                {
                    let topic = self
                        .domain_participant
                        .locally_created_topic_list
                        .iter()
                        .find(|t| t.topic_name == content_filtered_topic.related_topic_name)
                        .expect("Topic is guaranteed to exist");
                    topic.type_name.clone()
                } else if let Some(topic) = self
                    .domain_participant
                    .locally_created_topic_list
                    .iter()
                    .find(|t| t.topic_name == data_reader.topic_name)
                {
                    topic.type_name.clone()
                } else {
                    panic!("Reader is guaranteed to always have a related topic");
                };

                let the_reader = DataReaderAsync::new(
                    data_reader.instance_handle,
                    the_subscriber.clone(),
                    data_reader.topic_name.clone(),
                    type_name,
                );
                if data_reader
                    .listener_mask
                    .is_enabled(&StatusKind::RequestedDeadlineMissed)
                {
                    let status = data_reader.requested_deadline_missed_status.clone();
                    data_reader
                        .requested_deadline_missed_status
                        .total_count_change = 0;
                    if let Some(l) = &data_reader.listener_sender {
                        l.send(ListenerMail::RequestedDeadlineMissed { the_reader, status })
                            .ok();
                    }
                } else if subscriber_listener_mask.is_enabled(&StatusKind::RequestedDeadlineMissed)
                {
                    let status = data_reader.requested_deadline_missed_status.clone();
                    data_reader
                        .requested_deadline_missed_status
                        .total_count_change = 0;
                    if let Some(l) = &subscriber_listener_sender {
                        l.send(ListenerMail::RequestedDeadlineMissed { the_reader, status })
                            .ok();
                    }
                } else if self
                    .domain_participant
                    .listener_mask
                    .is_enabled(&StatusKind::RequestedDeadlineMissed)
                {
                    let status = data_reader.requested_deadline_missed_status.clone();
                    data_reader
                        .requested_deadline_missed_status
                        .total_count_change = 0;
                    if let Some(l) = &self.domain_participant.listener_sender {
                        l.send(ListenerMail::RequestedDeadlineMissed { the_reader, status })
                            .ok();
                    }
                }

                data_reader
                    .status_condition
                    .add_communication_state(StatusKind::RequestedDeadlineMissed);
            }
        }
    }

    pub fn check_missed_writer_deadline_for_writer(
        &mut self,
        publisher_handle: &InstanceHandle,
        writer_handle: &InstanceHandle,
        now: Time,
    ) {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|p| &p.instance_handle == publisher_handle)
        else {
            return;
        };
        let publisher_handle = publisher.instance_handle;
        let publisher_listener_mask = publisher.listener_mask;
        let publisher_listener_sender = publisher.listener_sender.clone();
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|w| &w.instance_handle == writer_handle)
        else {
            return;
        };
        if let DurationKind::Finite(deadline) = data_writer.qos.deadline.period {
            let mut missed_handles = Vec::new();
            for instance in data_writer.registered_instance_info.iter_mut() {
                if let Some(t) = &mut instance.last_write_time {
                    if now - *t > deadline {
                        *t += deadline;
                        missed_handles.push(instance.instance_handle);
                    }
                }
            }

            for instance_handle in missed_handles {
                let the_participant = DomainParticipantAsync::new(
                    self.dcps_sender.clone(),
                    self.domain_participant.domain_id,
                    self.domain_participant.instance_handle,
                );
                let the_publisher = PublisherAsync::new(publisher_handle, the_participant.clone());
                let topic = self
                    .domain_participant
                    .locally_created_topic_list
                    .iter()
                    .find(|x| x.topic_name == data_writer.topic_name)
                    .expect("Writer is guaranteed to have matching topic");
                let the_topic = TopicAsync::new(
                    topic.instance_handle,
                    topic.type_name.clone(),
                    data_writer.topic_name.clone(),
                    the_participant,
                );
                let the_writer =
                    DataWriterAsync::new(data_writer.instance_handle, the_publisher, the_topic);
                data_writer
                    .offered_deadline_missed_status
                    .last_instance_handle = instance_handle;
                data_writer.offered_deadline_missed_status.total_count += 1;
                data_writer
                    .offered_deadline_missed_status
                    .total_count_change += 1;

                if data_writer
                    .listener_mask
                    .is_enabled(&StatusKind::OfferedDeadlineMissed)
                {
                    let status = data_writer
                        .offered_deadline_missed_status
                        .get_offered_deadline_missed_status();

                    if let Some(l) = &data_writer.listener_sender {
                        l.send(ListenerMail::OfferedDeadlineMissed { the_writer, status })
                            .ok();
                    }
                } else if publisher_listener_mask.is_enabled(&StatusKind::OfferedDeadlineMissed) {
                    let status = data_writer
                        .offered_deadline_missed_status
                        .get_offered_deadline_missed_status();
                    if let Some(l) = &publisher_listener_sender {
                        l.send(ListenerMail::OfferedDeadlineMissed { the_writer, status })
                            .ok();
                    }
                } else if self
                    .domain_participant
                    .listener_mask
                    .is_enabled(&StatusKind::OfferedDeadlineMissed)
                {
                    let status = data_writer
                        .offered_deadline_missed_status
                        .get_offered_deadline_missed_status();
                    if let Some(l) = &self.domain_participant.listener_sender {
                        l.send(ListenerMail::OfferedDeadlineMissed { the_writer, status })
                            .ok();
                    }
                }

                data_writer
                    .status_condition
                    .add_communication_state(StatusKind::OfferedDeadlineMissed);
            }
        }
    }

    #[tracing::instrument(skip(self, transport_participant))]
    pub fn announce_data_writer(
        &mut self,
        publisher_handle: &InstanceHandle,
        data_writer_handle: &InstanceHandle,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter()
            .find(|x| &x.instance_handle == publisher_handle)
        else {
            return;
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter()
            .find(|x| &x.instance_handle == data_writer_handle)
        else {
            return;
        };
        let Some(topic) = self
            .domain_participant
            .locally_created_topic_list
            .iter()
            .find(|x| x.topic_name == data_writer.topic_name)
        else {
            return;
        };

        let topic_data = topic.qos.topic_data.clone();

        let type_information = enable_type_information.then(|| topic.type_information.clone());
        let dds_publication_data = PublicationBuiltinTopicData {
            key: BuiltInTopicKey {
                value: data_writer.transport_writer.guid().into(),
            },
            participant_key: BuiltInTopicKey {
                value: self.domain_participant.instance_handle.into(),
            },
            topic_name: data_writer.topic_name.to_string().into(),
            type_name: topic.type_name.to_string().into(),
            type_information,
            durability: data_writer.qos.durability.clone(),
            deadline: data_writer.qos.deadline.clone(),
            latency_budget: data_writer.qos.latency_budget.clone(),
            liveliness: data_writer.qos.liveliness.clone(),
            reliability: data_writer.qos.reliability.clone(),
            lifespan: data_writer.qos.lifespan.clone(),
            user_data: data_writer.qos.user_data.clone(),
            ownership: data_writer.qos.ownership.clone(),
            ownership_strength: data_writer.qos.ownership_strength.clone(),
            destination_order: data_writer.qos.destination_order.clone(),
            presentation: publisher.qos.presentation.clone(),
            partition: publisher.qos.partition.clone(),
            topic_data,
            group_data: publisher.qos.group_data.clone(),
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
        let writer_proxy = WriterProxy {
            remote_writer_guid: data_writer.transport_writer.guid(),
            remote_group_entity_id: Guid::from(<[u8; 16]>::from(publisher.instance_handle))
                .entity_id(),
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
        };
        let is_discovery_protected = data_writer
            .security_config
            .as_ref()
            .is_some_and(|c| c.parent.is_discovery_protected);
        let sample_instance_handle = data_writer.transport_writer.guid().into();
        let data_tags = data_writer.qos.data_tags.clone();

        if is_discovery_protected {
            if let Some(dw) = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_secure_writer
            {
                let discovered_writer_data_secure = DiscoveredWriterDataSecure {
                    dds_publication_data: PublicationBuiltinTopicDataSecure {
                        parent: dds_publication_data,
                        data_tags,
                    },
                    writer_proxy,
                };
                let serialized_data = discovered_writer_data_secure.into_bytes();
                dw.write_w_timestamp(
                    sample_instance_handle,
                    serialized_data,
                    now,
                    now,
                    None,
                    None,
                )
                .ok();
                super::communication_methods::write_stateful_writer_messages(
                    dw,
                    now,
                    transport_participant,
                );
                return;
            }
        }

        let discovered_writer_data = DiscoveredWriterData {
            dds_publication_data,
            writer_proxy,
        };

        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_writer;
            let serialized_data = discovered_writer_data.into_bytes();
            let sample_timestamp = now;
            dw.write_w_timestamp(
                sample_instance_handle,
                serialized_data,
                sample_timestamp,
                now,
                None,
                None,
            )
            .ok();
        }
        super::communication_methods::write_stateful_writer_messages(
            &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_writer,
            now,
            transport_participant,
        );
    }

    #[tracing::instrument(skip(self, data_writer, transport_participant))]
    pub(super) fn announce_deleted_data_writer(
        &mut self,
        data_writer: UserDefinedDataWriter,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        let timestamp = now;
        let is_discovery_protected = data_writer
            .security_config
            .as_ref()
            .is_some_and(|c| c.parent.is_discovery_protected);
        let topic_key_data = BuiltInTopicKey {
            value: data_writer.transport_writer.guid().into(),
        };
        let instance_handle = InstanceHandle::new(topic_key_data.value);
        let serialized_key = topic_key_data.into_bytes();

        if is_discovery_protected {
            if let Some(dw) = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_secure_writer
            {
                dw.unregister_w_timestamp(instance_handle, serialized_key, timestamp, None, None)
                    .ok();
                super::communication_methods::write_stateful_writer_messages(
                    dw,
                    now,
                    transport_participant,
                );
                return;
            }
        }

        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_writer;
            dw.unregister_w_timestamp(instance_handle, serialized_key, timestamp, None, None)
                .ok();
        }
        super::communication_methods::write_stateful_writer_messages(
            &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_writer,
            now,
            transport_participant,
        );
    }

    #[tracing::instrument(skip(self, transport_participant))]
    pub fn announce_data_reader(
        &mut self,
        subscriber_handle: &InstanceHandle,
        data_reader_handle: &InstanceHandle,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        let Some(subscriber) = self
            .domain_participant
            .user_defined_subscriber_list
            .iter()
            .find(|x| &x.subscriber_entity.instance_handle == subscriber_handle)
        else {
            return;
        };
        let Some(data_reader) = subscriber
            .data_reader_list
            .iter()
            .find(|x| &x.instance_handle == data_reader_handle)
        else {
            return;
        };

        let topic = if let Some(content_filtered_topic) = self
            .domain_participant
            .content_filtered_topic_list
            .iter()
            .find(|x| x.topic_name == data_reader.topic_name)
        {
            let Some(t) = self
                .domain_participant
                .locally_created_topic_list
                .iter()
                .find(|x| x.topic_name == content_filtered_topic.related_topic_name)
            else {
                return;
            };
            t
        } else {
            let Some(t) = self
                .domain_participant
                .locally_created_topic_list
                .iter()
                .find(|x| x.topic_name == data_reader.topic_name)
            else {
                return;
            };
            t
        };
        let guid = data_reader.transport_reader.guid();
        let type_information = enable_type_information.then(|| topic.type_information.clone());
        let dds_subscription_data = SubscriptionBuiltinTopicData {
            key: BuiltInTopicKey { value: guid.into() },
            participant_key: BuiltInTopicKey {
                value: self.domain_participant.instance_handle.into(),
            },
            topic_name: _String {
                value: topic.topic_name.to_string(),
            },
            type_name: _String {
                value: topic.type_name.to_string(),
            },
            type_information,
            durability: data_reader.qos.durability.clone(),
            deadline: data_reader.qos.deadline.clone(),
            latency_budget: data_reader.qos.latency_budget.clone(),
            liveliness: data_reader.qos.liveliness.clone(),
            reliability: data_reader.qos.reliability.clone(),
            ownership: data_reader.qos.ownership.clone(),
            destination_order: data_reader.qos.destination_order.clone(),
            user_data: data_reader.qos.user_data.clone(),
            time_based_filter: data_reader.qos.time_based_filter.clone(),
            presentation: subscriber.subscriber_entity.qos.presentation.clone(),
            partition: subscriber.subscriber_entity.qos.partition.clone(),
            topic_data: topic.qos.topic_data.clone(),
            group_data: subscriber.subscriber_entity.qos.group_data.clone(),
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
        let reader_proxy = ReaderProxy {
            remote_reader_guid: data_reader.transport_reader.guid(),
            remote_group_entity_id: Guid::from(<[u8; 16]>::from(
                subscriber.subscriber_entity.instance_handle,
            ))
            .entity_id(),
            unicast_locator_list: vec![],
            multicast_locator_list: vec![],
            expects_inline_qos: false,
        };
        let is_discovery_protected = data_reader
            .security_config
            .as_ref()
            .is_some_and(|c| c.parent.is_discovery_protected);
        let sample_instance_handle = data_reader.transport_reader.guid().into();
        let data_tags = data_reader.qos.data_tags.clone();

        if is_discovery_protected {
            if let Some(dw) = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_secure_writer
            {
                let discovered_reader_data_secure = DiscoveredReaderDataSecure {
                    dds_subscription_data: SubscriptionBuiltinTopicDataSecure {
                        parent: dds_subscription_data,
                        data_tags,
                    },
                    reader_proxy,
                };
                let serialized_data = discovered_reader_data_secure.into_bytes();
                dw.write_w_timestamp(
                    sample_instance_handle,
                    serialized_data,
                    now,
                    now,
                    None,
                    None,
                )
                .ok();
                super::communication_methods::write_stateful_writer_messages(
                    dw,
                    now,
                    transport_participant,
                );
                return;
            }
        }

        let discovered_reader_data = DiscoveredReaderData {
            dds_subscription_data,
            reader_proxy,
        };

        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_writer;
            let serialized_data = discovered_reader_data.into_bytes();
            let sample_timestamp = now;
            dw.write_w_timestamp(
                sample_instance_handle,
                serialized_data,
                sample_timestamp,
                now,
                None,
                None,
            )
            .ok();
        }
        super::communication_methods::write_stateful_writer_messages(
            &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_writer,
            now,
            transport_participant,
        );
    }

    #[tracing::instrument(skip(self, data_reader, transport_participant))]
    pub(super) fn announce_deleted_data_reader(
        &mut self,
        data_reader: UserDefinedDataReader,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        let timestamp = now;
        let is_discovery_protected = data_reader
            .security_config
            .as_ref()
            .is_some_and(|c| c.parent.is_discovery_protected);
        let topic_key_data = BuiltInTopicKey {
            value: data_reader.transport_reader.guid().into(),
        };
        let instance_handle = InstanceHandle::new(topic_key_data.value);
        let serialized_key = topic_key_data.into_bytes();

        if is_discovery_protected {
            if let Some(dw) = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_secure_writer
            {
                dw.unregister_w_timestamp(instance_handle, serialized_key, timestamp, None, None)
                    .ok();
                super::communication_methods::write_stateful_writer_messages(
                    dw,
                    now,
                    transport_participant,
                );
                return;
            }
        }

        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_writer;
            dw.unregister_w_timestamp(instance_handle, serialized_key, timestamp, None, None)
                .ok();
        }
        super::communication_methods::write_stateful_writer_messages(
            &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_writer,
            now,
            transport_participant,
        );
    }

    #[tracing::instrument(skip(self, transport_participant))]
    pub fn announce_topic(
        &mut self,
        topic_name: String,
        now: Time,
        enable_type_information: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        let Some(topic) = self
            .domain_participant
            .locally_created_topic_list
            .iter()
            .find(|x| x.topic_name.as_ref() == topic_name.as_str())
        else {
            return;
        };

        let type_information = enable_type_information.then(|| topic.type_information.clone());
        let discovered_topic_data = DiscoveredTopicData {
            topic_builtin_topic_data: TopicBuiltinTopicData {
                key: BuiltInTopicKey {
                    value: topic.instance_handle.into(),
                },
                name: topic.topic_name.to_string().into(),
                type_information,
                type_name: topic.type_name.to_string().into(),
                durability: topic.qos.durability.clone(),
                deadline: topic.qos.deadline.clone(),
                latency_budget: topic.qos.latency_budget.clone(),
                liveliness: topic.qos.liveliness.clone(),
                reliability: topic.qos.reliability.clone(),
                transport_priority: topic.qos.transport_priority.clone(),
                lifespan: topic.qos.lifespan.clone(),
                destination_order: topic.qos.destination_order.clone(),
                history: topic.qos.history.clone(),
                resource_limits: topic.qos.resource_limits.clone(),
                ownership: topic.qos.ownership.clone(),
                topic_data: topic.qos.topic_data.clone(),
                representation: topic.qos.representation.clone(),
            },
        };

        {
            let dw = &mut self.domain_participant.builtin_publisher.dcps_topics_writer;
            let sample_instance_handle = topic.instance_handle;
            let serialized_data = discovered_topic_data.into_bytes();
            let sample_timestamp = now;
            dw.write_w_timestamp(
                sample_instance_handle,
                serialized_data,
                sample_timestamp,
                now,
                None,
                None,
            )
            .ok();
        }
        super::communication_methods::write_stateful_writer_messages(
            &mut self.domain_participant.builtin_publisher.dcps_topics_writer,
            now,
            transport_participant,
        );
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(
        self,
        access_control_plugin,
        local_permissions_handle,
        remote_handles,
        transport_participant,
        crypto_plugin,
        crypto_handles
    ))]
    pub fn process_discovered_readers<
        Auth: Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
        Crypto: crate::security::plugins::cryptographic::Cryptographic,
    >(
        &mut self,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut access_control_plugin: Option<&mut Access>,
        local_permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut crate::dcps::dcps_domain_participant::crypto_methods::CryptoHandles<
            Crypto,
        >,
    ) {
        if self.domain_participant.discovered_reader_list.is_empty()
            || self
                .domain_participant
                .user_defined_publisher_list
                .is_empty()
        {
            return;
        }

        let security_enabled = self.security_info.is_some();
        let local_prefix =
            Guid::from(<[u8; 16]>::from(self.domain_participant.instance_handle)).prefix();
        let mut newly_matched_remote_readers: Vec<(Guid, Guid, bool)> = Vec::new();

        let DomainParticipantEntity {
            discovered_reader_list,
            user_defined_publisher_list,
            discovered_participant_list,
            discovered_topic_list,
            locally_created_topic_list,
            builtin_publisher,
            type_register,
            domain_id,
            instance_handle: participant_instance_handle,
            listener_mask: participant_listener_mask,
            listener_sender: participant_listener_sender,
            ignored_subscriptions,
            ignored_topics,
            ..
        } = &mut self.domain_participant;

        let domain_id = *domain_id;
        let participant_instance_handle = *participant_instance_handle;
        let participant_listener_mask = *participant_listener_mask;
        let dcps_sender = self.dcps_sender.clone();

        for publisher in user_defined_publisher_list.iter_mut() {
            let publisher_handle = publisher.instance_handle;
            let publisher_qos = publisher.qos.clone();
            let publisher_listener_mask = publisher.listener_mask;
            let publisher_listener_sender = publisher.listener_sender.clone();

            for data_writer in &mut publisher.data_writer_list {
                let writer_topic_name = data_writer.topic_name.clone();
                let is_writer_topic_ignored = discovered_topic_list.iter().any(|t| {
                    t.name() == writer_topic_name.as_ref()
                        && ignored_topics.contains(&InstanceHandle::new(t.key().value))
                }) || locally_created_topic_list.iter().any(|t| {
                    t.topic_name.as_ref() == writer_topic_name.as_ref()
                        && ignored_topics.contains(&t.instance_handle)
                });
                if is_writer_topic_ignored {
                    continue;
                }

                for discovered_reader_data in discovered_reader_list.iter().filter(|x| {
                    x.dds_subscription_data.topic_name.value.as_str() == writer_topic_name.as_ref()
                }) {
                    let reader_handle = InstanceHandle::new(
                        discovered_reader_data.dds_subscription_data.key().value,
                    );
                    if ignored_subscriptions.contains(&reader_handle) {
                        continue;
                    }
                    let already_matched = data_writer
                        .matched_subscription_list
                        .iter()
                        .find(|x| x.key() == discovered_reader_data.dds_subscription_data.key());
                    if let Some(matched) = already_matched {
                        if matched == &discovered_reader_data.dds_subscription_data {
                            continue;
                        }
                    }

                    if is_partition_matched(
                        &discovered_reader_data.dds_subscription_data.partition,
                        &publisher_qos.partition,
                    ) {
                        let is_matched_topic_name = discovered_reader_data
                            .dds_subscription_data
                            .topic_name
                            .value
                            .as_str()
                            == writer_topic_name.as_ref();
                        let writer_associated_topic = locally_created_topic_list
                            .iter_mut()
                            .find(|x| x.topic_name == writer_topic_name)
                            .expect("A matched topic to the writer must exist");

                        let is_read_protected = data_writer
                            .security_config
                            .as_ref()
                            .map(|c| c.parent.is_read_protected)
                            .or_else(|| {
                                writer_associated_topic
                                    .security_config
                                    .as_ref()
                                    .map(|c| c.is_read_protected)
                            })
                            .unwrap_or(false);
                        let local_publication_data = PublicationBuiltinTopicData {
                            key: BuiltInTopicKey {
                                value: data_writer.transport_writer.guid().into(),
                            },
                            participant_key: BuiltInTopicKey {
                                value: participant_instance_handle.into(),
                            },
                            topic_name: data_writer.topic_name.to_string().into(),
                            type_name: writer_associated_topic.type_name.to_string().into(),
                            type_information: None,
                            durability: data_writer.qos.durability.clone(),
                            deadline: data_writer.qos.deadline.clone(),
                            latency_budget: data_writer.qos.latency_budget.clone(),
                            liveliness: data_writer.qos.liveliness.clone(),
                            reliability: data_writer.qos.reliability.clone(),
                            lifespan: data_writer.qos.lifespan.clone(),
                            user_data: data_writer.qos.user_data.clone(),
                            ownership: data_writer.qos.ownership.clone(),
                            ownership_strength: data_writer.qos.ownership_strength.clone(),
                            destination_order: data_writer.qos.destination_order.clone(),
                            presentation: publisher_qos.presentation.clone(),
                            partition: publisher_qos.partition.clone(),
                            topic_data: writer_associated_topic.qos.topic_data.clone(),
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
                        let Some(relay_only) =
                            crate::dcps::dcps_domain_participant::security_methods::check_remote_datareader_access(
                                local_prefix,
                                domain_id,
                                security_enabled,
                                is_read_protected,
                                discovered_participant_list,
                                discovered_reader_data.reader_proxy.remote_reader_guid,
                                &local_publication_data,
                                &discovered_reader_data.dds_subscription_data,
                                access_control_plugin.as_deref_mut(),
                                local_permissions_handle,
                                remote_handles,
                            )
                        else {
                            data_writer.remove_matched_subscription(&reader_handle);
                            continue;
                        };

                        let is_matched_type = if self.enable_type_information {
                            match &discovered_reader_data
                                .dds_subscription_data
                                .type_information
                            {
                                Some(discovered_type_information) => {
                                    let discovered_type_id = &discovered_type_information
                                        .complete
                                        .typeid_with_size
                                        .type_id;

                                    // If the minimal hash match it is guaranteed compatible
                                    if writer_associated_topic
                                        .type_information
                                        .minimal
                                        .typeid_with_size
                                        == discovered_type_information.minimal.typeid_with_size
                                    {
                                        true
                                    } else if let Some(type_object) =
                                        type_register.get_type_object(discovered_type_id)
                                    {
                                        match &type_object {
                                            TypeObject::EkComplete { complete } => {
                                                if let Some(TypeObject::EkComplete {
                                                    complete: local_complete,
                                                }) = type_register.get_type_object(
                                                    &writer_associated_topic
                                                        .type_information
                                                        .complete
                                                        .typeid_with_size
                                                        .type_id,
                                                ) {
                                                    let resolver = |id: &TypeIdentifier| {
                                                        if let Some(TypeObject::EkComplete {
                                                            complete,
                                                        }) = type_register.get_type_object(id)
                                                        {
                                                            Some(complete)
                                                        } else {
                                                            None
                                                        }
                                                    };
                                                    complete.is_assignable_from_w_type_consistency(
                                                        &local_complete,
                                                        &discovered_reader_data
                                                            .dds_subscription_data
                                                            .type_consistency,
                                                        &resolver,
                                                    )
                                                } else {
                                                    false
                                                }
                                            }
                                            TypeObject::EkMinimal { minimal } => {
                                                if let Some(TypeObject::EkMinimal {
                                                    minimal: local_minimal,
                                                }) = type_register.get_type_object(
                                                    &writer_associated_topic
                                                        .type_information
                                                        .minimal
                                                        .typeid_with_size
                                                        .type_id,
                                                ) {
                                                    &local_minimal == minimal
                                                } else {
                                                    false
                                                }
                                            }
                                        }
                                    } else {
                                        if discovered_type_information
                                            .complete
                                            .dependent_typeid_count
                                            < 0
                                        {
                                            if !type_register
                                                .is_dependencies_lookup_pending(discovered_type_id)
                                            {
                                                let type_request_writer = &mut builtin_publisher
                                                    .type_lookup_request_writer;

                                                let type_lookup_request = TypeLookupRequest {
                                                header: RequestHeader {
                                                    request_id: SampleIdentity {
                                                        writer_guid: type_request_writer
                                                            .transport_writer
                                                            .guid(),
                                                        sequence_number: (type_request_writer
                                                            .last_change_sequence_number
                                                            + 1)
                                                        .into(),
                                                    },
                                                    instance_name: format!(
                                                        "dds.builtin.TOS.{:x}",
                                                        InstanceHandle::new(
                                                            discovered_reader_data
                                                                .dds_subscription_data
                                                                .participant_key()
                                                                .value
                                                        ),
                                                    ),
                                                },
                                                call:
                                                    TypeLookupCall::TypeLookupGetDependenciesHash {
                                                        get_type_dependencies:
                                                            TypeLookupGetTypeDependenciesIn {
                                                                type_ids: vec![
                                                                    discovered_type_id.clone(),
                                                                ],
                                                                continuation_point: Vec::new(),
                                                            },
                                                    },
                                            };
                                                let sample_instance_handle =
                                                    InstanceHandle::default();
                                                let serialized_data = serialize_cdr2_le(
                                                    &type_lookup_request.create_dynamic_sample(),
                                                )
                                                .unwrap();
                                                type_request_writer
                                                    .write_w_timestamp(
                                                        sample_instance_handle,
                                                        serialized_data,
                                                        now,
                                                        now,
                                                        None,
                                                        None,
                                                    )
                                                    .ok();
                                                type_register.add_pending_dependencies_lookup(
                                                    discovered_type_id.clone(),
                                                    InstanceHandle::new(
                                                        discovered_reader_data
                                                            .dds_subscription_data
                                                            .participant_key()
                                                            .value,
                                                    ),
                                                );
                                            }
                                        } else {
                                            type_register.register_type_dependencies(
                                                discovered_type_id,
                                                discovered_type_information
                                                    .complete
                                                    .dependent_typeids
                                                    .clone(),
                                            );
                                            let unresolved = type_register
                                                .get_unresolved_type_ids(discovered_type_id);
                                            if !unresolved.is_empty()
                                                && !type_register
                                                    .is_types_lookup_pending(&unresolved)
                                            {
                                                let type_request_writer = &mut builtin_publisher
                                                    .type_lookup_request_writer;

                                                let type_lookup_request = TypeLookupRequest {
                                                    header: RequestHeader {
                                                        request_id: SampleIdentity {
                                                            writer_guid: type_request_writer
                                                                .transport_writer
                                                                .guid(),
                                                            sequence_number: (type_request_writer
                                                                .last_change_sequence_number
                                                                + 1)
                                                            .into(),
                                                        },
                                                        instance_name: format!(
                                                            "dds.builtin.TOS.{:x}",
                                                            InstanceHandle::new(
                                                                discovered_reader_data
                                                                    .dds_subscription_data
                                                                    .participant_key()
                                                                    .value
                                                            ),
                                                        ),
                                                    },
                                                    call:
                                                        TypeLookupCall::TypeLookupGetTypesHashId {
                                                            get_types: TypeLookupGetTypesIn {
                                                                type_ids: unresolved.clone(),
                                                            },
                                                        },
                                                };
                                                let sample_instance_handle =
                                                    InstanceHandle::default();
                                                let serialized_data = serialize_cdr2_le(
                                                    &type_lookup_request.create_dynamic_sample(),
                                                )
                                                .unwrap();
                                                type_request_writer
                                                    .write_w_timestamp(
                                                        sample_instance_handle,
                                                        serialized_data,
                                                        now,
                                                        now,
                                                        None,
                                                        None,
                                                    )
                                                    .ok();
                                                type_register.add_pending_types_lookup(unresolved);
                                            }
                                        }
                                        continue;
                                    }
                                }
                                _ => {
                                    !discovered_reader_data
                                        .dds_subscription_data
                                        .type_consistency
                                        .force_type_validation
                                        && discovered_reader_data
                                            .dds_subscription_data
                                            .get_type_name()
                                            == writer_associated_topic.type_name.as_ref()
                                }
                            }
                        } else {
                            true
                        };

                        if is_matched_topic_name {
                            if is_matched_type {
                                let incompatible_qos_policy_list =
                                    get_discovered_reader_incompatible_qos_policy_list(
                                        &data_writer.qos,
                                        &discovered_reader_data.dds_subscription_data,
                                        &publisher_qos,
                                    );
                                if incompatible_qos_policy_list.is_empty() {
                                    let default_unicast_locator_list = if let Some(p) =
                                        discovered_participant_list.iter().find(|p| {
                                            p.guid_prefix
                                                == discovered_reader_data
                                                    .reader_proxy
                                                    .remote_reader_guid
                                                    .prefix()
                                        }) {
                                        p.default_unicast_locator_list.clone()
                                    } else {
                                        vec![]
                                    };

                                    let default_multicast_locator_list = if let Some(p) =
                                        discovered_participant_list.iter().find(|p| {
                                            p.guid_prefix
                                                == discovered_reader_data
                                                    .reader_proxy
                                                    .remote_reader_guid
                                                    .prefix()
                                        }) {
                                        p.default_multicast_locator_list.clone()
                                    } else {
                                        vec![]
                                    };

                                    match data_writer.matched_subscription_list.iter_mut().find(
                                        |x| {
                                            x.key()
                                                == discovered_reader_data
                                                    .dds_subscription_data
                                                    .key()
                                        },
                                    ) {
                                        Some(x) => {
                                            *x =
                                                discovered_reader_data.dds_subscription_data.clone()
                                        }
                                        None => data_writer.matched_subscription_list.push(
                                            discovered_reader_data.dds_subscription_data.clone(),
                                        ),
                                    };
                                    data_writer.set_matched_subscription_relay_only(
                                        reader_handle,
                                        relay_only,
                                    );
                                    data_writer.publication_matched_status.current_count =
                                        data_writer.matched_subscription_list.len() as i32;
                                    data_writer.publication_matched_status.current_count_change +=
                                        1;
                                    data_writer.publication_matched_status.total_count += 1;
                                    data_writer.publication_matched_status.total_count_change += 1;

                                    let unicast_locator_list = if discovered_reader_data
                                        .reader_proxy
                                        .unicast_locator_list
                                        .is_empty()
                                    {
                                        default_unicast_locator_list
                                    } else {
                                        discovered_reader_data
                                            .reader_proxy
                                            .unicast_locator_list
                                            .clone()
                                    };
                                    let multicast_locator_list = if discovered_reader_data
                                        .reader_proxy
                                        .multicast_locator_list
                                        .is_empty()
                                    {
                                        default_multicast_locator_list
                                    } else {
                                        discovered_reader_data
                                            .reader_proxy
                                            .multicast_locator_list
                                            .clone()
                                    };
                                    let reliability_kind = match discovered_reader_data
                                        .dds_subscription_data
                                        .reliability
                                        .kind
                                    {
                                        ReliabilityQosPolicyKind::BestEffort => {
                                            ReliabilityKind::BestEffort
                                        }
                                        ReliabilityQosPolicyKind::Reliable => {
                                            ReliabilityKind::Reliable
                                        }
                                    };
                                    let durability_kind = match discovered_reader_data
                                        .dds_subscription_data
                                        .durability
                                        .kind
                                    {
                                        DurabilityQosPolicyKind::Volatile => {
                                            DurabilityKind::Volatile
                                        }
                                        DurabilityQosPolicyKind::TransientLocal => {
                                            DurabilityKind::TransientLocal
                                        }
                                        DurabilityQosPolicyKind::Transient => {
                                            DurabilityKind::Transient
                                        }
                                        DurabilityQosPolicyKind::Persistent => {
                                            DurabilityKind::Persistent
                                        }
                                    };

                                    let reader_proxy = rtps::types::ReaderProxy {
                                        remote_reader_guid: discovered_reader_data
                                            .reader_proxy
                                            .remote_reader_guid,
                                        remote_group_entity_id: discovered_reader_data
                                            .reader_proxy
                                            .remote_group_entity_id,
                                        reliability_kind,
                                        durability_kind,
                                        unicast_locator_list,
                                        multicast_locator_list,
                                        expects_inline_qos: false,
                                    };
                                    data_writer.add_matched_reader(reader_proxy);
                                    if discovered_reader_data
                                        .reader_proxy
                                        .remote_reader_guid
                                        .prefix()
                                        != local_prefix
                                    {
                                        newly_matched_remote_readers.push((
                                            data_writer.transport_writer.guid(),
                                            discovered_reader_data.reader_proxy.remote_reader_guid,
                                            relay_only,
                                        ));
                                    }

                                    let is_listener_enabled = data_writer
                                        .listener_mask
                                        .is_enabled(&StatusKind::PublicationMatched)
                                        || publisher_listener_mask
                                            .is_enabled(&StatusKind::PublicationMatched)
                                        || participant_listener_mask
                                            .is_enabled(&StatusKind::PublicationMatched);

                                    if is_listener_enabled {
                                        let the_participant = DomainParticipantAsync::new(
                                            dcps_sender.clone(),
                                            domain_id,
                                            participant_instance_handle,
                                        );
                                        let the_publisher = PublisherAsync::new(
                                            publisher_handle,
                                            the_participant.clone(),
                                        );
                                        let the_topic = TopicAsync::new(
                                            writer_associated_topic.instance_handle,
                                            writer_associated_topic.type_name.clone(),
                                            writer_topic_name.clone(),
                                            the_participant,
                                        );
                                        let the_writer = DataWriterAsync::new(
                                            data_writer.instance_handle,
                                            the_publisher,
                                            the_topic,
                                        );
                                        let status = data_writer.publication_matched_status.get();
                                        if data_writer
                                            .listener_mask
                                            .is_enabled(&StatusKind::PublicationMatched)
                                        {
                                            if let Some(l) = &data_writer.listener_sender {
                                                l.send(ListenerMail::PublicationMatched {
                                                    the_writer,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if publisher_listener_mask
                                            .is_enabled(&StatusKind::PublicationMatched)
                                        {
                                            if let Some(l) = &publisher_listener_sender {
                                                l.send(ListenerMail::PublicationMatched {
                                                    the_writer,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if participant_listener_mask
                                            .is_enabled(&StatusKind::PublicationMatched)
                                        {
                                            if let Some(l) = participant_listener_sender {
                                                l.send(ListenerMail::PublicationMatched {
                                                    the_writer,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        }
                                    }

                                    data_writer
                                        .status_condition
                                        .add_communication_state(StatusKind::PublicationMatched);
                                } else {
                                    data_writer
                                        .incompatible_subscriptions
                                        .add_incompatible_subscription(
                                            InstanceHandle::new(
                                                discovered_reader_data
                                                    .dds_subscription_data
                                                    .key()
                                                    .value,
                                            ),
                                            incompatible_qos_policy_list,
                                        );

                                    let is_listener_enabled = data_writer
                                        .listener_mask
                                        .is_enabled(&StatusKind::OfferedIncompatibleQos)
                                        || publisher_listener_mask
                                            .is_enabled(&StatusKind::OfferedIncompatibleQos)
                                        || participant_listener_mask
                                            .is_enabled(&StatusKind::OfferedIncompatibleQos);

                                    if is_listener_enabled {
                                        let the_participant = DomainParticipantAsync::new(
                                            dcps_sender.clone(),
                                            domain_id,
                                            participant_instance_handle,
                                        );
                                        let the_publisher = PublisherAsync::new(
                                            publisher_handle,
                                            the_participant.clone(),
                                        );
                                        let the_topic = TopicAsync::new(
                                            writer_associated_topic.instance_handle,
                                            writer_associated_topic.type_name.clone(),
                                            writer_topic_name.clone(),
                                            the_participant,
                                        );
                                        let the_writer = DataWriterAsync::new(
                                            data_writer.instance_handle,
                                            the_publisher,
                                            the_topic,
                                        );
                                        let status = data_writer
                                            .incompatible_subscriptions
                                            .get_offered_incompatible_qos_status();

                                        if data_writer
                                            .listener_mask
                                            .is_enabled(&StatusKind::OfferedIncompatibleQos)
                                        {
                                            if let Some(l) = &data_writer.listener_sender {
                                                l.send(ListenerMail::OfferedIncompatibleQos {
                                                    the_writer,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if publisher_listener_mask
                                            .is_enabled(&StatusKind::OfferedIncompatibleQos)
                                        {
                                            if let Some(l) = &publisher_listener_sender {
                                                l.send(ListenerMail::OfferedIncompatibleQos {
                                                    the_writer,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if participant_listener_mask
                                            .is_enabled(&StatusKind::OfferedIncompatibleQos)
                                        {
                                            if let Some(l) = participant_listener_sender {
                                                l.send(ListenerMail::OfferedIncompatibleQos {
                                                    the_writer,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        }
                                    }

                                    data_writer.status_condition.add_communication_state(
                                        StatusKind::OfferedIncompatibleQos,
                                    );
                                }
                            } else {
                                writer_associated_topic
                                    .inconsistent_topic_status
                                    .total_count += 1;
                                writer_associated_topic
                                    .inconsistent_topic_status
                                    .total_count_change += 1;

                                let is_listener_enabled = writer_associated_topic
                                    .listener_mask
                                    .is_enabled(&StatusKind::InconsistentTopic)
                                    || participant_listener_mask
                                        .is_enabled(&StatusKind::InconsistentTopic);

                                if is_listener_enabled {
                                    let participant = DomainParticipantAsync::new(
                                        dcps_sender.clone(),
                                        domain_id,
                                        participant_instance_handle,
                                    );
                                    let the_topic = TopicAsync::new(
                                        writer_associated_topic.instance_handle,
                                        writer_associated_topic.type_name.clone(),
                                        writer_topic_name.clone(),
                                        participant,
                                    );
                                    if writer_associated_topic
                                        .listener_mask
                                        .is_enabled(&StatusKind::InconsistentTopic)
                                    {
                                        let status = writer_associated_topic
                                            .inconsistent_topic_status
                                            .get_inconsistent_topic_status();
                                        if let Some(l) = &writer_associated_topic.listener_sender {
                                            l.send(ListenerMail::InconsistentTopic {
                                                the_topic,
                                                status,
                                            })
                                            .ok();
                                        }
                                    } else if participant_listener_mask
                                        .is_enabled(&StatusKind::InconsistentTopic)
                                    {
                                        let status = writer_associated_topic
                                            .inconsistent_topic_status
                                            .get_inconsistent_topic_status();
                                        if let Some(l) = participant_listener_sender {
                                            l.send(ListenerMail::InconsistentTopic {
                                                the_topic,
                                                status,
                                            })
                                            .ok();
                                        }
                                    }
                                }
                                writer_associated_topic
                                    .status_condition
                                    .add_communication_state(StatusKind::InconsistentTopic);
                            }
                        }
                    }
                }
            }
        }

        if let Some(crypto) = crypto_plugin {
            for (local_writer_guid, remote_reader_guid, relay_only) in newly_matched_remote_readers
            {
                self.register_matched_user_datareader_crypto(
                    local_writer_guid,
                    remote_reader_guid,
                    relay_only,
                    now,
                    transport_participant,
                    remote_handles,
                    crypto,
                    crypto_handles,
                );
            }
        }
    }

    #[tracing::instrument(skip(self))]
    pub(crate) fn remove_discovered_reader(
        &mut self,
        subscription_handle: InstanceHandle,
        publisher_handle: InstanceHandle,
        data_writer_handle: InstanceHandle,
    ) {
        let Some(publisher) = self
            .domain_participant
            .user_defined_publisher_list
            .iter_mut()
            .find(|x| x.instance_handle == publisher_handle)
        else {
            return;
        };
        let Some(data_writer) = publisher
            .data_writer_list
            .iter_mut()
            .find(|x| x.instance_handle == data_writer_handle)
        else {
            return;
        };
        data_writer.remove_matched_subscription(&subscription_handle);
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(
        self,
        access_control_plugin,
        local_permissions_handle,
        remote_handles,
        transport_participant,
        crypto_plugin,
        crypto_handles
    ))]
    pub fn process_discovered_writers<
        Auth: Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
        Crypto: crate::security::plugins::cryptographic::Cryptographic,
    >(
        &mut self,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        mut access_control_plugin: Option<&mut Access>,
        local_permissions_handle: Option<&Access::PermissionsHandle>,
        remote_handles: &[RemoteParticipantSecurityHandles<Auth, Access>],
        crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut crate::dcps::dcps_domain_participant::crypto_methods::CryptoHandles<
            Crypto,
        >,
    ) {
        if self.domain_participant.discovered_writer_list.is_empty()
            || self
                .domain_participant
                .user_defined_subscriber_list
                .is_empty()
        {
            return;
        }

        let security_enabled = self.security_info.is_some();
        let local_prefix =
            Guid::from(<[u8; 16]>::from(self.domain_participant.instance_handle)).prefix();
        let mut newly_matched_remote_writers: Vec<(Guid, Guid, bool)> = Vec::new();

        let DomainParticipantEntity {
            discovered_writer_list,
            user_defined_subscriber_list,
            discovered_participant_list,
            discovered_topic_list,
            content_filtered_topic_list,
            locally_created_topic_list,
            builtin_publisher,
            type_register,
            domain_id,
            instance_handle: participant_instance_handle,
            listener_mask: participant_listener_mask,
            listener_sender: participant_listener_sender,
            ignored_publications,
            ignored_topics,
            ..
        } = &mut self.domain_participant;

        let domain_id = *domain_id;
        let participant_instance_handle = *participant_instance_handle;
        let participant_listener_mask = *participant_listener_mask;
        let dcps_sender = self.dcps_sender.clone();

        for subscriber in user_defined_subscriber_list.iter_mut() {
            let subscriber_handle = subscriber.subscriber_entity.instance_handle;
            let subscriber_qos = subscriber.subscriber_entity.qos.clone();
            let subscriber_listener_mask = subscriber.listener_mask;
            let subscriber_listener_sender = subscriber.listener_sender.clone();
            for data_reader in &mut subscriber.data_reader_list {
                let reader_topic_name = if let Some(matched_topic) = content_filtered_topic_list
                    .iter()
                    .find(|t| t.topic_name == data_reader.topic_name)
                {
                    matched_topic.related_topic_name.clone()
                } else {
                    data_reader.topic_name.clone()
                };
                let is_reader_topic_ignored = discovered_topic_list.iter().any(|t| {
                    t.name() == reader_topic_name.as_ref()
                        && ignored_topics.contains(&InstanceHandle::new(t.key().value))
                }) || locally_created_topic_list.iter().any(|t| {
                    t.topic_name.as_ref() == reader_topic_name.as_ref()
                        && ignored_topics.contains(&t.instance_handle)
                });
                if is_reader_topic_ignored {
                    continue;
                }

                for discovered_writer_data in discovered_writer_list
                    .iter()
                    .filter(|x| x.dds_publication_data.topic_name() == reader_topic_name.as_ref())
                {
                    let writer_handle = InstanceHandle::new(
                        discovered_writer_data.dds_publication_data.key().value,
                    );
                    if ignored_publications.contains(&writer_handle) {
                        continue;
                    }
                    if let Some(matched) = data_reader
                        .matched_publication_list
                        .iter()
                        .find(|x| x.key() == discovered_writer_data.dds_publication_data.key())
                    {
                        if matched == &discovered_writer_data.dds_publication_data {
                            continue;
                        }
                    }

                    if is_partition_matched(
                        &discovered_writer_data.dds_publication_data.partition,
                        &subscriber_qos.partition,
                    ) {
                        let reader_associated_topic = if let Some(matched_topic) =
                            content_filtered_topic_list
                                .iter()
                                .find(|t| t.topic_name == data_reader.topic_name)
                        {
                            if let Some(t) = locally_created_topic_list
                                .iter_mut()
                                .find(|x| x.topic_name == matched_topic.related_topic_name)
                            {
                                t
                            } else {
                                continue;
                            }
                        } else if let Some(t) = locally_created_topic_list
                            .iter_mut()
                            .find(|x| x.topic_name == data_reader.topic_name)
                        {
                            t
                        } else {
                            continue;
                        };

                        let is_write_protected = data_reader
                            .security_config
                            .as_ref()
                            .map(|c| c.parent.is_write_protected)
                            .or_else(|| {
                                reader_associated_topic
                                    .security_config
                                    .as_ref()
                                    .map(|c| c.is_write_protected)
                            })
                            .unwrap_or(false);
                        let local_subscription_data = SubscriptionBuiltinTopicData {
                            key: BuiltInTopicKey {
                                value: data_reader.transport_reader.guid().into(),
                            },
                            participant_key: BuiltInTopicKey {
                                value: participant_instance_handle.into(),
                            },
                            topic_name: _String {
                                value: reader_associated_topic.topic_name.to_string(),
                            },
                            type_name: _String {
                                value: reader_associated_topic.type_name.to_string(),
                            },
                            type_information: None,
                            durability: data_reader.qos.durability.clone(),
                            deadline: data_reader.qos.deadline.clone(),
                            latency_budget: data_reader.qos.latency_budget.clone(),
                            liveliness: data_reader.qos.liveliness.clone(),
                            reliability: data_reader.qos.reliability.clone(),
                            ownership: data_reader.qos.ownership.clone(),
                            destination_order: data_reader.qos.destination_order.clone(),
                            user_data: data_reader.qos.user_data.clone(),
                            time_based_filter: data_reader.qos.time_based_filter.clone(),
                            presentation: subscriber_qos.presentation.clone(),
                            partition: subscriber_qos.partition.clone(),
                            topic_data: reader_associated_topic.qos.topic_data.clone(),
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
                        if !crate::dcps::dcps_domain_participant::security_methods::check_remote_datawriter_access(
                            local_prefix,
                            domain_id,
                            security_enabled,
                            is_write_protected,
                            discovered_participant_list,
                            discovered_writer_data.writer_proxy.remote_writer_guid,
                            &local_subscription_data,
                            &discovered_writer_data.dds_publication_data,
                            access_control_plugin.as_deref_mut(),
                            local_permissions_handle,
                            remote_handles,
                        ) {
                            data_reader.remove_matched_publication(&writer_handle, now);
                            continue;
                        }

                        let is_matched_topic_name =
                            discovered_writer_data.dds_publication_data.topic_name()
                                == reader_associated_topic.topic_name.as_ref();

                        let is_matched_type = if self.enable_type_information {
                            match &discovered_writer_data.dds_publication_data.type_information {
                                Some(discovered_type_information) => {
                                    let discovered_type_id = &discovered_type_information
                                        .complete
                                        .typeid_with_size
                                        .type_id;

                                    // If the minimal hash match it is guaranteed compatible
                                    if reader_associated_topic
                                        .type_information
                                        .minimal
                                        .typeid_with_size
                                        == discovered_type_information.minimal.typeid_with_size
                                    {
                                        true
                                    } else if let Some(type_object) =
                                        type_register.get_type_object(discovered_type_id)
                                    {
                                        match &type_object {
                                            TypeObject::EkComplete { complete } => {
                                                if let Some(TypeObject::EkComplete {
                                                    complete: local_complete,
                                                }) = type_register.get_type_object(
                                                    &reader_associated_topic
                                                        .type_information
                                                        .complete
                                                        .typeid_with_size
                                                        .type_id,
                                                ) {
                                                    let resolver = |id: &TypeIdentifier| {
                                                        if let Some(TypeObject::EkComplete {
                                                            complete,
                                                        }) = type_register.get_type_object(id)
                                                        {
                                                            Some(complete)
                                                        } else {
                                                            None
                                                        }
                                                    };
                                                    local_complete
                                                        .is_assignable_from_w_type_consistency(
                                                            complete,
                                                            &data_reader.qos.type_consistency,
                                                            &resolver,
                                                        )
                                                } else {
                                                    false
                                                }
                                            }
                                            TypeObject::EkMinimal { minimal } => {
                                                if let Some(TypeObject::EkMinimal {
                                                    minimal: local_minimal,
                                                }) = type_register.get_type_object(
                                                    &reader_associated_topic
                                                        .type_information
                                                        .minimal
                                                        .typeid_with_size
                                                        .type_id,
                                                ) {
                                                    &local_minimal == minimal
                                                } else {
                                                    false
                                                }
                                            }
                                        }
                                    } else {
                                        if discovered_type_information
                                            .complete
                                            .dependent_typeid_count
                                            < 0
                                        {
                                            if !type_register
                                                .is_dependencies_lookup_pending(discovered_type_id)
                                            {
                                                let type_request_writer = &mut builtin_publisher
                                                    .type_lookup_request_writer;

                                                let type_lookup_request = TypeLookupRequest {
                                                header: RequestHeader {
                                                    request_id: SampleIdentity {
                                                        writer_guid: type_request_writer
                                                            .transport_writer
                                                            .guid(),
                                                        sequence_number: (type_request_writer
                                                            .last_change_sequence_number
                                                            + 1)
                                                        .into(),
                                                    },
                                                    instance_name: format!(
                                                        "dds.builtin.TOS.{:x}",
                                                        InstanceHandle::new(
                                                            discovered_writer_data
                                                                .dds_publication_data
                                                                .participant_key()
                                                                .value
                                                        ),
                                                    ),
                                                },
                                                call:
                                                    TypeLookupCall::TypeLookupGetDependenciesHash {
                                                        get_type_dependencies:
                                                            TypeLookupGetTypeDependenciesIn {
                                                                type_ids: vec![
                                                                    discovered_type_id.clone(),
                                                                ],
                                                                continuation_point: Vec::new(),
                                                            },
                                                    },
                                            };
                                                let sample_instance_handle =
                                                    InstanceHandle::default();
                                                let serialized_data = serialize_cdr2_le(
                                                    &type_lookup_request.create_dynamic_sample(),
                                                )
                                                .unwrap();
                                                type_request_writer
                                                    .write_w_timestamp(
                                                        sample_instance_handle,
                                                        serialized_data,
                                                        now,
                                                        now,
                                                        None,
                                                        None,
                                                    )
                                                    .ok();
                                                type_register.add_pending_dependencies_lookup(
                                                    discovered_type_id.clone(),
                                                    InstanceHandle::new(
                                                        discovered_writer_data
                                                            .dds_publication_data
                                                            .participant_key()
                                                            .value,
                                                    ),
                                                );
                                            }
                                        } else {
                                            type_register.register_type_dependencies(
                                                discovered_type_id,
                                                discovered_type_information
                                                    .complete
                                                    .dependent_typeids
                                                    .clone(),
                                            );
                                            let unresolved = type_register
                                                .get_unresolved_type_ids(discovered_type_id);
                                            if !unresolved.is_empty()
                                                && !type_register
                                                    .is_types_lookup_pending(&unresolved)
                                            {
                                                let type_request_writer = &mut builtin_publisher
                                                    .type_lookup_request_writer;

                                                let type_lookup_request = TypeLookupRequest {
                                                    header: RequestHeader {
                                                        request_id: SampleIdentity {
                                                            writer_guid: type_request_writer
                                                                .transport_writer
                                                                .guid(),
                                                            sequence_number: (type_request_writer
                                                                .last_change_sequence_number
                                                                + 1)
                                                            .into(),
                                                        },
                                                        instance_name: format!(
                                                            "dds.builtin.TOS.{:x}",
                                                            InstanceHandle::new(
                                                                discovered_writer_data
                                                                    .dds_publication_data
                                                                    .participant_key()
                                                                    .value
                                                            ),
                                                        ),
                                                    },
                                                    call:
                                                        TypeLookupCall::TypeLookupGetTypesHashId {
                                                            get_types: TypeLookupGetTypesIn {
                                                                type_ids: unresolved.clone(),
                                                            },
                                                        },
                                                };
                                                let sample_instance_handle =
                                                    InstanceHandle::default();
                                                let serialized_data = serialize_cdr2_le(
                                                    &type_lookup_request.create_dynamic_sample(),
                                                )
                                                .unwrap();
                                                type_request_writer
                                                    .write_w_timestamp(
                                                        sample_instance_handle,
                                                        serialized_data,
                                                        now,
                                                        now,
                                                        None,
                                                        None,
                                                    )
                                                    .ok();
                                                type_register.add_pending_types_lookup(unresolved);
                                            }
                                        }
                                        continue;
                                    }
                                }
                                _ => {
                                    !data_reader.qos.type_consistency.force_type_validation
                                        && discovered_writer_data
                                            .dds_publication_data
                                            .get_type_name()
                                            == reader_associated_topic.type_name.as_ref()
                                }
                            }
                        } else {
                            true
                        };

                        if is_matched_topic_name {
                            if is_matched_type {
                                let incompatible_qos_policy_list =
                                    get_discovered_writer_incompatible_qos_policy_list(
                                        data_reader,
                                        &discovered_writer_data.dds_publication_data,
                                        &subscriber_qos,
                                    );
                                if incompatible_qos_policy_list.is_empty() {
                                    let default_unicast_locator_list = if let Some(p) =
                                        discovered_participant_list.iter().find(|p| {
                                            p.guid_prefix
                                                == discovered_writer_data
                                                    .writer_proxy
                                                    .remote_writer_guid
                                                    .prefix()
                                        }) {
                                        p.default_unicast_locator_list.clone()
                                    } else {
                                        vec![]
                                    };

                                    let default_multicast_locator_list = if let Some(p) =
                                        discovered_participant_list.iter().find(|p| {
                                            p.guid_prefix
                                                == discovered_writer_data
                                                    .writer_proxy
                                                    .remote_writer_guid
                                                    .prefix()
                                        }) {
                                        p.default_multicast_locator_list.clone()
                                    } else {
                                        vec![]
                                    };

                                    data_reader.add_matched_publication(
                                        discovered_writer_data.dds_publication_data.clone(),
                                    );

                                    let unicast_locator_list = if discovered_writer_data
                                        .writer_proxy
                                        .unicast_locator_list
                                        .is_empty()
                                    {
                                        default_unicast_locator_list
                                    } else {
                                        discovered_writer_data
                                            .writer_proxy
                                            .unicast_locator_list
                                            .clone()
                                    };
                                    let multicast_locator_list = if discovered_writer_data
                                        .writer_proxy
                                        .multicast_locator_list
                                        .is_empty()
                                    {
                                        default_multicast_locator_list
                                    } else {
                                        discovered_writer_data
                                            .writer_proxy
                                            .multicast_locator_list
                                            .clone()
                                    };
                                    let reliability_kind = match data_reader.qos.reliability.kind {
                                        ReliabilityQosPolicyKind::BestEffort => {
                                            ReliabilityKind::BestEffort
                                        }
                                        ReliabilityQosPolicyKind::Reliable => {
                                            ReliabilityKind::Reliable
                                        }
                                    };
                                    let durability_kind = match data_reader.qos.durability.kind {
                                        DurabilityQosPolicyKind::Volatile => {
                                            DurabilityKind::Volatile
                                        }
                                        DurabilityQosPolicyKind::TransientLocal => {
                                            DurabilityKind::TransientLocal
                                        }
                                        DurabilityQosPolicyKind::Transient => {
                                            DurabilityKind::Transient
                                        }
                                        DurabilityQosPolicyKind::Persistent => {
                                            DurabilityKind::Persistent
                                        }
                                    };
                                    let writer_proxy = rtps::types::WriterProxy {
                                        remote_writer_guid: discovered_writer_data
                                            .writer_proxy
                                            .remote_writer_guid,
                                        remote_group_entity_id: discovered_writer_data
                                            .writer_proxy
                                            .remote_group_entity_id,
                                        unicast_locator_list,
                                        multicast_locator_list,
                                        reliability_kind,
                                        durability_kind,
                                    };
                                    data_reader.add_matched_writer(&writer_proxy);
                                    if discovered_writer_data
                                        .writer_proxy
                                        .remote_writer_guid
                                        .prefix()
                                        != local_prefix
                                    {
                                        let is_submessage_protected = data_reader
                                            .security_config
                                            .as_ref()
                                            .is_some_and(|c| c.is_submessage_protected);
                                        newly_matched_remote_writers.push((
                                            data_reader.transport_reader.guid(),
                                            discovered_writer_data.writer_proxy.remote_writer_guid,
                                            is_submessage_protected,
                                        ));
                                    }

                                    let is_listener_enabled = data_reader
                                        .listener_mask
                                        .is_enabled(&StatusKind::SubscriptionMatched)
                                        || subscriber_listener_mask
                                            .is_enabled(&StatusKind::SubscriptionMatched)
                                        || participant_listener_mask
                                            .is_enabled(&StatusKind::SubscriptionMatched);

                                    if is_listener_enabled {
                                        let the_participant = DomainParticipantAsync::new(
                                            dcps_sender.clone(),
                                            domain_id,
                                            participant_instance_handle,
                                        );
                                        let the_subscriber = SubscriberAsync::new(
                                            subscriber_handle,
                                            the_participant.clone(),
                                        );
                                        let the_reader = DataReaderAsync::new(
                                            data_reader.instance_handle,
                                            the_subscriber,
                                            data_reader.topic_name.clone(),
                                            reader_associated_topic.type_name.clone(),
                                        );
                                        let status = data_reader.get_subscription_matched_status();
                                        if data_reader
                                            .listener_mask
                                            .is_enabled(&StatusKind::SubscriptionMatched)
                                        {
                                            if let Some(l) = &data_reader.listener_sender {
                                                l.send(ListenerMail::SubscriptionMatched {
                                                    the_reader,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if subscriber_listener_mask
                                            .is_enabled(&StatusKind::SubscriptionMatched)
                                        {
                                            if let Some(l) = &subscriber_listener_sender {
                                                l.send(ListenerMail::SubscriptionMatched {
                                                    the_reader,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if participant_listener_mask
                                            .is_enabled(&StatusKind::SubscriptionMatched)
                                        {
                                            if let Some(l) = participant_listener_sender {
                                                l.send(ListenerMail::SubscriptionMatched {
                                                    the_reader,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        }
                                    }

                                    data_reader
                                        .status_condition
                                        .add_communication_state(StatusKind::SubscriptionMatched);
                                } else {
                                    data_reader.add_requested_incompatible_qos(
                                        InstanceHandle::new(
                                            discovered_writer_data.dds_publication_data.key().value,
                                        ),
                                        incompatible_qos_policy_list,
                                    );

                                    let is_listener_enabled = data_reader
                                        .listener_mask
                                        .is_enabled(&StatusKind::RequestedIncompatibleQos)
                                        || subscriber_listener_mask
                                            .is_enabled(&StatusKind::RequestedIncompatibleQos)
                                        || participant_listener_mask
                                            .is_enabled(&StatusKind::RequestedIncompatibleQos);

                                    if is_listener_enabled {
                                        let the_participant = DomainParticipantAsync::new(
                                            dcps_sender.clone(),
                                            domain_id,
                                            participant_instance_handle,
                                        );
                                        let the_subscriber = SubscriberAsync::new(
                                            subscriber_handle,
                                            the_participant.clone(),
                                        );
                                        let the_reader = DataReaderAsync::new(
                                            data_reader.instance_handle,
                                            the_subscriber,
                                            data_reader.topic_name.clone(),
                                            reader_associated_topic.type_name.clone(),
                                        );
                                        let status =
                                            data_reader.get_requested_incompatible_qos_status();
                                        if data_reader
                                            .listener_mask
                                            .is_enabled(&StatusKind::RequestedIncompatibleQos)
                                        {
                                            if let Some(l) = &data_reader.listener_sender {
                                                l.send(ListenerMail::RequestedIncompatibleQos {
                                                    the_reader,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if subscriber_listener_mask
                                            .is_enabled(&StatusKind::RequestedIncompatibleQos)
                                        {
                                            if let Some(l) = &subscriber_listener_sender {
                                                l.send(ListenerMail::RequestedIncompatibleQos {
                                                    the_reader,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        } else if participant_listener_mask
                                            .is_enabled(&StatusKind::RequestedIncompatibleQos)
                                        {
                                            if let Some(l) = participant_listener_sender {
                                                l.send(ListenerMail::RequestedIncompatibleQos {
                                                    the_reader,
                                                    status,
                                                })
                                                .ok();
                                            }
                                        }
                                    }

                                    data_reader.status_condition.add_communication_state(
                                        StatusKind::RequestedIncompatibleQos,
                                    );
                                }
                            } else {
                                reader_associated_topic
                                    .inconsistent_topic_status
                                    .total_count += 1;
                                reader_associated_topic
                                    .inconsistent_topic_status
                                    .total_count_change += 1;

                                let is_listener_enabled = reader_associated_topic
                                    .listener_mask
                                    .is_enabled(&StatusKind::InconsistentTopic)
                                    || participant_listener_mask
                                        .is_enabled(&StatusKind::InconsistentTopic);

                                if is_listener_enabled {
                                    let participant = DomainParticipantAsync::new(
                                        dcps_sender.clone(),
                                        domain_id,
                                        participant_instance_handle,
                                    );
                                    let the_topic = TopicAsync::new(
                                        reader_associated_topic.instance_handle,
                                        reader_associated_topic.type_name.clone(),
                                        reader_associated_topic.topic_name.clone(),
                                        participant,
                                    );
                                    if reader_associated_topic
                                        .listener_mask
                                        .is_enabled(&StatusKind::InconsistentTopic)
                                    {
                                        let status = reader_associated_topic
                                            .inconsistent_topic_status
                                            .get_inconsistent_topic_status();
                                        if let Some(l) = &reader_associated_topic.listener_sender {
                                            l.send(ListenerMail::InconsistentTopic {
                                                the_topic,
                                                status,
                                            })
                                            .ok();
                                        }
                                    } else if participant_listener_mask
                                        .is_enabled(&StatusKind::InconsistentTopic)
                                    {
                                        let status = reader_associated_topic
                                            .inconsistent_topic_status
                                            .get_inconsistent_topic_status();
                                        if let Some(l) = participant_listener_sender {
                                            l.send(ListenerMail::InconsistentTopic {
                                                the_topic,
                                                status,
                                            })
                                            .ok();
                                        }
                                    }
                                }
                                reader_associated_topic
                                    .status_condition
                                    .add_communication_state(StatusKind::InconsistentTopic);
                            }
                        }
                    }
                }
            }
        }

        if let Some(crypto) = crypto_plugin {
            for (local_reader_guid, remote_writer_guid, is_submessage_protected) in
                newly_matched_remote_writers
            {
                self.register_matched_user_datawriter_crypto(
                    local_reader_guid,
                    remote_writer_guid,
                    is_submessage_protected,
                    now,
                    transport_participant,
                    remote_handles,
                    crypto,
                    crypto_handles,
                );
            }
        }
    }

    pub fn handle_type_lookup_request(
        &mut self,
        type_lookup_request: TypeLookupRequest,
        now: Time,
        is_secure: bool,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        match type_lookup_request.call {
            TypeLookupCall::TypeLookupGetTypesHashId { get_types } => {
                let mut types = Vec::new();
                for type_id in get_types.type_ids {
                    if let Some(type_object) = self
                        .domain_participant
                        .type_register
                        .get_type_object(&type_id)
                    {
                        types.push(TypeIdentifierTypeObjectPair {
                            type_identifier: type_id,
                            type_object,
                        });
                    }
                }
                if !types.is_empty() {
                    let type_lookup_reply_writer = if is_secure {
                        self.domain_participant
                            .builtin_publisher
                            .type_lookup_reply_secure_writer
                            .as_mut()
                            .unwrap_or(
                                &mut self
                                    .domain_participant
                                    .builtin_publisher
                                    .type_lookup_reply_writer,
                            )
                    } else {
                        &mut self
                            .domain_participant
                            .builtin_publisher
                            .type_lookup_reply_writer
                    };
                    let type_lookup_reply = TypeLookupReply {
                        header: ReplyHeader {
                            related_request_id: type_lookup_request.header.request_id.clone(),
                            remote_ex: RemoteExceptionCode::Ok,
                        },
                        r#return: TypeLookupReturn::TypeLookupGetTypesHash {
                            get_type: TypeLookupGetTypesResult::Ok {
                                result: TypeLookupGetTypesOut {
                                    types,
                                    complete_to_minimal: Vec::new(),
                                },
                            },
                        },
                    };
                    let serialized_data =
                        serialize_cdr2_le(&type_lookup_reply.create_dynamic_sample()).unwrap();

                    type_lookup_reply_writer
                        .write_w_timestamp(
                            InstanceHandle::default(),
                            serialized_data,
                            now,
                            now,
                            None,
                            None,
                        )
                        .ok();
                    super::communication_methods::write_stateful_writer_messages(
                        type_lookup_reply_writer,
                        now,
                        transport_participant,
                    );
                }
            }
            TypeLookupCall::TypeLookupGetDependenciesHash {
                get_type_dependencies,
            } => {
                for type_id in get_type_dependencies.type_ids {
                    if let Some(dependent_typeids) = self
                        .domain_participant
                        .type_register
                        .get_type_dependencies_with_size(&type_id)
                    {
                        let type_lookup_reply_writer = if is_secure {
                            self.domain_participant
                                .builtin_publisher
                                .type_lookup_reply_secure_writer
                                .as_mut()
                                .unwrap_or(
                                    &mut self
                                        .domain_participant
                                        .builtin_publisher
                                        .type_lookup_reply_writer,
                                )
                        } else {
                            &mut self
                                .domain_participant
                                .builtin_publisher
                                .type_lookup_reply_writer
                        };
                        let type_lookup_reply = TypeLookupReply {
                            header: ReplyHeader {
                                related_request_id: type_lookup_request.header.request_id.clone(),
                                remote_ex: RemoteExceptionCode::Ok,
                            },
                            r#return: TypeLookupReturn::TypeLookupGetDependenciesHash {
                                get_type_dependencies: TypeLookupGetTypeDependenciesResult::Ok {
                                    result: TypeLookupGetTypeDependenciesOut {
                                        dependent_typeids,
                                        continuation_point: Vec::new(),
                                    },
                                },
                            },
                        };
                        let serialized_data =
                            serialize_cdr2_le(&type_lookup_reply.create_dynamic_sample()).unwrap();

                        type_lookup_reply_writer
                            .write_w_timestamp(
                                InstanceHandle::default(),
                                serialized_data,
                                now,
                                now,
                                None,
                                None,
                            )
                            .ok();
                        super::communication_methods::write_stateful_writer_messages(
                            type_lookup_reply_writer,
                            now,
                            transport_participant,
                        );
                    }
                }
            }
        }
    }

    pub fn handle_type_lookup_reply(
        &mut self,
        type_lookup_reply: TypeLookupReply,
        now: Time,
    ) -> bool {
        let mut type_lookup_reply_received = false;
        match &type_lookup_reply.r#return {
            TypeLookupReturn::TypeLookupGetDependenciesHash {
                get_type_dependencies: TypeLookupGetTypeDependenciesResult::Ok { result },
            } => {
                let pending_id = self
                    .domain_participant
                    .type_register
                    .get_pending_dependencies_type_id();

                if let Some((type_id, target_participant)) = pending_id {
                    self.domain_participant
                        .type_register
                        .remove_pending_dependencies_lookup(&type_id);
                    self.domain_participant
                        .type_register
                        .register_type_dependencies(&type_id, result.dependent_typeids.clone());

                    let unresolved = self
                        .domain_participant
                        .type_register
                        .get_unresolved_type_ids(&type_id);
                    if !unresolved.is_empty()
                        && !self
                            .domain_participant
                            .type_register
                            .is_types_lookup_pending(&unresolved)
                    {
                        let type_request_writer = &mut self
                            .domain_participant
                            .builtin_publisher
                            .type_lookup_request_writer;

                        let type_lookup_request = TypeLookupRequest {
                            header: RequestHeader {
                                request_id: SampleIdentity {
                                    writer_guid: type_request_writer.transport_writer.guid(),
                                    sequence_number: (type_request_writer
                                        .last_change_sequence_number
                                        + 1)
                                    .into(),
                                },
                                instance_name: format!("dds.builtin.TOS.{:x}", target_participant),
                            },
                            call: TypeLookupCall::TypeLookupGetTypesHashId {
                                get_types: TypeLookupGetTypesIn {
                                    type_ids: unresolved.clone(),
                                },
                            },
                        };
                        let sample_instance_handle = InstanceHandle::default();
                        let serialized_data =
                            serialize_cdr2_le(&type_lookup_request.create_dynamic_sample())
                                .unwrap();
                        type_request_writer
                            .write_w_timestamp(
                                sample_instance_handle,
                                serialized_data,
                                now,
                                now,
                                None,
                                None,
                            )
                            .ok();
                        self.domain_participant
                            .type_register
                            .add_pending_types_lookup(unresolved);
                    }
                }
            }
            TypeLookupReturn::TypeLookupGetTypesHash {
                get_type: TypeLookupGetTypesResult::Ok { result },
            } => {
                let mut received_ids = Vec::new();
                for type_identifier_pair in &result.types {
                    received_ids.push(type_identifier_pair.type_identifier.clone());
                    self.domain_participant
                        .type_register
                        .register_discovered_type_object(
                            type_identifier_pair.type_identifier.clone(),
                            type_identifier_pair.type_object.clone(),
                        );
                    type_lookup_reply_received = true;
                }

                for type_identifier_pair in &result.types {
                    for topic in &mut self.domain_participant.locally_created_topic_list {
                        let matches_discovered_topic = self
                            .domain_participant
                            .discovered_topic_list
                            .iter()
                            .any(|dt| {
                                dt.name.value.as_str() == topic.topic_name.as_ref()
                                    && dt.type_information.as_ref().is_some_and(|ti| {
                                        ti.complete.typeid_with_size.type_id
                                            == type_identifier_pair.type_identifier
                                    })
                            });

                        if !matches_discovered_topic {
                            continue;
                        }

                        let local_has_readers = self
                            .domain_participant
                            .user_defined_subscriber_list
                            .iter()
                            .flat_map(|s| s.data_reader_list.iter())
                            .any(|dr| dr.topic_name == topic.topic_name);
                        let discovered_has_readers = self
                            .domain_participant
                            .discovered_reader_list
                            .iter()
                            .any(|dr| {
                                dr.dds_subscription_data.topic_name() == topic.topic_name.as_ref()
                            });

                        let ignore_sequence_bounds =
                            if !local_has_readers && !discovered_has_readers {
                                true
                            } else {
                                self.domain_participant
                                    .user_defined_subscriber_list
                                    .iter()
                                    .flat_map(|s| s.data_reader_list.iter())
                                    .all(|dr| {
                                        dr.topic_name != topic.topic_name
                                            || dr.qos.type_consistency.ignore_sequence_bounds
                                    })
                                    && self.domain_participant.discovered_reader_list.iter().all(
                                        |dr| {
                                            dr.dds_subscription_data.topic_name()
                                                != topic.topic_name.as_ref()
                                                || dr
                                                    .dds_subscription_data
                                                    .type_consistency
                                                    .ignore_sequence_bounds
                                        },
                                    )
                            };
                        let ignore_string_bounds =
                            if !local_has_readers && !discovered_has_readers {
                                true
                            } else {
                                self.domain_participant
                                    .user_defined_subscriber_list
                                    .iter()
                                    .flat_map(|s| s.data_reader_list.iter())
                                    .all(|dr| {
                                        dr.topic_name != topic.topic_name
                                            || dr.qos.type_consistency.ignore_string_bounds
                                    })
                                    && self.domain_participant.discovered_reader_list.iter().all(
                                        |dr| {
                                            dr.dds_subscription_data.topic_name()
                                                != topic.topic_name.as_ref()
                                                || dr
                                                    .dds_subscription_data
                                                    .type_consistency
                                                    .ignore_string_bounds
                                        },
                                    )
                            };
                        let ignore_member_names =
                            if !local_has_readers && !discovered_has_readers {
                                true
                            } else {
                                self.domain_participant
                                    .user_defined_subscriber_list
                                    .iter()
                                    .flat_map(|s| s.data_reader_list.iter())
                                    .all(|dr| {
                                        dr.topic_name != topic.topic_name
                                            || dr.qos.type_consistency.ignore_member_names
                                    })
                                    && self.domain_participant.discovered_reader_list.iter().all(
                                        |dr| {
                                            dr.dds_subscription_data.topic_name()
                                                != topic.topic_name.as_ref()
                                                || dr
                                                    .dds_subscription_data
                                                    .type_consistency
                                                    .ignore_member_names
                                        },
                                    )
                            };
                        let prevent_type_widening =
                            if !local_has_readers && !discovered_has_readers {
                                false
                            } else {
                                self.domain_participant
                                    .user_defined_subscriber_list
                                    .iter()
                                    .flat_map(|s| s.data_reader_list.iter())
                                    .any(|dr| {
                                        dr.topic_name == topic.topic_name
                                            && dr.qos.type_consistency.prevent_type_widening
                                    })
                                    || self.domain_participant.discovered_reader_list.iter().any(
                                        |dr| {
                                            dr.dds_subscription_data.topic_name()
                                                == topic.topic_name.as_ref()
                                                && dr
                                                    .dds_subscription_data
                                                    .type_consistency
                                                    .prevent_type_widening
                                        },
                                    )
                            };
                        let topic_type_consistency = TypeConsistencyEnforcementQosPolicy {
                            ignore_member_names,
                            ignore_sequence_bounds,
                            ignore_string_bounds,
                            prevent_type_widening,
                            ..TypeConsistencyEnforcementQosPolicy::const_default()
                        };

                        let is_type_assignable = match &type_identifier_pair.type_object {
                            TypeObject::EkComplete { complete } => {
                                if let Some(TypeObject::EkComplete {
                                    complete: local_type,
                                }) = self.domain_participant.type_register.get_type_object(
                                    &topic.type_information.complete.typeid_with_size.type_id,
                                ) {
                                    let resolver = |id: &TypeIdentifier| {
                                        if let Some(TypeObject::EkComplete { complete }) = self
                                            .domain_participant
                                            .type_register
                                            .get_type_object(id)
                                        {
                                            Some(complete)
                                        } else {
                                            None
                                        }
                                    };
                                    local_type.is_assignable_from_w_type_consistency(
                                        complete,
                                        &topic_type_consistency,
                                        &resolver,
                                    ) || complete.is_assignable_from_w_type_consistency(
                                        &local_type,
                                        &topic_type_consistency,
                                        &resolver,
                                    )
                                } else {
                                    false
                                }
                            }
                            TypeObject::EkMinimal { minimal } => {
                                if let Some(TypeObject::EkMinimal {
                                    minimal: local_type,
                                }) = self.domain_participant.type_register.get_type_object(
                                    &topic.type_information.minimal.typeid_with_size.type_id,
                                ) {
                                    &local_type == minimal
                                } else {
                                    false
                                }
                            }
                        };

                        if !is_type_assignable {
                            topic.inconsistent_topic_status.total_count += 1;
                            topic.inconsistent_topic_status.total_count_change += 1;
                            let participant = DomainParticipantAsync::new(
                                self.dcps_sender.clone(),
                                self.domain_participant.domain_id,
                                self.domain_participant.instance_handle,
                            );
                            let the_topic = TopicAsync::new(
                                topic.instance_handle,
                                topic.type_name.clone(),
                                topic.topic_name.clone(),
                                participant,
                            );
                            if topic
                                .listener_mask
                                .is_enabled(&StatusKind::InconsistentTopic)
                            {
                                let status = topic
                                    .inconsistent_topic_status
                                    .get_inconsistent_topic_status();
                                if let Some(l) = &topic.listener_sender {
                                    l.send(ListenerMail::InconsistentTopic { the_topic, status })
                                        .ok();
                                }
                            } else if self
                                .domain_participant
                                .listener_mask
                                .is_enabled(&StatusKind::InconsistentTopic)
                            {
                                let status = topic
                                    .inconsistent_topic_status
                                    .get_inconsistent_topic_status();
                                if let Some(l) = &self.domain_participant.listener_sender {
                                    l.send(ListenerMail::InconsistentTopic { the_topic, status })
                                        .ok();
                                }
                            }
                            topic
                                .status_condition
                                .add_communication_state(StatusKind::InconsistentTopic);
                        }
                    }
                }
                self.domain_participant
                    .type_register
                    .remove_pending_types_lookup(&received_ids);
            }
        }
        type_lookup_reply_received
    }

    pub fn request_topic_type_representation(
        &mut self,
        now: Time,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
    ) {
        if self.domain_participant.discovered_topic_list.is_empty()
            || self
                .domain_participant
                .locally_created_topic_list
                .is_empty()
        {
            return;
        }
        for topic in &self.domain_participant.locally_created_topic_list {
            if self
                .domain_participant
                .is_topic_ignored(topic.topic_name.as_ref())
            {
                continue;
            }
            for discovered_topic in self
                .domain_participant
                .discovered_topic_list
                .iter()
                .filter(|t| t.name.value.as_str() == topic.topic_name.as_ref())
            {
                if let Some(discovered_type_information) = &discovered_topic.type_information {
                    let Some(target_participant) = self
                        .domain_participant
                        .discovered_writer_list
                        .iter()
                        .find(|w| {
                            w.dds_publication_data.topic_name()
                                == discovered_topic.name.value.as_str()
                                && w.dds_publication_data.type_information.as_ref()
                                    == Some(discovered_type_information)
                        })
                        .map(|w| {
                            InstanceHandle::new(w.dds_publication_data.participant_key().value)
                        })
                        .or_else(|| {
                            self.domain_participant
                                .discovered_reader_list
                                .iter()
                                .find(|r| {
                                    r.dds_subscription_data.topic_name()
                                        == discovered_topic.name.value.as_str()
                                        && r.dds_subscription_data.type_information.as_ref()
                                            == Some(discovered_type_information)
                                })
                                .map(|r| {
                                    InstanceHandle::new(
                                        r.dds_subscription_data.participant_key().value,
                                    )
                                })
                        })
                        .or_else(|| {
                            self.domain_participant
                                .discovered_participant_list
                                .iter()
                                .find(|p| p.guid_prefix == discovered_topic.key.value[0..12])
                                .map(|p| InstanceHandle::new(p.dds_participant_data.key().value))
                        })
                    else {
                        continue;
                    };
                    let discovered_type_id = &discovered_type_information
                        .complete
                        .typeid_with_size
                        .type_id;
                    if discovered_type_information.minimal != topic.type_information.minimal
                        && !self
                            .domain_participant
                            .type_register
                            .is_type_resolved(discovered_type_id)
                    {
                        if discovered_type_information.complete.dependent_typeid_count < 0 {
                            if !self
                                .domain_participant
                                .type_register
                                .is_dependencies_lookup_pending(discovered_type_id)
                            {
                                let type_request_writer = &mut self
                                    .domain_participant
                                    .builtin_publisher
                                    .type_lookup_request_writer;

                                let type_lookup_request = TypeLookupRequest {
                                    header: RequestHeader {
                                        request_id: SampleIdentity {
                                            writer_guid: type_request_writer
                                                .transport_writer
                                                .guid(),
                                            sequence_number: (type_request_writer
                                                .last_change_sequence_number
                                                + 1)
                                            .into(),
                                        },
                                        instance_name: format!(
                                            "dds.builtin.TOS.{:x}",
                                            target_participant,
                                        ),
                                    },
                                    call: TypeLookupCall::TypeLookupGetDependenciesHash {
                                        get_type_dependencies: TypeLookupGetTypeDependenciesIn {
                                            type_ids: vec![discovered_type_id.clone()],
                                            continuation_point: Vec::new(),
                                        },
                                    },
                                };
                                let sample_instance_handle = InstanceHandle::default();
                                let serialized_data =
                                    serialize_cdr2_le(&type_lookup_request.create_dynamic_sample())
                                        .unwrap();
                                type_request_writer
                                    .write_w_timestamp(
                                        sample_instance_handle,
                                        serialized_data,
                                        now,
                                        now,
                                        None,
                                        None,
                                    )
                                    .ok();
                                super::communication_methods::write_stateful_writer_messages(
                                    type_request_writer,
                                    now,
                                    transport_participant,
                                );
                                self.domain_participant
                                    .type_register
                                    .add_pending_dependencies_lookup(
                                        discovered_type_id.clone(),
                                        target_participant,
                                    );
                            }
                        } else {
                            self.domain_participant
                                .type_register
                                .register_type_dependencies(
                                    discovered_type_id,
                                    discovered_type_information
                                        .complete
                                        .dependent_typeids
                                        .clone(),
                                );
                            let unresolved = self
                                .domain_participant
                                .type_register
                                .get_unresolved_type_ids(discovered_type_id);
                            if !unresolved.is_empty()
                                && !self
                                    .domain_participant
                                    .type_register
                                    .is_types_lookup_pending(&unresolved)
                            {
                                let type_request_writer = &mut self
                                    .domain_participant
                                    .builtin_publisher
                                    .type_lookup_request_writer;

                                let type_lookup_request = TypeLookupRequest {
                                    header: RequestHeader {
                                        request_id: SampleIdentity {
                                            writer_guid: type_request_writer
                                                .transport_writer
                                                .guid(),
                                            sequence_number: (type_request_writer
                                                .last_change_sequence_number
                                                + 1)
                                            .into(),
                                        },
                                        instance_name: format!(
                                            "dds.builtin.TOS.{:x}",
                                            target_participant,
                                        ),
                                    },
                                    call: TypeLookupCall::TypeLookupGetTypesHashId {
                                        get_types: TypeLookupGetTypesIn {
                                            type_ids: unresolved.clone(),
                                        },
                                    },
                                };
                                let sample_instance_handle = InstanceHandle::default();
                                let serialized_data =
                                    serialize_cdr2_le(&type_lookup_request.create_dynamic_sample())
                                        .unwrap();
                                type_request_writer
                                    .write_w_timestamp(
                                        sample_instance_handle,
                                        serialized_data,
                                        now,
                                        now,
                                        None,
                                        None,
                                    )
                                    .ok();
                                super::communication_methods::write_stateful_writer_messages(
                                    type_request_writer,
                                    now,
                                    transport_participant,
                                );
                                self.domain_participant
                                    .type_register
                                    .add_pending_types_lookup(unresolved);
                            }
                        }
                    }
                }
            }
        }
    }

    fn is_security_plugin_compatible(
        local_security: &DcpsParticipantSecurityInfo,
        remote: &ParticipantBuiltinTopicData,
    ) -> bool {
        let (Some(remote_identity_token), Some(remote_permissions_token)) =
            (&remote.identity_token, &remote.permissions_token)
        else {
            return false;
        };

        if !local_security
            .identity_token
            .is_compatible_with(remote_identity_token)
        {
            return false;
        }

        if !local_security
            .permissions_token
            .is_compatible_with(remote_permissions_token)
        {
            return false;
        }

        let local_protection_info =
            ParticipantSecurityProtectionInfo::from(&local_security.participant_security_config);
        let remote_protection_info = remote
            .protection_info
            .unwrap_or(PARTICIPANT_SECURITY_ATTRIBUTES_INFO_DEFAULT);
        if !local_protection_info.is_compatible_with(&remote_protection_info) {
            return false;
        }

        let remote_digital_signature = remote.digital_signature.unwrap_or_default();
        if !local_security
            .algorithm_info
            .digital_signature
            .is_compatible_with(&remote_digital_signature)
        {
            return false;
        }

        let remote_key_establishment = remote.key_establishment.unwrap_or_default();
        if !local_security
            .algorithm_info
            .key_establishment
            .is_compatible_with(&remote_key_establishment)
        {
            return false;
        }

        let remote_symmetric_cipher = remote.symmetric_cipher.unwrap_or_default();
        local_security
            .algorithm_info
            .symmetric_cipher
            .is_compatible_with(&remote_symmetric_cipher)
    }

    #[expect(clippy::too_many_arguments)]
    #[tracing::instrument(skip(
        self,
        transport_participant,
        auth_plugin,
        local_identity_handle,
        access_control_plugin,
        remote_handles,
        crypto_plugin,
        crypto_handles
    ))]
    pub(crate) fn add_discovered_participant<
        Auth: Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
        Crypto: crate::security::plugins::cryptographic::Cryptographic,
    >(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
        now: Time,
        domain_tag: String,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        auth_plugin: Option<&mut Auth>,
        local_identity_handle: Option<&Auth::IdentityHandle>,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut crate::dcps::dcps_domain_participant::crypto_methods::CryptoHandles<
            Crypto,
        >,
    ) -> bool {
        // Check that the domainId of the discovered participant equals the local one.
        // If it is not equal then there the local endpoints are not configured to
        // communicate with the discovered participant.
        // AND
        // Check that the domainTag of the discovered participant equals the local one.
        // If it is not equal then there the local endpoints are not configured to
        // communicate with the discovered participant.
        // IN CASE no domain id was transmitted the a local domain id is assumed
        // (as specified in Table 9.19 - ParameterId mapping and default values)
        let is_domain_id_matching = match discovered_participant_data.participant_proxy.domain_id {
            Some(id) => id == self.domain_participant.domain_id,
            None => true,
        };
        let is_domain_tag_matching =
            discovered_participant_data.participant_proxy.domain_tag == domain_tag;
        let is_participant_discovered = self
            .domain_participant
            .discovered_participant_list
            .iter()
            .any(|p| {
                p.dds_participant_data.key().value
                    == discovered_participant_data.dds_participant_data.key.value
            });
        let is_participant_ignored = self
            .domain_participant
            .ignored_participants
            .iter()
            .any(|handle| handle == &discovered_participant_data.dds_participant_data.key.value);

        if is_domain_id_matching && is_domain_tag_matching && !is_participant_ignored {
            let is_local_participant = discovered_participant_data.participant_proxy.guid_prefix
                == Guid::from(<[u8; 16]>::from(self.domain_participant.instance_handle)).prefix();
            let (should_start_auth, allow_unauth) = if is_local_participant {
                (false, false)
            } else if let Some(local_security) = &self.security_info {
                let is_compatible = Self::is_security_plugin_compatible(
                    local_security,
                    &discovered_participant_data.dds_participant_data,
                );
                let allow_unauth = local_security
                    .participant_security_config
                    .allow_unauthenticated_participants;
                if !is_compatible {
                    if !allow_unauth {
                        // Discovered DomainParticipant entities that do not implement the DDS Security specification
                        // or do not contain compatible Security Plugins shall be rejected without attempting to authenticate them.
                        return false;
                    }
                    // allow_unauthenticated_participants is TRUE:
                    // allow matching other DomainParticipants—even if the remote DomainParticipant cannot authenticate—
                    // as long as there is not already a valid authentication with the same DomainParticipant's GUID.
                    let already_authenticated = self
                        .domain_participant
                        .discovered_participant_list
                        .iter()
                        .any(|p| {
                            p.dds_participant_data.key().value
                                == discovered_participant_data.dds_participant_data.key.value
                                && p.is_authenticated
                        });
                    if already_authenticated {
                        return false;
                    }
                    (false, true)
                } else {
                    (true, allow_unauth)
                }
            } else {
                (false, false)
            };

            if !is_participant_discovered {
                let mut auth = RemoteAuthState::default();
                if should_start_auth {
                    let prefix = discovered_participant_data.participant_proxy.guid_prefix;
                    if let Some(sec) = &mut self.security_info {
                        if let Some(pos) = sec
                            .pending_auth_requests
                            .iter()
                            .position(|(p, _)| *p == prefix)
                        {
                            let (_, tok) = sec.pending_auth_requests.swap_remove(pos);
                            auth.remote_auth_request_token = Some(tok);
                        }
                    }
                }
                let discovered_participant_info = DiscoveredParticipantInfo {
                    dds_participant_data: discovered_participant_data.dds_participant_data.clone(),
                    spdp_data: discovered_participant_data.clone(),
                    guid_prefix: discovered_participant_data.participant_proxy.guid_prefix,
                    default_unicast_locator_list: discovered_participant_data
                        .participant_proxy
                        .default_unicast_locator_list
                        .clone(),
                    default_multicast_locator_list: discovered_participant_data
                        .participant_proxy
                        .default_multicast_locator_list
                        .clone(),
                    lease_duration: discovered_participant_data.lease_duration,
                    last_communication_timestamp: now,
                    is_authenticated: is_local_participant && self.security_info.is_some(),
                    auth,
                };
                self.domain_participant
                    .discovered_participant_list
                    .push(discovered_participant_info);

                self.announce_participant(
                    now,
                    domain_tag,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                );

                if should_start_auth {
                    self.add_matched_stateless_builtin_endpoints(discovered_participant_data);
                    if let (Some(auth_plugin), Some(local_identity_handle)) =
                        (auth_plugin, local_identity_handle)
                    {
                        let remote_guid =
                            Guid::from(discovered_participant_data.dds_participant_data.key.value);
                        self.run_validate_remote_identity(
                            remote_guid,
                            now,
                            transport_participant,
                            auth_plugin,
                            local_identity_handle,
                            access_control_plugin,
                            remote_handles,
                            crypto_plugin,
                            crypto_handles,
                        );
                    }
                } else {
                    self.match_regular_builtin_endpoints(discovered_participant_data);
                }
            } else if let Some((was_authenticated, phase, qos_changed)) = self
                .domain_participant
                .discovered_participant_list
                .iter()
                .find(|p| {
                    p.dds_participant_data.key().value
                        == discovered_participant_data.dds_participant_data.key.value
                })
                .map(|p| {
                    let qos_changed = p.dds_participant_data.user_data
                        != discovered_participant_data.dds_participant_data.user_data
                        || p.dds_participant_data.property
                            != discovered_participant_data.dds_participant_data.property;
                    (p.is_authenticated, p.auth.phase.clone(), qos_changed)
                })
            {
                if was_authenticated && !is_local_participant && qos_changed {
                    let remote_guid =
                        Guid::from(discovered_participant_data.dds_participant_data.key.value);
                    if !self.check_remote_participant_qos_update(
                        remote_guid,
                        &discovered_participant_data.dds_participant_data,
                        now,
                        access_control_plugin,
                        remote_handles,
                        crypto_plugin,
                        crypto_handles,
                    ) {
                        return false;
                    }
                } else if should_start_auth
                    && !was_authenticated
                    && phase == RemoteAuthPhase::Unvalidated
                {
                    if let Some(p) = self
                        .domain_participant
                        .discovered_participant_list
                        .iter_mut()
                        .find(|p| {
                            p.dds_participant_data.key().value
                                == discovered_participant_data.dds_participant_data.key.value
                        })
                    {
                        p.dds_participant_data =
                            discovered_participant_data.dds_participant_data.clone();
                        p.spdp_data = discovered_participant_data.clone();
                        p.default_unicast_locator_list = discovered_participant_data
                            .participant_proxy
                            .default_unicast_locator_list
                            .clone();
                        p.default_multicast_locator_list = discovered_participant_data
                            .participant_proxy
                            .default_multicast_locator_list
                            .clone();
                        p.lease_duration = discovered_participant_data.lease_duration;
                        p.last_communication_timestamp = now;
                    }
                    self.add_matched_stateless_builtin_endpoints(discovered_participant_data);
                    if let (Some(auth_plugin), Some(local_identity_handle)) =
                        (auth_plugin, local_identity_handle)
                    {
                        let remote_guid =
                            Guid::from(discovered_participant_data.dds_participant_data.key.value);
                        self.run_validate_remote_identity(
                            remote_guid,
                            now,
                            transport_participant,
                            auth_plugin,
                            local_identity_handle,
                            access_control_plugin,
                            remote_handles,
                            crypto_plugin,
                            crypto_handles,
                        );
                    }
                    let handle = InstanceHandle::new(
                        discovered_participant_data.dds_participant_data.key.value,
                    );
                    return !self
                        .domain_participant
                        .ignored_participants
                        .contains(&handle);
                }

                if let Some(p) = self
                    .domain_participant
                    .discovered_participant_list
                    .iter_mut()
                    .find(|p| {
                        p.dds_participant_data.key().value
                            == discovered_participant_data.dds_participant_data.key.value
                    })
                {
                    p.dds_participant_data =
                        discovered_participant_data.dds_participant_data.clone();
                    p.spdp_data = discovered_participant_data.clone();
                    p.default_unicast_locator_list = discovered_participant_data
                        .participant_proxy
                        .default_unicast_locator_list
                        .clone();
                    p.default_multicast_locator_list = discovered_participant_data
                        .participant_proxy
                        .default_multicast_locator_list
                        .clone();
                    p.lease_duration = discovered_participant_data.lease_duration;
                    p.last_communication_timestamp = now;
                }

                if !should_start_auth && !was_authenticated && allow_unauth {
                    self.match_regular_builtin_endpoints(discovered_participant_data);
                }
            }
            let handle =
                InstanceHandle::new(discovered_participant_data.dds_participant_data.key.value);
            !self
                .domain_participant
                .ignored_participants
                .contains(&handle)
        } else {
            false
        }
    }

    /// Remove discovered [domain participant](SpdpDiscoveredParticipantData) with the speficied [handle](InstanceHandle).
    pub fn remove_discovered_participant(&mut self, handle: &InstanceHandle, now: Time) -> bool {
        let is_participant_discovered = self
            .domain_participant
            .discovered_participant_list
            .iter()
            .any(|domain_participant| &domain_participant.dds_participant_data.key.value == handle);
        if !is_participant_discovered {
            return false;
        }

        self.domain_participant
            .discovered_participant_list
            .retain(|domain_participant| {
                &domain_participant.dds_participant_data.key.value != handle
            });

        let prefix = Guid::from(<[u8; 16]>::from(*handle)).prefix();

        self.domain_participant
            .discovered_writer_list
            .retain(|w| w.dds_publication_data.key().value[..12] != prefix);
        self.domain_participant
            .discovered_reader_list
            .retain(|r| r.dds_subscription_data.key().value[..12] != prefix);

        for subscriber in &mut self.domain_participant.user_defined_subscriber_list {
            let (subscriber_status_condition, data_reader_list) = (
                &mut subscriber.status_condition,
                &mut subscriber.data_reader_list,
            );
            for data_reader in data_reader_list {
                let removed_writer_guids: Vec<_> = data_reader
                    .matched_publication_list
                    .iter()
                    .filter(|m| m.key.value[0..12] == prefix)
                    .map(|m| m.key.value)
                    .collect();
                for key in removed_writer_guids {
                    data_reader.delete_matched_writer(key.into());
                    data_reader.remove_matched_publication(&InstanceHandle::new(key), now);
                    subscriber_status_condition.add_communication_state(StatusKind::DataOnReaders);
                }
            }
        }

        for publisher in &mut self.domain_participant.user_defined_publisher_list {
            for data_writer in &mut publisher.data_writer_list {
                data_writer.remove_matched_subscriptions_by_prefix(prefix);
            }
        }

        self.remove_matched_participant_message_reader(prefix);
        self.remove_matched_participant_message_writer(prefix);

        self.remove_matched_publications_detector(prefix);
        self.remove_matched_publications_announcer(prefix);

        self.remove_matched_subscriptions_detector(prefix);
        self.remove_matched_subscriptions_announcer(prefix);

        self.remove_matched_topics_detector(prefix);
        self.remove_matched_topics_announcer(prefix);

        self.remove_matched_service_request_data_reader(prefix);
        self.remove_matched_service_request_data_writer(prefix);
        self.remove_matched_service_reply_data_reader(prefix);
        self.remove_matched_service_reply_data_writer(prefix);
        self.remove_matched_security_builtin_endpoints(prefix);
        true
    }

    pub fn remove_discovered_publication(&mut self, handle: &InstanceHandle, now: Time) {
        self.domain_participant.remove_discovered_writer(handle);

        for subscriber in &mut self.domain_participant.user_defined_subscriber_list {
            let (subscriber_status_condition, data_reader_list) = (
                &mut subscriber.status_condition,
                &mut subscriber.data_reader_list,
            );
            for data_reader in data_reader_list {
                if data_reader
                    .matched_publication_list
                    .iter()
                    .any(|x| &x.key().value == handle.as_ref())
                {
                    data_reader.remove_matched_publication(handle, now);
                    subscriber_status_condition.add_communication_state(StatusKind::DataOnReaders);
                }
            }
        }
    }

    pub fn remove_discovered_subscription(&mut self, handle: &InstanceHandle) {
        self.domain_participant.remove_discovered_reader(handle);

        for publisher in &mut self.domain_participant.user_defined_publisher_list {
            for data_writer in &mut publisher.data_writer_list {
                data_writer.remove_matched_subscription(handle);
            }
        }
    }

    pub fn remove_discovered_topic_endpoints(&mut self, topic_name: &str, now: Time) {
        let writer_handles: Vec<InstanceHandle> = self
            .domain_participant
            .discovered_writer_list
            .iter()
            .filter(|w| w.dds_publication_data.topic_name() == topic_name)
            .map(|w| InstanceHandle::new(w.dds_publication_data.key().value))
            .collect();
        for handle in writer_handles {
            self.remove_discovered_publication(&handle, now);
        }

        let reader_handles: Vec<InstanceHandle> = self
            .domain_participant
            .discovered_reader_list
            .iter()
            .filter(|r| r.dds_subscription_data.topic_name() == topic_name)
            .map(|r| InstanceHandle::new(r.dds_subscription_data.key().value))
            .collect();
        for handle in reader_handles {
            self.remove_discovered_subscription(&handle);
        }

        let DomainParticipantEntity {
            user_defined_subscriber_list,
            user_defined_publisher_list,
            content_filtered_topic_list,
            ..
        } = &mut self.domain_participant;

        for subscriber in user_defined_subscriber_list.iter_mut() {
            let (subscriber_status_condition, data_reader_list) = (
                &mut subscriber.status_condition,
                &mut subscriber.data_reader_list,
            );
            for data_reader in data_reader_list {
                let reader_topic_name = content_filtered_topic_list
                    .iter()
                    .find(|t| t.topic_name == data_reader.topic_name)
                    .map(|t| t.related_topic_name.as_ref())
                    .unwrap_or(data_reader.topic_name.as_ref());
                if reader_topic_name == topic_name {
                    let matched_handles: Vec<InstanceHandle> = data_reader
                        .matched_publication_list
                        .iter()
                        .map(|m| InstanceHandle::new(m.key().value))
                        .collect();
                    for handle in matched_handles {
                        data_reader.remove_matched_publication(&handle, now);
                        subscriber_status_condition
                            .add_communication_state(StatusKind::DataOnReaders);
                    }
                }
            }
        }

        for publisher in user_defined_publisher_list.iter_mut() {
            for data_writer in &mut publisher.data_writer_list {
                if data_writer.topic_name.as_ref() == topic_name {
                    let matched_handles: Vec<InstanceHandle> = data_writer
                        .matched_subscription_list
                        .iter()
                        .map(|m| InstanceHandle::new(m.key().value))
                        .collect();
                    for handle in matched_handles {
                        data_writer.remove_matched_subscription(&handle);
                    }
                }
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_participant_message_reader(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_DATA_READER)
        {
            let remote_reader_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_READER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;
            let expects_inline_qos = false;
            let reader_proxy = rtps::types::ReaderProxy {
                remote_reader_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                expects_inline_qos,
            };
            {
                let dw = &mut self
                    .domain_participant
                    .builtin_publisher
                    .participant_message_writer;
                dw.add_matched_reader(reader_proxy);
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_participant_message_reader(&mut self, prefix: GuidPrefix) {
        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .participant_message_writer;
            let guid = Guid::new(prefix, ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_READER);
            dw.transport_writer.delete_matched_reader(guid);
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_participant_message_writer(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_PARTICIPANT_MESSAGE_DATA_WRITER)
        {
            let remote_writer_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_WRITER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;

            let writer_proxy = rtps::types::WriterProxy {
                remote_writer_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
            };
            let dr = &mut self
                .domain_participant
                .builtin_subscriber
                .participant_message_reader;
            dr.add_matched_writer(&writer_proxy);
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_participant_message_writer(&mut self, prefix: GuidPrefix) {
        let dr = &mut self
            .domain_participant
            .builtin_subscriber
            .participant_message_reader;
        let guid = Guid::new(prefix, ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_WRITER);
        dr.delete_matched_writer(guid);
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_publications_detector(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_PUBLICATIONS_DETECTOR)
        {
            let remote_reader_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_DETECTOR,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;
            let expects_inline_qos = false;
            let reader_proxy = rtps::types::ReaderProxy {
                remote_reader_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                expects_inline_qos,
            };
            {
                let dw = &mut self
                    .domain_participant
                    .builtin_publisher
                    .dcps_publications_writer;
                dw.add_matched_reader(reader_proxy);
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_publications_detector(&mut self, prefix: GuidPrefix) {
        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_publications_writer;
            let guid = Guid::new(prefix, ENTITYID_SEDP_BUILTIN_PUBLICATIONS_DETECTOR);
            dw.transport_writer.delete_matched_reader(guid);
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_publications_announcer(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_PUBLICATIONS_ANNOUNCER)
        {
            let remote_writer_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_ANNOUNCER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;

            let writer_proxy = rtps::types::WriterProxy {
                remote_writer_guid,
                remote_group_entity_id,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
            };
            let dr = &mut self
                .domain_participant
                .builtin_subscriber
                .dcps_publication_reader;
            dr.add_matched_writer(&writer_proxy);
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_publications_announcer(&mut self, prefix: GuidPrefix) {
        let dr = &mut self
            .domain_participant
            .builtin_subscriber
            .dcps_publication_reader;
        let guid = Guid::new(prefix, ENTITYID_SEDP_BUILTIN_PUBLICATIONS_ANNOUNCER);
        dr.delete_matched_writer(guid);
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_subscriptions_detector(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_SUBSCRIPTIONS_DETECTOR)
        {
            let remote_reader_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_DETECTOR,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;
            let expects_inline_qos = false;
            let reader_proxy = rtps::types::ReaderProxy {
                remote_reader_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                expects_inline_qos,
            };
            {
                let dw = &mut self
                    .domain_participant
                    .builtin_publisher
                    .dcps_subscriptions_writer;
                dw.add_matched_reader(reader_proxy);
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_subscriptions_detector(&mut self, prefix: GuidPrefix) {
        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .dcps_subscriptions_writer;
            let guid = Guid::new(prefix, ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_DETECTOR);
            dw.transport_writer.delete_matched_reader(guid);
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_subscriptions_announcer(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_SUBSCRIPTIONS_ANNOUNCER)
        {
            let remote_writer_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_ANNOUNCER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;

            let writer_proxy = rtps::types::WriterProxy {
                remote_writer_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
            };
            let dr = &mut self
                .domain_participant
                .builtin_subscriber
                .dcps_subscription_reader;
            dr.add_matched_writer(&writer_proxy);
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_subscriptions_announcer(&mut self, prefix: GuidPrefix) {
        let dr = &mut self
            .domain_participant
            .builtin_subscriber
            .dcps_subscription_reader;
        let guid = Guid::new(prefix, ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_ANNOUNCER);
        dr.delete_matched_writer(guid);
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_topics_detector(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_TOPICS_DETECTOR)
        {
            let remote_reader_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_SEDP_BUILTIN_TOPICS_DETECTOR,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;
            let expects_inline_qos = false;
            let reader_proxy = rtps::types::ReaderProxy {
                remote_reader_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                expects_inline_qos,
            };
            {
                let dw = &mut self.domain_participant.builtin_publisher.dcps_topics_writer;
                dw.add_matched_reader(reader_proxy);
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_topics_detector(&mut self, prefix: GuidPrefix) {
        {
            let dw = &mut self.domain_participant.builtin_publisher.dcps_topics_writer;
            let guid = Guid::new(prefix, ENTITYID_SEDP_BUILTIN_TOPICS_DETECTOR);
            dw.transport_writer.delete_matched_reader(guid);
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_topics_announcer(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_TOPICS_ANNOUNCER)
        {
            let remote_writer_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_SEDP_BUILTIN_TOPICS_ANNOUNCER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;

            let writer_proxy = rtps::types::WriterProxy {
                remote_writer_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::TransientLocal,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
            };
            let dr = &mut self.domain_participant.builtin_subscriber.dcps_topic_reader;
            dr.add_matched_writer(&writer_proxy);
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_topics_announcer(&mut self, prefix: GuidPrefix) {
        let dr = &mut self.domain_participant.builtin_subscriber.dcps_topic_reader;
        let guid = Guid::new(prefix, ENTITYID_SEDP_BUILTIN_TOPICS_ANNOUNCER);
        dr.delete_matched_writer(guid);
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_service_request_data_reader(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REQUEST_DATA_READER)
        {
            let remote_reader_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_TL_SVC_REQ_READER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;
            let expects_inline_qos = false;
            let reader_proxy = rtps::types::ReaderProxy {
                remote_reader_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::Volatile,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                expects_inline_qos,
            };
            {
                let dw = &mut self
                    .domain_participant
                    .builtin_publisher
                    .type_lookup_request_writer;
                dw.add_matched_reader(reader_proxy);
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_service_request_data_reader(&mut self, prefix: GuidPrefix) {
        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .type_lookup_request_writer;
            let guid = Guid::new(prefix, ENTITYID_TL_SVC_REQ_READER);
            dw.transport_writer.delete_matched_reader(guid);
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_service_request_data_writer(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REQUEST_DATA_WRITER)
        {
            let remote_writer_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_TL_SVC_REQ_WRITER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;

            let writer_proxy = rtps::types::WriterProxy {
                remote_writer_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::Volatile,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
            };
            let dr = &mut self
                .domain_participant
                .builtin_subscriber
                .type_lookup_request_reader;
            dr.add_matched_writer(&writer_proxy);
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_service_request_data_writer(&mut self, prefix: GuidPrefix) {
        let dr = &mut self
            .domain_participant
            .builtin_subscriber
            .type_lookup_request_reader;
        let guid = Guid::new(prefix, ENTITYID_TL_SVC_REQ_WRITER);
        dr.delete_matched_writer(guid);
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_service_reply_data_reader(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REPLY_DATA_READER)
        {
            let remote_reader_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_TL_SVC_REPLY_READER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;
            let expects_inline_qos = false;
            let reader_proxy = rtps::types::ReaderProxy {
                remote_reader_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::Volatile,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
                expects_inline_qos,
            };
            {
                let dw = &mut self
                    .domain_participant
                    .builtin_publisher
                    .type_lookup_reply_writer;
                dw.add_matched_reader(reader_proxy);
            }
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_service_reply_data_reader(&mut self, prefix: GuidPrefix) {
        {
            let dw = &mut self
                .domain_participant
                .builtin_publisher
                .type_lookup_reply_writer;
            let guid = Guid::new(prefix, ENTITYID_TL_SVC_REPLY_READER);
            dw.transport_writer.delete_matched_reader(guid);
        }
    }

    #[tracing::instrument(skip(self))]
    fn add_matched_service_reply_data_writer(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        if discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints
            .has(BuiltinEndpointSet::BUILTIN_ENDPOINT_TYPE_LOOKUP_SERVICE_REPLY_DATA_WRITER)
        {
            let remote_writer_guid = Guid::new(
                discovered_participant_data.participant_proxy.guid_prefix,
                ENTITYID_TL_SVC_REPLY_WRITER,
            );
            let remote_group_entity_id = ENTITYID_UNKNOWN;

            let writer_proxy = rtps::types::WriterProxy {
                remote_writer_guid,
                remote_group_entity_id,
                reliability_kind: ReliabilityKind::Reliable,
                durability_kind: DurabilityKind::Volatile,
                unicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_unicast_locator_list
                    .to_vec(),
                multicast_locator_list: discovered_participant_data
                    .participant_proxy
                    .metatraffic_multicast_locator_list
                    .to_vec(),
            };
            let dr = &mut self
                .domain_participant
                .builtin_subscriber
                .type_lookup_reply_reader;
            dr.add_matched_writer(&writer_proxy);
        }
    }

    #[tracing::instrument(skip(self))]
    fn remove_matched_service_reply_data_writer(&mut self, prefix: GuidPrefix) {
        let dr = &mut self
            .domain_participant
            .builtin_subscriber
            .type_lookup_reply_reader;
        let guid = Guid::new(prefix, ENTITYID_TL_SVC_REPLY_WRITER);
        dr.delete_matched_writer(guid);
    }

    pub(crate) fn match_regular_builtin_endpoints(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        self.add_matched_participant_message_reader(discovered_participant_data);
        self.add_matched_participant_message_writer(discovered_participant_data);
        self.add_matched_publications_detector(discovered_participant_data);
        self.add_matched_publications_announcer(discovered_participant_data);
        self.add_matched_subscriptions_detector(discovered_participant_data);
        self.add_matched_subscriptions_announcer(discovered_participant_data);
        self.add_matched_topics_detector(discovered_participant_data);
        self.add_matched_topics_announcer(discovered_participant_data);
        self.add_matched_service_request_data_reader(discovered_participant_data);
        self.add_matched_service_request_data_writer(discovered_participant_data);
        self.add_matched_service_reply_data_reader(discovered_participant_data);
        self.add_matched_service_reply_data_writer(discovered_participant_data);
    }

    pub(crate) fn add_matched_stateless_builtin_endpoints(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
    ) {
        let endpoints = &discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints;
        let unicast_locators = &discovered_participant_data
            .participant_proxy
            .metatraffic_unicast_locator_list;
        let multicast_locators = &discovered_participant_data
            .participant_proxy
            .metatraffic_multicast_locator_list;

        if endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_STATELESS_MESSAGE_READER) {
            if let Some(stateless_writer) = &mut self
                .domain_participant
                .builtin_publisher
                .participant_stateless_message_writer
            {
                for &locator in unicast_locators.iter().chain(multicast_locators.iter()) {
                    stateless_writer
                        .transport_writer
                        .reader_locator_add(locator);
                }
            }
        }
    }

    pub(crate) fn is_remote_participant_authenticated_by_handle(
        &self,
        handle: &InstanceHandle,
    ) -> bool {
        self.domain_participant
            .discovered_participant_list
            .iter()
            .any(|p| &p.dds_participant_data.key.value == handle && p.is_authenticated)
    }

    pub(crate) fn add_matched_security_builtin_endpoints(
        &mut self,
        discovered_participant_data: &SpdpDiscoveredParticipantData,
        is_remote_authenticated: bool,
    ) {
        let endpoints = &discovered_participant_data
            .participant_proxy
            .available_builtin_endpoints;
        let guid_prefix = discovered_participant_data.participant_proxy.guid_prefix;
        let unicast_locators = &discovered_participant_data
            .participant_proxy
            .metatraffic_unicast_locator_list;
        let multicast_locators = &discovered_participant_data
            .participant_proxy
            .metatraffic_multicast_locator_list;

        self.add_matched_stateless_builtin_endpoints(discovered_participant_data);

        if !is_remote_authenticated {
            return;
        }

        let match_reader = |writer_opt: Option<&mut DataWriterEntity<RtpsStatefulWriter>>,
                            has_remote_reader: bool,
                            remote_reader_entity_id: EntityId,
                            durability_kind: DurabilityKind| {
            if let (Some(dw), true) = (writer_opt, has_remote_reader) {
                dw.add_matched_reader(rtps::types::ReaderProxy {
                    remote_reader_guid: Guid::new(guid_prefix, remote_reader_entity_id),
                    remote_group_entity_id: ENTITYID_UNKNOWN,
                    reliability_kind: ReliabilityKind::Reliable,
                    durability_kind,
                    unicast_locator_list: unicast_locators.clone(),
                    multicast_locator_list: multicast_locators.clone(),
                    expects_inline_qos: false,
                });
            }
        };

        let match_writer = |reader_opt: Option<&mut DataReaderEntity<RtpsStatefulReader>>,
                            has_remote_writer: bool,
                            remote_writer_entity_id: EntityId,
                            durability_kind: DurabilityKind| {
            if let (Some(dr), true) = (reader_opt, has_remote_writer) {
                dr.add_matched_writer(&rtps::types::WriterProxy {
                    remote_writer_guid: Guid::new(guid_prefix, remote_writer_entity_id),
                    remote_group_entity_id: ENTITYID_UNKNOWN,
                    reliability_kind: ReliabilityKind::Reliable,
                    durability_kind,
                    unicast_locator_list: unicast_locators.clone(),
                    multicast_locator_list: multicast_locators.clone(),
                });
            }
        };

        let pub_builtin = &mut self.domain_participant.builtin_publisher;
        let sub_builtin = &mut self.domain_participant.builtin_subscriber;

        match_reader(
            pub_builtin.dcps_participant_secure_writer.as_mut(),
            endpoints.has(BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_READER),
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
            DurabilityKind::TransientLocal,
        );
        match_writer(
            sub_builtin.dcps_participant_secure_reader.as_mut(),
            endpoints.has(BuiltinEndpointSet::SPDP_BUILTIN_PARTICIPANT_SECURE_WRITER),
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
            DurabilityKind::TransientLocal,
        );

        match_reader(
            pub_builtin.dcps_publications_secure_writer.as_mut(),
            endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_READER),
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
            DurabilityKind::TransientLocal,
        );
        match_writer(
            sub_builtin.dcps_publications_secure_reader.as_mut(),
            endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER),
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
            DurabilityKind::TransientLocal,
        );

        match_reader(
            pub_builtin.dcps_subscriptions_secure_writer.as_mut(),
            endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER),
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
            DurabilityKind::TransientLocal,
        );
        match_writer(
            sub_builtin.dcps_subscriptions_secure_reader.as_mut(),
            endpoints.has(BuiltinEndpointSet::SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER),
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
            DurabilityKind::TransientLocal,
        );

        match_reader(
            pub_builtin.participant_message_secure_writer.as_mut(),
            endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
            DurabilityKind::TransientLocal,
        );
        match_writer(
            sub_builtin.participant_message_secure_reader.as_mut(),
            endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            DurabilityKind::TransientLocal,
        );

        match_reader(
            pub_builtin
                .participant_volatile_message_secure_writer
                .as_mut(),
            endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_READER),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
            DurabilityKind::Volatile,
        );
        match_writer(
            sub_builtin
                .participant_volatile_message_secure_reader
                .as_mut(),
            endpoints.has(BuiltinEndpointSet::BUILTIN_PARTICIPANT_VOLATILE_MESSAGE_SECURE_WRITER),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
            DurabilityKind::Volatile,
        );

        if let Some(endpoints_ext) = &discovered_participant_data
            .dds_participant_data
            .available_builtin_endpoints_ext
        {
            match_reader(
                pub_builtin.type_lookup_request_secure_writer.as_mut(),
                endpoints_ext.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REQUEST_SECURE_READER),
                ENTITYID_TL_SVC_REQ_SECURE_READER,
                DurabilityKind::Volatile,
            );
            match_writer(
                sub_builtin.type_lookup_request_secure_reader.as_mut(),
                endpoints_ext.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REQUEST_SECURE_WRITER),
                ENTITYID_TL_SVC_REQ_SECURE_WRITER,
                DurabilityKind::Volatile,
            );
            match_reader(
                pub_builtin.type_lookup_reply_secure_writer.as_mut(),
                endpoints_ext.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REPLY_SECURE_READER),
                ENTITYID_TL_SVC_REPLY_SECURE_READER,
                DurabilityKind::Volatile,
            );
            match_writer(
                sub_builtin.type_lookup_reply_secure_reader.as_mut(),
                endpoints_ext.has(BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REPLY_SECURE_WRITER),
                ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
                DurabilityKind::Volatile,
            );
        }
    }

    fn remove_matched_security_builtin_endpoints(&mut self, prefix: GuidPrefix) {
        let pub_builtin = &mut self.domain_participant.builtin_publisher;
        let sub_builtin = &mut self.domain_participant.builtin_subscriber;

        let remove_reader = |writer_opt: Option<&mut DataWriterEntity<RtpsStatefulWriter>>,
                             entity_id: EntityId| {
            if let Some(dw) = writer_opt {
                dw.transport_writer
                    .delete_matched_reader(Guid::new(prefix, entity_id));
            }
        };
        let remove_writer = |reader_opt: Option<&mut DataReaderEntity<RtpsStatefulReader>>,
                             entity_id: EntityId| {
            if let Some(dr) = reader_opt {
                dr.delete_matched_writer(Guid::new(prefix, entity_id));
            }
        };

        remove_reader(
            pub_builtin.dcps_participant_secure_writer.as_mut(),
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_READER,
        );
        remove_writer(
            sub_builtin.dcps_participant_secure_reader.as_mut(),
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
        );

        remove_reader(
            pub_builtin.dcps_publications_secure_writer.as_mut(),
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_READER,
        );
        remove_writer(
            sub_builtin.dcps_publications_secure_reader.as_mut(),
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
        );

        remove_reader(
            pub_builtin.dcps_subscriptions_secure_writer.as_mut(),
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_READER,
        );
        remove_writer(
            sub_builtin.dcps_subscriptions_secure_reader.as_mut(),
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
        );

        remove_reader(
            pub_builtin.participant_message_secure_writer.as_mut(),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_READER,
        );
        remove_writer(
            sub_builtin.participant_message_secure_reader.as_mut(),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
        );

        remove_reader(
            pub_builtin
                .participant_volatile_message_secure_writer
                .as_mut(),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_READER,
        );
        remove_writer(
            sub_builtin
                .participant_volatile_message_secure_reader
                .as_mut(),
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
        );

        remove_reader(
            pub_builtin.type_lookup_request_secure_writer.as_mut(),
            ENTITYID_TL_SVC_REQ_SECURE_READER,
        );
        remove_writer(
            sub_builtin.type_lookup_request_secure_reader.as_mut(),
            ENTITYID_TL_SVC_REQ_SECURE_WRITER,
        );

        remove_reader(
            pub_builtin.type_lookup_reply_secure_writer.as_mut(),
            ENTITYID_TL_SVC_REPLY_SECURE_READER,
        );
        remove_writer(
            sub_builtin.type_lookup_reply_secure_reader.as_mut(),
            ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
        );
    }

    #[tracing::instrument(skip(self))]
    pub fn _request_type_lookup(&mut self, type_ids: Vec<TypeIdentifier>, now: Time) {
        {
            let w = &mut self
                .domain_participant
                .builtin_publisher
                .type_lookup_request_writer;
            let dynamic_data = TypeLookupRequest {
                header: RequestHeader {
                    request_id: SampleIdentity {
                        writer_guid: w.transport_writer.guid(),
                        sequence_number: (w.last_change_sequence_number + 1).into(),
                    },
                    instance_name: String::from(""),
                },
                call: TypeLookupCall::TypeLookupGetTypesHashId {
                    get_types: TypeLookupGetTypesIn { type_ids },
                },
            }
            .create_dynamic_sample();

            let timestamp = now;
            let sample_instance_handle = self.domain_participant.instance_handle;
            let serialized_data = serialize_cdr2_le(&dynamic_data).unwrap();
            let sample_timestamp = timestamp;
            let now = timestamp;
            w.write_w_timestamp(
                sample_instance_handle,
                serialized_data,
                sample_timestamp,
                now,
                None,
                None,
            )
            .ok();
        }
    }
}

#[tracing::instrument]
fn get_discovered_reader_incompatible_qos_policy_list(
    writer_qos: &DataWriterQos,
    discovered_reader_data: &SubscriptionBuiltinTopicData,
    publisher_qos: &PublisherQos,
) -> Vec<QosPolicyId> {
    let mut incompatible_qos_policy_list = Vec::new();
    if &writer_qos.durability < discovered_reader_data.durability() {
        incompatible_qos_policy_list.push(DURABILITY_QOS_POLICY_ID);
    }

    if !(publisher_qos.presentation.access_scope
        >= discovered_reader_data.presentation.access_scope
        && (!discovered_reader_data.presentation.coherent_access
            || publisher_qos.presentation.coherent_access)
        && (!discovered_reader_data.presentation.ordered_access
            || publisher_qos.presentation.ordered_access))
    {
        incompatible_qos_policy_list.push(PRESENTATION_QOS_POLICY_ID);
    }
    if &writer_qos.deadline > discovered_reader_data.deadline() {
        incompatible_qos_policy_list.push(DEADLINE_QOS_POLICY_ID);
    }
    if &writer_qos.latency_budget > discovered_reader_data.latency_budget() {
        incompatible_qos_policy_list.push(LATENCYBUDGET_QOS_POLICY_ID);
    }
    if &writer_qos.liveliness < discovered_reader_data.liveliness() {
        incompatible_qos_policy_list.push(LIVELINESS_QOS_POLICY_ID);
    }
    if writer_qos.reliability.kind < discovered_reader_data.reliability().kind {
        incompatible_qos_policy_list.push(RELIABILITY_QOS_POLICY_ID);
    }
    if &writer_qos.destination_order < discovered_reader_data.destination_order() {
        incompatible_qos_policy_list.push(DESTINATIONORDER_QOS_POLICY_ID);
    }
    if writer_qos.ownership.kind != discovered_reader_data.ownership().kind {
        incompatible_qos_policy_list.push(OWNERSHIP_QOS_POLICY_ID);
    }

    let writer_offered_representation = writer_qos
        .representation
        .value
        .first()
        .unwrap_or(&XCDR_DATA_REPRESENTATION);
    let reader_representation = if discovered_reader_data.representation().value.is_empty() {
        &[XCDR_DATA_REPRESENTATION, XCDR2_DATA_REPRESENTATION][..]
    } else {
        discovered_reader_data.representation().value.as_slice()
    };
    if !reader_representation.contains(writer_offered_representation) {
        incompatible_qos_policy_list.push(DATA_REPRESENTATION_QOS_POLICY_ID);
    }

    incompatible_qos_policy_list
}

#[tracing::instrument(skip(data_reader))]
fn get_discovered_writer_incompatible_qos_policy_list<R>(
    data_reader: &DataReaderEntity<R>,
    publication_builtin_topic_data: &PublicationBuiltinTopicData,
    subscriber_qos: &SubscriberQos,
) -> Vec<QosPolicyId> {
    let mut incompatible_qos_policy_list = Vec::new();

    if !publication_builtin_topic_data
        .presentation()
        .is_compatible_with_requested(&subscriber_qos.presentation)
    {
        incompatible_qos_policy_list.push(PRESENTATION_QOS_POLICY_ID);
    }
    if &data_reader.qos.durability > publication_builtin_topic_data.durability() {
        incompatible_qos_policy_list.push(DURABILITY_QOS_POLICY_ID);
    }
    if &data_reader.qos.deadline < publication_builtin_topic_data.deadline() {
        incompatible_qos_policy_list.push(DEADLINE_QOS_POLICY_ID);
    }
    if &data_reader.qos.latency_budget < publication_builtin_topic_data.latency_budget() {
        incompatible_qos_policy_list.push(LATENCYBUDGET_QOS_POLICY_ID);
    }
    if &data_reader.qos.liveliness > publication_builtin_topic_data.liveliness() {
        incompatible_qos_policy_list.push(LIVELINESS_QOS_POLICY_ID);
    }
    if data_reader.qos.reliability.kind > publication_builtin_topic_data.reliability().kind {
        incompatible_qos_policy_list.push(RELIABILITY_QOS_POLICY_ID);
    }
    if &data_reader.qos.destination_order > publication_builtin_topic_data.destination_order() {
        incompatible_qos_policy_list.push(DESTINATIONORDER_QOS_POLICY_ID);
    }
    if data_reader.qos.ownership.kind != publication_builtin_topic_data.ownership().kind {
        incompatible_qos_policy_list.push(OWNERSHIP_QOS_POLICY_ID);
    }

    let writer_offered_representation = publication_builtin_topic_data
        .representation()
        .value
        .first()
        .unwrap_or(&XCDR_DATA_REPRESENTATION);
    let reader_representation = if data_reader.qos.representation.value.is_empty() {
        &[XCDR_DATA_REPRESENTATION, XCDR2_DATA_REPRESENTATION][..]
    } else {
        data_reader.qos.representation.value.as_slice()
    };
    if !reader_representation.contains(writer_offered_representation) {
        incompatible_qos_policy_list.push(DATA_REPRESENTATION_QOS_POLICY_ID);
    }

    incompatible_qos_policy_list
}

fn is_partition_matched(p1: &PartitionQosPolicy, p2: &PartitionQosPolicy) -> bool {
    let default_partition = [String::new()];
    let p1_names = if p1.name.is_empty() {
        default_partition.as_slice()
    } else {
        p1.name.as_slice()
    };
    let p2_names = if p2.name.is_empty() {
        default_partition.as_slice()
    } else {
        p2.name.as_slice()
    };
    if p1_names == p2_names {
        return true;
    }
    if p1_names.iter().any(|n| p2_names.contains(n)) {
        return true;
    }
    let p1_has_wildcard = p1_names.iter().any(|n| n.contains(['*', '?', '[', '+']));
    let p2_has_wildcard = p2_names.iter().any(|n| n.contains(['*', '?', '[', '+']));
    if p1_has_wildcard
        && p1_names
            .iter()
            .filter(|n| n.contains(['*', '?', '[', '+']))
            .filter_map(|n| Regex::new(&fnmatch_to_regex(n)).ok())
            .any(|regex| p2_names.iter().any(|n| regex.is_match(n)))
    {
        return true;
    }
    if p2_has_wildcard
        && p2_names
            .iter()
            .filter(|n| n.contains(['*', '?', '[', '+']))
            .filter_map(|n| Regex::new(&fnmatch_to_regex(n)).ok())
            .any(|regex| p1_names.iter().any(|n| regex.is_match(n)))
    {
        return true;
    }
    false
}

fn fnmatch_to_regex(pattern: &str) -> String {
    fn flush_literal(out: &mut String, lit: &mut String) {
        if !lit.is_empty() {
            out.push_str(&regex::escape(lit));
            lit.clear();
        }
    }

    let mut out = String::from("^");
    let mut literal = String::new();
    let mut chars = pattern.chars().peekable();

    while let Some(c) = chars.next() {
        match c {
            // backslash escapes next char literally
            '\\' => {
                if let Some(next) = chars.next() {
                    literal.push(next);
                } else {
                    literal.push('\\');
                }
            }

            // glob wildcards
            '*' => {
                flush_literal(&mut out, &mut literal);
                out.push_str(".*");
            }
            '?' => {
                flush_literal(&mut out, &mut literal);
                out.push('.');
            }

            // character class
            '[' => {
                flush_literal(&mut out, &mut literal);

                let mut class = String::from("[");
                // handle fnmatch negation [!...] -> regex [^...]
                if let Some(&next) = chars.peek() {
                    if next == '!' {
                        chars.next();
                        class.push('^');
                    } else if next == '^' {
                        // treat ^ the same if user used it
                        chars.next();
                        class.push('^');
                    }
                }

                let mut closed = false;
                while let Some(ch) = chars.next() {
                    class.push(ch);
                    if ch == ']' {
                        closed = true;
                        break;
                    }
                    // preserve escaped chars inside class
                    if ch == '\\' {
                        if let Some(esc) = chars.next() {
                            class.push(esc);
                        }
                    }
                }

                if closed {
                    out.push_str(&class);
                } else {
                    // unclosed '[' — treat as literal
                    literal.push('[');
                    literal.push_str(&class[1..]); // append rest as literal
                }
            }

            '+' => {
                flush_literal(&mut out, &mut literal);
                out.push('+'); // regex plus (quantifier)
            }

            // default: accumulate literal characters (will be escaped when flushed)
            other => literal.push(other),
        }
    }

    flush_literal(&mut out, &mut literal);
    out.push('$');
    out
}

impl PresentationQosPolicy {
    fn is_compatible_with_requested(&self, requested: &Self) -> bool {
        self.access_scope >= requested.access_scope
            && (!requested.coherent_access || self.coherent_access)
            && (!requested.ordered_access || self.ordered_access)
    }
}

impl PublicationMatchedStatus {
    pub(crate) fn get(&mut self) -> Self {
        let status = self.clone();
        self.current_count_change = 0;
        self.total_count_change = 0;

        status
    }
}

impl IncompatibleSubscriptions {
    fn add_incompatible_subscription(
        &mut self,
        handle: InstanceHandle,
        incompatible_qos_policy_list: Vec<QosPolicyId>,
    ) {
        if !self.incompatible_subscription_list.contains(&handle) {
            self.offered_incompatible_qos_status.total_count += 1;
            self.offered_incompatible_qos_status.total_count_change += 1;
            self.offered_incompatible_qos_status.last_policy_id = incompatible_qos_policy_list[0];

            self.incompatible_subscription_list.push(handle);
            for incompatible_qos_policy in incompatible_qos_policy_list.into_iter() {
                if let Some(policy_count) = self
                    .offered_incompatible_qos_status
                    .policies
                    .iter_mut()
                    .find(|x| x.policy_id == incompatible_qos_policy)
                {
                    policy_count.count += 1;
                } else {
                    self.offered_incompatible_qos_status
                        .policies
                        .push(QosPolicyCount {
                            policy_id: incompatible_qos_policy,
                            count: 1,
                        })
                }
            }
        }
    }

    fn get_offered_incompatible_qos_status(&mut self) -> OfferedIncompatibleQosStatus {
        let status = self.offered_incompatible_qos_status.clone();
        self.offered_incompatible_qos_status.total_count_change = 0;
        status
    }
}

impl OfferedDeadlineMissedStatus {
    fn get_offered_deadline_missed_status(&mut self) -> OfferedDeadlineMissedStatus {
        let status = self.clone();
        self.total_count_change = 0;

        status
    }
}

impl InconsistentTopicStatus {
    fn get_inconsistent_topic_status(&mut self) -> InconsistentTopicStatus {
        let status = self.clone();
        self.total_count_change = 0;

        status
    }
}

impl BuiltInTopicKey {
    fn into_bytes(self) -> Vec<u8> {
        let mut buffer = Vec::new();
        let mut pl = ParameterListSerializer::new(&mut buffer);
        pl.write_header();
        pl.write_xcdr1_parameter(PID_ENDPOINT_GUID, self);
        pl.write_sentinel();
        buffer
    }
}
