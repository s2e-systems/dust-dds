use crate::{
    builtin_topics::{
        DCPS_PARTICIPANT, DCPS_PARTICIPANT_MESSAGE, DCPS_PARTICIPANT_MESSAGE_SECURE,
        DCPS_PARTICIPANT_STATELESS_MESSAGE, DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE,
        DCPS_PARTICIPANTS_SECURE, DCPS_PUBLICATION, DCPS_PUBLICATIONS_SECURE, DCPS_SUBSCRIPTION,
        DCPS_SUBSCRIPTIONS_SECURE, DCPS_TOPIC, ParticipantBuiltinTopicData,
        ParticipantBuiltinTopicDataSecure, ParticipantMessageData, ParticipantStatelessMessage,
        ParticipantVolatileMessageSecure, PublicationBuiltinTopicData,
        PublicationBuiltinTopicDataSecure, SubscriptionBuiltinTopicData,
        SubscriptionBuiltinTopicDataSecure, TopicBuiltinTopicData,
    },
    dcps::{
        channels::rpc::rpc_channel,
        data_representation_builtin_endpoints::type_lookup::{TypeLookupReply, TypeLookupRequest},
        dcps_domain_participant::{
            builtin_constants::{
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_WRITER,
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_ANNOUNCER,
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_ANNOUNCER,
                ENTITYID_SEDP_BUILTIN_TOPICS_ANNOUNCER, ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER,
                ENTITYID_TL_SVC_REPLY_WRITER, ENTITYID_TL_SVC_REQ_WRITER,
                PARTICIPANT_STATELESS_WRITER_QOS, PARTICIPANT_VOLATILE_SECURE_WRITER_QOS,
                TYPE_LOOKUP_REPLY_TOPIC_NAME, TYPE_LOOKUP_REQUEST_TOPIC_NAME,
                TYPE_LOOKUP_WRITER_QOS,
            },
            builtin_publisher::BuiltinPublisher,
            builtin_subscriber::BuiltinSubscriber,
            data_writer_entity::DataWriterEntity,
            participant_entity::{
                DcpsDomainParticipant, DcpsParticipantSecurityInfo, DomainParticipantEntity,
            },
            type_register::TypeRegister,
        },
        dcps_mail::{DcpsReply, DeleteParticipantMail, DomainParticipantMail},
        listeners::domain_participant_listener::DcpsDomainParticipantListener,
        status_mask::StatusMask,
        xtypes_glue::key_and_instance_handle::KeyHolderType,
    },
    dds_async::domain_participant_factory::DcpsSender,
    infrastructure::{
        configuration::DustDdsConfiguration,
        domain::DomainId,
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::{
            DataWriterQos, DomainParticipantFactoryQos, DomainParticipantQos, PublisherQos,
            QosKind, SubscriberQos, TopicQos,
        },
        qos_policy::{
            DurabilityQosPolicy, DurabilityQosPolicyKind, HistoryQosPolicy, HistoryQosPolicyKind,
            ReliabilityQosPolicy, ReliabilityQosPolicyKind,
        },
        time::{Duration, DurationKind, Time},
    },
    rtps::{stateful_writer::RtpsStatefulWriter, stateless_writer::RtpsStatelessWriter},
    runtime::{Either3, TaskHandle, select3_future},
    security::{
        builtin_constants::{
            ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER,
            ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
            ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
            ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
            ENTITYID_TL_SVC_REPLY_SECURE_WRITER, ENTITYID_TL_SVC_REQ_SECURE_WRITER,
        },
        plugins::{
            access_control::AccessControl,
            authentication::{Authentication, ValidateLocalIdentityOut},
            cryptographic::{Cryptographic, RegisterLocalParticipantOut},
            types::DdsSecurityPlugins,
        },
    },
    transport::{
        interface::{RtpsParticipant, Transport},
        types::Guid,
    },
    xtypes::type_support::Type,
};
use alloc::{boxed::Box, collections::BTreeSet, string::ToString, sync::Arc, vec::Vec};
use core::sync::atomic::AtomicBool;

struct ParticipantRecord {
    handle: InstanceHandle,
    domain_id: DomainId,
    sender: DcpsSender,
    run_loop: Arc<AtomicBool>,
    task_handle: Box<dyn TaskHandle>,
}

pub struct DcpsParticipantFactory {
    participant_list: Vec<ParticipantRecord>,
    qos: DomainParticipantFactoryQos,
    default_participant_qos: DomainParticipantQos,
    configuration: DustDdsConfiguration,
}

impl DcpsParticipantFactory {
    pub fn new(configuration: DustDdsConfiguration) -> Self {
        Self {
            participant_list: Default::default(),
            qos: Default::default(),
            default_participant_qos: Default::default(),
            configuration,
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn create_participant<
        Auth,
        Access,
        Crypto,
        T: crate::transport::interface::Transport,
        Timer: crate::runtime::Timer + Clone + Send + 'static,
        Clock: crate::runtime::Clock + Clone + Send + 'static,
        Spawner: crate::runtime::Spawner + Clone + Send + 'static,
    >(
        &mut self,
        domain_id: DomainId,
        qos: QosKind<DomainParticipantQos>,
        dcps_listener: Option<DcpsDomainParticipantListener>,
        listener_mask: StatusMask,
        transport: &mut T,
        now: Time,
        timer: &Timer,
        clock: &Clock,
        spawner: &Spawner,
        security_plugins: &mut Option<DdsSecurityPlugins<Auth, Access, Crypto>>,
    ) -> DdsResult<(InstanceHandle, DcpsSender)>
    where
        Auth: Authentication,
        Access: AccessControl,
        Crypto: Cryptographic,
    {
        let domain_participant_qos = match qos {
            QosKind::Default => self.default_participant_qos.clone(),
            QosKind::Specific(q) => q,
        };

        let listener_sender = dcps_listener.map(|l| l.spawn(spawner));

        let mut transport_participant = transport.create_participant(domain_id);

        let candidate_participant_guid = transport_participant.guid();

        let (guid, security_info) = if let Some(security) = security_plugins {
            let ValidateLocalIdentityOut {
                local_identity_handle,
                adjusted_participant_guid,
            } = security
                .authentication_plugin
                .validate_local_identity(
                    domain_id,
                    &domain_participant_qos,
                    candidate_participant_guid,
                )
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let permissions_handle = security
                .access_control_plugin
                .validate_local_permissions(
                    &mut security.authentication_plugin,
                    &local_identity_handle,
                    domain_id,
                    &domain_participant_qos,
                )
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            security
                .access_control_plugin
                .check_create_participant(&permissions_handle, domain_id, &domain_participant_qos)
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let identity_token = security
                .authentication_plugin
                .get_identity_token(&local_identity_handle)
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let identity_status_token = security
                .authentication_plugin
                .get_identity_status_token(&local_identity_handle)
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let permissions_token = security
                .access_control_plugin
                .get_permissions_token(&permissions_handle)
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let permissions_credential_token = security
                .access_control_plugin
                .get_permissions_credential_token(&permissions_handle)
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            security
                .authentication_plugin
                .set_permissions_credential_and_token(
                    &local_identity_handle,
                    permissions_credential_token,
                )
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let participant_security_config = security
                .access_control_plugin
                .get_participant_security_config(&permissions_handle)
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let participant_security_algorithm_info = security
                .authentication_plugin
                .set_participant_security_config(
                    &local_identity_handle,
                    &participant_security_config,
                )
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            let RegisterLocalParticipantOut {
                participant_crypto_handle: _,
                adjusted_algorithm_info,
            } = security
                .cryptographic_plugin
                .register_local_participant(
                    &mut security.authentication_plugin,
                    &mut security.access_control_plugin,
                    &local_identity_handle,
                    &permissions_handle,
                    domain_participant_qos.property.value.iter(),
                    &participant_security_config,
                )
                .map_err(|_| DdsError::NotAllowedBySecurity)?;

            (
                adjusted_participant_guid,
                Some(DcpsParticipantSecurityInfo {
                    identity_token,
                    identity_status_token,
                    permissions_token,
                    participant_security_config,
                    participant_security_algorithm_info,
                    adjusted_algorithm_info,
                }),
            )
        } else {
            (candidate_participant_guid, None)
        };

        let guid_prefix = guid.prefix();

        let mut dcps_participant_transport_writer = RtpsStatelessWriter::new(Guid::new(
            guid_prefix,
            ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER,
        ));
        for &discovery_locator in transport_participant.metatraffic_multicast_locator_list() {
            dcps_participant_transport_writer.reader_locator_add(discovery_locator);
        }
        let dcps_participant_writer = DataWriterEntity::new(
            InstanceHandle::new(dcps_participant_transport_writer.guid().into()),
            dcps_participant_transport_writer,
            Arc::from(DCPS_PARTICIPANT),
            spdp_writer_qos(),
            KeyHolderType::new(&ParticipantBuiltinTopicData::TYPE),
        );

        let fragment_size = transport_participant.fragment_size();

        let dcps_topics_transport_writer = RtpsStatefulWriter::new(
            Guid::new(guid_prefix, ENTITYID_SEDP_BUILTIN_TOPICS_ANNOUNCER),
            fragment_size,
        );
        let dcps_topics_writer = DataWriterEntity::new(
            InstanceHandle::new(dcps_topics_transport_writer.guid().into()),
            dcps_topics_transport_writer,
            Arc::from(DCPS_TOPIC),
            sedp_data_writer_qos(),
            KeyHolderType::new(&TopicBuiltinTopicData::TYPE),
        );

        let dcps_publications_transport_writer = RtpsStatefulWriter::new(
            Guid::new(guid_prefix, ENTITYID_SEDP_BUILTIN_PUBLICATIONS_ANNOUNCER),
            fragment_size,
        );
        let dcps_publications_writer = DataWriterEntity::new(
            InstanceHandle::new(dcps_publications_transport_writer.guid().into()),
            dcps_publications_transport_writer,
            Arc::from(DCPS_PUBLICATION),
            sedp_data_writer_qos(),
            KeyHolderType::new(&PublicationBuiltinTopicData::TYPE),
        );

        let dcps_subscriptions_transport_writer = RtpsStatefulWriter::new(
            Guid::new(guid_prefix, ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_ANNOUNCER),
            fragment_size,
        );
        let dcps_subscriptions_writer = DataWriterEntity::new(
            InstanceHandle::new(dcps_subscriptions_transport_writer.guid().into()),
            dcps_subscriptions_transport_writer,
            Arc::from(DCPS_SUBSCRIPTION),
            sedp_data_writer_qos(),
            KeyHolderType::new(&SubscriptionBuiltinTopicData::TYPE),
        );

        let participant_message_writer_transport_writer = RtpsStatefulWriter::new(
            Guid::new(guid_prefix, ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_WRITER),
            fragment_size,
        );
        let participant_message_writer = DataWriterEntity::new(
            InstanceHandle::new(participant_message_writer_transport_writer.guid().into()),
            participant_message_writer_transport_writer,
            Arc::from(DCPS_PARTICIPANT_MESSAGE),
            sedp_data_writer_qos(),
            KeyHolderType::new(&ParticipantMessageData::TYPE),
        );

        let type_lookup_request_transport_writer = RtpsStatefulWriter::new(
            Guid::new(guid_prefix, ENTITYID_TL_SVC_REQ_WRITER),
            fragment_size,
        );
        let type_lookup_request_writer = DataWriterEntity::new(
            InstanceHandle::new(type_lookup_request_transport_writer.guid().into()),
            type_lookup_request_transport_writer,
            Arc::from(TYPE_LOOKUP_REQUEST_TOPIC_NAME),
            TYPE_LOOKUP_WRITER_QOS,
            KeyHolderType::new(&TypeLookupRequest::TYPE),
        );

        let type_lookup_reply_transport_writer = RtpsStatefulWriter::new(
            Guid::new(guid_prefix, ENTITYID_TL_SVC_REPLY_WRITER),
            fragment_size,
        );
        let type_lookup_reply_writer = DataWriterEntity::new(
            InstanceHandle::new(type_lookup_reply_transport_writer.guid().into()),
            type_lookup_reply_transport_writer,
            Arc::from(TYPE_LOOKUP_REPLY_TOPIC_NAME),
            TYPE_LOOKUP_WRITER_QOS,
            KeyHolderType::new(&TypeLookupReply::TYPE),
        );

        let has_security = security_info.is_some();
        let create_stateful_secure_writer =
            |entity_id,
             topic_name: &str,
             qos: DataWriterQos,
             dynamic_type: &dust_dds::xtypes::dynamic_type::DynamicType<'static>| {
                let transport_writer =
                    RtpsStatefulWriter::new(Guid::new(guid_prefix, entity_id), fragment_size);
                DataWriterEntity::new(
                    InstanceHandle::new(transport_writer.guid().into()),
                    transport_writer,
                    Arc::from(topic_name),
                    qos,
                    KeyHolderType::new(dynamic_type),
                )
            };

        let dcps_participant_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_SPDP_RELIABLE_BUILTIN_PARTICIPANT_SECURE_WRITER,
                DCPS_PARTICIPANTS_SECURE,
                sedp_data_writer_qos(),
                &ParticipantBuiltinTopicDataSecure::TYPE,
            )
        });

        let dcps_publications_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_SEDP_BUILTIN_PUBLICATIONS_SECURE_WRITER,
                DCPS_PUBLICATIONS_SECURE,
                sedp_data_writer_qos(),
                &PublicationBuiltinTopicDataSecure::TYPE,
            )
        });

        let dcps_subscriptions_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_SEDP_BUILTIN_SUBSCRIPTIONS_SECURE_WRITER,
                DCPS_SUBSCRIPTIONS_SECURE,
                sedp_data_writer_qos(),
                &SubscriptionBuiltinTopicDataSecure::TYPE,
            )
        });

        let participant_message_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_P2P_BUILTIN_PARTICIPANT_MESSAGE_SECURE_WRITER,
                DCPS_PARTICIPANT_MESSAGE_SECURE,
                sedp_data_writer_qos(),
                &ParticipantMessageData::TYPE,
            )
        });

        let participant_stateless_message_writer = has_security.then(|| {
            let transport_writer = RtpsStatelessWriter::new(Guid::new(
                guid_prefix,
                ENTITYID_P2P_BUILTIN_PARTICIPANT_STATELESS_WRITER,
            ));
            DataWriterEntity::new(
                InstanceHandle::new(transport_writer.guid().into()),
                transport_writer,
                Arc::from(DCPS_PARTICIPANT_STATELESS_MESSAGE),
                PARTICIPANT_STATELESS_WRITER_QOS,
                KeyHolderType::new(&ParticipantStatelessMessage::TYPE),
            )
        });

        let participant_volatile_message_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_P2P_BUILTIN_PARTICIPANT_VOLATILE_SECURE_WRITER,
                DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE,
                PARTICIPANT_VOLATILE_SECURE_WRITER_QOS,
                &ParticipantVolatileMessageSecure::TYPE,
            )
        });

        let type_lookup_request_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_TL_SVC_REQ_SECURE_WRITER,
                TYPE_LOOKUP_REQUEST_TOPIC_NAME,
                TYPE_LOOKUP_WRITER_QOS,
                &TypeLookupRequest::TYPE,
            )
        });

        let type_lookup_reply_secure_writer = has_security.then(|| {
            create_stateful_secure_writer(
                ENTITYID_TL_SVC_REPLY_SECURE_WRITER,
                TYPE_LOOKUP_REPLY_TOPIC_NAME,
                TYPE_LOOKUP_WRITER_QOS,
                &TypeLookupReply::TYPE,
            )
        });

        let builtin_publisher = BuiltinPublisher {
            dcps_participant_writer,
            dcps_topics_writer,
            dcps_publications_writer,
            dcps_subscriptions_writer,
            participant_message_writer,
            type_lookup_request_writer,
            type_lookup_reply_writer,
            dcps_participant_secure_writer,
            dcps_publications_secure_writer,
            dcps_subscriptions_secure_writer,
            participant_message_secure_writer,
            participant_stateless_message_writer,
            participant_volatile_message_secure_writer,
            type_lookup_request_secure_writer,
            type_lookup_reply_secure_writer,
            enabled: false,
        };

        let participant_handle = InstanceHandle::new(guid.into());

        let builtin_subscriber = BuiltinSubscriber::new(guid.prefix(), has_security);

        let domain_participant = DomainParticipantEntity {
            domain_id,
            instance_handle: participant_handle,
            topic_counter: 0,
            qos: domain_participant_qos,
            builtin_subscriber,
            builtin_publisher,
            user_defined_subscriber_list: Vec::new(),
            default_subscriber_qos: SubscriberQos::const_default(),
            user_defined_publisher_list: Vec::new(),
            default_publisher_qos: PublisherQos::const_default(),
            locally_created_topic_list: Vec::new(),
            content_filtered_topic_list: Vec::new(),
            type_register: TypeRegister::new(),
            default_topic_qos: TopicQos::const_default(),
            discovered_participant_list: Vec::new(),
            discovered_topic_list: Vec::new(),
            discovered_reader_list: Vec::new(),
            discovered_writer_list: Vec::new(),
            enabled: false,
            ignored_participants: BTreeSet::new(),
            ignored_publications: BTreeSet::new(),
            ignored_subscriptions: BTreeSet::new(),
            _ignored_topic_list: BTreeSet::new(),
            listener_sender,
            listener_mask,
            find_topic_sender_list: Vec::new(),
            last_announcement_timestamp: None,
        };

        let (participant_sender, participant_receiver) = rpc_channel();

        let mut dcps_participant = DcpsDomainParticipant {
            reader_counter: 0,
            writer_counter: 0,
            publisher_counter: 0,
            subscriber_counter: 0,
            domain_participant,
            dcps_sender: participant_sender.clone(),
            domain_tag: self.configuration.domain_tag().to_string(),
            enable_type_information: self.configuration.enable_type_information(),
            security_info,
        };

        if self.qos.entity_factory.autoenable_created_entities {
            dcps_participant.enable_domain_participant(
                now,
                self.configuration.domain_tag().to_string(),
                &mut transport_participant,
            )?;
        }

        let run_loop = Arc::new(AtomicBool::new(true));
        let run_loop_clone = run_loop.clone();
        let participant_announcement_interval =
            self.configuration.participant_announcement_interval();
        let domain_tag = self.configuration.domain_tag().to_string();
        let mut timer_handle = timer.clone();
        let clock_clone = clock.clone();
        let spawner_clone = spawner.clone();

        let task_handle = spawner.spawn(async move {
            let span = tracing::trace_span!("dds_participant_loop");
            let _enter = span.enter();
            while run_loop_clone.load(core::sync::atomic::Ordering::Relaxed) {
                let now = clock_clone.now();
                let (delay, event) = dcps_participant
                    .time_until_next_event(now, participant_announcement_interval.into());

                match select3_future(
                    participant_receiver.receive(),
                    timer_handle.delay(delay.into()),
                    transport_participant.read(),
                )
                .await
                {
                    Either3::A((user_mail, reply_sender)) => {
                        let now = clock_clone.now();
                        let is_delete =
                            matches!(user_mail, DomainParticipantMail::DeleteParticipant);
                        let reply = dcps_participant.handle(
                            user_mail,
                            now,
                            &spawner_clone,
                            &mut transport_participant,
                        );
                        let should_terminate = is_delete && matches!(&reply, DcpsReply::Ok(Ok(())));
                        reply_sender.send(reply);
                        if should_terminate {
                            break;
                        }
                    }
                    Either3::B(_) => {
                        let now = clock_clone.now();
                        dcps_participant.handle_timed_event(
                            event,
                            now,
                            participant_announcement_interval.into(),
                            &domain_tag,
                            &mut transport_participant,
                        );
                    }
                    Either3::C(data) => {
                        let now = clock_clone.now();
                        dcps_participant.handle_data(data, now);
                        dcps_participant.process_builtin_cache_changes(
                            now,
                            domain_tag.clone(),
                            &mut transport_participant,
                        );
                        dcps_participant.notify_find_topic_senders(now);
                        dcps_participant.process_user_defined_received_cache_changes(now);
                        dcps_participant
                            .request_topic_type_representation(now, &mut transport_participant);
                        dcps_participant.write_messages(now, &mut transport_participant);
                    }
                }
            }
        });

        self.participant_list.push(ParticipantRecord {
            handle: participant_handle,
            domain_id,
            sender: participant_sender.clone(),
            run_loop,
            task_handle: Box::new(task_handle),
        });

        Ok((participant_handle, participant_sender))
    }

    pub async fn delete_participant<T: Transport>(
        &mut self,
        participant_handle: &InstanceHandle,
        transport: &mut T,
    ) -> DdsResult<()> {
        let index = self
            .participant_list
            .iter()
            .position(|r| &r.handle == participant_handle)
            .ok_or(DdsError::AlreadyDeleted)?;

        let record = &self.participant_list[index];
        record.sender.execute(DeleteParticipantMail).await?;

        let record = self.participant_list.remove(index);
        record
            .run_loop
            .store(false, core::sync::atomic::Ordering::Relaxed);
        record.task_handle.join();
        let guid = Guid::from(<[u8; 16]>::from(record.handle));
        transport.delete_participant(guid);
        Ok(())
    }

    pub fn lookup_participant(&self, domain_id: DomainId) -> Option<(InstanceHandle, DcpsSender)> {
        self.participant_list
            .iter()
            .find(|r| r.domain_id == domain_id)
            .map(|r| (r.handle, r.sender.clone()))
    }

    pub fn set_default_participant_qos(
        &mut self,
        qos: QosKind<DomainParticipantQos>,
    ) -> DdsResult<()> {
        let qos = match qos {
            QosKind::Default => DomainParticipantQos::default(),
            QosKind::Specific(q) => q,
        };

        self.default_participant_qos = qos;

        Ok(())
    }

    pub fn get_default_participant_qos(&mut self) -> DomainParticipantQos {
        self.default_participant_qos.clone()
    }

    pub fn set_qos(&mut self, qos: QosKind<DomainParticipantFactoryQos>) -> DdsResult<()> {
        let qos = match qos {
            QosKind::Default => DomainParticipantFactoryQos::default(),
            QosKind::Specific(q) => q,
        };

        self.qos = qos;
        Ok(())
    }

    pub fn get_qos(&mut self) -> DomainParticipantFactoryQos {
        self.qos.clone()
    }
}

fn spdp_writer_qos() -> DataWriterQos {
    DataWriterQos {
        durability: DurabilityQosPolicy {
            kind: DurabilityQosPolicyKind::TransientLocal,
        },
        history: HistoryQosPolicy {
            kind: HistoryQosPolicyKind::KeepLast(1),
        },
        reliability: ReliabilityQosPolicy {
            kind: ReliabilityQosPolicyKind::BestEffort,
            max_blocking_time: DurationKind::Finite(Duration::new(0, 0)),
        },
        ..Default::default()
    }
}

fn sedp_data_writer_qos() -> DataWriterQos {
    DataWriterQos {
        durability: DurabilityQosPolicy {
            kind: DurabilityQosPolicyKind::TransientLocal,
        },
        history: HistoryQosPolicy {
            kind: HistoryQosPolicyKind::KeepLast(1),
        },
        reliability: ReliabilityQosPolicy {
            kind: ReliabilityQosPolicyKind::Reliable,
            max_blocking_time: DurationKind::Finite(Duration::new(0, 0)),
        },
        ..Default::default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transport::{
        interface::Write,
        types::{ENTITYID_PARTICIPANT, LOCATOR_INVALID, Locator},
    };

    #[derive(Default)]
    struct AnnouncementTransport {
        sent_messages: usize,
    }

    impl RtpsParticipant for AnnouncementTransport {
        type Writer<'a> = &'a mut Self;

        fn guid(&self) -> Guid {
            Guid::new([1; 12], ENTITYID_PARTICIPANT)
        }

        fn default_unicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn metatraffic_unicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn metatraffic_multicast_locator_list(&self) -> &[Locator] {
            &[LOCATOR_INVALID]
        }

        fn default_multicast_locator_list(&self) -> &[Locator] {
            &[]
        }

        fn fragment_size(&self) -> usize {
            1344
        }

        fn writer<'a>(&'a mut self, _: &'a [Locator]) -> Self::Writer<'a> {
            self
        }

        async fn read(&mut self) -> &[u8] {
            core::future::pending().await
        }
    }

    impl Write for &mut AnnouncementTransport {
        fn write(&mut self, _: &[u8]) {}

        fn flush(&mut self) {
            self.sent_messages += 1;
        }
    }

    #[test]
    fn spdp_announcements_keep_only_the_latest_sample() {
        let mut transport = AnnouncementTransport::default();
        let mut participant = spdp_participant(&transport);
        let participant_handle = participant.domain_participant.instance_handle;

        for sequence_number in 1..=3 {
            participant.announce_participant(
                Time::new(sequence_number, 0),
                Default::default(),
                &mut transport,
            );

            let writer = &participant
                .domain_participant
                .builtin_publisher
                .dcps_participant_writer;
            let expected_sequence_number = i64::from(sequence_number);
            let [instance] = writer.registered_instance_info.as_slice() else {
                panic!("expected one registered SPDP instance");
            };
            assert_eq!(instance.instance_handle, participant_handle);
            assert_eq!(instance.samples, [expected_sequence_number]);

            let [change] = writer.transport_writer.changes() else {
                panic!("expected one SPDP cache change");
            };
            assert_eq!(change.sequence_number, expected_sequence_number);
            assert_eq!(transport.sent_messages, sequence_number as usize);
        }
    }

    fn spdp_participant(transport: &AnnouncementTransport) -> DcpsDomainParticipant {
        let guid = transport.guid();
        let handle = InstanceHandle::new(guid.into());
        let writer_guid = Guid::new(guid.prefix(), ENTITYID_SPDP_BUILTIN_PARTICIPANT_WRITER);
        let mut spdp_writer = RtpsStatelessWriter::new(writer_guid);
        spdp_writer.reader_locator_add(transport.metatraffic_multicast_locator_list()[0]);
        let unused_writer = || {
            DataWriterEntity::new(
                InstanceHandle::default(),
                RtpsStatefulWriter::new(guid, transport.fragment_size()),
                Arc::from(""),
                DataWriterQos::default(),
                KeyHolderType::default(),
            )
        };
        let mut builtin_publisher = BuiltinPublisher {
            dcps_participant_writer: DataWriterEntity::new(
                InstanceHandle::new(writer_guid.into()),
                spdp_writer,
                Arc::from(DCPS_PARTICIPANT),
                spdp_writer_qos(),
                KeyHolderType::new(&ParticipantBuiltinTopicData::TYPE),
            ),
            dcps_topics_writer: unused_writer(),
            dcps_publications_writer: unused_writer(),
            dcps_subscriptions_writer: unused_writer(),
            participant_message_writer: unused_writer(),
            type_lookup_request_writer: unused_writer(),
            type_lookup_reply_writer: unused_writer(),
            dcps_participant_secure_writer: None,
            dcps_publications_secure_writer: None,
            dcps_subscriptions_secure_writer: None,
            participant_message_secure_writer: None,
            participant_stateless_message_writer: None,
            participant_volatile_message_secure_writer: None,
            type_lookup_request_secure_writer: None,
            type_lookup_reply_secure_writer: None,
            enabled: false,
        };
        builtin_publisher.enable();
        let (dcps_sender, _) = rpc_channel();
        DcpsDomainParticipant {
            reader_counter: 0,
            writer_counter: 0,
            publisher_counter: 0,
            subscriber_counter: 0,
            domain_participant: DomainParticipantEntity {
                domain_id: 0,
                topic_counter: 0,
                instance_handle: handle,
                qos: Default::default(),
                builtin_subscriber: BuiltinSubscriber::new(guid.prefix(), false),
                builtin_publisher,
                user_defined_subscriber_list: Vec::new(),
                default_subscriber_qos: Default::default(),
                user_defined_publisher_list: Vec::new(),
                default_publisher_qos: Default::default(),
                locally_created_topic_list: Vec::new(),
                content_filtered_topic_list: Vec::new(),
                type_register: TypeRegister::new(),
                default_topic_qos: Default::default(),
                discovered_participant_list: Vec::new(),
                discovered_topic_list: Vec::new(),
                discovered_reader_list: Vec::new(),
                discovered_writer_list: Vec::new(),
                enabled: true,
                ignored_participants: BTreeSet::new(),
                ignored_publications: BTreeSet::new(),
                ignored_subscriptions: BTreeSet::new(),
                _ignored_topic_list: BTreeSet::new(),
                listener_sender: None,
                listener_mask: StatusMask::default(),
                find_topic_sender_list: Vec::new(),
                last_announcement_timestamp: None,
            },
            dcps_sender,
            domain_tag: Default::default(),
            enable_type_information: false,
            security_info: None,
        }
    }
}
