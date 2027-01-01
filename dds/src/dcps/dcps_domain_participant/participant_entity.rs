use crate::{
    builtin_topics::{
        BuiltInTopicKey, DCPS_PARTICIPANT, DCPS_PARTICIPANT_MESSAGE,
        DCPS_PARTICIPANT_MESSAGE_SECURE, DCPS_PARTICIPANT_STATELESS_MESSAGE,
        DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE, DCPS_PARTICIPANTS_SECURE, DCPS_PUBLICATION,
        DCPS_PUBLICATIONS_SECURE, DCPS_SUBSCRIPTION, DCPS_SUBSCRIPTIONS_SECURE, DCPS_TOPIC,
        ParticipantBuiltinTopicData, TopicBuiltinTopicData,
    },
    dcps::{
        builtin_topics::{MessageIdentity, ParticipantGenericMessage},
        channels::{mpsc::MpscSender, oneshot::OneshotSender},
        data_representation_builtin_endpoints::{
            discovered_reader_data::DiscoveredReaderData,
            discovered_writer_data::DiscoveredWriterData,
            spdp_discovered_participant_data::SpdpDiscoveredParticipantData,
        },
        dcps_domain_participant::{
            builtin_constants::{TYPE_LOOKUP_REPLY_TOPIC_NAME, TYPE_LOOKUP_REQUEST_TOPIC_NAME},
            builtin_publisher::BuiltinPublisher,
            builtin_subscriber::BuiltinSubscriber,
            security_methods::RemoteParticipantSecurityHandles,
            topic_entity::{ContentFilteredTopicEntity, TopicEntity},
            type_register::TypeRegister,
            user_defined_publisher::PublisherEntity,
            user_defined_subscriber::UserDefinedSubscriber,
        },
        listeners::domain_participant_listener::ListenerMail,
        status_condition::DcpsStatusCondition,
        status_mask::StatusMask,
    },
    dds_async::domain_participant_factory::DcpsSender,
    infrastructure::{
        domain::DomainId,
        error::{DdsError, DdsResult},
        instance::InstanceHandle,
        qos::{DomainParticipantQos, PublisherQos, SubscriberQos, TopicQos},
        qos_policy::ReliabilityQosPolicyKind,
        time::{Duration, DurationKind, TIME_INVALID_NSEC, TIME_INVALID_SEC, Time},
    },
    security::{
        plugins::authentication::Authentication,
        types::{
            AuthRequestMessageToken, AuthenticatedPeerCredentialToken, BuiltinEndpointSetExt,
            HandshakeMessageToken, IdentityStatusToken, IdentityToken,
            PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_DISCOVERY_PROTECTED,
            PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_KEY_REVISION_ENABLED,
            PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_LIVELINESS_PROTECTED,
            PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_RTPS_AXK_PROTECTED,
            PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_RTPS_PSK_PROTECTED,
            PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_VALID,
            PARTICIPANT_SECURITY_OPT_ATTRIBUTES_FLAG_ALLOW_UNAUTHENTICATED_PARTICIPANTS,
            PARTICIPANT_SECURITY_OPT_ATTRIBUTES_FLAG_IS_ACCESS_PROTECTED,
            ParticipantSecurityAlgorithmInfo, ParticipantSecurityAttributesMaskExt,
            ParticipantSecurityConfig, ParticipantSecurityProtectionInfo, PermissionsToken,
        },
    },
    transport::types::{GuidPrefix, Locator, USER_DEFINED_TOPIC},
    xtypes::dynamic_type::DynamicType,
};
use alloc::{
    collections::BTreeSet,
    string::{String, ToString},
    sync::Arc,
    vec::Vec,
};

/// Authentication phase for a discovered remote participant.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum RemoteAuthPhase {
    /// Not yet validated (or unauthenticated / disabled).
    #[default]
    Unvalidated,
    /// `validate_remote_identity` returned `PendingRetry`.
    PendingValidateRemote,
    /// Waiting to call or retry `begin_handshake_request`.
    PendingBeginHandshakeRequest,
    /// Waiting for an incoming `HandshakeMessageToken` from the initiator.
    WaitingForHandshakeRequest,
    /// Initiator sent message 1 and is waiting for message 2.
    WaitingHandshakeReply,
    /// Handshake is in progress after sending a reply message.
    HandshakeInProgress,
    /// `begin_handshake_reply` returned `PendingRetry`.
    PendingBeginHandshakeReply {
        /// Pending incoming handshake token.
        token: HandshakeMessageToken,
        /// Message identity of the incoming request.
        related_message_identity: MessageIdentity,
    },
    /// `process_handshake` returned `PendingRetry`.
    PendingProcessHandshake {
        /// Pending incoming handshake token.
        token: HandshakeMessageToken,
        /// Message identity of the incoming message.
        related_message_identity: MessageIdentity,
    },
    /// Handshake completed successfully.
    Authenticated,
    /// Validation or handshake failed.
    Failed,
}

/// Inline authentication state stored directly on [`DiscoveredParticipantInfo`].
#[derive(Debug, Clone, Default)]
pub struct RemoteAuthState {
    pub phase: RemoteAuthPhase,
    pub authenticated_peer_credential_token: Option<AuthenticatedPeerCredentialToken>,
    pub remote_auth_request_token: Option<AuthRequestMessageToken>,
    pub last_sent_handshake_message: Option<ParticipantGenericMessage>,
    pub last_sent_message_identity: Option<MessageIdentity>,
    pub last_received_handshake_seq: Option<i64>,
    pub retry_at: Option<Time>,
    pub retry_count: u32,
}

pub struct DiscoveredParticipantInfo {
    pub dds_participant_data: ParticipantBuiltinTopicData,
    pub spdp_data: SpdpDiscoveredParticipantData,
    pub guid_prefix: GuidPrefix,
    pub default_unicast_locator_list: Vec<Locator>,
    pub default_multicast_locator_list: Vec<Locator>,
    pub lease_duration: Duration,
    pub last_communication_timestamp: Time,
    pub is_authenticated: bool,
    pub auth: RemoteAuthState,
}

/// Represents a specific timed event that has expired or is scheduled to run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimedEvent {
    /// Announce the domain participant.
    AnnounceParticipant,
    /// Remove a stale discovered participant whose lease duration expired.
    RemoveStaleParticipant {
        /// Handle of the discovered participant.
        handle: InstanceHandle,
    },
    /// Check deadline for a specific data reader.
    CheckMissedReaderDeadline {
        /// Handle of the subscriber containing the reader.
        subscriber_handle: InstanceHandle,
        /// Handle of the data reader.
        reader_handle: InstanceHandle,
    },
    /// Check deadline for a specific data writer.
    CheckMissedWriterDeadline {
        /// Handle of the publisher containing the writer.
        publisher_handle: InstanceHandle,
        /// Handle of the data writer.
        writer_handle: InstanceHandle,
    },
    /// Remove stale samples for a specific data writer.
    RemoveStaleWriterSamples {
        /// Handle of the publisher containing the writer.
        publisher_handle: InstanceHandle,
        /// Handle of the data writer.
        writer_handle: InstanceHandle,
    },
    /// Remove stale samples for a specific data reader.
    RemoveStaleReaderSamples {
        /// Handle of the subscriber containing the reader.
        subscriber_handle: InstanceHandle,
        /// Handle of the data reader.
        reader_handle: InstanceHandle,
    },
    /// Check timeout for a pending write sample on a specific data writer.
    CheckPendingWriterSampleTimeout {
        /// Handle of the publisher containing the writer.
        publisher_handle: InstanceHandle,
        /// Handle of the data writer.
        writer_handle: InstanceHandle,
    },
    /// Send heartbeat for a specific builtin stateful data writer.
    SendBuiltinWriterHeartbeat {
        /// Handle of the builtin writer.
        writer_handle: InstanceHandle,
    },
    /// Send heartbeat for a specific user-defined data writer.
    SendUserWriterHeartbeat {
        /// Handle of the publisher containing the writer.
        publisher_handle: InstanceHandle,
        /// Handle of the data writer.
        writer_handle: InstanceHandle,
    },
    /// Notify senders waiting on topic discovery whose deadlines expired.
    NotifyFindTopicSenders,
    /// Retry or resend pending security authentication operations.
    ProcessSecurityRetry,
}

pub struct DcpsParticipantSecurityInfo {
    pub identity_token: IdentityToken,
    pub identity_status_token: Option<IdentityStatusToken>,
    pub permissions_token: PermissionsToken,
    pub participant_security_config: ParticipantSecurityConfig,
    pub algorithm_info: ParticipantSecurityAlgorithmInfo,
    pub pending_auth_requests: Vec<(GuidPrefix, AuthRequestMessageToken)>,
    pub next_auth_message_seq: i64,
    pub pending_volatile_crypto_messages: Vec<ParticipantGenericMessage>,
    pub next_volatile_message_seq: i64,
}

pub struct DcpsDomainParticipant {
    pub reader_counter: u16,
    pub writer_counter: u16,
    pub publisher_counter: u8,
    pub subscriber_counter: u8,
    pub domain_participant: DomainParticipantEntity,
    pub dcps_sender: DcpsSender,
    pub domain_tag: String,
    pub participant_lease_duration: Duration,
    pub enable_type_information: bool,
    pub security_info: Option<DcpsParticipantSecurityInfo>,
}
impl From<&ParticipantSecurityConfig> for ParticipantSecurityProtectionInfo {
    fn from(config: &ParticipantSecurityConfig) -> Self {
        let mut mask = PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_VALID;
        if config.is_rtps_axk_protected {
            mask |= PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_RTPS_AXK_PROTECTED;
        }
        if config.is_discovery_protected {
            mask |= PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_DISCOVERY_PROTECTED;
        }
        if config.is_liveliness_protected {
            mask |= PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_LIVELINESS_PROTECTED;
        }
        if config.is_key_revision_enabled {
            mask |= PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_KEY_REVISION_ENABLED;
        }
        if config.is_rtps_psk_protected {
            mask |= PARTICIPANT_SECURITY_ATTRIBUTES_FLAG_IS_RTPS_PSK_PROTECTED;
        }

        let mut opt_mask: u16 = 0;
        let mut opt_is_set: u16 = 0;

        opt_is_set |= PARTICIPANT_SECURITY_OPT_ATTRIBUTES_FLAG_ALLOW_UNAUTHENTICATED_PARTICIPANTS;
        if config.allow_unauthenticated_participants {
            opt_mask |= PARTICIPANT_SECURITY_OPT_ATTRIBUTES_FLAG_ALLOW_UNAUTHENTICATED_PARTICIPANTS;
        }

        opt_is_set |= PARTICIPANT_SECURITY_OPT_ATTRIBUTES_FLAG_IS_ACCESS_PROTECTED;
        if config.is_access_protected {
            opt_mask |= PARTICIPANT_SECURITY_OPT_ATTRIBUTES_FLAG_IS_ACCESS_PROTECTED;
        }

        Self {
            participant_security_attributes: mask,
            plugin_participant_security_attributes: config.plugin_participant_attributes,
            participant_security_optional_attributes: ParticipantSecurityAttributesMaskExt {
                is_set: opt_is_set,
                value: opt_mask,
            },
        }
    }
}

impl DcpsDomainParticipant {
    pub fn participant_builtin_topic_data(&self) -> ParticipantBuiltinTopicData {
        let builtin_topic_key = *self.domain_participant.instance_handle.as_ref();
        let (
            identity_token,
            permissions_token,
            protection_info,
            digital_signature,
            key_establishment,
            symmetric_cipher,
        ) = match &self.security_info {
            Some(security_data) => (
                Some(security_data.identity_token.clone()),
                Some(security_data.permissions_token.clone()),
                Some((&security_data.participant_security_config).into()),
                Some(security_data.algorithm_info.digital_signature),
                Some(security_data.algorithm_info.key_establishment),
                Some(security_data.algorithm_info.symmetric_cipher),
            ),
            None => (None, None, None, None, None, None),
        };
        let available_builtin_endpoints_ext = self.security_info.as_ref().map(|_| {
            BuiltinEndpointSetExt::new(
                BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REQUEST_SECURE_WRITER
                    | BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REQUEST_SECURE_READER
                    | BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REPLY_SECURE_WRITER
                    | BuiltinEndpointSetExt::TYPE_LOOKUP_SERVICE_REPLY_SECURE_READER,
            )
        });
        ParticipantBuiltinTopicData {
            key: BuiltInTopicKey {
                value: builtin_topic_key,
            },
            user_data: self.domain_participant.qos.user_data.clone(),
            identity_token,
            permissions_token,
            protection_info,
            available_builtin_endpoints_ext,
            digital_signature,
            key_establishment,
            symmetric_cipher,
            property: Some(self.domain_participant.qos.property.clone()),
        }
    }

    pub fn time_until_participant_announcement(
        &self,
        now: Time,
        participant_announcement_interval: Duration,
    ) -> Option<Duration> {
        self.domain_participant
            .time_until_participant_announcement(now, participant_announcement_interval)
    }

    pub fn time_until_next_event(
        &self,
        now: Time,
        participant_announcement_interval: Duration,
    ) -> (Duration, TimedEvent) {
        let mut min_time = self
            .time_until_participant_announcement(now, participant_announcement_interval)
            .unwrap_or(Duration::new(0, 0));
        let mut earliest_event = TimedEvent::AnnounceParticipant;

        let mut update = |duration: Duration, event: TimedEvent| {
            if duration < min_time {
                min_time = duration;
                earliest_event = event;
            }
        };

        for dp in &self.domain_participant.discovered_participant_list {
            let elapsed = now - dp.last_communication_timestamp;
            let remaining = if dp.lease_duration > elapsed {
                dp.lease_duration - elapsed
            } else {
                Duration::new(0, 0)
            };
            update(
                remaining,
                TimedEvent::RemoveStaleParticipant {
                    handle: InstanceHandle::new(dp.dds_participant_data.key.value),
                },
            );
        }

        for t in &self.domain_participant.find_topic_sender_list {
            let remaining = if t.deadline > now {
                t.deadline - now
            } else {
                Duration::new(0, 0)
            };
            update(remaining, TimedEvent::NotifyFindTopicSenders);
        }

        for dw in self
            .domain_participant
            .builtin_publisher
            .stateful_data_writer_list()
        {
            if !dw.changes().is_empty() {
                if let Some(hb_time) = dw.time_until_next_heartbeat(now) {
                    update(
                        hb_time,
                        TimedEvent::SendBuiltinWriterHeartbeat {
                            writer_handle: dw.instance_handle,
                        },
                    );
                }
            }
        }

        for subscriber in &self.domain_participant.user_defined_subscriber_list {
            for data_reader in &subscriber.data_reader_list {
                if let DurationKind::Finite(deadline) = data_reader.qos.deadline.period {
                    for instance in &data_reader.instances {
                        let last_received = instance.last_received_time_stamp();
                        if last_received != Time::new(TIME_INVALID_SEC, TIME_INVALID_NSEC) {
                            let elapsed = now - last_received;
                            let remaining = if deadline > elapsed {
                                deadline - elapsed
                            } else {
                                Duration::new(0, 0)
                            };
                            update(
                                remaining,
                                TimedEvent::CheckMissedReaderDeadline {
                                    subscriber_handle: subscriber.subscriber_entity.instance_handle,
                                    reader_handle: data_reader.instance_handle,
                                },
                            );
                        }
                    }
                }

                let has_finite_lifespan = data_reader
                    .matched_publication_list
                    .iter()
                    .any(|p| matches!(p.lifespan().duration, DurationKind::Finite(_)));
                if has_finite_lifespan {
                    for sample in &data_reader.sample_list {
                        let timestamp = sample
                            .source_timestamp
                            .unwrap_or(sample.reception_timestamp);
                        if let Some(matched_publication) = data_reader
                            .matched_publication_list
                            .iter()
                            .find(|x| x.key().value == sample.writer_guid)
                        {
                            if let DurationKind::Finite(lifespan) =
                                matched_publication.lifespan().duration
                            {
                                let expiry = timestamp + lifespan;
                                let remaining = if expiry > now {
                                    expiry - now
                                } else {
                                    Duration::new(0, 0)
                                };
                                update(
                                    remaining,
                                    TimedEvent::RemoveStaleReaderSamples {
                                        subscriber_handle: subscriber
                                            .subscriber_entity
                                            .instance_handle,
                                        reader_handle: data_reader.instance_handle,
                                    },
                                );
                            }
                        }
                    }
                }
            }
        }

        for publisher in &self.domain_participant.user_defined_publisher_list {
            for data_writer in &publisher.data_writer_list {
                if let DurationKind::Finite(deadline) = data_writer.qos.deadline.period {
                    for instance in &data_writer.registered_instance_info {
                        if let Some(last_write_time) = instance.last_write_time {
                            let elapsed = now - last_write_time;
                            let remaining = if deadline > elapsed {
                                deadline - elapsed
                            } else {
                                Duration::new(0, 0)
                            };
                            update(
                                remaining,
                                TimedEvent::CheckMissedWriterDeadline {
                                    publisher_handle: publisher.instance_handle,
                                    writer_handle: data_writer.instance_handle,
                                },
                            );
                        }
                    }
                }

                if let DurationKind::Finite(lifespan) = data_writer.qos.lifespan.duration {
                    if let Some(cc) = data_writer.changes().first() {
                        let expiry = Time::from(cc.source_timestamp) + lifespan;
                        let remaining = if expiry > now {
                            expiry - now
                        } else {
                            Duration::new(0, 0)
                        };
                        update(
                            remaining,
                            TimedEvent::RemoveStaleWriterSamples {
                                publisher_handle: publisher.instance_handle,
                                writer_handle: data_writer.instance_handle,
                            },
                        );
                    }
                }

                if let Some(pending) = &data_writer.pending_write_sample {
                    if let Some(expiration_time) = pending.expiration_time {
                        let remaining = if expiration_time > now {
                            expiration_time - now
                        } else {
                            Duration::new(0, 0)
                        };
                        update(
                            remaining,
                            TimedEvent::CheckPendingWriterSampleTimeout {
                                publisher_handle: publisher.instance_handle,
                                writer_handle: data_writer.instance_handle,
                            },
                        );
                    }
                }

                if data_writer.qos.reliability.kind == ReliabilityQosPolicyKind::Reliable
                    && !data_writer.changes().is_empty()
                {
                    if let Some(hb_time) = data_writer.time_until_next_heartbeat(now) {
                        update(
                            hb_time,
                            TimedEvent::SendUserWriterHeartbeat {
                                publisher_handle: publisher.instance_handle,
                                writer_handle: data_writer.instance_handle,
                            },
                        );
                    }
                }
            }
        }

        for dp in &self.domain_participant.discovered_participant_list {
            if let Some(retry_at) = dp.auth.retry_at {
                let remaining = if retry_at > now {
                    retry_at - now
                } else {
                    Duration::new(0, 0)
                };
                update(remaining, TimedEvent::ProcessSecurityRetry);
            }
        }

        (min_time, earliest_event)
    }

    #[expect(clippy::too_many_arguments)]
    pub fn handle_timed_event<
        Auth: Authentication,
        Access: crate::security::plugins::access_control::AccessControl,
        Crypto: crate::security::plugins::cryptographic::Cryptographic,
    >(
        &mut self,
        event: TimedEvent,
        now: Time,
        announcement_interval: Duration,
        domain_tag: &str,
        transport_participant: &mut impl crate::transport::interface::RtpsParticipant,
        auth_plugin: Option<&mut Auth>,
        local_identity_handle: Option<&Auth::IdentityHandle>,
        access_control_plugin: Option<&mut Access>,
        remote_handles: &mut Vec<RemoteParticipantSecurityHandles<Auth, Access>>,
        mut crypto_plugin: Option<&mut Crypto>,
        crypto_handles: &mut crate::dcps::dcps_domain_participant::crypto_methods::CryptoHandles<
            Crypto,
        >,
    ) {
        match event {
            TimedEvent::AnnounceParticipant => {
                self.announce_participant_if_needed(
                    now,
                    announcement_interval,
                    domain_tag.to_string(),
                    transport_participant,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            TimedEvent::ProcessSecurityRetry => {
                self.handle_security_retry(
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
            TimedEvent::RemoveStaleParticipant { handle } => {
                let prefix = crate::transport::types::Guid::from(<[u8; 16]>::from(handle)).prefix();
                crate::dcps::dcps_domain_participant::security_methods::remove_remote_handles(
                    remote_handles,
                    prefix,
                );
                if let Some(crypto) = crypto_plugin.as_deref_mut() {
                    self.unregister_remote_participant_crypto(prefix, crypto, crypto_handles);
                }
                self.remove_discovered_participant(&handle, now);
                self.process_pending_write_samples(
                    now,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                );
                self.write_messages_secure(
                    now,
                    transport_participant,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            TimedEvent::CheckMissedReaderDeadline {
                subscriber_handle,
                reader_handle,
            } => {
                self.check_missed_reader_deadline_for_reader(
                    &subscriber_handle,
                    &reader_handle,
                    now,
                );
            }
            TimedEvent::CheckMissedWriterDeadline {
                publisher_handle,
                writer_handle,
            } => {
                self.check_missed_writer_deadline_for_writer(
                    &publisher_handle,
                    &writer_handle,
                    now,
                );
            }
            TimedEvent::RemoveStaleWriterSamples {
                publisher_handle,
                writer_handle,
            } => {
                if let Some(publisher) = self
                    .domain_participant
                    .user_defined_publisher_list
                    .iter_mut()
                    .find(|p| p.instance_handle == publisher_handle)
                {
                    if let Some(data_writer) = publisher
                        .data_writer_list
                        .iter_mut()
                        .find(|w| w.instance_handle == writer_handle)
                    {
                        if let DurationKind::Finite(lifespan) = data_writer.qos.lifespan.duration {
                            data_writer
                                .changes_mut()
                                .retain(|cc| Time::from(cc.source_timestamp) + lifespan > now);
                        }
                    }
                }
                self.process_pending_write_samples(
                    now,
                    transport_participant,
                    crypto_plugin.as_deref_mut(),
                    crypto_handles,
                );
                self.write_messages_secure(
                    now,
                    transport_participant,
                    crypto_plugin,
                    crypto_handles,
                );
            }
            TimedEvent::RemoveStaleReaderSamples {
                subscriber_handle,
                reader_handle,
            } => {
                if let Some(subscriber) = self
                    .domain_participant
                    .user_defined_subscriber_list
                    .iter_mut()
                    .find(|s| s.subscriber_entity.instance_handle == subscriber_handle)
                {
                    if let Some(data_reader) = subscriber
                        .data_reader_list
                        .iter_mut()
                        .find(|r| r.instance_handle == reader_handle)
                    {
                        data_reader.remove_stale_samples(now);
                    }
                }
            }
            TimedEvent::CheckPendingWriterSampleTimeout {
                publisher_handle,
                writer_handle,
            } => {
                if let Some(publisher) = self
                    .domain_participant
                    .user_defined_publisher_list
                    .iter_mut()
                    .find(|p| p.instance_handle == publisher_handle)
                {
                    if let Some(data_writer) = publisher
                        .data_writer_list
                        .iter_mut()
                        .find(|w| w.instance_handle == writer_handle)
                    {
                        if let Some(pending) = &data_writer.pending_write_sample {
                            if let Some(expiration_time) = pending.expiration_time {
                                if now >= expiration_time {
                                    let pending = data_writer.pending_write_sample.take().unwrap();
                                    pending.reply_sender.send(Err(DdsError::Timeout));
                                }
                            }
                        }
                    }
                }
            }
            TimedEvent::SendBuiltinWriterHeartbeat { writer_handle } => {
                let participant_config = self
                    .security_info
                    .as_ref()
                    .map(|s| &s.participant_security_config);
                for dw in self
                    .domain_participant
                    .builtin_publisher
                    .stateful_data_writer_list_mut()
                {
                    if dw.instance_handle == writer_handle {
                        let is_submessage_protected = participant_config.is_some_and(|cfg| {
                            super::crypto_methods::is_builtin_submessage_protected(
                                dw.transport_writer.guid().entity_id(),
                                cfg,
                            )
                        });
                        super::communication_methods::write_stateful_writer_messages_secure(
                            dw,
                            false,
                            is_submessage_protected,
                            now,
                            transport_participant,
                            crypto_plugin,
                            crypto_handles,
                            participant_config,
                        );
                        break;
                    }
                }
            }
            TimedEvent::SendUserWriterHeartbeat {
                publisher_handle,
                writer_handle,
            } => {
                let participant_config = self
                    .security_info
                    .as_ref()
                    .map(|s| &s.participant_security_config);
                if let Some(publisher) = self
                    .domain_participant
                    .user_defined_publisher_list
                    .iter_mut()
                    .find(|p| p.instance_handle == publisher_handle)
                {
                    if let Some(dw) = publisher
                        .data_writer_list
                        .iter_mut()
                        .find(|w| w.instance_handle == writer_handle)
                    {
                        let (is_payload_protected, is_submessage_protected) =
                            dw.security_config.as_ref().map_or((false, false), |c| {
                                (c.is_payload_protected, c.is_submessage_protected)
                            });
                        super::communication_methods::write_stateful_writer_messages_secure(
                            &mut dw.writer,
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
            TimedEvent::NotifyFindTopicSenders => {
                self.notify_find_topic_senders(now);
            }
        }
    }
}

pub const BUILT_IN_TOPIC_NAME_LIST: [&str; 13] = [
    DCPS_PARTICIPANT,
    DCPS_TOPIC,
    DCPS_PUBLICATION,
    DCPS_SUBSCRIPTION,
    DCPS_PARTICIPANT_MESSAGE,
    DCPS_PARTICIPANTS_SECURE,
    DCPS_PUBLICATIONS_SECURE,
    DCPS_SUBSCRIPTIONS_SECURE,
    DCPS_PARTICIPANT_MESSAGE_SECURE,
    DCPS_PARTICIPANT_STATELESS_MESSAGE,
    DCPS_PARTICIPANT_VOLATILE_MESSAGE_SECURE,
    TYPE_LOOKUP_REQUEST_TOPIC_NAME,
    TYPE_LOOKUP_REPLY_TOPIC_NAME,
];

pub struct FindTopicNotification {
    pub topic_name: String,
    pub deadline: Time,
    pub type_support: DynamicType<'static>,
    pub reply_sender: OneshotSender<DdsResult<(InstanceHandle, String)>>,
}

pub struct DomainParticipantEntity {
    pub domain_id: DomainId,
    pub topic_counter: u16,
    pub instance_handle: InstanceHandle,
    pub qos: DomainParticipantQos,
    pub builtin_subscriber: BuiltinSubscriber,
    pub builtin_publisher: BuiltinPublisher,
    pub user_defined_subscriber_list: Vec<UserDefinedSubscriber>,
    pub default_subscriber_qos: SubscriberQos,
    pub user_defined_publisher_list: Vec<PublisherEntity>,
    pub default_publisher_qos: PublisherQos,
    pub locally_created_topic_list: Vec<TopicEntity>,
    pub content_filtered_topic_list: Vec<ContentFilteredTopicEntity>,
    pub type_register: TypeRegister,
    pub default_topic_qos: TopicQos,
    pub discovered_participant_list: Vec<DiscoveredParticipantInfo>,
    pub discovered_topic_list: Vec<TopicBuiltinTopicData>,
    pub discovered_reader_list: Vec<DiscoveredReaderData>,
    pub discovered_writer_list: Vec<DiscoveredWriterData>,
    pub enabled: bool,
    pub ignored_participants: BTreeSet<InstanceHandle>,
    pub ignored_publications: BTreeSet<InstanceHandle>,
    pub ignored_subscriptions: BTreeSet<InstanceHandle>,
    pub ignored_topics: BTreeSet<InstanceHandle>,
    pub listener_sender: Option<MpscSender<ListenerMail>>,
    pub listener_mask: StatusMask,
    pub find_topic_sender_list: Vec<FindTopicNotification>,
    pub last_announcement_timestamp: Option<Time>,
}

impl DomainParticipantEntity {
    pub fn time_until_participant_announcement(
        &self,
        now: Time,
        participant_announcement_interval: Duration,
    ) -> Option<Duration> {
        if self.enabled {
            match self.last_announcement_timestamp {
                Some(last_announcement) => {
                    let elapsed = now - last_announcement;
                    if elapsed >= participant_announcement_interval {
                        Some(Duration::new(0, 0))
                    } else {
                        Some(participant_announcement_interval - elapsed)
                    }
                }
                None => Some(Duration::new(0, 0)),
            }
        } else {
            None
        }
    }

    pub fn add_discovered_topic(&mut self, topic_builtin_topic_data: TopicBuiltinTopicData) {
        match self
            .discovered_topic_list
            .iter_mut()
            .find(|t| t.key() == topic_builtin_topic_data.key())
        {
            Some(x) => *x = topic_builtin_topic_data,
            None => self.discovered_topic_list.push(topic_builtin_topic_data),
        }
    }

    pub fn remove_discovered_writer(&mut self, discovered_writer_handle: &InstanceHandle) {
        self.discovered_writer_list
            .retain(|x| &x.dds_publication_data.key().value != discovered_writer_handle.as_ref());
    }

    pub fn is_topic_ignored(&self, topic_name: &str) -> bool {
        self.discovered_topic_list.iter().any(|t| {
            t.name() == topic_name
                && self
                    .ignored_topics
                    .contains(&InstanceHandle::new(t.key().value))
        }) || self.locally_created_topic_list.iter().any(|t| {
            t.topic_name.as_ref() == topic_name && self.ignored_topics.contains(&t.instance_handle)
        })
    }

    pub fn get_discovered_topic_data(
        &self,
        topic_handle: &InstanceHandle,
    ) -> Option<&TopicBuiltinTopicData> {
        if self.ignored_topics.contains(topic_handle) {
            return None;
        }
        self.discovered_topic_list
            .iter()
            .find(|x| &x.key().value == topic_handle.as_ref() && !self.is_topic_ignored(x.name()))
    }

    pub fn find_topic(
        &mut self,
        topic_name: &str,
        type_support: DynamicType<'static>,
    ) -> Option<(InstanceHandle, String)> {
        if let Some(topic) = self
            .locally_created_topic_list
            .iter()
            .find(|x| x.topic_name.as_ref() == topic_name)
        {
            Some((topic.instance_handle, topic.type_name.to_string()))
        } else if let Some(discovered_topic_data) =
            self.discovered_topic_list
                .iter()
                .find(|&discovered_topic_data| {
                    discovered_topic_data.name() == topic_name
                        && !self.is_topic_ignored(discovered_topic_data.name())
                })
        {
            let qos = TopicQos {
                topic_data: discovered_topic_data.topic_data().clone(),
                durability: discovered_topic_data.durability().clone(),
                deadline: discovered_topic_data.deadline().clone(),
                latency_budget: discovered_topic_data.latency_budget().clone(),
                liveliness: discovered_topic_data.liveliness().clone(),
                reliability: discovered_topic_data.reliability().clone(),
                destination_order: discovered_topic_data.destination_order().clone(),
                history: discovered_topic_data.history().clone(),
                resource_limits: discovered_topic_data.resource_limits().clone(),
                transport_priority: discovered_topic_data.transport_priority().clone(),
                lifespan: discovered_topic_data.lifespan().clone(),
                ownership: discovered_topic_data.ownership().clone(),
                representation: discovered_topic_data.representation().clone(),
            };
            let type_name = discovered_topic_data.type_name.clone();
            let topic_handle = InstanceHandle::new([
                self.instance_handle[0],
                self.instance_handle[1],
                self.instance_handle[2],
                self.instance_handle[3],
                self.instance_handle[4],
                self.instance_handle[5],
                self.instance_handle[6],
                self.instance_handle[7],
                self.instance_handle[8],
                self.instance_handle[9],
                self.instance_handle[10],
                self.instance_handle[11],
                0,
                self.topic_counter.to_ne_bytes()[0],
                self.topic_counter.to_ne_bytes()[1],
                USER_DEFINED_TOPIC,
            ]);
            self.topic_counter += 1;
            let status_condition = DcpsStatusCondition::default();
            let type_information = self
                .type_register
                .register_local_type(Arc::from(type_name.value.as_str()), type_support);
            let mut topic = TopicEntity::new(
                qos,
                Arc::from(type_name.value.as_str()),
                Arc::from(topic_name),
                topic_handle,
                status_condition,
                None,
                StatusMask::default(),
                type_information,
                None,
            );
            topic.enabled = true;

            match self
                .locally_created_topic_list
                .iter_mut()
                .find(|x| x.topic_name == topic.topic_name)
            {
                Some(x) => *x = topic,
                None => self.locally_created_topic_list.push(topic),
            }

            Some((topic_handle, type_name.value))
        } else {
            None
        }
    }

    pub fn add_discovered_reader(&mut self, discovered_reader_data: DiscoveredReaderData) {
        match self.discovered_reader_list.iter_mut().find(|x| {
            x.dds_subscription_data.key() == discovered_reader_data.dds_subscription_data.key()
        }) {
            Some(x) => *x = discovered_reader_data,
            None => self.discovered_reader_list.push(discovered_reader_data),
        }
    }

    pub fn remove_discovered_reader(&mut self, discovered_reader_handle: &InstanceHandle) {
        self.discovered_reader_list
            .retain(|x| &x.dds_subscription_data.key().value != discovered_reader_handle.as_ref());
    }

    pub fn add_discovered_writer(&mut self, discovered_writer_data: DiscoveredWriterData) {
        match self.discovered_writer_list.iter_mut().find(|x| {
            x.dds_publication_data.key() == discovered_writer_data.dds_publication_data.key()
        }) {
            Some(x) => *x = discovered_writer_data,
            None => self.discovered_writer_list.push(discovered_writer_data),
        }
    }

    pub fn remove_subscriber(&mut self, handle: &InstanceHandle) -> Option<UserDefinedSubscriber> {
        let i = self
            .user_defined_subscriber_list
            .iter()
            .position(|x| &x.subscriber_entity.instance_handle == handle)?;

        Some(self.user_defined_subscriber_list.remove(i))
    }

    pub fn remove_publisher(&mut self, handle: &InstanceHandle) -> Option<PublisherEntity> {
        let i = self
            .user_defined_publisher_list
            .iter()
            .position(|x| &x.instance_handle == handle)?;

        Some(self.user_defined_publisher_list.remove(i))
    }

    pub fn is_empty(&self) -> bool {
        let no_user_defined_topics = self
            .locally_created_topic_list
            .iter()
            .filter(|t| !BUILT_IN_TOPIC_NAME_LIST.contains(&t.topic_name.as_ref()))
            .count()
            == 0;

        self.user_defined_publisher_list.is_empty()
            && self.user_defined_subscriber_list.is_empty()
            && self.content_filtered_topic_list.is_empty()
            && no_user_defined_topics
    }
}
